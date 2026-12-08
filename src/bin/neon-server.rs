//! Room server for online play. Owns every table; clients only send actions.
//! Usage: neon-server [bind address, default 0.0.0.0:7777]
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use macroquad::rand;
use neon_poker::net::{clean_chat, clean_name, view_for, C2S, MAX_SEATS, S2C};
use neon_poker::poker::{Action, Diff, Table};

const TURN: Duration = Duration::from_secs(30);
const BETWEEN_HANDS: Duration = Duration::from_secs(6);
const MAX_LINE: u64 = 4096;
const CHAT_GAP: Duration = Duration::from_millis(700); // anti-spam: min time between messages

struct Seat {
    id: u64,
    name: String,
    tx: Option<mpsc::Sender<S2C>>, // None once disconnected
}

struct Room {
    seats: Vec<Seat>,
    host: u64,
    table: Option<Table>,
    deadline: Instant,
    next_hand: Option<Instant>,
    note: String,
}

type Rooms = Arc<Mutex<HashMap<String, Room>>>;

fn main() {
    let addr = std::env::args().nth(1).unwrap_or_else(|| "0.0.0.0:7777".into());
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    rand::srand(seed as u64);
    let listener = TcpListener::bind(&addr).unwrap_or_else(|e| panic!("cannot bind {addr}: {e}"));
    println!("neon-server listening on {addr}");
    let rooms: Rooms = Arc::default();
    {
        let rooms = rooms.clone();
        thread::spawn(move || loop {
            thread::sleep(Duration::from_millis(200));
            tick(&mut rooms.lock().unwrap());
        });
    }
    let ids = Arc::new(AtomicU64::new(1));
    for stream in listener.incoming().flatten() {
        let (rooms, id) = (rooms.clone(), ids.fetch_add(1, Ordering::Relaxed));
        thread::spawn(move || handle(stream, rooms, id));
    }
}

fn handle(stream: TcpStream, rooms: Rooms, id: u64) {
    let _ = stream.set_nodelay(true);
    let Ok(mut w) = stream.try_clone() else { return };
    let (tx, rx) = mpsc::channel::<S2C>();
    thread::spawn(move || {
        for msg in rx {
            let mut line = serde_json::to_string(&msg).expect("serialize");
            line.push('\n');
            if w.write_all(line.as_bytes()).is_err() {
                break;
            }
        }
    });
    let mut reader = BufReader::new(stream);
    let mut room: Option<String> = None;
    let mut last_chat = Instant::now() - CHAT_GAP;
    loop {
        let mut line = String::new();
        match reader.by_ref().take(MAX_LINE).read_line(&mut line) {
            Ok(0) | Err(_) => break,
            _ if !line.ends_with('\n') => break, // over-long line: drop the client
            _ => {}
        }
        let Ok(msg) = serde_json::from_str::<C2S>(&line) else {
            let _ = tx.send(S2C::Error("BAD MESSAGE".into()));
            continue;
        };
        let mut rooms = rooms.lock().unwrap();
        match (msg, &room) {
            (C2S::Create { name }, None) => {
                let code = new_code(&rooms);
                let seat = Seat { id, name: clean_name(&name), tx: Some(tx.clone()) };
                let r = Room { seats: vec![seat], host: id, table: None, deadline: Instant::now(), next_hand: None, note: String::new() };
                broadcast(&r, &code);
                rooms.insert(code.clone(), r);
                room = Some(code);
            }
            (C2S::Join { name, code }, None) => {
                let code = code.trim().to_uppercase();
                let err = match rooms.get_mut(&code) {
                    None => Some("ROOM NOT FOUND"),
                    Some(r) if r.table.is_some() => Some("GAME ALREADY STARTED"),
                    Some(r) if r.seats.len() >= MAX_SEATS => Some("ROOM IS FULL"),
                    Some(r) => {
                        let mut name = clean_name(&name);
                        while r.seats.iter().any(|s| s.name == name) {
                            name = format!("{}{}", name.chars().take(8).collect::<String>(), rand::gen_range(0, 10));
                        }
                        r.seats.push(Seat { id, name, tx: Some(tx.clone()) });
                        broadcast(r, &code);
                        room = Some(code);
                        None
                    }
                };
                if let Some(e) = err {
                    let _ = tx.send(S2C::Error(e.into()));
                }
            }
            (C2S::Start, Some(code)) => {
                if let Some(r) = rooms.get_mut(code) {
                    if r.host == id && r.table.is_none() && r.seats.len() >= 2 {
                        let names: Vec<String> = r.seats.iter().map(|s| s.name.clone()).collect();
                        let mut t = Table::new(Diff::Medium, &names, names.len());
                        t.start_hand();
                        r.table = Some(t);
                        r.note.clear();
                        settle(r);
                        broadcast(r, code);
                    }
                }
            }
            (C2S::Act(a), Some(code)) => {
                if let Some(r) = rooms.get_mut(code) {
                    let seat = r.seats.iter().position(|s| s.id == id);
                    if let (Some(t), Some(seat)) = (&mut r.table, seat) {
                        if t.hand_over.is_none() && t.turn == seat {
                            t.act(a);
                            settle(r);
                            broadcast(r, code);
                        }
                    }
                }
            }
            (C2S::Chat(text), Some(code)) => {
                if let (Some(r), Some(text)) = (rooms.get(code), clean_chat(&text)) {
                    if last_chat.elapsed() < CHAT_GAP {
                        let _ = tx.send(S2C::Error("SLOW DOWN".into()));
                    } else if let Some(me) = r.seats.iter().find(|s| s.id == id) {
                        last_chat = Instant::now();
                        for s in &r.seats {
                            if let Some(tx) = &s.tx {
                                let _ = tx.send(S2C::Chat { from: me.name.clone(), text: text.clone() });
                            }
                        }
                    }
                }
            }
            (C2S::Leave, _) => break,
            _ => {
                let _ = tx.send(S2C::Error("NOT ALLOWED NOW".into()));
            }
        }
    }
    if let Some(code) = room {
        leave(&mut rooms.lock().unwrap(), &code, id);
    }
}

fn leave(rooms: &mut HashMap<String, Room>, code: &str, id: u64) {
    let Some(r) = rooms.get_mut(code) else { return };
    let Some(i) = r.seats.iter().position(|s| s.id == id) else { return };
    if let Some(t) = &mut r.table {
        // mid-game: keep the seat so indexes stay valid, but sit the player out
        r.seats[i].tx = None;
        t.players[i].away = true;
        settle(r);
    } else {
        r.seats.remove(i);
    }
    if r.host == id {
        if let Some(s) = r.seats.iter().find(|s| s.tx.is_some()) {
            r.host = s.id;
        }
    }
    if r.seats.iter().all(|s| s.tx.is_none()) {
        rooms.remove(code);
    } else {
        broadcast(r, code);
    }
}

/// After any change: fold for away players, arm the turn timer or schedule the next hand.
fn settle(r: &mut Room) {
    let Some(t) = &mut r.table else { return };
    while t.hand_over.is_none() && t.players[t.turn].away {
        t.act(Action::Fold);
    }
    if t.hand_over.is_some() {
        r.next_hand.get_or_insert(Instant::now() + BETWEEN_HANDS);
    } else {
        r.deadline = Instant::now() + TURN;
    }
}

fn tick(rooms: &mut HashMap<String, Room>) {
    let now = Instant::now();
    for (code, r) in rooms.iter_mut() {
        let Some(t) = &mut r.table else { continue };
        if t.hand_over.is_none() && now > r.deadline {
            let to_call = t.current_bet - t.players[t.turn].bet;
            t.act(if to_call == 0 { Action::Call } else { Action::Fold });
            settle(r);
            broadcast(r, code);
        } else if r.next_hand.is_some_and(|at| now > at) {
            r.next_hand = None;
            let alive: Vec<usize> = (0..t.players.len()).filter(|&i| t.players[i].chips > 0 && !t.players[i].away).collect();
            if alive.len() >= 2 {
                t.start_hand();
                settle(r);
            } else {
                // game over: back to the lobby, without the players who left
                r.note = match alive.first() {
                    Some(&w) => format!("{} WON THE LAST GAME", t.players[w].name),
                    None => String::new(),
                };
                r.table = None;
                r.seats.retain(|s| s.tx.is_some());
            }
            broadcast(r, code);
        }
    }
}

fn broadcast(r: &Room, code: &str) {
    let host = r.seats.iter().position(|s| s.id == r.host).unwrap_or(0);
    let secs_left = r.deadline.saturating_duration_since(Instant::now()).as_secs_f32();
    for (i, s) in r.seats.iter().enumerate() {
        let Some(tx) = &s.tx else { continue };
        let msg = match &r.table {
            Some(t) => S2C::State { table: view_for(t, i), secs_left },
            None => S2C::Lobby {
                code: code.into(),
                players: r.seats.iter().map(|s| s.name.clone()).collect(),
                host,
                you: i,
                note: r.note.clone(),
            },
        };
        let _ = tx.send(msg);
    }
}

fn new_code(rooms: &HashMap<String, Room>) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789"; // no 0/O or 1/I
    loop {
        let code: String = (0..6).map(|_| ALPHABET[rand::gen_range(0, ALPHABET.len())] as char).collect();
        if !rooms.contains_key(&code) {
            return code;
        }
    }
}

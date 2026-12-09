//! Online play: the wire protocol (one JSON message per WebSocket text frame) and a client connection.
use std::sync::mpsc;

use serde::{Deserialize, Serialize};

use crate::poker::{Action, Card, Table};

pub const MAX_SEATS: usize = 6;
pub const NAME_MAX: usize = 10;
pub const CHAT_MAX: usize = 100;
/// Set NEON_SERVER at build time (e.g. wss://my-server.onrender.com) to point a release at your server.
pub const DEFAULT_SERVER: &str = match option_env!("NEON_SERVER") {
    Some(s) if !s.is_empty() => s, // CI passes "" when the variable is unset
    _ => "ws://127.0.0.1:7777",
};

/// Accepts a bare "host:port" too, for profiles saved before the WebSocket switch.
pub fn ws_url(addr: &str) -> String {
    if addr.contains("://") { addr.to_string() } else { format!("ws://{addr}") }
}

#[derive(Debug, Serialize, Deserialize)]
pub enum C2S {
    Create { name: String },
    Join { name: String, code: String },
    Start,
    Act(Action),
    Chat(String),
    Leave,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum S2C {
    Lobby { code: String, players: Vec<String>, host: usize, you: usize, note: String },
    /// The table as seen from your seat: you are always player 0, others' cards are hidden.
    State { table: Table, secs_left: f32 },
    Chat { from: String, text: String },
    Error(String),
    /// Never sent by the server: the client's reader reports a dropped connection with it.
    Disconnected,
}

/// Server-side: what seat `seat` may see. Rotates so the viewer is player 0, hides unseen hole cards.
pub fn view_for(t: &Table, seat: usize) -> Table {
    let mut v = t.clone();
    let n = v.players.len();
    for (i, p) in v.players.iter_mut().enumerate() {
        let show = i == seat || (t.showdown && p.live());
        if !show {
            p.hole = p.hole.iter().map(|_| Card { rank: 2, suit: 0 }).collect();
        }
        p.ai = i != seat; // client-side meaning: "not controlled from this screen"
    }
    v.players.rotate_left(seat);
    v.dealer = (v.dealer + n - seat) % n;
    v.turn = (v.turn + n - seat) % n;
    v
}

/// Letters the embedded VT323 font has: Latin-1, Latin Extended-A and all of Vietnamese.
fn is_font_letter(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(c, '\u{C0}'..='\u{17E}' | '\u{1A0}' | '\u{1A1}' | '\u{1AF}' | '\u{1B0}' | '\u{1EA0}'..='\u{1EF9}') && c.is_alphabetic()
}

/// Chat text the font can draw, at most CHAT_MAX chars; None if nothing is left.
pub fn clean_chat(s: &str) -> Option<String> {
    let t: String = s.chars().filter(|&c| c.is_ascii_graphic() || c == ' ' || is_font_letter(c)).collect();
    let t: String = t.trim().chars().take(CHAT_MAX).collect();
    (!t.is_empty()).then_some(t)
}

/// Keeps what the pixel font can draw; never empty.
pub fn clean_name(s: &str) -> String {
    let n: String = s.chars().filter(|&c| is_font_letter(c) || c == ' ' || c == '_').collect();
    let n: String = n.trim().chars().take(NAME_MAX).collect();
    let n = n.trim_end().to_uppercase();
    if n.is_empty() { "PLAYER".into() } else { n }
}

/// A server connection. Connecting happens in the background; failure arrives as S2C::Disconnected.
pub struct Client {
    out: mpsc::Sender<String>,
    rx: mpsc::Receiver<S2C>,
}

impl Client {
    pub fn connect(addr: &str) -> Client {
        let (out, out_rx) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        sock::run(ws_url(addr), out_rx, tx);
        Client { out, rx }
    }

    pub fn send(&mut self, m: &C2S) {
        let _ = self.out.send(serde_json::to_string(m).expect("serialize")); // a dead socket shows up as Disconnected
    }

    pub fn poll(&self) -> Vec<S2C> {
        #[cfg(target_arch = "wasm32")]
        sock::pump();
        self.rx.try_iter().collect()
    }
}
// Dropping a Client drops `out`, which closes the socket.

#[cfg(not(target_arch = "wasm32"))]
mod sock {
    use super::S2C;
    use std::io::ErrorKind;
    use std::sync::mpsc::{Receiver, Sender, TryRecvError};
    use std::time::Duration;
    use tungstenite::stream::MaybeTlsStream;
    use tungstenite::{Error, Message};

    pub fn run(url: String, out: Receiver<String>, tx: Sender<S2C>) {
        std::thread::spawn(move || {
            if let Ok((mut ws, _)) = tungstenite::connect(url.as_str()) {
                let tcp = match ws.get_ref() {
                    MaybeTlsStream::Plain(s) => Some(s),
                    MaybeTlsStream::NativeTls(s) => Some(s.get_ref()),
                    _ => None,
                };
                if let Some(tcp) = tcp {
                    let _ = tcp.set_nodelay(true);
                    let _ = tcp.set_read_timeout(Some(Duration::from_millis(30))); // so this loop can also send
                }
                'conn: loop {
                    loop {
                        match out.try_recv() {
                            Ok(m) => {
                                if ws.send(Message::text(m)).is_err() {
                                    break 'conn;
                                }
                            }
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => {
                                let _ = ws.close(None);
                                break 'conn;
                            }
                        }
                    }
                    match ws.read() {
                        Ok(Message::Text(t)) => {
                            if let Ok(msg) = serde_json::from_str(t.as_str()) {
                                let _ = tx.send(msg);
                            }
                        }
                        Ok(Message::Close(_)) => break,
                        Ok(_) => {}
                        Err(Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                        Err(_) => break,
                    }
                }
            }
            let _ = tx.send(S2C::Disconnected);
        });
    }
}

#[cfg(target_arch = "wasm32")]
mod sock {
    //! One browser WebSocket at a time, driven from web/ws.js.
    use super::S2C;
    use std::cell::RefCell;
    use std::sync::mpsc::{Receiver, Sender, TryRecvError};

    extern "C" {
        fn neon_ws_open(ptr: *const u8, len: usize);
        fn neon_ws_send(ptr: *const u8, len: usize);
        fn neon_ws_close();
        /// Bytes in the next received message; -1 if none yet, -2 if the socket is closed.
        fn neon_ws_next_len() -> i32;
        fn neon_ws_take(ptr: *mut u8);
    }

    thread_local! {
        static LINK: RefCell<Option<(Receiver<String>, Sender<S2C>)>> = const { RefCell::new(None) };
    }

    pub fn run(url: String, out: Receiver<String>, tx: Sender<S2C>) {
        unsafe { neon_ws_open(url.as_ptr(), url.len()) };
        LINK.with(|l| *l.borrow_mut() = Some((out, tx)));
    }

    pub fn pump() {
        LINK.with(|l| {
            let mut l = l.borrow_mut();
            let Some((out, tx)) = l.as_ref() else { return };
            loop {
                match out.try_recv() {
                    Ok(m) => unsafe { neon_ws_send(m.as_ptr(), m.len()) },
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        unsafe { neon_ws_close() };
                        *l = None;
                        return;
                    }
                }
            }
            loop {
                let n = unsafe { neon_ws_next_len() };
                if n == -2 {
                    let _ = tx.send(S2C::Disconnected);
                    *l = None;
                    return;
                }
                if n < 0 {
                    return;
                }
                let mut buf = vec![0u8; n as usize];
                unsafe { neon_ws_take(buf.as_mut_ptr()) };
                if let Ok(msg) = serde_json::from_slice(&buf) {
                    let _ = tx.send(msg);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::poker::Diff;

    #[test]
    fn view_hides_and_rotates() {
        let names: Vec<String> = ["A", "B", "C"].map(String::from).to_vec();
        let mut t = Table::new(Diff::Medium, &names, 3);
        t.start_hand();
        let v = view_for(&t, 1);
        assert_eq!(v.players[0].name, "B");
        assert_eq!(v.players[0].hole, t.players[1].hole);
        assert!(v.players[1].hole.iter().all(|c| *c == Card { rank: 2, suit: 0 }));
        assert!(!v.players[0].ai && v.players[1].ai);
        assert_eq!(v.players[v.turn].name, t.players[t.turn].name);
        assert_eq!(v.players[v.dealer].name, t.players[t.dealer].name);
        // the hidden deck never goes over the wire
        assert!(!serde_json::to_string(&v).unwrap().contains("deck"));
        // and what the client parses back is the same table
        let msg = serde_json::to_string(&S2C::State { table: v, secs_left: 30.0 }).unwrap();
        let S2C::State { table: back, .. } = serde_json::from_str(&msg).unwrap() else { panic!() };
        assert_eq!(back.players[0].hole, t.players[1].hole);
        assert_eq!(back.pot(), t.pot());
    }

    #[test]
    fn names_are_cleaned() {
        assert_eq!(clean_name("  bob\n<script>"), "BOBSCRIPT");
        assert_eq!(clean_name("\u{1F600}"), "PLAYER");
        assert_eq!(clean_name("abcdefghijklmnop").len(), NAME_MAX);
        assert_eq!(clean_name("Dũng"), "DŨNG");
        assert_eq!(clean_name("nguyễn ơi"), "NGUYỄN ƠI");
    }

    #[test]
    fn chat_is_cleaned() {
        assert_eq!(clean_chat("  Chào cả nhà, ĐI ĐÂU? 😀 ").as_deref(), Some("Chào cả nhà, ĐI ĐÂU?"));
        assert_eq!(clean_chat("x\u{200B}y\u{301}").as_deref(), Some("xy")); // invisible / combining marks dropped
        assert_eq!(clean_chat("\n\t 😀"), None);
        assert_eq!(clean_chat(&"x".repeat(500)).unwrap().len(), CHAT_MAX);
    }
}

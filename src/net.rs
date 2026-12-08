//! Online play: the wire protocol (one JSON message per line over TCP) and a client connection.
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::poker::{Action, Card, Table};

pub const MAX_SEATS: usize = 6;
pub const NAME_MAX: usize = 10;
pub const CHAT_MAX: usize = 100;
pub const DEFAULT_SERVER: &str = "127.0.0.1:7777";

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

/// Vietnamese letters to their plain base letter ("Dũng" -> "Dung"): the pixel font is ASCII only.
pub fn strip_accents(s: &str) -> String {
    const GROUPS: [(&str, char); 7] = [
        ("àáạảãâầấậẩẫăằắặẳẵ", 'a'),
        ("èéẹẻẽêềếệểễ", 'e'),
        ("ìíịỉĩ", 'i'),
        ("òóọỏõôồốộổỗơờớợởỡ", 'o'),
        ("ùúụủũưừứựửữ", 'u'),
        ("ỳýỵỷỹ", 'y'),
        ("đ", 'd'),
    ];
    s.chars()
        .map(|c| {
            let lower = c.to_lowercase().next().unwrap_or(c);
            match GROUPS.iter().find(|(g, _)| g.contains(lower)) {
                Some(&(_, base)) if c.is_uppercase() => base.to_ascii_uppercase(),
                Some(&(_, base)) => base,
                None => c,
            }
        })
        .collect()
}

/// Chat text the font can draw, at most CHAT_MAX chars; None if nothing is left.
pub fn clean_chat(s: &str) -> Option<String> {
    let t: String = strip_accents(s).chars().filter(|c| c.is_ascii_graphic() || *c == ' ').collect();
    let t: String = t.trim().chars().take(CHAT_MAX).collect();
    (!t.is_empty()).then_some(t)
}

/// Keeps what the pixel font can draw; never empty.
pub fn clean_name(s: &str) -> String {
    let n: String = strip_accents(s).chars().filter(|c| c.is_ascii_alphanumeric() || *c == ' ' || *c == '_').collect();
    let n: String = n.trim().chars().take(NAME_MAX).collect();
    let n = n.trim_end().to_uppercase();
    if n.is_empty() { "PLAYER".into() } else { n }
}

pub struct Client {
    stream: TcpStream,
    rx: mpsc::Receiver<S2C>,
}

impl Client {
    // shortcut: connects on the calling (UI) thread, freezing up to 3 s on a dead address
    pub fn connect(addr: &str) -> std::io::Result<Client> {
        let a = addr
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "bad address"))?;
        let stream = TcpStream::connect_timeout(&a, Duration::from_secs(3))?;
        stream.set_nodelay(true)?;
        let reader = BufReader::new(stream.try_clone()?);
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for line in reader.lines() {
                let Ok(line) = line else { break };
                if let Ok(msg) = serde_json::from_str(&line) {
                    if tx.send(msg).is_err() {
                        return;
                    }
                }
            }
            let _ = tx.send(S2C::Disconnected);
        });
        Ok(Client { stream, rx })
    }

    pub fn send(&mut self, m: &C2S) {
        let mut line = serde_json::to_string(m).expect("serialize");
        line.push('\n');
        let _ = self.stream.write_all(line.as_bytes()); // a dead socket shows up as Disconnected
    }

    pub fn poll(&self) -> Vec<S2C> {
        self.rx.try_iter().collect()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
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
        assert_eq!(clean_name("Dũng"), "DUNG");
    }

    #[test]
    fn chat_is_cleaned() {
        assert_eq!(clean_chat("  Chào cả nhà, ĐI ĐÂU? 😀 ").as_deref(), Some("Chao ca nha, DI DAU?"));
        assert_eq!(clean_chat("\n\t 😀"), None);
        assert_eq!(clean_chat(&"x".repeat(500)).unwrap().len(), CHAT_MAX);
    }
}

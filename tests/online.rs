//! Starts the real server and talks to it over WebSocket with the game's client.
use neon_poker::net::{Client, C2S, S2C};
use std::time::{Duration, Instant};

#[test]
fn create_and_join_over_websocket() {
    let mut server = std::process::Command::new(env!("CARGO_BIN_EXE_neon-server")).env("PORT", "17777").spawn().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let wait = |c: &Client| {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(m) = c.poll().into_iter().next() {
                return m;
            }
            assert!(Instant::now() < end, "no reply");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let mut a = Client::connect("127.0.0.1:17777"); // bare host:port still works
    a.send(&C2S::Create { name: "ann".into() });
    let S2C::Lobby { code, .. } = wait(&a) else { panic!() };
    let mut b = Client::connect("ws://127.0.0.1:17777");
    b.send(&C2S::Join { name: "bob".into(), code: code.clone() });
    let S2C::Lobby { players, .. } = wait(&b) else { panic!() };
    assert_eq!(players, ["ANN", "BOB"]);
    server.kill().unwrap();
}

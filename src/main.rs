mod poker;
mod sfx;

use std::collections::HashMap;
use std::f32::consts::PI;

use macroquad::prelude::*;
use poker::{Action, Card, Diff, Player, Table};
use sfx::Snd;

const INK: Color = Color::new(0.12, 0.08, 0.18, 1.0);
const TEAL: Color = Color::new(0.10, 0.65, 0.70, 1.0);
const ORANGE: Color = Color::new(0.95, 0.45, 0.15, 1.0);
const RED: Color = Color::new(0.85, 0.22, 0.30, 1.0);
const PLUM: Color = Color::new(0.55, 0.16, 0.36, 1.0);
const DARK: Color = Color::new(0.16, 0.13, 0.24, 1.0);
const GOLD: Color = Color::new(1.0, 0.80, 0.25, 1.0);

const DECK: Vec2 = vec2(640.0, 185.0);
const POT: Vec2 = vec2(640.0, 240.0);
const BOARD: usize = 9; // slot owner id for community cards

// ---------------------------------------------------------------- card art

fn draw_suit(s: u8, cx: f32, cy: f32, r: f32, col: Color) {
    let stem = |col| {
        draw_triangle(vec2(cx, cy), vec2(cx - r * 0.35, cy + r), vec2(cx + r * 0.35, cy + r), col)
    };
    match s {
        0 => {
            draw_circle(cx - r * 0.5, cy - r * 0.3, r * 0.55, col);
            draw_circle(cx + r * 0.5, cy - r * 0.3, r * 0.55, col);
            draw_triangle(
                vec2(cx - r * 1.03, cy - r * 0.15),
                vec2(cx + r * 1.03, cy - r * 0.15),
                vec2(cx, cy + r),
                col,
            );
        }
        1 => {
            let (l, rr) = (vec2(cx - r * 0.7, cy), vec2(cx + r * 0.7, cy));
            draw_triangle(vec2(cx, cy - r), l, rr, col);
            draw_triangle(vec2(cx, cy + r), l, rr, col);
        }
        2 => {
            draw_circle(cx, cy - r * 0.45, r * 0.45, col);
            draw_circle(cx - r * 0.5, cy + r * 0.15, r * 0.45, col);
            draw_circle(cx + r * 0.5, cy + r * 0.15, r * 0.45, col);
            stem(col);
        }
        _ => {
            draw_circle(cx - r * 0.5, cy + r * 0.2, r * 0.5, col);
            draw_circle(cx + r * 0.5, cy + r * 0.2, r * 0.5, col);
            draw_triangle(vec2(cx - r, cy + r * 0.05), vec2(cx + r, cy + r * 0.05), vec2(cx, cy - r), col);
            stem(col);
        }
    }
}

/// Card face (or back when `None`) at (0,0), width `w`. Only used to bake textures.
fn paint_card(c: Option<Card>, w: f32) {
    let (h, s) = (w * 1.4, w / 100.0);
    let Some(c) = c else {
        draw_rectangle(0.0, 0.0, w, h, PLUM);
        for k in 0..6 {
            let y = 18.0 * s + k as f32 * 20.0 * s;
            draw_line(10.0 * s, y, w - 10.0 * s, y + 14.0 * s, 2.0 * s, Color::new(1.0, 1.0, 1.0, 0.08));
        }
        draw_rectangle_lines(8.0 * s, 8.0 * s, w - 16.0 * s, h - 16.0 * s, 3.0 * s, GOLD);
        draw_suit(1, w / 2.0, h / 2.0, 22.0 * s, GOLD);
        draw_rectangle_lines(0.0, 0.0, w, h, 4.0 * s, INK);
        return;
    };
    draw_rectangle(0.0, 0.0, w, h, Color::from_rgba(246, 238, 222, 255));
    draw_rectangle_lines(0.0, 0.0, w, h, 4.0 * s, INK);
    let col = if c.suit < 2 { Color::from_rgba(214, 52, 72, 255) } else { Color::from_rgba(44, 42, 90, 255) };
    draw_text(&c.label(), 8.0 * s, 32.0 * s, 36.0 * s, col);
    draw_suit(c.suit, w - 20.0 * s, 20.0 * s, 9.0 * s, col);
    draw_suit(c.suit, w / 2.0, h / 2.0 + 12.0 * s, 26.0 * s, col);
}

/// 52 faces + back (index 52), rendered once so cards can be rotated and flipped.
/// The render targets must outlive their textures, or the GL textures get freed and reused.
fn bake_cards() -> (Vec<RenderTarget>, Vec<Texture2D>) {
    let faces = (0..4).flat_map(|s| (2..=14).map(move |r| Some(Card { rank: r, suit: s })));
    let rts: Vec<RenderTarget> = faces
        .chain([None])
        .map(|c| {
            let rt = render_target(200, 280);
            rt.texture.set_filter(FilterMode::Linear);
            let mut cam = Camera2D::from_display_rect(Rect::new(0.0, 0.0, 200.0, 280.0));
            cam.render_target = Some(rt.clone());
            set_camera(&cam);
            clear_background(BLANK);
            paint_card(c, 200.0);
            rt
        })
        .collect();
    set_default_camera();
    let tex = rts.iter().map(|rt| rt.texture.clone()).collect();
    (rts, tex)
}

fn tex_index(c: Card) -> usize {
    c.suit as usize * 13 + c.rank as usize - 2
}

// ---------------------------------------------------------------- effects

/// One card on the table, easing toward wherever the game state says it belongs.
struct Slot {
    face: usize, // texture index
    pos: Vec2,
    rot: f32,
    w: f32,
    flip: f32, // 0 = back, 1 = face
    alpha: f32,
    start: f32, // time it leaves the deck
    launched: bool,
}

struct Chip {
    from: Vec2,
    to: Vec2,
    start: f32,
    col: Color,
}

struct Popup {
    text: String,
    pos: Vec2,
    born: f32,
    col: Color,
}

#[derive(Default)]
struct Fx {
    slots: HashMap<(usize, usize), Slot>,
    leaving: Vec<Slot>,
    next_deal: f32,
    chips: Vec<Chip>,
    popups: Vec<Popup>,
    prev_chips: Vec<i32>,
    prev_last: Vec<String>,
    hand_no: u32,
    shake: f32,
    sounds: Vec<(f32, Snd)>, // (when, what)
}

impl Fx {
    /// True while cards are still flying, so nobody acts mid-animation.
    fn busy(&self, now: f32) -> bool {
        now < self.next_deal + 0.45
    }

    fn slot(&mut self, key: (usize, usize), face: usize, now: f32) -> &mut Slot {
        let next = &mut self.next_deal;
        self.slots.entry(key).or_insert_with(|| {
            let start = next.max(now);
            *next = start + 0.13;
            Slot { face, pos: DECK, rot: rand::gen_range(-2.5, 2.5), w: 56.0, flip: 0.0, alpha: 1.0, start, launched: false }
        })
    }
}

/// Above the seat, or below it for the top seat so it stays on screen.
fn popup_at(seat: Vec2) -> Vec2 {
    vec2(seat.x, if seat.y < 150.0 { seat.y + 90.0 } else { seat.y - 50.0 })
}

fn ease(cur: f32, goal: f32, rate: f32, dt: f32) -> f32 {
    cur + (goal - cur) * (1.0 - (-rate * dt).exp())
}

/// Moves a slot toward its target; returns true once it has landed.
fn steer(s: &mut Slot, to: Vec2, rot: f32, w: f32, face_up: bool, now: f32, dt: f32) -> bool {
    if now < s.start {
        return false;
    }
    if !s.launched {
        s.launched = true;
        sfx::play(Snd::Deal);
    }
    let was_up = s.flip > 0.5;
    s.pos.x = ease(s.pos.x, to.x, 9.0, dt);
    s.pos.y = ease(s.pos.y, to.y, 9.0, dt);
    s.rot = ease(s.rot, rot, 8.0, dt);
    s.w = ease(s.w, w, 8.0, dt);
    let landed = s.pos.distance(to) < 6.0;
    let goal = if face_up && landed { 1.0 } else if face_up { s.flip } else { 0.0 };
    s.flip = ease(s.flip, goal, 10.0, dt);
    if !was_up && s.flip > 0.5 {
        sfx::play(Snd::Flip);
    }
    landed
}

fn draw_slot(s: &Slot, tex: &[Texture2D], now: f32) {
    if now < s.start || s.alpha <= 0.01 {
        return;
    }
    let squash = (s.flip * PI).cos().abs().max(0.03);
    let t = &tex[if s.flip > 0.5 { s.face } else { 52 }];
    let (w, h) = (s.w * squash, s.w * 1.4);
    let params = || DrawTextureParams { dest_size: Some(vec2(w, h)), rotation: s.rot, flip_y: true, ..Default::default() };
    // cards closer to the deck are "in the air": bigger shadow offset
    let lift = 5.0 + (1.0 - squash) * 10.0;
    draw_texture_ex(t, s.pos.x - w / 2.0 + lift, s.pos.y - h / 2.0 + lift * 1.3, Color::new(0.0, 0.0, 0.0, 0.35 * s.alpha), params());
    draw_texture_ex(t, s.pos.x - w / 2.0, s.pos.y - h / 2.0, Color::new(1.0, 1.0, 1.0, s.alpha), params());
}

fn draw_chip(p: Vec2, col: Color) {
    draw_circle(p.x + 2.0, p.y + 3.0, 10.0, Color::new(0.0, 0.0, 0.0, 0.4));
    draw_circle(p.x, p.y, 10.0, col);
    draw_circle_lines(p.x, p.y, 10.0, 2.0, INK);
    draw_circle_lines(p.x, p.y, 6.0, 2.0, Color::new(1.0, 1.0, 1.0, 0.7));
}

// ---------------------------------------------------------------- ui bits

fn text_center(s: &str, cx: f32, y: f32, size: f32, col: Color) {
    let m = measure_text(s, None, size as u16, 1.0);
    draw_text(s, cx - m.width / 2.0, y, size, col);
}

fn panel(x: f32, y: f32, w: f32, h: f32, col: Color) {
    draw_rectangle(x + 4.0, y + 5.0, w, h, Color::new(0.0, 0.0, 0.0, 0.45));
    draw_rectangle(x, y, w, h, col);
    draw_rectangle_lines(x, y, w, h, 3.0, INK);
}

fn button(x: f32, y: f32, w: f32, h: f32, label: &str, col: Color, enabled: bool) -> bool {
    let (mx, my) = mouse_position();
    let hover = enabled && Rect::new(x, y, w, h).contains(vec2(mx, my));
    let off = if hover { -3.0 } else { 0.0 };
    let c = if !enabled {
        Color::new(0.35, 0.33, 0.4, 1.0)
    } else if hover {
        Color::new(col.r * 1.15, col.g * 1.15, col.b * 1.15, 1.0)
    } else {
        col
    };
    panel(x, y + off, w, h, c);
    text_center(label, x + w / 2.0, y + off + h / 2.0 + 10.0, 30.0, WHITE);
    let clicked = hover && is_mouse_button_pressed(MouseButton::Left);
    if clicked {
        sfx::play(Snd::Click);
    }
    clicked
}

/// AI seat layout: (panel x, panel y, cards x, cards y).
fn ai_seats(n: usize) -> &'static [(f32, f32, f32, f32)] {
    const LEFT: (f32, f32, f32, f32) = (40.0, 300.0, 225.0, 285.0);
    const TOP: (f32, f32, f32, f32) = (440.0, 40.0, 625.0, 30.0);
    const RIGHT: (f32, f32, f32, f32) = (1070.0, 300.0, 935.0, 285.0);
    match n {
        1 => &[TOP],
        2 => &[LEFT, RIGHT],
        _ => &[LEFT, TOP, RIGHT],
    }
}

const ME_PANEL: (f32, f32) = (330.0, 470.0);

fn seat_center(i: usize, n_ai: usize) -> Vec2 {
    if i == 0 {
        vec2(ME_PANEL.0 + 85.0, ME_PANEL.1 + 40.0)
    } else {
        let (px, py, ..) = ai_seats(n_ai)[i - 1];
        vec2(px + 85.0, py + 40.0)
    }
}

fn seat_panel(p: &Player, x: f32, y: f32, my_turn: bool, dealer: bool, t: f32) {
    let col = if p.in_hand || p.chips > 0 { DARK } else { Color::new(0.1, 0.1, 0.12, 0.8) };
    panel(x, y, 170.0, 80.0, col);
    if my_turn {
        let a = 0.6 + (t * 6.0).sin() * 0.4;
        draw_rectangle_lines(x - 4.0, y - 4.0, 178.0, 88.0, 4.0, Color::new(1.0, 0.8, 0.25, a));
    }
    draw_text(&p.name, x + 12.0, y + 28.0, 28.0, WHITE);
    draw_text(&format!("${}", p.chips), x + 12.0, y + 58.0, 30.0, GOLD);
    if dealer {
        draw_circle(x + 150.0, y + 20.0, 13.0, WHITE);
        text_center("D", x + 150.0, y + 27.0, 22.0, INK);
    }
    let status = if !p.in_hand && p.chips == 0 {
        "OUT".to_string()
    } else if my_turn && p.ai {
        ".".repeat(1 + (t * 3.0) as usize % 3)
    } else {
        p.last.clone()
    };
    let c = if p.folded { LIGHTGRAY } else { TEAL };
    text_center(&status, x + 85.0, y + 104.0, 24.0, c);
    if p.bet > 0 {
        text_center(&format!("BET {}", p.bet), x + 85.0, y + 128.0, 24.0, ORANGE);
    }
}

// ---------------------------------------------------------------- background

const VERT: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
varying lowp vec2 uv;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1);
    uv = texcoord;
}"#;

// Pixelated, posterized swirl background.
const FRAG: &str = r#"#version 100
precision mediump float;
varying lowp vec2 uv;
uniform vec4 _Time;
void main() {
    vec2 g = floor(uv * vec2(320.0, 180.0)) / vec2(320.0, 180.0);
    vec2 p = g * 2.0 - 1.0;
    p.x *= 1.777;
    float t = _Time.x * 0.25;
    float r = length(p);
    float a = atan(p.y, p.x + 0.0001) + r * 2.2 - t * 1.4;
    vec2 q = vec2(cos(a), sin(a)) * r;
    float v = sin(q.x * 5.0 + t * 2.0) + sin(q.y * 5.0 - t * 1.3) + sin((q.x + q.y) * 3.0 + t);
    v = floor(v * 2.0) / 2.0;
    vec3 c1 = vec3(0.14, 0.06, 0.26);
    vec3 c2 = vec3(0.04, 0.30, 0.36);
    vec3 c3 = vec3(0.50, 0.16, 0.36);
    vec3 col = mix(c1, c2, smoothstep(-1.5, 0.5, v));
    col = mix(col, c3, smoothstep(0.5, 2.5, v));
    col *= 1.0 - 0.18 * r * r;
    gl_FragColor = vec4(col, 1.0);
}"#;

fn conf() -> Conf {
    Conf {
        window_title: "Neon Hold'em".into(),
        window_width: 1280,
        window_height: 720,
        window_resizable: false,
        ..Default::default()
    }
}

// ---------------------------------------------------------------- per-frame fx

/// Syncs card slots, chips and popups with the table state.
fn update_fx(fx: &mut Fx, tb: &Table, now: f32, dt: f32) {
    let n = tb.players.len();
    if fx.hand_no != tb.hand_no {
        // sweep last hand's cards back into the deck, then deal fresh
        fx.hand_no = tb.hand_no;
        if !fx.slots.is_empty() {
            fx.sounds.push((now, Snd::Fold));
        }
        fx.leaving.extend(fx.slots.drain().map(|(_, s)| s));
        fx.next_deal = now + 0.35;
        fx.prev_last = vec![String::new(); n];
    }
    if fx.prev_chips.len() != n {
        fx.prev_chips = tb.players.iter().map(|p| p.chips + p.total).collect();
        fx.prev_last = vec![String::new(); n];
    }

    // chips: money that left a stack flies to the pot, money that arrived flies from it
    let palette = [GOLD, RED, TEAL, ORANGE];
    for i in 0..n {
        let d = fx.prev_chips[i] - tb.players[i].chips;
        if d != 0 {
            let count = (2 + d.abs() / 40).min(12);
            let seat = seat_center(i, n - 1);
            let won = d < 0;
            let t0 = if won { fx.next_deal.max(now) + 0.8 } else { now };
            for k in 0..count {
                let jitter = vec2(rand::gen_range(-18.0, 18.0), rand::gen_range(-10.0, 10.0));
                let (from, to) = if won { (POT + jitter, seat) } else { (seat, POT + jitter) };
                let col = palette[(k as usize + i) % 4];
                fx.chips.push(Chip { from, to, start: t0 + k as f32 * 0.04, col });
                if k % 2 == 0 {
                    fx.sounds.push((t0 + k as f32 * 0.04 + 0.5, Snd::Chip)); // on landing
                }
            }
            if won && i == 0 {
                fx.sounds.push((t0, Snd::Win));
            }
            if won {
                fx.popups.push(Popup { text: format!("+{}", -d), pos: popup_at(seat), born: t0 + 0.3, col: GOLD });
            }
            fx.prev_chips[i] = tb.players[i].chips;
        }
        let last = &tb.players[i].last;
        if *last != fx.prev_last[i] {
            if !last.is_empty() {
                let col = match last.as_str() {
                    "FOLD" => LIGHTGRAY,
                    "CHECK" => TEAL,
                    l if l.starts_with("CALL") => TEAL,
                    "ALL IN" => RED,
                    _ => ORANGE,
                };
                if last == "ALL IN" {
                    fx.shake = 0.5;
                }
                match last.as_str() {
                    "CHECK" => fx.sounds.push((now, Snd::Check)),
                    "FOLD" => fx.sounds.push((now, Snd::Fold)),
                    "ALL IN" => fx.sounds.push((now, Snd::AllIn)),
                    _ => {}
                }
                fx.popups.push(Popup { text: last.clone(), pos: popup_at(seat_center(i, n - 1)), born: now, col });
            }
            fx.prev_last[i] = last.clone();
        }
    }

    // cards: deal order is card 1 to everyone left of the button, then card 2, then the board
    for j in 0..2 {
        for k in 1..=n {
            let i = (tb.dealer + k) % n;
            if let Some(&c) = tb.players[i].hole.get(j) {
                fx.slot((i, j), tex_index(c), now);
            }
        }
    }
    for (k, &c) in tb.board.iter().enumerate() {
        fx.slot((BOARD, k), tex_index(c), now);
    }

    let reveal = tb.showdown && now > fx.next_deal + 0.2;
    let (mx, my) = mouse_position();
    for (&(i, j), s) in fx.slots.iter_mut() {
        let fan = (j as f32 - 0.5) * 0.14;
        let (to, rot, w, up) = if i == BOARD {
            (vec2(640.0 - 160.0 + j as f32 * 80.0, 329.0), 0.0, 70.0, true)
        } else if tb.players[i].folded {
            // mucked: fly into the middle, spin and fade
            let spin = ((i * 7 + j * 3) % 5) as f32 - 2.0;
            s.alpha = (s.pos.distance(DECK) / 160.0).clamp(0.0, 1.0);
            (DECK, spin, 56.0, false)
        } else if i == 0 {
            let c = vec2(590.0 + j as f32 * 100.0, 528.0);
            let hover = Rect::new(535.0, 450.0, 210.0, 150.0).contains(vec2(mx, my));
            let tilt = if hover { (mx - c.x) * 0.0015 } else { 0.0 };
            let bob = (now * 1.6 + j as f32).sin() * 0.025;
            let to = c - vec2(0.0, if hover { 14.0 } else { 0.0 });
            (to, fan + tilt + bob, 90.0, true)
        } else {
            let (_, _, cx, cy) = ai_seats(n - 1)[i - 1];
            (vec2(cx + 28.0 + j as f32 * 62.0, cy + 39.0), fan, 56.0, reveal)
        };
        steer(s, to, rot, w, up, now, dt);
    }
    for s in &mut fx.leaving {
        s.launched = true;
        steer(s, DECK, 0.0, 56.0, false, now, dt);
        s.alpha = (s.pos.distance(DECK) / 120.0).clamp(0.0, 1.0);
    }
    fx.leaving.retain(|s| s.alpha > 0.01);
    fx.chips.retain(|c| now < c.start + 0.55);
    fx.popups.retain(|p| now < p.born + 1.3);
}

fn draw_fx_cards(fx: &Fx, tex: &[Texture2D], now: f32) {
    for s in &fx.leaving {
        draw_slot(s, tex, now);
    }
    // board first, then opponents, you last (on top)
    let mut keys: Vec<_> = fx.slots.keys().copied().collect();
    keys.sort_by_key(|&(i, j)| (if i == BOARD { 0 } else if i == 0 { 2 } else { 1 }, i, j));
    for k in keys {
        draw_slot(&fx.slots[&k], tex, now);
    }
}

fn draw_fx_overlay(fx: &Fx, now: f32) {
    for c in &fx.chips {
        let p = ((now - c.start) / 0.55).clamp(0.0, 1.0);
        if now < c.start {
            continue;
        }
        let e = 1.0 - (1.0 - p).powi(3);
        let pos = c.from.lerp(c.to, e) - vec2(0.0, (p * PI).sin() * 50.0);
        draw_chip(pos, c.col);
    }
    for pu in &fx.popups {
        let age = now - pu.born;
        if age < 0.0 {
            continue;
        }
        let pop = if age < 0.15 { 1.0 + (0.15 - age) * 3.0 } else { 1.0 };
        let a = (1.3 - age).clamp(0.0, 0.4) / 0.4;
        let y = pu.pos.y - age * 35.0;
        text_center(&pu.text, pu.pos.x + 2.0, y + 3.0, 34.0 * pop, Color::new(0.0, 0.0, 0.0, 0.6 * a));
        text_center(&pu.text, pu.pos.x, y, 34.0 * pop, Color::new(pu.col.r, pu.col.g, pu.col.b, a));
    }
}

#[macroquad::main(conf)]
async fn main() {
    rand::srand(macroquad::miniquad::date::now() as u64);
    let bg = load_material(ShaderSource::Glsl { vertex: VERT, fragment: FRAG }, MaterialParams::default())
        .expect("background shader");
    let (_keep_alive, tex) = bake_cards();
    sfx::init().await;

    // dev aid: NEON_SHOT=/path.png starts a game, saves a screenshot after a few seconds and quits
    let shot = std::env::var("NEON_SHOT").ok();

    let mut diff = Diff::Medium;
    let mut n_ai = 3;
    let mut table: Option<Table> = None;
    let mut fx = Fx::default();
    let mut raise_to = 0;
    let mut ai_timer = 0.0;
    let mut was_my_turn = false;
    let mut ended = false;

    loop {
        let dt = get_frame_time();
        let t = get_time() as f32;
        if is_key_pressed(KeyCode::M) {
            sfx::toggle_mute();
        }

        fx.shake = (fx.shake - dt).max(0.0);
        let s = fx.shake * 14.0;
        let off = vec2(rand::gen_range(-s, s), rand::gen_range(-s, s));
        set_camera(&Camera2D::from_display_rect(Rect::new(off.x, off.y + 720.0, 1280.0, -720.0)));

        gl_use_material(&bg);
        draw_rectangle(-20.0, -20.0, 1320.0, 760.0, WHITE);
        gl_use_default_material();

        let mut start = shot.is_some() && table.is_none();
        match &mut table {
            None => {
                // ---- menu ----
                for k in 0..5 {
                    let a = (k as f32 - 2.0) * 0.22 + (t * 1.3).sin() * 0.05;
                    let piv = vec2(640.0, 820.0);
                    let c = piv + vec2(a.sin(), -a.cos()) * 210.0;
                    let face = tex_index(Card { rank: 14 - k as u8, suit: (k % 4) as u8 });
                    let slot = Slot { face, pos: c, rot: a, w: 90.0, flip: 1.0, alpha: 1.0, start: 0.0, launched: true };
                    draw_slot(&slot, &tex, t);
                }
                let wob = (t * 2.0).sin() * 6.0;
                text_center("NEON HOLD'EM", 643.0, 175.0 + wob, 110.0, INK);
                text_center("NEON HOLD'EM", 640.0, 170.0 + wob, 110.0, GOLD);
                text_center("Texas Hold'em vs AI  -  $1000 stack, blinds 10/20", 640.0, 225.0, 28.0, WHITE);
                panel(340.0, 250.0, 600.0, 330.0, Color::new(0.10, 0.08, 0.16, 0.92));
                text_center("DIFFICULTY", 640.0, 290.0, 30.0, LIGHTGRAY);
                for (i, (d, label)) in [(Diff::Easy, "EASY"), (Diff::Medium, "MEDIUM"), (Diff::Hard, "HARD")]
                    .into_iter()
                    .enumerate()
                {
                    let col = if diff == d { GOLD } else { DARK };
                    if button(370.0 + i as f32 * 185.0, 305.0, 170.0, 56.0, label, col, true) {
                        diff = d;
                    }
                }
                text_center("OPPONENTS", 640.0, 400.0, 30.0, LIGHTGRAY);
                for k in 1..=3 {
                    let col = if n_ai == k { GOLD } else { DARK };
                    if button(455.0 + (k - 1) as f32 * 130.0, 415.0, 110.0, 56.0, &k.to_string(), col, true) {
                        n_ai = k;
                    }
                }
                start |= button(520.0, 500.0, 240.0, 60.0, "DEAL ME IN", TEAL, true) || is_key_pressed(KeyCode::Enter);
            }
            Some(tb) => {
                update_fx(&mut fx, tb, t, dt);
                let busy = fx.busy(t);
                fx.sounds.retain(|&(at, snd)| at > t || {
                    sfx::play(snd);
                    false
                });
                let my_turn = tb.hand_over.is_none() && !busy && tb.turn == 0;
                if my_turn && !was_my_turn {
                    sfx::play(Snd::Turn);
                }
                was_my_turn = my_turn;

                // ---- table felt ----
                draw_ellipse(640.0, 330.0, 545.0, 265.0, 0.0, INK);
                draw_ellipse(640.0, 330.0, 530.0, 250.0, 0.0, Color::new(0.30, 0.15, 0.22, 1.0));
                draw_ellipse(640.0, 330.0, 505.0, 228.0, 0.0, Color::new(0.06, 0.30, 0.30, 1.0));
                for i in 0..5 {
                    let x = 640.0 - 195.0 + i as f32 * 80.0;
                    draw_rectangle_lines(x, 280.0, 70.0, 98.0, 2.0, Color::new(1.0, 1.0, 1.0, 0.15));
                }
                // the shoe
                for k in 0..4 {
                    let back = Slot { face: 52, pos: DECK - vec2(k as f32, k as f32 * 2.0), rot: 0.0, w: 56.0, flip: 0.0, alpha: 1.0, start: 0.0, launched: true };
                    draw_slot(&back, &tex, t);
                }

                let pot = tb.pot();
                if pot > 0 {
                    for k in 0..(pot / 60).clamp(1, 6) {
                        draw_chip(POT + vec2(-70.0, -8.0 - k as f32 * 4.0), [GOLD, RED, TEAL][k as usize % 3]);
                    }
                    text_center(&format!("POT ${}", pot), 660.0, 250.0, 34.0, GOLD);
                }

                let playing = tb.hand_over.is_none();
                for (k, &(px, py, ..)) in ai_seats(tb.players.len() - 1).iter().enumerate() {
                    let i = k + 1;
                    seat_panel(&tb.players[i], px, py, playing && !busy && tb.turn == i, tb.dealer == i, t);
                }
                let me = &tb.players[0];
                seat_panel(me, ME_PANEL.0, ME_PANEL.1, playing && !busy && tb.turn == 0, tb.dealer == 0, t);

                draw_fx_cards(&fx, &tex, t);

                if me.live() && tb.board.len() >= 3 && !busy {
                    let sc = poker::best(&[&me.hole[..], &tb.board[..]].concat());
                    text_center(poker::hand_name(sc), 840.0, 520.0, 30.0, GOLD);
                }

                if let Some(msg) = tb.hand_over.as_ref().filter(|_| !busy) {
                    // ---- hand result ----
                    let pulse = 1.0 + (t * 5.0).sin() * 0.04;
                    draw_rectangle(-20.0, 395.0, 1320.0, 50.0, Color::new(0.0, 0.0, 0.0, 0.55));
                    text_center(msg, 640.0, 430.0, 30.0 * pulse, GOLD);
                    let busted = tb.players[0].chips == 0;
                    let champion = tb.players[1..].iter().all(|p| p.chips == 0);
                    if (busted || champion) && !ended {
                        ended = true;
                        sfx::play(if busted { Snd::Lose } else { Snd::Win });
                    }
                    if busted || champion {
                        draw_rectangle(-20.0, -20.0, 1320.0, 760.0, Color::new(0.0, 0.0, 0.0, 0.5));
                        let (title, col) = if busted { ("BUSTED", RED) } else { ("TABLE CLEARED!", GOLD) };
                        text_center(title, 640.0, 330.0, 100.0 * pulse, col);
                        if button(540.0, 640.0, 200.0, 56.0, "MENU", PLUM, true) {
                            table = None;
                        }
                    } else if button(540.0, 640.0, 200.0, 56.0, "NEXT HAND", TEAL, true)
                        || is_key_pressed(KeyCode::Enter)
                    {
                        tb.start_hand();
                        ai_timer = 0.0;
                    }
                } else if tb.hand_over.is_none() && tb.players[tb.turn].ai {
                    if !busy {
                        ai_timer += dt;
                    }
                    if ai_timer > 0.8 {
                        let a = tb.decide();
                        tb.act(a);
                        ai_timer = 0.0;
                    }
                } else if tb.hand_over.is_none() {
                    // ---- your turn ----
                    let me = &tb.players[0];
                    let ok = !busy;
                    let to_call = tb.current_bet - me.bet;
                    let max = me.chips + me.bet;
                    let min = (tb.current_bet + tb.min_raise).min(max);
                    let can_raise = ok && me.chips > to_call;
                    raise_to = raise_to.clamp(min, max);
                    let wheel = mouse_wheel().1;
                    if wheel != 0.0 {
                        raise_to = (raise_to + wheel.signum() as i32 * tb.bb).clamp(min, max);
                    }
                    let call_label = match to_call {
                        0 => "CHECK".to_string(),
                        c if c >= me.chips => "ALL IN".to_string(),
                        c => format!("CALL {}", c),
                    };
                    let mut action = None;
                    if button(330.0, 640.0, 150.0, 56.0, "FOLD", RED, ok) || (ok && is_key_pressed(KeyCode::F)) {
                        action = Some(Action::Fold);
                    }
                    if button(495.0, 640.0, 200.0, 56.0, &call_label, TEAL, ok) || (ok && is_key_pressed(KeyCode::C)) {
                        action = Some(Action::Call);
                    }
                    if button(710.0, 640.0, 50.0, 56.0, "-", DARK, can_raise) {
                        raise_to = (raise_to - tb.bb).max(min);
                    }
                    let raise_label = if raise_to == max { "ALL IN".to_string() } else { format!("RAISE {}", raise_to) };
                    if button(770.0, 640.0, 220.0, 56.0, &raise_label, ORANGE, can_raise)
                        || (can_raise && is_key_pressed(KeyCode::R))
                    {
                        action = Some(Action::RaiseTo(raise_to));
                    }
                    if button(1000.0, 640.0, 50.0, 56.0, "+", DARK, can_raise) {
                        raise_to = (raise_to + tb.bb).min(max);
                    }
                    if button(1065.0, 640.0, 170.0, 56.0, "ALL IN", PLUM, can_raise) {
                        action = Some(Action::RaiseTo(max));
                    }
                    if let Some(a) = action {
                        tb.act(a);
                        ai_timer = 0.0;
                    }
                }
                draw_fx_overlay(&fx, t);
            }
        }
        if start {
            let mut tb = Table::new(diff, n_ai);
            tb.start_hand();
            table = Some(tb);
            fx = Fx::default();
            ai_timer = 0.0;
            ended = false;
        }

        let hint = if sfx::muted() { "M: SOUND OFF" } else { "M: SOUND ON" };
        draw_text(hint, 1130.0, 24.0, 20.0, Color::new(1.0, 1.0, 1.0, 0.5));

        // CRT scanlines
        let mut y = -20.0;
        while y < 740.0 {
            draw_line(-20.0, y, 1300.0, y, 1.0, Color::new(0.0, 0.0, 0.0, 0.10));
            y += 3.0;
        }

        if let Some(path) = &shot {
            if t > std::env::var("NEON_SHOT_T").ok().and_then(|v| v.parse().ok()).unwrap_or(6.0) {
                get_screen_data().export_png(path);
                return;
            }
        }
        next_frame().await
    }
}

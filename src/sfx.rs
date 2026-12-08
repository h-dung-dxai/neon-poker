//! Procedurally synthesized sound effects and a music loop: no audio files needed.
use std::cell::RefCell;
use std::f32::consts::{PI, TAU};

use macroquad::audio::{load_sound_from_bytes, play_sound, set_sound_volume, PlaySoundParams, Sound};

const SR: f32 = 44100.0;
const MUSIC_VOL: f32 = 0.45;

#[derive(Clone, Copy, Debug)]
pub enum Snd {
    Deal,
    Flip,
    Chip,
    Check,
    Fold,
    AllIn,
    Win,
    Lose,
    Click,
    Turn,
}

struct Audio {
    sounds: Vec<Sound>, // indexed by Snd
    music: Sound,
    muted: bool,
}

thread_local! {
    static AUDIO: RefCell<Option<Audio>> = const { RefCell::new(None) };
}

pub async fn init() {
    let mut sounds = vec![];
    for buf in effects() {
        sounds.push(load_sound_from_bytes(&wav(&buf)).await.expect("sfx"));
    }
    let music = load_sound_from_bytes(&wav(&music())).await.expect("music");
    play_sound(&music, PlaySoundParams { looped: true, volume: MUSIC_VOL });
    AUDIO.with(|a| *a.borrow_mut() = Some(Audio { sounds, music, muted: false }));
}

pub fn play(s: Snd) {
    AUDIO.with(|a| {
        if let Some(a) = a.borrow().as_ref().filter(|a| !a.muted) {
            play_sound(&a.sounds[s as usize], PlaySoundParams { looped: false, volume: 1.0 });
        }
    });
}

pub fn toggle_mute() {
    AUDIO.with(|a| {
        if let Some(a) = a.borrow_mut().as_mut() {
            a.muted = !a.muted;
            set_sound_volume(&a.music, if a.muted { 0.0 } else { MUSIC_VOL });
        }
    });
}

pub fn muted() -> bool {
    AUDIO.with(|a| a.borrow().as_ref().is_some_and(|a| a.muted))
}

// ---------------------------------------------------------------- synthesis

fn render(secs: f32, mut f: impl FnMut(f32) -> f32) -> Vec<f32> {
    (0..(secs * SR) as usize).map(|i| f(i as f32 / SR)).collect()
}

struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

fn sine(f: f32, t: f32) -> f32 {
    (TAU * f * t).sin()
}

fn midi(m: f32) -> f32 {
    440.0 * 2f32.powf((m - 69.0) / 12.0)
}

/// Decaying note started at `at`, silent before it.
fn pluck(t: f32, at: f32, f: f32, decay: f32) -> f32 {
    let d = t - at;
    if d < 0.0 {
        0.0
    } else {
        (sine(f, d) + 0.3 * sine(2.0 * f, d)) * (-d * decay).exp() * (d * 800.0).min(1.0)
    }
}

/// One buffer per `Snd`, in enum order.
fn effects() -> Vec<Vec<f32>> {
    let mut n = Noise(0x9E37_79B9);
    let mut lp = 0.0;
    // card deal: short high-passed noise flick
    let deal = render(0.09, |t| {
        let x = n.next();
        lp += (x - lp) * 0.25;
        (x - lp) * (t * 400.0).min(1.0) * (-t * 40.0).exp() * 0.55
    });
    let flip = render(0.05, |t| {
        let x = n.next();
        lp += (x - lp) * 0.3;
        (x - lp) * (-t * 90.0).exp() * 0.45 + sine(2200.0, t) * (-t * 150.0).exp() * 0.2
    });
    // two clay chips clacking: inharmonic partials, second hit slightly later
    let hit = |t: f32| -> f32 {
        if t < 0.0 {
            return 0.0;
        }
        [(3100.0, 0.4), (4300.0, 0.3), (5600.0, 0.2), (7400.0, 0.1)]
            .iter()
            .map(|&(f, a)| sine(f, t) * a)
            .sum::<f32>()
            * (-t * 50.0).exp()
    };
    let chip = render(0.18, |t| (hit(t) + 0.5 * hit(t - 0.028)) * 0.55);
    // two knuckle raps on the felt
    let knock = |t: f32| if t < 0.0 { 0.0 } else { sine(160.0, t) * (-t * 35.0).exp() };
    let check = render(0.24, |t| (knock(t) + 0.8 * knock(t - 0.11)) * 0.7);
    let fold = render(0.28, |t| {
        let x = n.next();
        lp += (x - lp) * (0.04 + t);
        lp * (PI * t / 0.28).sin() * 0.9
    });
    // low boom + rising buzz
    let allin = render(0.9, |t| {
        let boom = sine(55.0 + 40.0 * (-t * 20.0).exp(), t) * (-t * 4.0).exp() * 0.8;
        let rise = (TAU * (220.0 * t + 300.0 * t * t)).sin().signum() * 0.08 * (1.0 - t / 0.9);
        boom + rise
    });
    let win = render(1.0, |t| {
        [72.0, 76.0, 79.0, 84.0].iter().enumerate().map(|(k, &m)| pluck(t, k as f32 * 0.09, midi(m), 6.0)).sum::<f32>()
            * 0.28
    });
    let lose = render(1.2, |t| {
        [67.0, 63.0, 60.0, 55.0]
            .iter()
            .enumerate()
            .map(|(k, &m)| {
                let d = t - k as f32 * 0.22;
                if d < 0.0 { 0.0 } else { (3.0 * sine(midi(m), d)).tanh() * (-d * 3.0).exp() }
            })
            .sum::<f32>()
            * 0.2
    });
    let click = render(0.035, |t| sine(1200.0, t) * (-t * 120.0).exp() * 0.3);
    let turn = render(0.5, |t| (pluck(t, 0.0, midi(83.0), 7.0) + pluck(t, 0.08, midi(88.0), 7.0)) * 0.22);
    vec![deal, flip, chip, check, fold, allin, win, lose, click, turn]
}

/// 8-second lounge loop: Am7 - Fmaj7 - Cmaj7 - G6, pad + bass + arpeggio + hats.
fn music() -> Vec<f32> {
    const CHORDS: [[f32; 4]; 4] = [[57.0, 60.0, 64.0, 67.0], [53.0, 57.0, 60.0, 64.0], [60.0, 64.0, 67.0, 71.0], [55.0, 59.0, 62.0, 64.0]];
    const BASS: [f32; 4] = [45.0, 41.0, 48.0, 43.0];
    let mut n = Noise(12345);
    let mut lp = 0.0;
    render(8.0, |t| {
        let c = ((t / 2.0) as usize).min(3);
        let ct = t % 2.0;
        let env = (ct / 0.4).min(1.0) * ((2.0 - ct) / 0.4).min(1.0);
        let pad: f32 = CHORDS[c].iter().map(|&m| sine(midi(m), t) + sine(midi(m) * 1.003, t)).sum::<f32>() * 0.04 * env;
        let bt = t % 0.5;
        let bass = sine(midi(BASS[c]), t) * (-bt * 4.0).exp() * 0.3;
        let idx = (t / 0.25) as usize;
        let at = t % 0.25;
        let f = midi(CHORDS[c][idx % 4] + 12.0);
        let arp = sine(f, at) * (-at * 12.0).exp() * 0.1 + sine(2.0 * f, at) * (-at * 20.0).exp() * 0.03;
        let x = n.next();
        lp += (x - lp) * 0.2;
        let hat = if idx % 2 == 1 { (x - lp) * (-at * 60.0).exp() * 0.05 } else { 0.0 };
        ((pad + bass + arp + hat) * 1.2).tanh()
    })
}

/// 16-bit mono PCM WAV.
fn wav(samples: &[f32]) -> Vec<u8> {
    let data = (samples.len() * 2) as u32;
    let mut b = Vec::with_capacity(44 + data as usize);
    b.extend(b"RIFF");
    b.extend((36 + data).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend(1u16.to_le_bytes()); // PCM
    b.extend(1u16.to_le_bytes()); // mono
    b.extend((SR as u32).to_le_bytes());
    b.extend((SR as u32 * 2).to_le_bytes());
    b.extend(2u16.to_le_bytes());
    b.extend(16u16.to_le_bytes());
    b.extend(b"data");
    b.extend(data.to_le_bytes());
    for s in samples {
        b.extend(((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffers_are_sane() {
        let fx = effects();
        assert_eq!(fx.len(), Snd::Turn as usize + 1);
        for (i, b) in fx.iter().chain([&music()]).enumerate() {
            assert!(!b.is_empty(), "buffer {i} empty");
            let peak = b.iter().fold(0f32, |m, s| m.max(s.abs()));
            assert!(peak.is_finite() && peak > 0.01 && peak <= 1.05, "buffer {i} peak {peak}");
        }
        assert_eq!(wav(&[0.0; 10]).len(), 44 + 20);
    }
}

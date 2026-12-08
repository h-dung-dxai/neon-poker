//! Texas Hold'em rules, hand evaluation and AI. No drawing here.
use macroquad::rand::{gen_range, ChooseRandom};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Card {
    pub rank: u8, // 2..=14, 14 = Ace
    pub suit: u8, // 0 hearts, 1 diamonds, 2 clubs, 3 spades
}

impl Card {
    pub fn label(self) -> String {
        match self.rank {
            10 => "10".into(),
            11 => "J".into(),
            12 => "Q".into(),
            13 => "K".into(),
            14 => "A".into(),
            r => r.to_string(),
        }
    }
}

pub fn full_deck() -> Vec<Card> {
    (0..4).flat_map(|s| (2..=14).map(move |r| Card { rank: r, suit: s })).collect()
}

const HAND_NAMES: [&str; 9] = [
    "HIGH CARD", "PAIR", "TWO PAIR", "THREE OF A KIND", "STRAIGHT",
    "FLUSH", "FULL HOUSE", "FOUR OF A KIND", "STRAIGHT FLUSH",
];

/// Comparable score of exactly 5 cards: category in the high bits, kickers below.
fn score5(c: &[Card]) -> u32 {
    let mut cnt = [0u8; 15];
    for x in c {
        cnt[x.rank as usize] += 1;
    }
    let mut ranks: Vec<u8> = (2..=14u8).filter(|&r| cnt[r as usize] > 0).collect();
    ranks.sort_by_key(|&r| std::cmp::Reverse((cnt[r as usize], r)));
    let flush = c.iter().all(|x| x.suit == c[0].suit);
    let straight = if ranks.len() == 5 && ranks[0] - ranks[4] == 4 {
        Some(ranks[0])
    } else if ranks[..] == [14, 5, 4, 3, 2] {
        Some(5)
    } else {
        None
    };
    let top = cnt[ranks[0] as usize];
    let second = ranks.get(1).map_or(0, |&r| cnt[r as usize]);
    let cat = match (straight.is_some(), flush, top, second) {
        (true, true, ..) => 8,
        (_, _, 4, _) => 7,
        (_, _, 3, 2) => 6,
        (_, true, ..) => 5,
        (true, ..) => 4,
        (_, _, 3, _) => 3,
        (_, _, 2, 2) => 2,
        (_, _, 2, _) => 1,
        _ => 0,
    };
    let kick = match straight {
        Some(h) => h as u32,
        None => ranks.iter().fold(0, |a, &r| a * 16 + r as u32),
    };
    (cat << 20) | kick
}

/// Best 5-card score out of 5..=7 cards.
pub fn best(cards: &[Card]) -> u32 {
    let n = cards.len();
    (0u32..1 << n)
        .filter(|m| m.count_ones() == 5)
        .map(|m| {
            let h: Vec<Card> = (0..n).filter(|i| m >> i & 1 == 1).map(|i| cards[i]).collect();
            score5(&h)
        })
        .max()
        .unwrap_or(0)
}

pub fn hand_name(score: u32) -> &'static str {
    HAND_NAMES[(score >> 20) as usize]
}

/// Monte Carlo chance that `hole` wins against `opps` random hands.
pub fn equity(hole: &[Card], board: &[Card], opps: usize, sims: usize) -> f32 {
    let mut rest: Vec<Card> =
        full_deck().into_iter().filter(|c| !hole.contains(c) && !board.contains(c)).collect();
    let need = 5 - board.len();
    let mut won = 0.0;
    for _ in 0..sims {
        rest.shuffle();
        let b = [board, &rest[..need]].concat();
        let mine = best(&[hole, &b].concat());
        let (mut lose, mut ties) = (false, 0);
        for o in 0..opps {
            let s = best(&[&rest[need + 2 * o..need + 2 * o + 2], &b[..]].concat());
            lose |= s > mine;
            ties += (s == mine) as i32;
        }
        if !lose {
            won += 1.0 / (ties + 1) as f32;
        }
    }
    won / sims as f32
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Diff {
    Easy,
    Medium,
    Hard,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Action {
    Fold,
    Call, // also check
    RaiseTo(i32),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Player {
    pub name: String,
    pub chips: i32,
    pub hole: Vec<Card>,
    pub bet: i32,   // this street
    pub total: i32, // this hand
    pub in_hand: bool,
    pub folded: bool,
    pub acted: bool,
    pub last: String,
    pub ai: bool,
    pub away: bool, // disconnected online player: sits out future hands
}

impl Player {
    pub fn live(&self) -> bool {
        self.in_hand && !self.folded
    }
    pub fn can_act(&self) -> bool {
        self.live() && self.chips > 0
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Table {
    pub players: Vec<Player>,
    #[serde(skip)]
    deck: Vec<Card>,
    pub board: Vec<Card>,
    pub dealer: usize,
    pub turn: usize,
    pub current_bet: i32,
    pub min_raise: i32,
    pub bb: i32,
    pub hand_over: Option<String>,
    pub showdown: bool,
    pub diff: Diff,
    pub hand_no: u32,
}

impl Table {
    /// Seats `names` in order; players from index `ai_from` on are bots.
    pub fn new(diff: Diff, names: &[String], ai_from: usize) -> Self {
        let players = names
            .iter()
            .enumerate()
            .map(|(i, n)| Player {
                name: n.clone(),
                chips: 1000,
                hole: vec![],
                bet: 0,
                total: 0,
                in_hand: false,
                folded: false,
                acted: false,
                last: String::new(),
                ai: i >= ai_from,
                away: false,
            })
            .collect();
        Table {
            players,
            deck: vec![],
            board: vec![],
            dealer: names.len() - 1, // first hand moves the button to seat 0
            turn: 0,
            current_bet: 0,
            min_raise: 20,
            bb: 20,
            hand_over: None,
            showdown: false,
            diff,
            hand_no: 0,
        }
    }

    pub fn pot(&self) -> i32 {
        self.players.iter().map(|p| p.total).sum()
    }

    fn next(&self, from: usize, f: impl Fn(&Player) -> bool) -> usize {
        let n = self.players.len();
        (1..=n).map(|k| (from + k) % n).find(|&j| f(&self.players[j])).unwrap_or(from)
    }

    fn put(&mut self, i: usize, amt: i32) {
        let p = &mut self.players[i];
        let amt = amt.min(p.chips);
        p.chips -= amt;
        p.bet += amt;
        p.total += amt;
    }

    pub fn start_hand(&mut self) {
        self.hand_no += 1;
        self.deck = full_deck();
        self.deck.shuffle();
        self.board.clear();
        self.hand_over = None;
        self.showdown = false;
        for p in &mut self.players {
            p.in_hand = p.chips > 0 && !p.away;
            p.hole = if p.in_hand { self.deck.split_off(self.deck.len() - 2) } else { vec![] };
            p.bet = 0;
            p.total = 0;
            p.folded = false;
            p.acted = false;
            p.last.clear();
        }
        self.dealer = self.next(self.dealer, |p| p.in_hand);
        let heads_up = self.players.iter().filter(|p| p.in_hand).count() == 2;
        let sb = if heads_up { self.dealer } else { self.next(self.dealer, |p| p.in_hand) };
        let bbp = self.next(sb, |p| p.in_hand);
        self.put(sb, self.bb / 2);
        self.put(bbp, self.bb);
        self.players[sb].last = "SMALL BLIND".into();
        self.players[bbp].last = "BIG BLIND".into();
        self.current_bet = self.bb;
        self.min_raise = self.bb;
        self.advance(bbp);
    }

    pub fn act(&mut self, a: Action) {
        let i = self.turn;
        let to_call = self.current_bet - self.players[i].bet;
        match a {
            Action::Fold => {
                self.players[i].folded = true;
                self.players[i].last = "FOLD".into();
            }
            Action::RaiseTo(t) if self.players[i].chips > to_call => {
                // never trust the requested size: at least a min raise, at most all-in
                let p = &self.players[i];
                let t = t.max(self.current_bet + self.min_raise).min(p.chips + p.bet);
                let before = self.current_bet;
                self.put(i, t - self.players[i].bet);
                let bet = self.players[i].bet;
                if bet > before {
                    // shortcut: a short all-in raise also reopens betting (real rules: it doesn't)
                    self.min_raise = self.min_raise.max(bet - before);
                    self.current_bet = bet;
                    for p in &mut self.players {
                        p.acted = false;
                    }
                }
                self.players[i].last = format!("RAISE {}", bet);
            }
            _ => {
                self.put(i, to_call);
                self.players[i].last =
                    if to_call == 0 { "CHECK".into() } else { format!("CALL {}", to_call) };
            }
        }
        if self.players[i].live() && self.players[i].chips == 0 {
            self.players[i].last = "ALL IN".into();
        }
        self.players[i].acted = true;
        self.advance(i);
    }

    fn advance(&mut self, from: usize) {
        let live: Vec<usize> = (0..self.players.len()).filter(|&i| self.players[i].live()).collect();
        if live.len() == 1 {
            let pot = self.pot();
            let w = &mut self.players[live[0]];
            w.chips += pot;
            self.hand_over = Some(format!("{} WINS {}", w.name, pot));
            self.clear_bets();
            return;
        }
        let cb = self.current_bet;
        let j = self.next(from, |p| p.can_act() && (!p.acted || p.bet < cb));
        let p = &self.players[j];
        if p.can_act() && (!p.acted || p.bet < cb) {
            self.turn = j;
        } else {
            self.next_street();
        }
    }

    fn next_street(&mut self) {
        loop {
            for p in &mut self.players {
                p.bet = 0;
                p.acted = false;
            }
            self.current_bet = 0;
            self.min_raise = self.bb;
            let k = match self.board.len() {
                0 => 3,
                3 | 4 => 1,
                _ => return self.do_showdown(),
            };
            let at = self.deck.len() - k;
            self.board.extend(self.deck.split_off(at));
            if self.players.iter().filter(|p| p.can_act()).count() >= 2 {
                self.turn = self.next(self.dealer, |p| p.can_act());
                return;
            }
            // fewer than two players can still bet: run out the board
        }
    }

    fn clear_bets(&mut self) {
        for p in &mut self.players {
            p.bet = 0;
            p.total = 0;
        }
    }

    pub(crate) fn do_showdown(&mut self) {
        self.showdown = true;
        let n = self.players.len();
        let scores: Vec<u32> = self
            .players
            .iter()
            .map(|p| if p.live() { best(&[&p.hole[..], &self.board[..]].concat()) } else { 0 })
            .collect();
        let mut levels: Vec<i32> = self.players.iter().map(|p| p.total).filter(|&t| t > 0).collect();
        levels.sort_unstable();
        levels.dedup();
        let mut won = vec![0; n];
        let mut prev = 0;
        // each level is one (side) pot; only players who put in that much can win it
        for lv in levels {
            let slice: i32 = self.players.iter().map(|p| p.total.min(lv) - p.total.min(prev)).sum();
            let mut elig: Vec<usize> =
                (0..n).filter(|&i| self.players[i].live() && self.players[i].total >= lv).collect();
            if elig.is_empty() {
                elig = (0..n).filter(|&i| self.players[i].live()).collect();
            }
            let top = elig.iter().map(|&i| scores[i]).max().unwrap();
            let ws: Vec<usize> = elig.into_iter().filter(|&i| scores[i] == top).collect();
            for (k, &w) in ws.iter().enumerate() {
                won[w] += slice / ws.len() as i32 + if k == 0 { slice % ws.len() as i32 } else { 0 };
            }
            prev = lv;
        }
        let mut msg = vec![];
        for i in 0..n {
            if won[i] > 0 {
                self.players[i].chips += won[i];
                msg.push(format!("{} WINS {} - {}", self.players[i].name, won[i], hand_name(scores[i])));
            }
        }
        self.hand_over = Some(msg.join("   "));
        self.clear_bets();
    }

    pub fn decide(&self) -> Action {
        let p = &self.players[self.turn];
        let opps = self.players.iter().filter(|q| q.live()).count() - 1;
        let (sims, noise) = match self.diff {
            Diff::Easy => (60, 0.25),
            Diff::Medium => (200, 0.10),
            Diff::Hard => (500, 0.0),
        };
        let e = (equity(&p.hole, &self.board, opps, sims) + gen_range(-noise, noise)).clamp(0.0, 1.0);
        let to_call = self.current_bet - p.bet;
        let pot = self.pot();
        let odds = if to_call == 0 { 0.0 } else { to_call as f32 / (pot + to_call) as f32 };
        let rel = e * (opps + 1) as f32; // 1.0 = an average hand at this table
        let r = gen_range(0.0, 1.0);
        let raise = |frac: f32| {
            Action::RaiseTo(self.current_bet + self.min_raise.max((pot as f32 * frac) as i32))
        };
        match self.diff {
            Diff::Easy => {
                if to_call > 0 && e < odds * 0.5 && r < 0.6 {
                    Action::Fold
                } else if r < 0.15 || rel > 2.0 {
                    raise(0.3)
                } else {
                    Action::Call
                }
            }
            Diff::Medium => {
                if rel > 1.7 && r < 0.7 {
                    raise(0.5)
                } else if to_call == 0 || e >= odds {
                    Action::Call
                } else {
                    Action::Fold
                }
            }
            Diff::Hard => {
                if rel > 2.0 {
                    raise(0.75)
                } else if (rel > 1.4 && r < 0.5) || (to_call == 0 && r < 0.1) {
                    raise(0.5) // value bet, or the occasional bluff
                } else if to_call == 0 || e >= odds + 0.03 {
                    Action::Call
                } else {
                    Action::Fold
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cards(v: &[(u8, u8)]) -> Vec<Card> {
        v.iter().map(|&(rank, suit)| Card { rank, suit }).collect()
    }
    pub fn names(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("P{i}")).collect()
    }
    fn name(v: &[(u8, u8)]) -> &'static str {
        hand_name(best(&cards(v)))
    }

    #[test]
    fn hand_categories() {
        assert_eq!(name(&[(14, 0), (9, 1), (7, 2), (4, 3), (2, 0)]), "HIGH CARD");
        assert_eq!(name(&[(2, 0), (3, 1), (4, 2), (5, 3), (14, 0)]), "STRAIGHT");
        assert_eq!(name(&[(12, 0), (13, 1), (14, 2), (2, 3), (3, 0)]), "HIGH CARD");
        assert_eq!(name(&[(5, 0), (5, 1), (5, 2), (8, 3), (8, 0), (8, 1), (2, 2)]), "FULL HOUSE");
        assert_eq!(name(&[(5, 2), (6, 2), (7, 2), (8, 2), (9, 2), (9, 0), (9, 1)]), "STRAIGHT FLUSH");
        assert_eq!(name(&[(2, 1), (7, 1), (9, 1), (11, 1), (13, 1), (13, 0), (13, 2)]), "FLUSH");
    }

    #[test]
    fn kickers_and_wheel() {
        let pair_k = best(&cards(&[(9, 0), (9, 1), (13, 2), (4, 3), (2, 0)]));
        let pair_q = best(&cards(&[(9, 2), (9, 3), (12, 2), (4, 1), (2, 1)]));
        assert!(pair_k > pair_q);
        let wheel = best(&cards(&[(2, 0), (3, 1), (4, 2), (5, 3), (14, 0)]));
        let six = best(&cards(&[(2, 0), (3, 1), (4, 2), (5, 3), (6, 0)]));
        assert!(six > wheel);
    }

    #[test]
    fn bots_conserve_chips() {
        let mut t = Table::new(Diff::Easy, &names(4), 0);
        for _ in 0..150 {
            if t.players.iter().filter(|p| p.chips > 0).count() < 2 {
                break;
            }
            t.start_hand();
            let mut steps = 0;
            while t.hand_over.is_none() {
                assert!(t.players[t.turn].can_act());
                t.act(t.decide());
                steps += 1;
                assert!(steps < 500, "hand never ended");
            }
            assert_eq!(t.players.iter().map(|p| p.chips).sum::<i32>(), 4000);
        }
    }

    #[test]
    fn side_pot() {
        let mut t = Table::new(Diff::Hard, &names(3), 1);
        t.board = cards(&[(2, 0), (7, 1), (9, 2), (11, 3), (4, 0)]);
        let holes = [cards(&[(14, 0), (14, 1)]), cards(&[(13, 0), (13, 1)]), cards(&[(3, 2), (5, 3)])];
        for (i, (h, tot)) in holes.into_iter().zip([100, 300, 300]).enumerate() {
            let p = &mut t.players[i];
            p.hole = h;
            p.total = tot;
            p.chips = 0;
            p.in_hand = true;
        }
        t.do_showdown();
        assert_eq!(t.players[0].chips, 300); // main pot 3 x 100
        assert_eq!(t.players[1].chips, 400); // side pot 2 x 200
        assert_eq!(t.players[2].chips, 0);
    }
}

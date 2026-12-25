//! Attacks under a cost, beside the player that knows only the rules (CR 508.1d, 508.1f, 508.1h to
//! 508.1j, 605.3a; #6979): at each step of a declaration, an attack is listed when the total of
//! all attackers can be paid once they are tapped, and only then; and what is declared can be
//! paid at the mana window.

use std::collections::BTreeSet;

use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::operand::{self, Action};

use super::engine::{Payment, Spot};
use super::player::{Ask, Bill};
use super::{CARDS, DRAWN, Draw, Mode, STARTS, TWINS, first, ty};

/// What each attacker of the taxed seat costs.
pub const TOLL: u8 = 2;

/// The attackers declared, a bit each, and how many of them attack the taxed seat.
#[derive(Clone, Copy)]
struct Declared {
    all: u8,
    taxed: u8,
}

struct Battle<'a> {
    bill: Bill<'a>,
    play: Payment,
    board: String,
    /// The cards in hand: the seat has drawn one.
    hand: u8,
    found: Vec<String>,
    asked: u32,
}

impl Battle<'_> {
    /// Whether some way pays for `d`.
    fn pays(&self, d: Declared) -> bool {
        let mut from = first(&STARTS[0], (0, 0, 0, d.taxed * TOLL));
        (from.tapped, from.hand) = (d.all, self.hand);
        self.bill.finishes(from)[&(from, Ask::Window)]
    }

    /// The attacks listed at `spot`: the creature, whether at the taxed seat, the answer's place.
    fn listed(&mut self, spot: &mut Spot) -> Vec<(u8, bool, usize)> {
        let mut out = vec![];
        for (i, &code) in self.play.list_apart(spot).iter().enumerate() {
            if let Action::Attack { slot, target } = operand::decode(code) {
                let toll = target == operand::Ref::Seat(self.play.taxed());
                out.push((self.play.place(slot).unwrap(), toll, i));
            }
        }
        out
    }

    /// Every attack that may be added to `d` at `spot`, creatures from `next` on.
    fn declare(&mut self, mut spot: Spot, d: Declared, next: u8, path: &str) {
        let list = self.listed(&mut spot);
        let creatures = self.bill.all().filter(|&p| self.bill.is(p, ty::CREATURE));
        for p in creatures.filter(|&p| p >= next).collect::<Vec<_>>() {
            for toll in [true, false] {
                self.asked += 1;
                let to = Declared {
                    all: d.all | 1 << p,
                    taxed: d.taxed + u8::from(toll),
                };
                let what = format!(
                    "{path} {}{}",
                    self.bill.name(p),
                    ["-", "!"][usize::from(toll)]
                );
                let can = self.pays(to);
                let is = list.iter().find(|x| (x.0, x.1) == (p, toll));
                match is {
                    None if can => self.found.push(format!("HIDDEN {}:{what}", self.board)),
                    Some(_) if !can => self.found.push(format!("DEAD {}:{what}", self.board)),
                    Some(&(.., i)) => {
                        let after = self.play.answer(&spot, i);
                        self.finish(&after, &what);
                        if after.asked.kind == DecisionKind::DeclareAttackers {
                            self.declare(after, to, p + 1, &what);
                        }
                    }
                    None => {}
                }
            }
        }
    }

    /// Ends the declaration at `spot` and looks for a run of answers that pays for it.
    fn finish(&mut self, spot: &Spot, what: &str) {
        let mut spot = spot.clone();
        if spot.asked.kind == DecisionKind::DeclareAttackers {
            let done = |&c: &u32| operand::decode(c) == Action::Done;
            let Some(i) = self.play.list(&mut spot).iter().position(done) else {
                self.found.push(format!("UNENDED {}:{what}", self.board));
                return;
            };
            spot = self.play.answer(&spot, i);
        }
        let (mut open, mut met) = (vec![spot], BTreeSet::new());
        while let Some(mut s) = open.pop() {
            match s.asked.kind {
                DecisionKind::Priority => return,
                DecisionKind::DeclareAttackers => continue,
                _ => {}
            }
            let list = self.play.list(&mut s);
            // Two sources can ask for the same sacrifice, so only the windows are told apart.
            let window = s.asked.topic == Topic::Mana;
            if window && !met.insert(format!("{:?} {list:?}", self.play.seen(&s))) {
                continue;
            }
            for (i, &c) in list.iter().enumerate() {
                if operand::decode(c) != Action::Abandon {
                    open.push(self.play.answer(&s, i));
                }
            }
        }
        self.found.push(format!("UNPAID {}:{what}", self.board));
    }
}

/// What is wrong on a board, and how many attacks were asked about.
fn walk(cards: &[usize], reads: bool) -> (Vec<String>, u32) {
    let bill = Bill {
        cards,
        mode: Mode::Plain,
        fixed: false,
    };
    let names: Vec<_> = cards.iter().map(|&c| CARDS[c].name).collect();
    let (play, spot) = Payment::attack(cards, &STARTS[0], reads);
    let hand = play.seen(&spot).hand;
    let mut b = Battle {
        hand,
        bill,
        play,
        board: names.join(" "),
        found: vec![],
        asked: 0,
    };
    let none = Declared { all: 0, taxed: 0 };
    b.declare(spot, none, 0, "");
    (b.found, b.asked)
}

/// The cards that turn a source on or off by a tap, and those beside them: the first three first.
const TURNS: [&str; 10] = [
    "FORGE", "WARDEN", "ECHO", "LENS", "GROVE", "MOSS", "HUSK", "LOOM", "WISP", "S_CREZ",
];

/// Whether the engine is known not to look for more on the board `cards`: a source that is off
/// before the attackers tap, and that only a land tapped for the payment turns on (#7064).
fn waits(cards: &[usize]) -> bool {
    let has = |name| cards.iter().any(|&c| CARDS[c].name == name);
    let land = cards.iter().any(|&c| CARDS[c].types & ty::LAND != 0);
    has("FORGE") && has("ECHO") && land && !has("WARDEN")
}

/// Sources that the tap of an attacker turns off, and that the tap of a land turns on
/// (CR 508.1f, 508.1i, 602.5b, 611.3a).
#[test]
fn an_attack_is_listed_when_what_its_tap_or_a_land_turns_on_can_pay() {
    let (mut draw, mut found, mut asked, mut left) = (Draw(4), vec![], 0, 0);
    let place = |name| CARDS.iter().position(|c| c.name == name).unwrap();
    for n in 0..120 {
        let mut cards = vec![place("FORGE"), place(TURNS[1 + n % 2])];
        cards.extend((0..2 + draw.next(3)).map(|_| place(TURNS[draw.next(TURNS.len())])));
        let (f, a) = walk(&cards, false);
        asked += a;
        let known = |f: &String| waits(&cards) && f.starts_with("HIDDEN");
        left += f.iter().filter(|f| known(f)).count();
        found.extend(f.into_iter().filter(|f| !known(f)));
    }
    assert!(asked > 14 * 120, "{asked}");
    assert!(found.is_empty(), "{} of {asked}: {found:#?}", found.len());
    assert!(left > 0, "no longer hidden: take `waits` out");
}

/// A source that is off while two creatures or more are untapped, on boards of up to five of them:
/// the taps of the attackers turn it on (CR 508.1f, 508.1i, 604.3).
#[test]
fn an_attack_is_listed_when_its_taps_lower_a_count_of_untapped_creatures() {
    let (mut draw, mut found, mut asked) = (Draw(6), vec![], 0);
    let place = |name| CARDS.iter().position(|c| c.name == name).unwrap();
    for _ in 0..60 {
        let mut cards: Vec<_> = ["FORGE", "SWARM", "HUSK"].map(place).to_vec();
        cards.extend((0..draw.next(4)).map(|_| place(["HUSK", "SWARM", "LENS"][draw.next(3)])));
        let (f, a) = walk(&cards, false);
        asked += a;
        found.extend(f);
    }
    assert!(asked > 10 * 60, "{asked}");
    assert!(found.is_empty(), "{} of {asked}: {found:#?}", found.len());
}

/// The boards of one seed; `GX_ATTACKS` walks more of them.
#[test]
fn an_attack_is_listed_when_its_cost_can_be_paid() {
    let n: u32 = std::env::var("GX_ATTACKS").map_or(60, |n| n.parse().unwrap());
    let mut draw = Draw(9);
    let (mut found, mut asked, mut boards) = (vec![], 0, 0);
    while boards < n {
        let cards: Vec<usize> = (0..2 + draw.next(4))
            .map(|_| draw.next(DRAWN + TWINS.len()))
            .collect();
        if !cards.iter().any(|&c| CARDS[c].types & ty::CREATURE != 0) {
            continue;
        }
        boards += 1;
        // Once more with something on the board that reads what is tapped: the attackers are then
        // tapped while the question is asked.
        for reads in [false, true] {
            let (f, a) = walk(&cards, reads);
            found.extend(f);
            asked += a;
        }
    }
    assert!(asked > 14 * n, "{asked}");
    assert!(found.is_empty(), "{} of {asked}: {found:#?}", found.len());
}

/// With no undo mark left, or no room in its buffer for the taps of all attackers, an attack is
/// judged by the count of the mana there could be, and nothing of the taps stays behind
/// (CR 508.1f).
#[test]
fn a_question_with_no_room_for_the_taps_leaves_the_game_as_it_was() {
    // Two attackers are declared where nothing is asked for them; the third would cost mana.
    let is = |&c: &usize| CARDS[c].types & ty::CREATURE != 0;
    let cards: Vec<usize> = (0..CARDS.len()).filter(is).take(3).collect();
    let (mut play, mut spot) = Payment::attack(&cards, &STARTS[0], true);
    let taxed = operand::Ref::Seat(play.taxed());
    let free = |&c: &u32| matches!(operand::decode(c), Action::Attack { target, .. } if target != taxed);
    for _ in 0..2 {
        let i = play.list(&mut spot).iter().position(free).unwrap();
        spot = play.answer(&spot, i);
    }
    let whole = play.list(&mut spot);
    play.list_cramped(&spot, None);
    for room in (0..400).step_by(8) {
        play.list_cramped(&spot, Some(room));
    }
    assert_eq!(play.list(&mut spot), whole);
}

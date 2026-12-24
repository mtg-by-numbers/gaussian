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
        for (i, &code) in self.play.list(spot).iter().enumerate() {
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
fn walk(cards: &[usize]) -> (Vec<String>, u32) {
    let bill = Bill {
        cards,
        mode: Mode::Plain,
        fixed: false,
    };
    let names: Vec<_> = cards.iter().map(|&c| CARDS[c].name).collect();
    let (play, spot) = Payment::attack(cards, &STARTS[0]);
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
        let (f, a) = walk(&cards);
        found.extend(f);
        asked += a;
    }
    assert!(asked > 7 * n, "{asked}");
    assert!(found.is_empty(), "{} of {asked}: {found:#?}", found.len());
}

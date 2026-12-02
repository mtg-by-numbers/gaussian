//! The `fixed` and `fixed-commander` baselines: keep, land, commander, first
//! castable, attack with everything, never block.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`).
//!
//! One fair copy of the fixed policy that the bench driver
//! (`gx-bench::real_game`), the wire bot (`gx-server::bot`) and the 12-01
//! cross-engine driver each carry. It reads only the seat's [`SeatView`] and
//! the legal list: no store, no slot number (a code is only compared for
//! equality or classified), no deal position. [`Fixed::plain`] is the wire
//! bot's documented rules; [`Fixed::commander`] adds the bench's Commander
//! extras (marked `[C]` below).
//!
//! # The rules, in order
//!
//! | Decision | Answer | CR |
//! |---|---|---|
//! | mulligan | keep | 103.5 |
//! | priority, not the active seat's or the stack not empty | pass | 117.3d |
//! | priority, precombat main, first one of the turn | play the first listed land, else pass | 116.2a, 305.1 |
//! | priority, main, `[C]` | cast the first listed cast from the command zone | 903.8 |
//! | priority, postcombat main | cast the first listed spell | 601.2 |
//! | priority, postcombat main, nothing to cast, `[C]` | activate the first listed non-mana ability, at most 4 a turn | 602.2 |
//! | priority, anything else | pass | 117.3d |
//! | declare attackers | attack, first listed (the lowest live opponent comes first); else done | 508.1 |
//! | declare blockers | done | 509.1 |
//! | any choose (topic-blind, wire-bot order) | `done` if listed; else `abandon` if listed; else the first mana option not taken in this payment; else the target rule (a `choose` with operand `< 16` other than the seat's own number, then one with operand in `16..16 + 0xffff` not owned by this seat); else the first listed | 601.2c, 601.2g, 601.2h, 605.3a |
//! | trigger order | the first listed | 603.3b |
//!
//! The payment rule: a mana ability with a mana cost that does not tap is
//! listed again in the window that pays its own cost, and taking it there
//! (CR 605.3a) nests for ever, so the policy remembers the mana option codes
//! it took since the last decision that was not a choose listing a mana
//! option and takes the first one not among them (a full memory of 16
//! records no more and still skips those 16). A choose that lists `abandon`
//! is one the engine found unpayable (CR 601.2g): the policy takes it
//! (CR 601.2h) and casts nothing more that turn.
//!
//! # Known quirk
//!
//! Because `Choose` is handled topic-blind in the wire bot's order, a
//! `YesNo` or `Announce` choose can be answered by the target rule (an
//! operand `< 16` other than the seat's own number looks like an opponent
//! seat), and a `Library` choose that lists `done` is answered `done`.
//! `fixed` is pinned to the wire bot's rules; a topic-aware fixed policy
//! would be a new baseline, not a change to this one.
//!
//! # Where the other earlier copies differ
//!
//! - **Bench `Policy::Commander`** (`real_game.rs`): no abandon (its decks
//!   pay by `free_mana`: the first mana ability with no mana cost, read from
//!   the store), so [`Fixed::commander`] follows the wire bot's payment
//!   rule. Its state-based offer of a commander's return answers index 1 in
//!   code while its doc says first listed: this copy follows the wire bot's
//!   `Choose` rule. Its "land played" turn is set at the first
//!   precombat-main priority even with no land listed; so is this copy's,
//!   and so is the wire bot's.
//! - **12-01 driver** (`xengine.rs`): ranks by hidden deal positions; this
//!   copy cannot, and orders by the legal list only.

use gx_core::control::step::id as stepid;
use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::operand::{Action, OBJECT_BASE, decode};
use gx_core::legal::{class, class_of};
use gx_encode::view::{Named, Place};
use gx_encode::{Pending, SeatView};

use crate::{Ctx, Info, Policy, Tier};

/// Mana option codes remembered for one payment.
const TAKEN: usize = 16;
/// Activations per turn the `[C]` rules make at most (bench `ACTIVATIONS`).
const ACTIVATIONS: u32 = 4;
/// No turn.
const NEVER: u32 = u32::MAX;

/// What the policy remembers between decisions, fixed-size.
#[derive(Clone, Copy, Debug)]
struct Memory {
    /// The turn a land was last played (or none was listed) in.
    land_turn: u32,
    /// The turn and the activations made in it.
    acts: (u32, u32),
    /// Mana option codes taken since the last decision that was not a mana
    /// window.
    taken: [u32; TAKEN],
    /// How many of `taken` are used.
    n: u8,
    /// The turn a cast was abandoned in: nothing more is cast in it.
    no_cast: u32,
}

impl Memory {
    const NEW: Memory = Memory {
        land_turn: NEVER,
        acts: (NEVER, 0),
        taken: [0; TAKEN],
        n: 0,
        no_cast: NEVER,
    };
}

/// The fixed policy; [`Fixed::plain`] or [`Fixed::commander`].
#[derive(Clone, Copy, Debug)]
pub struct Fixed {
    commander: bool,
    m: Memory,
}

/// `fixed`'s description.
pub static PLAIN_INFO: Info = Info {
    name: "fixed",
    tier: Tier::Baseline,
    needs_autopay: false,
    needs_chars: false,
    memory_bytes: core::mem::size_of::<Memory>() as u16,
};

/// `fixed-commander`'s description.
pub static COMMANDER_INFO: Info = Info {
    name: "fixed-commander",
    tier: Tier::Baseline,
    needs_autopay: false,
    needs_chars: false,
    memory_bytes: core::mem::size_of::<Memory>() as u16,
};

impl Fixed {
    /// The wire bot's rules (registry name `fixed`).
    pub const fn plain() -> Self {
        Fixed {
            commander: false,
            m: Memory::NEW,
        }
    }

    /// The same plus the Commander extras (registry name `fixed-commander`).
    pub const fn commander() -> Self {
        Fixed {
            commander: true,
            m: Memory::NEW,
        }
    }

    /// Priority (CR 117).
    fn priority(&mut self, v: &SeatView<'_>, p: &Pending<'_>) -> Option<usize> {
        // CR 117.3d: only the active seat with an empty stack acts.
        if v.active() != 0 || v.stack_len() != 0 {
            return None;
        }
        let t = v.turn();
        let step = v.step();
        if step == stepid::MAIN1 && self.m.land_turn != t {
            // CR 116.2a, 305.1: one land a turn, the first listed.
            self.m.land_turn = t;
            return p
                .codes
                .iter()
                .position(|&c| matches!(decode(c), Action::PlayLand { .. }));
        }
        let main = step == stepid::MAIN1 || step == stepid::MAIN2;
        // CR 903.8: the commander, when it is listed.
        if self.commander
            && main
            && self.m.no_cast != t
            && let Some(i) = commander_cast(v, p)
        {
            return Some(i);
        }
        if step != stepid::MAIN2 {
            return None;
        }
        let cast = if self.m.no_cast == t {
            None
        } else {
            first(p, class::CAST)
        };
        if cast.is_some() || !self.commander {
            return cast;
        }
        // CR 602.2: the first listed ability, a few a turn.
        let act = first(p, class::ACTIVATE)?;
        if self.m.acts.0 != t {
            self.m.acts = (t, 0);
        }
        if self.m.acts.1 >= ACTIVATIONS {
            return None;
        }
        self.m.acts.1 += 1;
        Some(act)
    }

    /// A mana window (CR 601.2g).
    fn window(&mut self, p: &Pending<'_>, turn: u32) -> Option<usize> {
        if let Some(i) = p.codes.iter().position(|&c| decode(c) == Action::Done) {
            return Some(i);
        }
        if let Some(i) = p.codes.iter().position(|&c| decode(c) == Action::Abandon) {
            // CR 601.2h: give the cast up, and cast nothing more this turn.
            self.m.no_cast = turn;
            return Some(i);
        }
        let used = usize::from(self.m.n).min(TAKEN);
        let taken = self.m.taken.get(..used).unwrap_or(&[]);
        let i = p
            .codes
            .iter()
            .position(|&c| class_of(c) == class::MANA && !taken.contains(&c))?;
        if let (Some(&c), Some(cell)) = (p.codes.get(i), self.m.taken.get_mut(used)) {
            *cell = c;
            self.m.n += 1;
        }
        Some(i)
    }
}

/// The first listed code of class `c`.
fn first(p: &Pending<'_>, c: u8) -> Option<usize> {
    p.codes.iter().position(|&x| class_of(x) == c)
}

/// The first listed cast whose card is in the command zone.
fn commander_cast(v: &SeatView<'_>, p: &Pending<'_>) -> Option<usize> {
    let pending: Pending<'_> = *p;
    let o = v.options(&pending).ok()?;
    p.codes.iter().enumerate().position(|(i, &c)| {
        class_of(c) == class::CAST
            && o.get(i).is_some_and(|a| match a.subject {
                Named::Object(at) => v
                    .objects()
                    .nth(usize::from(at))
                    .is_some_and(|ob| ob.place == Place::Command),
                _ => false,
            })
    })
}

/// Whether `named` is an object owned by the answering seat (relative 0).
fn own_is_self(v: &SeatView<'_>, named: Named) -> bool {
    matches!(named, Named::Object(at)
        if v.objects().nth(usize::from(at)).is_some_and(|ob| ob.owner == 0))
}

/// The wire bot's target rule (CR 601.2c, applied topic-blind to any
/// `Choose`): a `choose` operand `< OBJECT_BASE` other than this seat's number,
/// then one in `OBJECT_BASE..OBJECT_BASE + 0xffff` not owned by this seat.
fn target(v: &SeatView<'_>, p: &Pending<'_>) -> Option<usize> {
    let seat = u32::from(v.seat());
    let opp_seat = p
        .codes
        .iter()
        .position(|&c| matches!(decode(c), Action::Choose { n } if n < OBJECT_BASE && n != seat));
    if opp_seat.is_some() {
        return opp_seat;
    }
    let pending: Pending<'_> = *p;
    let o = v.options(&pending).ok();
    p.codes.iter().enumerate().position(|(i, &c)| {
        let Action::Choose { n } = decode(c) else {
            return false;
        };
        if !(OBJECT_BASE..OBJECT_BASE + 0xffff).contains(&n) {
            return false;
        }
        match p.topic {
            Topic::Target => o
                .as_ref()
                .and_then(|o| o.get(i))
                .is_none_or(|a| !own_is_self(v, a.target)),
            Topic::Hand | Topic::Permanent | Topic::StateBased => o
                .as_ref()
                .and_then(|o| o.get(i))
                .is_none_or(|a| !own_is_self(v, a.subject)),
            _ => true,
        }
    })
}

impl Policy for Fixed {
    fn info(&self) -> &'static Info {
        if self.commander {
            &COMMANDER_INFO
        } else {
            &PLAIN_INFO
        }
    }

    fn reset(&mut self, _seed: u64, _seat: u8) {
        self.m = Memory::NEW;
    }

    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, _cx: &Ctx) -> u16 {
        let window = p.kind == DecisionKind::Choose && first(p, class::MANA).is_some();
        if !window {
            self.m.n = 0;
        }
        let i = match p.kind {
            // CR 103.5.
            DecisionKind::Mulligan => first(p, class::KEEP),
            DecisionKind::Priority => self.priority(v, p),
            // CR 508.1: everything attacks.
            DecisionKind::DeclareAttackers => {
                first(p, class::ATTACK).or_else(|| first(p, class::DONE))
            }
            // CR 509.1: nothing blocks.
            DecisionKind::DeclareBlockers => first(p, class::DONE),
            DecisionKind::Choose => self.window(p, v.turn()).or_else(|| target(v, p)),
            _ => None,
        };
        i.and_then(|i| u16::try_from(i).ok()).unwrap_or(0)
    }
}

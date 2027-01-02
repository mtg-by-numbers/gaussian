//! The `hbot` baseline: the frame of the default policy port (HB2), gorge's
//! in-walk heuristic bot (`bots/botpolicy` driven by `heuristic.Bot`) ported
//! rule by rule, with every stage not yet ported answering exactly as
//! `heuristic-v0` ([`Heuristic`]) does. [`ability`] is HB4.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`);
//! `docs/hld/26-policies.md` (proposal §3, §3.1); D-SR4 (owner:
//! `OWNER-DECISIONS.md:267`), D-HB1.
//!
//! # The frame
//!
//! [`choose`](Policy::choose) fills `board::Board` once for the decision,
//! lazily by kind (a priority decision reads the seat's hand, pool, mana
//! producers, ability sources and its own battlefield creatures; a combat
//! decision reads battlefield creatures only), then
//! dispatches on the decision kind and topic to one stage function. A stage
//! returns `Option<usize>`, the index of an answer in `p.codes`; `None` falls
//! back to [`Heuristic`], so an unported stage answers exactly as today's
//! default policy. A stage never draws: every tie goes to the lowest listed
//! index, so the answer is a pure function of `(view, pending, facts,
//! memory)`.
//!
//! # The rules
//!
//! | Decision | Answer | Reason | CR |
//! |---|---|---|---|
//! | mulligan | keep a hand of 2 to 5 lands, else mulligan once (as `heuristic-v0`) | too few lands cannot cast, too many cast nothing | 103.5 |
//! | priority, own main, a land listed | the land `land` ranks L1 to L4 | the drop that covers the hand's largest colour gap is the one that unlocks the most cards | 305.1 |
//! | priority, own turn, a non-empty stack | `cast` ranks the listed instant-speed casts (`cast` C5, C7) | a response window is gorge's own, and a counter needs a foreign spell | 117.1a |
//! | priority, a cast the engine allows | `cast` ranks the listed casts by worth, reserve and command-zone tax (`cast` C1 to C8) | a creature outranks a one-shot, the biggest one-shot wins, the reserve is a preference and a recast must be worth its tax | 601.2 |
//! | priority, an opponent's end step | the listed instant of the highest mana value (`cast` C7) | instants stay up through the opponents' turns | 513.1 |
//! | priority, an ability listed | `ability` takes the top-ranked one; when none ranks, the pass (A4) | the pass is what ends a turn no activation improves | 602.1 |
//! | priority, anything else | pass (class `PASS`, entry 0) | | 117.3d |
//! | a mana window | done if listed, else abandon if listed and cast nothing more this turn | the engine pays | 601.2g, 601.2h |
//! | declare attackers | `combat` and `attack` (HB5; a stub in HB2) | | 508.1 |
//! | declare blockers | `block` (HB6): BR1 to BR5 below | a trade that kills and survives is free, a chump only when the damage would be lethal or close the commander clock | 509.1 |
//! | a target | `target`: R1 to R8 | a target of one's own is never taken while an opponent's is listed, and the face ranks below every creature | 601.2c |
//! | a trigger order | `choose`: the most valuable source first, ties to the lowest index | the source the board says is worth most goes on the stack first and resolves last | 603.3b |
//! | an optional trigger, a commander's return, a mode | `choose`: yes, the command zone, the first listed | the offer is a gain, and the command zone is where a commander is castable from | 608.2d, 903.9a, 700.2 |
//! | a cost paid with permanents | `price`: stop when it is met, and tap the fewest and smallest for a total power | a pick past the cost buys nothing | 601.2h, 702.122a |
//! | `hbot-v3`: what it gives up, a creature type, a colour | `price` P5 and P6, `own` | the least missed object; what most of its creatures have | 601.2h, 614.1c |
//! | every other choose | `choose` answers nothing, so `heuristic-v0` does | the stage is not ported | 117.3d |
//!
//! # The ability rules (HB4)
//!
//! | Rule | Answer | Reason | CR |
//! |---|---|---|---|
//! | A1 | never a provable no-op: an attach already on a creature of the seat's, an attach with no creature of the seat's to receive it, a keyword grant the source already gained from that same ability this turn, crewing a vehicle that is a creature already | an activation that leaves the board as it is spends a decision on nothing | 701.3a, 611.2 |
//! | A2 | among the rest, the cheaper mana cost ranks higher | a free ability forgoes nothing, so it is at least as good a trial as one that spends mana | 602.2, 118.3 |
//! | A3 | a tie goes to the lowest listed index | nothing here draws, so the answer stays a pure function of the decision | 117.3d |
//! | A4 | when nothing ranks as worth taking, pass | the explicit pass is what ends a turn no activation improves | 117.3d |
//! | A5 | at most four activations of one source a turn; a source the turn's table has no cell for is not activated again this turn | an activation the seat can repeat with no change to the board is offered again at the next priority | 605.1a |
//! | A6 | an ability that would make its activator skip a turn is never taken: the printed facts carry no rider | a skipped turn costs an untap, a draw, a land drop and an attack, and nothing here proves the gain | 500.1 |
//! | A7 | a loyalty ability outranks an ordinary one: ultimate, plus, zero, then the other minuses cheapest first; a minus that would kill the walker ranks below ordinary | a walker activates one loyalty ability a turn, but spending the walker itself forgoes what it can still pay for | 606.2, 606.4 |
//! | A8 | never an ability that cannot do anything for this bot: one that only gives an effect, has no target and left its source as it was the last time this turn; one with `{X}` and no target, because the bot announces the least X | the first only adds the same effect again, the second is paid for X = 0 | 611.2, 107.3a |
//! | C1 to C5 | `hbot-v3` only: `cost` counts all that an activation takes, declines one that gives a card away for nothing, and crews only before combat | energy, life and permanents are spent as mana is | 118.3, 602.2b, 302.6, 702.122a |
//!
//! # The versions
//!
//! A name keeps its answers, so that old figures can be repeated: `hbot-v1`, then `hbot`, then
//! `hbot-v3`, each with the rules of the one before (`hbot-v2` is kept free for what `hbot` is
//! today, should the plain name move on).
//!
//! # The blocker rules (HB6)
//!
//! | Rule | Answer | Reason | CR |
//! |---|---|---|---|
//! | BR1 | block when the blocker kills the attacker and survives, or trades even or up (the attacker's worth is no less than the blocker's), spending the cheapest viable blocker | a block that kills without losing more than it gains costs nothing | 509.1, 510.1, 704.5g |
//! | BR2 | a chump blocks only when the still-unblocked damage this combat would be lethal; against trample it saves only the blocker's remaining toughness | a creature that dies killing nothing is thrown away unless the damage would end the game | 509.1, 702.19b |
//! | BR3 | BR2 also fires when an unblocked commander would bring this seat to 21 commander damage from it | the commander clock is a second losing condition | 903.10a |
//! | BR4 | attackers are handled biggest threat first, a commander closing its clock counting as power 21 | the biggest threat takes the first pick of blockers and the first chump | 509.1 |
//! | BR5 | a block against a menace attacker needs a second unused blocker, or the attacker is left unblocked | a lone block on a menace attacker is a declaration the engine refuses | 702.111b |
//! | BR0 | a pick the engine withholds `DONE` for is answered with the first listed pair | a requirement is not a value judgement, and the engine rejects a declaration that ends below its floor | 509.1c |
//! | DONE | when no rule picks, the declaration ends | blocking is never mandatory | 509.1a |
//!
//! BR0 is this engine's floor, not one of gorge's five; the whole assignment
//! is planned at the first pick of a combat, and [`block`]'s doc has the shape
//! and the reason.
//!
//! # Overflow
//!
//! Every board table is a fixed array sized by a named constant. A decision
//! that does not fit is counted once in the [`Note`]
//! ([`Note::OVERFLOW`]) and answered by
//! [`Heuristic`] instead, never a panic.
//!
//! # Porting
//!
//! The behaviour is gorge's; the code and docs are gaussian's. Each stage
//! module names the gorge file and the rule labels it ports in its own doc.

mod ability;
mod aims;
mod attack;
mod block;
mod board;
mod cast;
mod choose;
mod combat;
mod cost;
mod land;
mod own;
mod price;
mod target;

use gx_compile::layout::types::INSTANT;
use gx_core::control::DecisionKind;
use gx_core::control::Topic;
use gx_core::control::step::id as stepid;
use gx_core::legal::operand::{Action, decode};
use gx_core::legal::{class, class_of};
use gx_encode::view::{Named, Object, Place};
use gx_encode::{Pending, SeatView};

use crate::heuristic::Heuristic;
use crate::obs::Note;
use crate::repeat::TurnHistory;
use crate::{Ctx, Info, Policy, Tier};

use core::cell::RefCell;

use board::Board;

thread_local! {
    /// Reusable per-thread scratch board for [`Hbot::choose`]: avoids
    /// zero-initializing and returning a ~10 KB [`Board`] by value on every
    /// decision while keeping [`Hbot`] `Copy` and zero-alloc.
    static SCRATCH_BOARD: RefCell<Board> = const { RefCell::new(Board::EMPTY) };
}

/// Read-only empty board for non-trigger `Choose` stages that never read a table.
static EMPTY_BOARD: Board = Board::EMPTY;

/// No turn.
const NEVER: u32 = u32::MAX;

/// The most sources the activation table counts in one turn (A5).
const ACT_SOURCES: usize = 16;

/// The most activations one source may make in one turn (A5).
const MAX_ACTIVATIONS: u8 = 4;

/// The per-turn activation table (A5, A1).
///
/// One cell per activated source: its list position, how many times the seat
/// has activated it this turn, and the ability index and keyword set of that
/// last activation. A5 reads the count; A1's redundant keyword grant reads
/// the keyword sets the source has gained since (a grant that added one is a
/// no-op the second time).
///
/// The table is `Copy` and keyed by turn, so a clone of the policy in a walk
/// re-derives it from the turn number, and the table is cleared when the turn
/// changes (CR 500.1).
///
/// A source is keyed by its list position, as the brief orders. Positions
/// move when a permanent enters or leaves the battlefield ahead of it, so a
/// source that moves takes a fresh cell: the budget is one per source as
/// listed, not one per store object, and a shift can only ever spend the
/// budget twice on one permanent, never activate a source the seat never
/// chose.
#[derive(Clone, Copy, Debug)]
struct Acts {
    /// The turn the table belongs to.
    turn: u32,
    /// The counted sources, by list position.
    at: [u16; ACT_SOURCES],
    /// How many times each of [`Acts::at`] has been activated this turn.
    count: [u8; ACT_SOURCES],
    /// The ability index of each source's last activation this turn.
    ability: [u8; ACT_SOURCES],
    /// Each source's keyword set before that activation (A1).
    keywords: [u64; ACT_SOURCES],
    /// Each source's power and toughness before that activation (A8).
    size: [(i16, i16); ACT_SOURCES],
    /// How many cells are in use.
    used: u8,
    /// An activation found no cell: no more activations this turn (A5).
    full: bool,
    /// The table was full since the last decision: reported in the [`Note`].
    spill: bool,
}

impl Acts {
    const NEW: Acts = Acts {
        turn: NEVER,
        at: [0; ACT_SOURCES],
        count: [0; ACT_SOURCES],
        ability: [0; ACT_SOURCES],
        keywords: [0; ACT_SOURCES],
        size: [(0, 0); ACT_SOURCES],
        used: 0,
        full: false,
        spill: false,
    };

    /// Copies only the live prefix `..src.used` of the activation table.
    #[inline]
    fn fork_from(&mut self, src: &Self) {
        self.turn = src.turn;
        self.used = src.used;
        self.full = src.full;
        self.spill = src.spill;
        let n = usize::from(src.used);
        if n != 0 {
            self.at[..n].copy_from_slice(&src.at[..n]);
            self.count[..n].copy_from_slice(&src.count[..n]);
            self.ability[..n].copy_from_slice(&src.ability[..n]);
            self.keywords[..n].copy_from_slice(&src.keywords[..n]);
            self.size[..n].copy_from_slice(&src.size[..n]);
        }
    }

    /// Clears the table when turn `t` is a new turn (CR 500.1).
    fn turn(&mut self, t: u32) {
        if self.turn != t {
            *self = Acts {
                turn: t,
                ..Acts::NEW
            };
        }
    }

    /// The cell counting source `at`, if the table holds one.
    fn cell(&self, at: u16) -> Option<usize> {
        self.at[..usize::from(self.used)]
            .iter()
            .position(|&x| x == at)
    }

    /// How many times source `at` has been activated this turn (A5).
    fn count(&self, at: u16) -> u8 {
        self.cell(at).map_or(0, |i| self.count[i])
    }

    /// A1: source `at` gained a keyword since it last activated ability
    /// `ability` this turn, so that activation's grant already landed.
    fn granted(&self, at: u16, ability: u8, keywords: u64) -> bool {
        self.cell(at)
            .is_some_and(|i| self.ability[i] == ability && keywords & !self.keywords[i] != 0)
    }

    /// A8: ability `ability` was the last one of source `s` this turn, and `s`
    /// looks as it did before it.
    fn idle(&self, s: &board::Source, ability: u8) -> bool {
        self.cell(s.at).is_some_and(|i| {
            self.ability[i] == ability && self.keywords[i] == s.keywords && self.size[i] == s.size
        })
    }

    /// Records one activation of ability `ability` of source `s` as it is
    /// before it; `false` when the table is full.
    fn note(&mut self, s: &board::Source, ability: u8) -> bool {
        let at = s.at;
        let i = match self.cell(at) {
            Some(i) => i,
            None => {
                let i = usize::from(self.used);
                if i >= ACT_SOURCES {
                    self.full = true;
                    self.spill = true;
                    return false;
                }
                self.at[i] = at;
                self.used += 1;
                i
            }
        };
        self.count[i] = self.count[i].saturating_add(1);
        self.ability[i] = ability;
        self.keywords[i] = s.keywords;
        self.size[i] = s.size;
        true
    }
}

/// What the policy remembers between decisions, fixed-size and `Copy`.
///
/// A later lane keys its own cached derivation by turn or combat here. HB4
/// keeps the facts its ported rules need (the mulligan, the abandoned cast
/// and the turn's activation table), so a clone in a walk re-derives the
/// answer. HB5 keys the combat's declared mask by turn and the step cursor,
/// and HB6 keys the block plan by turn and the step cursor too, so a clone in
/// a walk recomputes the same declaration; every other fact their rules read
/// is re-derived from the view.
#[derive(Clone, Copy, Debug)]
struct Memory {
    /// A mulligan was taken: the next hand is kept.
    mulled: bool,
    /// The turn a cast was abandoned in: nothing more is cast in it.
    no_cast: u32,
    /// The turn an attack cost could not be paid in (CR 508.1h): nothing
    /// attacks again in it, so the declaration is not made over and over.
    no_attack: u32,
    /// The last decision answered was an attacker declaration: a mana window
    /// now is its attack cost, not a cast.
    attacking: bool,
    /// This turn's activations, per source (A5, A1).
    acts: Acts,
    /// This turn's targets, per card (R8).
    aims: aims::Aims,
    /// A board table overflowed since the last [`reset`](Policy::reset).
    overflow: bool,
    /// The combat the declared mask belongs to: turn and step cursor.
    combat: (u32, u8),
    /// The attacking creatures this combat, one bit per creature-census row.
    declared: u64,
    /// The blocker stage's plan for the combat this decision belongs to
    /// (HB6), served one pick at a time.
    plan: block::Plan,
    repeat: TurnHistory,
}

impl Memory {
    const NEW: Memory = Memory {
        mulled: false,
        no_cast: NEVER,
        no_attack: NEVER,
        attacking: false,
        acts: Acts::NEW,
        aims: aims::Aims::NEW,
        overflow: false,
        combat: (NEVER, 0),
        declared: 0,
        plan: block::Plan::NEW,
        repeat: TurnHistory::NEW,
    };

    /// [`Self::NEW`] in place, without rewriting the turn history's arrays.
    fn clear(&mut self) {
        self.mulled = false;
        self.no_cast = NEVER;
        self.no_attack = NEVER;
        self.attacking = false;
        self.acts = Acts::NEW;
        self.aims = aims::Aims::NEW;
        self.overflow = false;
        self.combat = (NEVER, 0);
        self.declared = 0;
        self.plan = block::Plan::NEW;
        self.repeat.clear();
    }

    /// `src`'s memory but the turn history, which starts empty.
    fn fork_from(&mut self, src: &Self) {
        self.mulled = src.mulled;
        self.no_cast = src.no_cast;
        self.no_attack = src.no_attack;
        self.attacking = src.attacking;
        self.acts.fork_from(&src.acts);
        self.aims.fork_from(&src.aims);
        self.overflow = src.overflow;
        self.combat = src.combat;
        self.declared = src.declared;
        self.plan.fork_from(&src.plan);
        self.repeat.clear();
    }
}

/// The default policy port, stage by stage.
#[derive(Clone, Copy, Debug)]
pub struct Hbot {
    m: Memory,
    /// `heuristic-v0`: the answer of every stage HB2 has not ported.
    fallback: Heuristic,
    version: Version,
}

/// Which of the bot's versions answers, in the order they came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Version {
    /// `hbot-v1`: a tie between players goes to the lowest listed, as before
    /// #5125.
    V1,
    /// `hbot`.
    Plain,
    /// `hbot-v3`: the whole cost of an ability counts (#8221).
    V3,
}

/// `hbot-v1`'s description: `hbot` as it was before a tie between players
/// went to the seat next in turn order, kept so that old figures can be
/// repeated.
pub static INFO_V1: Info = Info {
    name: "hbot-v1",
    tier: Tier::Experimental,
    needs_autopay: true,
    needs_chars: true,
    memory_bytes: core::mem::size_of::<Memory>() as u16,
};

/// `hbot-v3`'s description: `hbot` with the rules of `cost`, `own` and `price` P5 and P6.
pub static INFO_V3: Info = Info {
    name: "hbot-v3",
    tier: Tier::Experimental,
    needs_autopay: true,
    needs_chars: true,
    memory_bytes: core::mem::size_of::<Memory>() as u16,
};

/// `hbot`'s description.
pub static INFO: Info = Info {
    name: "hbot",
    tier: Tier::Experimental,
    needs_autopay: true,
    needs_chars: true,
    memory_bytes: core::mem::size_of::<Memory>() as u16,
};

impl Hbot {
    /// A fresh `hbot`.
    pub const fn new() -> Self {
        Hbot {
            m: Memory::NEW,
            fallback: Heuristic::new(),
            version: Version::Plain,
        }
    }

    /// `hbot-v1`: `hbot` with a tie between players going to the lowest listed.
    pub const fn v1() -> Self {
        let mut h = Self::new();
        h.version = Version::V1;
        h
    }

    /// `hbot-v3`: `hbot` that counts the whole cost of an ability, gives up what it misses least and
    /// names the type and the colour of its own creatures.
    pub const fn v3() -> Self {
        let mut h = Self::new();
        h.version = Version::V3;
        h
    }

    /// Whether the rules of `hbot-v3` apply.
    fn is_v3(&self) -> bool {
        self.version == Version::V3
    }

    /// CR 103.5: keep 2 to 5 lands, else mulligan once (as `heuristic-v0`;
    /// gorge's library-ratio rule needs the library land count, deferred).
    fn mulligan(&mut self, v: &SeatView<'_>, p: &Pending<'_>) -> Option<usize> {
        let lands = v
            .objects()
            .filter(|o| o.place == Place::Hand && o.types & gx_compile::layout::types::LAND != 0)
            .count();
        let keep = self.m.mulled || (2..=5).contains(&lands);
        let i = if keep {
            first(p, class::KEEP)
        } else {
            first(p, class::MULLIGAN)
        };
        if i.is_some_and(|i| {
            p.codes
                .get(i)
                .is_some_and(|&c| class_of(c) == class::MULLIGAN)
        }) {
            self.m.mulled = true;
        }
        i
    }

    /// Whether a priority decision needs [`Board::priority`] at all; when
    /// `false`, both [`Hbot::priority`] and [`Heuristic::priority`] answer with
    /// `pass(p)` (index 0) regardless of board contents.
    #[inline]
    fn priority_needs_board(&self, v: &SeatView<'_>, p: &Pending<'_>) -> bool {
        let t = v.turn();
        if v.active() != 0 {
            return v.stack_len() == 0
                && v.step() == stepid::END
                && self.m.no_cast != t
                && cast_listed(v, p, true, None);
        }
        if v.stack_len() != 0 {
            return self.m.no_cast != t && cast_listed(v, p, false, None);
        }
        let step = v.step();
        if step != stepid::MAIN1 && step != stepid::MAIN2 {
            return false;
        }
        play_land_listed(p) || (self.m.no_cast != t && cast_code_listed(p)) || activate_listed(p)
    }

    /// Priority (CR 117): land, cast, ability, pass, in gorge's order
    /// (`policy.go:518-633`), dropping any action that led back to a state key
    /// already seen this turn (CR 732.2a, 104.4b).
    fn priority(&mut self, v: &SeatView<'_>, p: &Pending<'_>, b: &Board) -> Option<usize> {
        let t = v.turn();
        let key = self.m.repeat.observe(v);
        let chosen = self.priority_pick(v, p, b, t, key);
        self.m.repeat.finish(v, p, key, chosen)
    }

    fn priority_pick(
        &mut self,
        v: &SeatView<'_>,
        p: &Pending<'_>,
        b: &Board,
        t: u32,
        key: u64,
    ) -> Option<usize> {
        if v.active() != 0 {
            // CR 513.1: an opponent's end step, an instant only.
            if v.stack_len() == 0
                && v.step() == stepid::END
                && self.m.no_cast != t
                && cast_listed(v, p, true, Some((&self.m.repeat, key)))
            {
                return cast_or_pass(v, p, b, &self.m.repeat, key);
            }
            return pass(p);
        }
        // C7: a response window on the seat's own turn (CR 117.1a): the stack
        // holds a spell or ability, so every cast listed now is instant-speed.
        // gorge casts in every priority window; off its own turn this lane
        // keeps `heuristic-v0`.
        if v.stack_len() != 0 {
            if self.m.no_cast != t && cast_listed(v, p, false, Some((&self.m.repeat, key))) {
                return cast_or_pass(v, p, b, &self.m.repeat, key);
            }
            return pass(p);
        }
        let step = v.step();
        if step != stepid::MAIN1 && step != stepid::MAIN2 {
            return pass(p);
        }
        // CR 305.1: the land drop ranks before the cast (gorge's own order).
        if let Some(i) = land::choose(v, p, b)
            && !self.m.repeat.is_banned_at(p, key, i)
        {
            return Some(i);
        }
        if self.m.no_cast == t {
            return pass(p);
        }
        if cast_listed(v, p, false, Some((&self.m.repeat, key))) {
            return cast_or_pass(v, p, b, &self.m.repeat, key);
        }
        if activate_listed(p) {
            let seat = self.is_v3().then(|| cost::Seat::of(v, b));
            return ability::choose(
                v,
                p,
                b,
                &mut self.m.acts,
                seat.as_ref(),
                &self.m.repeat,
                key,
            );
        }
        pass(p)
    }

    /// A mana window (CR 601.2g).
    fn window(&mut self, p: &Pending<'_>, turn: u32) -> Option<usize> {
        if let Some(i) = p.codes.iter().position(|&c| decode(c) == Action::Done) {
            return Some(i);
        }
        let i = p.codes.iter().position(|&c| decode(c) == Action::Abandon)?;
        if self.m.attacking {
            // CR 508.1h: an attack cost that cannot be paid undoes the
            // declaration; attack with nothing more this turn.
            self.m.no_attack = turn;
        } else {
            // CR 601.2h: give the cast up, and cast nothing more this turn.
            self.m.no_cast = turn;
        }
        Some(i)
    }
    fn choose_with_board(&mut self, v: &SeatView<'_>, p: &Pending<'_>) -> Option<usize> {
        SCRATCH_BOARD.with(|cell| {
            let mut b = cell.borrow_mut();
            match p.kind {
                DecisionKind::Priority => b.priority(v, p, activate_listed(p)),
                DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => {
                    b.combat(v, p);
                }
                DecisionKind::Choose => b.target(v, p),
                DecisionKind::TriggerOrder => b.trigger(v, p),
                DecisionKind::Mulligan => unreachable!(),
            }
            if b.overflow {
                self.m.overflow = true;
                return None;
            }
            match p.kind {
                DecisionKind::Priority => self.priority(v, p, &b),
                DecisionKind::DeclareAttackers => combat::choose(v, p, &b, &mut self.m),
                DecisionKind::DeclareBlockers => block::choose(v, p, &b, &mut self.m),
                DecisionKind::Choose => {
                    target::choose(v, p, &b, &mut self.m.aims, self.version != Version::V1)
                }
                DecisionKind::TriggerOrder => choose::choose(v, p, &b, self.is_v3()),
                DecisionKind::Mulligan => unreachable!(),
            }
        })
    }
}

impl Default for Hbot {
    fn default() -> Self {
        Self::new()
    }
}

/// The first listed code of class `c`.
fn first(p: &Pending<'_>, c: u8) -> Option<usize> {
    p.codes.iter().position(|&x| class_of(x) == c)
}

/// The pass: the `PASS` code, entry 0 of a priority list (CR 117.3d).
fn pass(p: &Pending<'_>) -> Option<usize> {
    first(p, class::PASS)
}

/// The cast stage's listed pick, else a pass: a cast the stage refuses is not
/// handed to `heuristic-v0`, which would cast it (C5, C6).
fn cast_or_pass(
    v: &SeatView<'_>,
    p: &Pending<'_>,
    b: &Board,
    repeat: &TurnHistory,
    key: u64,
) -> Option<usize> {
    cast::choose(v, p, b, repeat, key).or_else(|| pass(p))
}

/// The object `n` names, if the seat lists it.
fn object(v: &SeatView<'_>, n: Named) -> Option<Object> {
    match n {
        Named::Object(at) => v.object_at(at),
        _ => None,
    }
}

/// Whether the list holds any `CAST` code.
fn cast_code_listed(p: &Pending<'_>) -> bool {
    p.codes.iter().any(|&c| class_of(c) == class::CAST)
}

/// Whether the list holds any `PlayLand` action.
fn play_land_listed(p: &Pending<'_>) -> bool {
    p.codes
        .iter()
        .any(|&c| matches!(decode(c), Action::PlayLand { .. }))
}

/// Whether the list holds a cast the gate takes (optionally skipping codes
/// `ban` dropped): an instant while `instants_only`, else any cast.
fn cast_listed(
    v: &SeatView<'_>,
    p: &Pending<'_>,
    instants_only: bool,
    ban: Option<(&TurnHistory, u64)>,
) -> bool {
    if !cast_code_listed(p) {
        return false;
    }
    let Ok(o) = v.options(p) else {
        return false;
    };
    o.iter().enumerate().any(|(i, a)| {
        a.class == class::CAST
            && !ban.is_some_and(|(r, k)| r.is_banned_at(p, k, i))
            && object(v, a.subject).is_some_and(|c| !instants_only || c.types & INSTANT != 0)
    })
}

/// Whether the list holds an activated ability.
fn activate_listed(p: &Pending<'_>) -> bool {
    p.codes.iter().any(|&c| class_of(c) == class::ACTIVATE)
}

/// Whether `Heuristic::choose` mutates memory beyond `blocked` / `attacking`
/// for `p`, requiring an eager call even when `Hbot` answers the decision.
#[inline]
fn fallback_mutates_state(p: &Pending<'_>) -> bool {
    matches!(
        p.kind,
        DecisionKind::Mulligan | DecisionKind::DeclareBlockers
    ) || (p.kind == DecisionKind::Choose && p.topic == Topic::Mana)
}

impl Policy for Hbot {
    fn info(&self) -> &'static Info {
        match self.version {
            Version::V1 => &INFO_V1,
            Version::Plain => &INFO,
            Version::V3 => &INFO_V3,
        }
    }

    fn reset(&mut self, _seed: u64, _seat: u8) {
        self.m.clear();
    }

    fn track_repeat(&mut self, on: bool) {
        self.m.repeat.track(on);
        self.fallback.track_repeat(on);
    }

    fn fork_from(&mut self, src: &Self)
    where
        Self: Sized + Clone,
    {
        self.m.fork_from(&src.m);
        self.fallback.fork_from(&src.fallback);
    }

    /// A priority decision with one legal action, the pass (CR 117.3d).
    /// `choose` there writes memory four ways: the fallback's (kept in step
    /// by its own hook), the per-decision `overflow` and `spill`, which it
    /// clears, and `attacking`, which a priority decision ends. `priority` reaches no stage that writes: with no activation
    /// listed, `ability` never counts one in the turn's table. No board is
    /// filled here, so no table overflows. Every other kind asks.
    fn forced(&mut self, kind: DecisionKind) -> bool {
        if kind != DecisionKind::Priority
            || self.m.repeat.has_pending()
            || !self.fallback.forced(kind)
        {
            return false;
        }
        self.m.overflow = false;
        self.m.acts.spill = false;
        self.m.attacking = false;
        self.m.repeat.got_priority();
        true
    }

    fn choose(&mut self, v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> u16 {
        // Keep `heuristic-v0`'s memory in sync: eager only for the three kinds
        // whose stages write `mulled`, `no_cast`/`no_attack`, or `blocked*`;
        // every other kind only updates `blocked`/`attacking`, synced cheaply
        // when `Hbot` answers directly and evaluated lazily on fallback.
        let fallback = fallback_mutates_state(p).then(|| self.fallback.choose(v, p, cx));
        self.m.overflow = false;
        self.m.acts.spill = false;
        if p.kind == DecisionKind::Priority {
            self.m.repeat.got_priority();
        }
        let i = match p.kind {
            DecisionKind::Mulligan => self.mulligan(v, p),
            DecisionKind::Priority if !self.priority_needs_board(v, p) => {
                self.m.repeat.settle_if_pending(v);
                pass(p)
            }
            DecisionKind::DeclareAttackers if self.m.no_attack == v.turn() => first(p, class::DONE),
            DecisionKind::Choose if p.topic == Topic::Mana => self.window(p, v.turn()),
            DecisionKind::Choose if p.topic == Topic::YesNo => {
                choose::optional(v, p, &mut self.m.repeat)
            }
            DecisionKind::Choose if p.topic != Topic::Target => {
                choose::choose(v, p, &EMPTY_BOARD, self.is_v3())
            }
            _ => self.choose_with_board(v, p),
        };
        if self.m.overflow {
            if p.kind == DecisionKind::Priority {
                self.m.repeat.settle_if_pending(v);
            }
            return fallback.unwrap_or_else(|| self.fallback.choose(v, p, cx));
        }
        self.m.overflow |= self.m.acts.spill;
        match p.kind {
            DecisionKind::DeclareAttackers => self.m.attacking = true,
            DecisionKind::Priority | DecisionKind::DeclareBlockers => self.m.attacking = false,
            _ => {}
        }
        if let Some(ans) = i.and_then(|i| u16::try_from(i).ok()) {
            if fallback.is_none() {
                self.fallback.sync_without_choose(p.kind);
            }
            ans
        } else {
            fallback.unwrap_or_else(|| self.fallback.choose(v, p, cx))
        }
    }

    fn note(&self) -> Note {
        Note {
            has: if self.m.overflow { Note::OVERFLOW } else { 0 },
            ..Note::NONE
        }
    }
}

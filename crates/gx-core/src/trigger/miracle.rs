//! Miracle (CR 702.94a, 702.94b): "You may reveal this card from your hand as you draw it if it's
//! the first card you've drawn this turn. When you reveal this card this way, you may cast it by
//! paying [cost] rather than its mana cost."
//!
//! `act` looks at each batch that draws, while the program has a miracle card (one bit of the
//! rare-parts word, `gx_prog::rare::MIRACLE`): [`Asks::of`] keeps, before the batch is written,
//! each seat's first card of the turn if it has miracle, and [`Asks::pose`] pushes that seat's
//! question above whatever drew ([`choose::miracle`](crate::control::choose::miracle)). The batch
//! then counts as suspended, so the next draw of the same instruction waits for the answer (CR
//! 121.2). The cards an opening hand is drawn from are drawn in no turn and ask nothing.
//!
//! A yes reveals the card and pends one [`MIRACLE`] trigger, whose built-in routine ([`spell`])
//! offers the cast as madness's does (CR 608.2g: no timing test), for the cost in the same cell
//! (`Program::madness_cost`). A card that left the hand before that is a new object (CR 400.7):
//! nothing happens. A card not cast stays in the hand.
//!
//! A player rule of a permanent has the same card revealed, or lets the player do so
//! (`gx_prog::player_rule::kind::REVEAL_FIRST_DRAW`, CR 121.2, 701.20a). A card that is only shown is
//! revealed right after the batch ([`Asks::shown`]) and asks nothing. One that may be asks once for each
//! such permanent, the card's own miracle first and then the permanents in battlefield order
//! ([`next`]): each answer is about one ability, and none changes what the others may do. Each permanent
//! that has the card revealed is an act of its own on it (`act_kind::REVEALS_DRAWN`), which its linked
//! ability hears (CR 607.2d); the trigger waits as any does (CR 603.3).

use super::*;
use crate::control::StepError;
use crate::exec::cast_flag;
use gx_prog::filter::sig;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, Mode, Opcode};
use gx_prog::spell::Spell;
use gx_view::ce::part::zone_bit;
use gx_view::derive::View;

/// The miracle trigger's ability code, from the engine mark registry.
pub use crate::marks::routine::MIRACLE;

/// Encoded 1-clause filter matching a card in a hand.
const HAND_FILTER: [u32; 10] = {
    let mask = 0xFFu128 << sig::ZONE;
    let want = (zone_bit::HAND as u128) << sig::ZONE;
    [
        1,
        mask as u32,
        (mask >> 32) as u32,
        (mask >> 64) as u32,
        (mask >> 96) as u32,
        want as u32,
        (want >> 32) as u32,
        (want >> 64) as u32,
        (want >> 96) as u32,
        0,
    ]
};

const REG: u8 = Mode::Reg as u8;
const IMM: u8 = Mode::Imm as u8;

/// Built-in 6-op routine for [`MIRACLE`] (CR 702.94a):
/// ```text
/// 0: LOAD r0, ctx.source            // the revealed card
/// 1: TEST r1, #0, r0                // still in the hand (CR 400.7)
/// 2: JUMP_IF_NOT r1, #5
/// 3: SET_ADD s0, r0, #0
/// 4: CAST s0, #(MAY | MADNESS), #0xFFFF
/// 5: RET
/// ```
const OPS: [Op; 6] = [
    Op::new(
        Opcode::Load,
        REG | (Mode::Ctx as u8) << 2,
        0,
        Ctx::Source as u16,
        0,
    ),
    Op::new(Opcode::Test, REG | IMM << 2 | REG << 4, 1, 0, 0),
    Op::new(Opcode::JumpIfNot, REG | IMM << 2, 1, 5, 0),
    Op::new(Opcode::SetAdd, IMM | REG << 2 | IMM << 4, 0, 0, 0),
    Op::new(
        Opcode::Cast,
        IMM | IMM << 2 | IMM << 4,
        0,
        cast_flag::MAY | cast_flag::MADNESS,
        0xFFFF,
    ),
    Op::new(Opcode::Ret, 0, 0, 0, 0),
];

/// The `Spell` view of [`MIRACLE`], resolved through `control::resolve`.
pub fn spell() -> Spell<'static> {
    Spell {
        ops: &OPS,
        consts: &HAND_FILTER,
        routine: MIRACLE,
        ..super::madness::spell()
    }
}

/// Whether `rows` draw a card at all.
#[inline]
pub(crate) fn draws(rows: &[Event]) -> bool {
    rows.iter().any(|e| e.kind == K::Draw as u8)
}

/// The next permanent after `after`, the first for `None`, whose rule has `seat` reveal the first card they
/// draw this turn: one that lets them for `may`, else one that has them (CR 121.2, 701.20a). A permanent counts
/// once, whatever number of such rules it has.
pub(crate) fn next<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    v: &View<'_>,
    prog: &dyn Program,
    (seat, may): (u8, bool),
    after: Option<u32>,
) -> Option<u32> {
    use gx_prog::player_rule::{first_draw, kind};
    // Engine point (CR 102.1): wrong, a rule for the player's own turns is there in every turn.
    let own = g.regions().turn_plan.active == seat || gx_state::mutant::on("first-draw-any-turn");
    // Engine point (CR 607.2d): wrong, one permanent alone has the card revealed.
    if after.is_some() && gx_state::mutant::on("first-draw-one-source") {
        return None;
    }
    // Engine point (CR 701.20a): wrong, a player who may reveal the card does.
    let lets = !gx_state::mutant::on("first-draw-unasked");
    let after = after.map(|o| ObjRef::from_u32(o).slot);
    let mut past = after.is_none();
    let mut found = None;
    let want = |k| k == kind::REVEAL_FIRST_DRAW;
    crate::control::player_rules::each_from(prog, g, v, seat, want, |r, at| {
        if after == Some(at.slot) {
            (past, found) = (true, None);
        } else if past
            && found.is_none()
            && (lets && r.n & first_draw::MAY != 0) == may
            && (own || r.n & first_draw::OWN_TURN == 0)
        {
            found = Some(at.slot);
        }
    });
    let slot = found?;
    let incarnation = g.regions().slots.get(usize::from(slot))?.incarnation;
    Some(ObjRef { slot, incarnation }.to_u32())
}

/// What the draws of one batch bring about: for each seat, the first card it draws this turn as the batch
/// finds it in the library, 0 for none.
pub(crate) struct Asks {
    /// The card, if it asks.
    asks: [u32; 8],
    /// Who asks about it first: a permanent, or 0 for the card's own miracle (CR 702.94a).
    by: [u32; 8],
    /// The card, if a rule has it revealed without asking.
    shown: [u32; 8],
}

impl Asks {
    /// The questions the draws among `rows` pose, read before the batch is written. A draw a
    /// replacement took away is no row here (CR 121.6), and a card put into a hand is no draw.
    /// With them, how many rows are written before the questions: those before the next draw of a
    /// player who is asked (CR 121.2, 702.94a).
    #[cold]
    pub(crate) fn of<G: EmitStore + Source + ?Sized>(
        g: &mut G,
        v: &View<'_>,
        prog: &dyn Program,
        rows: &[Event],
        batch: u16,
    ) -> Option<(Self, usize)> {
        // The game's own frame alone: the opening hands, before the first turn (CR 103.5).
        if g.regions().control.depth <= 1 {
            return None;
        }
        let mut out = Self {
            asks: [0; 8],
            by: [0; 8],
            shown: [0; 8],
        };
        let mut drew = 0u8;
        let mut cut = rows.len();
        for (i, ev) in rows.iter().enumerate() {
            if ev.event_kind() != Some(K::Draw) {
                continue;
            }
            let seat = ev.seat();
            if out.asks.get(usize::from(seat)).is_some_and(|&a| a != 0)
                && !crate::replace::drawn::asked_after_every()
            {
                cut = i;
                break;
            }
            let o = crate::act::resolved(g, rows, i, batch).a;
            let r = g.regions();
            let before = r
                .history
                .get(usize::from(seat))
                .and_then(|h| h.get(usize::from(gx_prog::spell::tally::DRAWS)))
                .copied()
                .unwrap_or(0);
            let nth = before != 0 || drew >> seat & 1 != 0;
            // CR 121.4: an empty library gives no card, so the next one is still the first.
            if o == 0 || (nth && !gx_state::mutant::on("miracle-on-any-draw")) {
                continue;
            }
            drew |= 1 << seat;
            let has = r
                .slots
                .get(usize::from(o as u16))
                .is_some_and(|s| prog.miracle(s.card, s.face));
            out.first(g, v, prog, (seat, o, has));
        }
        let any = |of: &[u32; 8]| of.iter().any(|&a| a != 0);
        (any(&out.asks) || any(&out.shown)).then_some((out, cut))
    }

    /// Notes what the first card `card` that `seat` draws brings about; `miracle` when it has that.
    fn first<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        v: &View<'_>,
        prog: &dyn Program,
        (seat, card, miracle): (u8, u32, bool),
    ) {
        let s = usize::from(seat);
        let may = if miracle {
            Some(0)
        } else {
            next(g, v, prog, (seat, true), None)
        };
        let put = |to: &mut [u32; 8], what: u32| {
            if let Some(a) = to.get_mut(s) {
                *a = what;
            }
        };
        if let Some(by) = may {
            put(&mut self.asks, card);
            put(&mut self.by, by);
        }
        if next(g, v, prog, (seat, false), None).is_some() {
            put(&mut self.shown, card);
        }
    }

    /// Whether some card asks: the batch then waits for an answer.
    pub(crate) fn waits(&self) -> bool {
        self.asks.iter().any(|&a| a != 0)
    }

    /// The card that `seat` reveals without being asked, now in their hand, `None` for none.
    pub(crate) fn shown<G: EmitStore + ?Sized>(&self, g: &mut G, seat: u8) -> Option<u32> {
        in_hand(g, seat, *self.shown.get(usize::from(seat))?)
    }

    /// Pushes the questions for the cards that are now in their drawers' hands, the active
    /// seat's on top so that it answers first (CR 101.4). The topmost frame, `None` when no card
    /// got there.
    pub(crate) fn pose<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
        &self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
    ) -> Result<Option<u16>, StepError> {
        let (n, active) = {
            let r = g.regions();
            (r.n, usize::from(r.turn_plan.active))
        };
        let mut top = None;
        for s in (0..n).rev().map(|k| (active + k) % n) {
            let card = self.asks.get(s).copied().unwrap_or(0);
            let by = self.by.get(s).copied().unwrap_or(0);
            if let Some(o) = in_hand(g, s as u8, card) {
                let at =
                    crate::control::choose::miracle::pose::<J, L, G>(g, d, log, s as u8, (o, by))?;
                top = Some(at);
            }
        }
        Ok(top)
    }
}

/// The reference of `card`, as it was in the library, if it is in the hand of `seat` now.
fn in_hand<G: EmitStore + ?Sized>(g: &mut G, seat: u8, card: u32) -> Option<u32> {
    let slot = card as u16;
    let sl = (g.regions().slots.get(usize::from(slot))).filter(|_| card != 0)?;
    (sl.zone == zone::hand(usize::from(seat))).then(|| {
        ObjRef {
            slot,
            incarnation: sl.incarnation,
        }
        .to_u32()
    })
}

/// Pends the [`MIRACLE`] trigger of revealed card `card` for `seat` (CR 702.94a, 603.3).
pub(crate) fn pend<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    seat: u8,
    card: u32,
) -> Result<(), TrigError> {
    let batch = next_batch(g)?;
    super::inherent::pend_inherent::<J, L, G>(g, d, log, seat, card, MIRACLE, batch)
}

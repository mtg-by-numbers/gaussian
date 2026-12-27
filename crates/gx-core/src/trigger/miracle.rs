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

use super::*;
use crate::control::StepError;
use crate::exec::cast_flag;
use gx_prog::filter::sig;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, Mode, Opcode};
use gx_prog::spell::Spell;
use gx_view::ce::part::zone_bit;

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

/// The questions of one batch: for each seat, the first card it draws this turn if that card has
/// miracle (CR 702.94a), as the batch finds it in the library; 0 for none.
pub(crate) struct Asks([u32; 8]);

impl Asks {
    /// The questions the draws among `rows` pose, read before the batch is written. A draw a
    /// replacement took away is no row here (CR 121.6), and a card put into a hand is no draw.
    /// With them, how many rows are written before the questions: those before the next draw of a
    /// player who is asked (CR 121.2, 702.94a).
    #[cold]
    pub(crate) fn of<G: EmitStore + ?Sized>(
        g: &mut G,
        prog: &dyn Program,
        rows: &[Event],
        batch: u16,
    ) -> Option<(Self, usize)> {
        // The game's own frame alone: the opening hands, before the first turn (CR 103.5).
        if g.regions().control.depth <= 1 {
            return None;
        }
        let mut asks = Self([0; 8]);
        let mut drew = 0u8;
        let mut cut = rows.len();
        for (i, ev) in rows.iter().enumerate() {
            if ev.event_kind() != Some(K::Draw) {
                continue;
            }
            let seat = ev.seat();
            if asks.0.get(usize::from(seat)).is_some_and(|&a| a != 0)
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
            if let Some(a) = asks.0.get_mut(usize::from(seat)).filter(|_| has) {
                *a = o;
            }
        }
        asks.0.iter().any(|&a| a != 0).then_some((asks, cut))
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
            let card = self.0.get(s).copied().unwrap_or(0);
            let r = g.regions();
            let now = r
                .slots
                .get(usize::from(card as u16))
                .filter(|sl| card != 0 && sl.zone == zone::hand(s))
                .map(|sl| {
                    ObjRef {
                        slot: card as u16,
                        incarnation: sl.incarnation,
                    }
                    .to_u32()
                });
            if let Some(o) = now {
                let at = crate::control::choose::miracle::pose::<J, L, G>(g, d, log, s as u8, o)?;
                top = Some(at);
            }
        }
        Ok(top)
    }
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

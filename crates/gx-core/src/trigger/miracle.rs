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
//! (`Program::madness_cost`).
//!
//! A static ability may give miracle to the cards of a hand (CR 113.10). A card has it once it is in the hand,
//! so [`Asks::of`] keeps the first card a player draws while something in play gives any, and [`asks`] reads
//! what that card was given. Each miracle a card has asks its own question, two of one cost too (CR 113.2c), which
//! names the giver; a yes pends a trigger of its own, whose amount names the given ability (0 for the printed one): the cost is known after its giver has left
//! ([`given_cost`]).
//!
//! A card that left the hand before that is a new object (CR 400.7):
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
use crate::act::ActError;
use crate::exec::cast_flag;
use crate::replace::ReplError;
use gx_prog::filter::sig;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, Mode, Opcode};
use gx_prog::spell::{Pips, Spell};
use gx_state::store::d04_control_stack::FrameResolve;
use gx_view::ce::part::{Op as Op6, copy_val, zone_bit};
use gx_view::chars;
use gx_view::derive::{View, Work};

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

/// Whether a permanent that gives miracle is in play, by the text it has now (CR 113.10, 707.2,
/// 702.140e). One that has lost the ability counts too: what a card was given is read from the card.
#[cold]
#[inline(never)]
fn given_now<G: EmitStore + Source + ?Sized>(g: &mut G, v: &View<'_>, prog: &dyn Program) -> bool {
    // Engine point (CR 702.140e, 702.94a): wrong, only the top card of a permanent is read.
    let top_only = gx_state::mutant::on("given-miracle-top-card-only");
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    r.slots.iter().enumerate().any(|(si, s)| {
        s.zone == bf
            && s.status & zone::status::PHASED_OUT == 0
            && chars::get(v, si).is_some_and(|e| {
                if top_only {
                    prog.gives_miracle(copy_val::card(e.copy), copy_val::face(e.copy))
                } else {
                    chars::value_faces(prog, r.patches, e.copy)
                        .any(|(card, face)| prog.gives_miracle(card, face))
                }
            })
    })
}

/// The next miracle after `after` that the card in `slot` was given (CR 113.10), as its giver and the routine of the
/// static ability: the least by routine, then by the giver's slot. Each instance is an ability of its own, though
/// two are the same or have one cost (CR 113.2c, 702.94a). The giver of the one asked about last may have left since:
/// the walk goes by what is named, never by a place in a list, so it neither misses one nor asks again.
#[cold]
fn given<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized, W: Work + ?Sized>(
    g: &G,
    d: &mut D,
    (prog, w): (&dyn Program, &mut W),
    slot: u16,
    after: Option<(u32, u16)>,
) -> Option<(u32, u16)> {
    // Engine point (CR 113.10): wrong, only a printed miracle asks.
    if gx_state::mutant::on("given-miracle-asks-nothing") {
        return None;
    }
    let slot = usize::from(slot);
    if chars::grants_at(d.view().chars, slot).1 == 0 {
        return None;
    }
    let key = |(by, r): (u32, u16)| (r, ObjRef::from_u32(by).slot);
    // Engine point (CR 113.2c): wrong, the second of two that are the same asks again, without end.
    let again = gx_state::mutant::on("same-miracle-asks-without-end");
    // Engine point (CR 113.2c): wrong, of those with one cost one asks.
    let once = gx_state::mutant::on("miracles-of-one-cost-ask-once");
    let past = |x| after.is_none_or(|a| key(x) > key(a) || again && key(x) == key(a));
    let mut found = None;
    let walked = chars::layer6_trace(g, d, &prog, w, slot, &mut |s| match s.op {
        // CR 113.10b: a removal drops every ability given before it.
        Op6::RemoveAll if s.reaches => found = None,
        Op6::GrantStatic if s.reaches => {
            let x = (s.src, s.arg as u16);
            let same = |a: (u32, u16)| given_pips(prog, a.1) == given_pips(prog, x.1);
            if given_pips(prog, x.1).is_some()
                && past(x)
                && !(once && after.is_some_and(same))
                && found.is_none_or(|f| key(x) < key(f))
            {
                found = Some(x);
            }
        }
        _ => {}
    });
    walked.ok().and(found)
}

/// The cost of the given miracle `routine`.
fn given_pips(prog: &dyn Program, routine: u16) -> Option<Pips> {
    let c = prog.granted_static(routine)?.casting?;
    c.miracle().then_some(c.pips)
}

/// The cost of the given miracle whose trigger, resolving now, offers the card in `slot` (CR 702.94a, 113.7a);
/// `None` where the card's own is offered, or none is.
pub(crate) fn given_cost<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    slot: u16,
) -> Option<Pips> {
    const AT: usize = core::mem::offset_of!(FrameResolve, obj);
    let r = g.regions();
    let mut at = r.control.top;
    while let Some(f) = crate::control::frame_at(r.frames, r.control.used, at) {
        let obj = r
            .frames
            .get(usize::from(at) + AT..)
            .and_then(|b| b.first_chunk::<4>());
        if f.kind == crate::control::FrameKind::Resolve
            && let Some(o) = obj.map(|b| ObjRef::from_u32(u32::from_le_bytes(*b)))
            && let Some(s) = r.slots.get(usize::from(o.slot))
            && s.stack_source != 0
            && s.stack_ability == MIRACLE
            && ObjRef::from_u32(s.stack_source).slot == slot
        {
            return given_pips(prog, s.counters_1 as u16);
        }
        at = f.below;
    }
    None
}

/// Who asks `seat` about the drawn card `card`, now in their hand, after `last`: the card's own miracle
/// `(0, 0)`, each it was given `(giver, routine)`, then each permanent whose rule lets them reveal it `(it, 0)`.
/// `chars` is pulled.
pub(crate) fn asks<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized, W: Work + ?Sized>(
    g: &mut G,
    d: &mut D,
    (prog, w): (&dyn Program, &mut W),
    (seat, card): (u8, u32),
    last: Option<(u32, u16)>,
) -> Option<(u32, u16)> {
    let slot = ObjRef::from_u32(card).slot;
    if last.is_none() {
        let s = g.regions().slots.get(usize::from(slot))?;
        if prog.miracle(s.card, s.face) {
            return Some((0, 0));
        }
    }
    // The permanent whose rule asked last, once they do.
    let rule = last.filter(|&(by, via)| by != 0 && via == 0).map(|l| l.0);
    // Engine point (CR 113.2c): wrong, a card asks for one of its miracles.
    let more = last.is_none() || !gx_state::mutant::on("one-miracle-asks");
    if rule.is_none() && more {
        let after = last.filter(|l| l.1 != 0);
        if let Some(x) = given(&*g, d, (prog, w), slot, after) {
            return Some(x);
        }
    }
    let by = next(g, &d.view(), prog, (seat, true), rule)?;
    Some((by, 0))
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
    /// The card, if it asks, or may: what it is given is known once it is in the hand ([`asks`]).
    asks: [u32; 8],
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
            shown: [0; 8],
        };
        let mut drew = 0u8;
        let mut gives = None;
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
                .is_some_and(|s| prog.miracle(s.card, s.face))
                || *gives.get_or_insert_with(|| given_now(g, v, prog));
            out.first(g, v, prog, (seat, o, has));
        }
        let any = |of: &[u32; 8]| of.iter().any(|&a| a != 0);
        (any(&out.asks) || any(&out.shown)).then_some((out, cut))
    }

    /// Notes what the first card `card` that `seat` draws brings about; `miracle` when it has that or
    /// may be given it.
    fn first<G: EmitStore + Source + ?Sized>(
        &mut self,
        g: &mut G,
        v: &View<'_>,
        prog: &dyn Program,
        (seat, card, miracle): (u8, u32, bool),
    ) {
        let s = usize::from(seat);
        let may = miracle || next(g, v, prog, (seat, true), None).is_some();
        let put = |to: &mut [u32; 8], what: u32| {
            if let Some(a) = to.get_mut(s) {
                *a = what;
            }
        };
        if may {
            put(&mut self.asks, card);
        }
        if next(g, v, prog, (seat, false), None).is_some() {
            put(&mut self.shown, card);
        }
    }

    /// Whether some card asks, or may: the rows after it then wait in a frame.
    pub(crate) fn waits(&self) -> bool {
        self.asks.iter().any(|&a| a != 0)
    }

    /// The card that `seat` reveals without being asked, now in their hand, `None` for none.
    pub(crate) fn shown<G: EmitStore + ?Sized>(&self, g: &mut G, seat: u8) -> Option<u32> {
        in_hand(g, seat, *self.shown.get(usize::from(seat))?)
    }

    /// Pushes the questions for the cards that are now in their drawers' hands, the active
    /// seat's on top so that it answers first (CR 101.4). The topmost frame, `None` when no card
    /// asks.
    pub(crate) fn pose<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        pcx: &mut PullCx<'_>,
    ) -> Result<Option<u16>, ActError>
    where
        G::Derived: Buffer,
    {
        let (n, active) = {
            let r = g.regions();
            (r.n, usize::from(r.turn_plan.active))
        };
        let mut top = None;
        for s in (0..n).rev().map(|k| (active + k) % n) {
            let card = self.asks.get(s).copied().unwrap_or(0);
            let Some(o) = in_hand(g, s as u8, card) else {
                continue;
            };
            pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
            let prog = pcx.prog;
            if let Some(by) = asks(g, d, (prog, &mut pcx.work), (s as u8, o), None) {
                use crate::control::choose::miracle::pose;
                let at = pose::<J, L, G>(g, d, log, s as u8, (o, by)).map_err(ActError::Frame)?;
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

/// Pends the [`MIRACLE`] trigger of revealed card `card` for `seat` (CR 702.94a, 603.3): of the miracle it was
/// given by the static ability `via`, or its own for 0.
pub(crate) fn pend<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    seat: u8,
    (card, via): (u32, u16),
) -> Result<(), TrigError> {
    let batch = next_batch(g)?;
    super::inherent::pend_by::<J, L, G>(g, d, log, (seat, card), (MIRACLE, via), batch)
}

//! `gx-core::control::cast::origin::ruled`: a cost that a rule lets a player pay rather than the mana cost of a
//! spell they cast ([`kind::COST_INSTEAD`], CR 118.9, 601.2b).
//!
//! The cost is a [`Casting`] record of the face with the rule ([`Casting::given`]), and [`RecAt`] is its place in
//! the program. [`nth`] finds those that a spell may be cast for now, each with the permanent that gives it;
//! [`take`] writes the one chosen into the `Cast` frame and spends its use for the turn, under the cast's undo mark.
//! The frame keeps the place of the cost, not the permanent: the permanent may leave while the spell is cast, and
//! the cost stays what was announced (CR 601.2b, 601.2f). [`paid`] is that cost, and what reads the cost of a cast
//! reads it there. It is listed and asked for with the card's own alternative cost (`alt_cast`, `alt_ask`).
//!
//! **In the frame**: the plan's `alt` byte, the index of an alternative cost (05-cost-plan.toml), is 0 for none and
//! else one more than the record's place, four bits of the face over four of the ordinal. The card stands in two
//! bytes of the plan's pip vector that no pip uses; while the question stands these hold the answers it has.
//!
//! **The use** of a rule for once each turn is its bit in the per-turn row of the other permissions
//! (`top_permit::each_turn`), so a source that left and came back has a new one (CR 400.7).
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).
use core::mem::offset_of;
use core::ops::ControlFlow;

use gx_prog::casting::{Casting, OF_GIVEN, OF_PERMIT};
use gx_prog::player_rule::{instead, kind, names_cost};
use gx_prog::side::price;
use gx_prog::spell::{FlexPip, GENERIC, Leg, tally};
use gx_state::event::EmitStore;
use gx_state::event::emit::cast_as;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_view::derive::{Buffer, Program, Source, View, ViewId};

use super::top_permit::each_turn::{bit, write_row};
use super::top_permit::faces::at_own_cost;
use super::top_permit::{Src, each_bound, entry_as, passes_from, spent_of};
use super::{alt_cast, exile_permit};
use crate::control::cast::{FROM, PLAN, header_byte};
use crate::control::player_rules::{GRANTED_FACE, rules_of};
use crate::control::{Ctx, FrameRef, GameStore, StepError};

/// The plan's `alt` byte in a `Cast` frame.
const PLACE_AT: usize = PLAN + 20;
/// Two bytes of the plan's pip vector past the ones in use.
const CARD_AT: usize = PLAN + 12;
/// The costs without a limit that [`nth`] tells apart.
const SEEN: usize = 8;

/// Where a given cost stands in the program: the `nth` [`Casting::given`] record of a face, or the cost of a
/// permission or an ability that an effect gives ([`Permit::cost`](gx_prog::side::Permit::cost)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::control) struct RecAt {
    card: u16,
    face: u8,
    nth: u8,
}

impl RecAt {
    /// The record.
    pub(in crate::control::cast) fn of(self, prog: &dyn Program) -> Option<&Casting> {
        if self.face == OF_PERMIT {
            let row = prog.permit(self.card);
            return row.filter(|p| p.price == price::COST).map(|p| &p.cost);
        }
        if self.face == OF_GIVEN {
            return prog
                .granted_static(self.card)?
                .casting
                .filter(|c| c.given());
        }
        let given = prog.casting(self.card, self.face).iter();
        given.filter(|c| c.given()).nth(usize::from(self.nth))
    }

    /// The record of the rule at `idx` of face `face` of `card`: the rules before it have those before.
    pub(super) fn named_by(prog: &dyn Program, (card, face): (u16, u8), idx: usize) -> Self {
        let before = rules_of(prog, card, face).iter().take(idx);
        Self {
            card,
            face: if face == GRANTED_FACE { OF_GIVEN } else { face },
            nth: before.filter(|r| names_cost(r)).count() as u8,
        }
    }

    /// The cost written in the way to cast that the ability `routine` gives its card (CR 113.10, 118.9).
    pub(super) const fn of_given(routine: u16) -> Self {
        Self {
            card: routine,
            face: OF_GIVEN,
            nth: 0,
        }
    }

    /// The cost of the permission in row `row`.
    pub(in crate::control) const fn of_permit(row: u16) -> Self {
        Self {
            card: row,
            face: OF_PERMIT,
            nth: 0,
        }
    }

    /// Its place as `Program::added_cost` gives it, and back.
    pub(super) const fn parts(self) -> (u16, u8, u8) {
        (self.card, self.face, self.nth)
    }

    pub(super) const fn from_parts((card, face, nth): (u16, u8, u8)) -> Self {
        Self { card, face, nth }
    }

    /// The `alt` byte of the plan; `None` for a face or an ordinal that it can't hold.
    const fn place(self) -> Option<u8> {
        if self.face <= OF_PERMIT && self.nth < 15 {
            Some((self.face << 4 | self.nth) + 1)
        } else {
            None
        }
    }

    /// What [`Self::place`] and the card say.
    const fn read(place: u8, card: u16) -> Option<Self> {
        match place.checked_sub(1) {
            None => None,
            Some(p) => Some(Self {
                card,
                face: p >> 4,
                nth: p & 15,
            }),
        }
    }
}

/// Whether some rule of the program gives such a cost: the one test of a game without one.
#[inline]
pub(in crate::control::cast) fn any(prog: &dyn Program) -> bool {
    prog.rare() & gx_prog::rare::COST_INSTEAD != 0
}

/// The use the rule `s` has left this turn: its source's row once spent, `None` inside for a rule without a limit.
/// `None` when it is spent.
fn unspent<G: EmitStore + ?Sized>(g: &mut G, s: &Src) -> Option<Option<u16>> {
    if s.n & instead::ONCE == 0 {
        return Some(None);
    }
    let row = spent_of(g, s.obj);
    (row & bit(s.idx) == 0).then_some(Some(row | bit(s.idx)))
}

/// A spell that a player would cast, as a rule's filter reads it.
#[derive(Clone, Copy)]
struct Cast {
    /// Its card and face.
    id: (u16, u8),
    /// What it would be on the stack.
    entry: Option<ChEntry>,
    /// The zone it is cast from and its card's owner.
    from: Option<(u8, u8)>,
}

/// Calls `each` with every cost that `seat` may pay now rather than the mana cost of the spell, in battlefield order,
/// the permanent that gives it and that permanent's row once its use is spent. `mine` is whether it is that seat's
/// turn.
fn each_way<G: EmitStore + Source + ?Sized, B>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    (seat, mine): (u8, bool),
    Cast { id, entry, from }: Cast,
    mut each: impl FnMut(RecAt, ObjRef, Option<u16>) -> ControlFlow<B>,
) -> ControlFlow<B> {
    // CR 601.2i: a spell being cast now is not cast yet, so it is none of these.
    let cast = g.regions().history.get(usize::from(seat));
    let cast = cast.and_then(|r| r.get(usize::from(tally::CASTS)));
    // Engine point (wrong): each spell counts as the first.
    let later = cast.is_some_and(|&n| n != 0) && !gx_state::mutant::on("given-cost-first-unread");
    let no = if mine { 0 } else { instead::YOUR_TURN } | if later { instead::FIRST } else { 0 };
    let barred = |n: u8| n & no;
    each_bound(
        prog,
        g,
        v,
        (seat, true),
        |r| r.what() == kind::COST_INSTEAD && barred(r.n) == 0,
        |g, s| match unspent(g, s) {
            Some(row) if passes_from(prog, g, seat, (id, from), entry, s) => {
                let at = RecAt::named_by(prog, (s.card, s.face), usize::from(s.idx));
                let keyword = at.of(prog).map_or(0, Casting::given_keyword);
                if alt_cast::timed(g, seat, keyword) == Some(false) {
                    return ControlFlow::Continue(());
                }
                each(at, s.obj, row)
            }
            _ => ControlFlow::Continue(()),
        },
    )
}

/// Whether a spell cast as `mode` is cast for its mana cost if no other cost is chosen: one that is cast for a cost
/// already, or for none, takes no other (CR 118.9a). The mode of a bestowed spell doesn't tell: [`nth`] knows it.
pub(super) const fn open(mode: u8) -> bool {
    matches!(
        mode,
        cast_as::NORMAL
            | cast_as::HALF
            | cast_as::FUSED
            | cast_as::INSET
            | cast_as::PROTOTYPE
            | super::YARD
            | super::TURN
            | super::AFTERMATH
            | super::EXILE_PERMIT
            | exile_permit::HELD_CAST_AS
            | exile_permit::HELD_CAST_AS_COLOUR
            | super::TOP
            | super::GRAVE_TYPE
            | super::RETRACE
            | super::JUMP_START
    )
}

/// The zone that the card in `slot` is cast from, the frame's word once the cast has begun and else where it is, and
/// the card's owner (CR 601.2a, 108.3).
fn from<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    f: Option<FrameRef>,
) -> Option<(u8, u8)> {
    let begun = f.map(|f| cx.read(f.at as usize + FROM, 1) as u8);
    let r = cx.g.regions();
    let s = r.slots.get(usize::from(slot))?;
    let zone = begun.or_else(|| crate::target::code_of(s.zone, r.n))?;
    Some((zone, s.owner()))
}

/// The `n`-th cost that a rule lets `seat` pay now rather than the mana cost of the card in `slot`, cast as `face`,
/// and the permanent that gives it (CR 118.9); `f` is the frame of the cast once it has begun. The same cost of two
/// permanents is one, unless each has a use of its own. A bestowed spell has an alternative cost already (CR 118.9a,
/// 702.103a). While the cast is asked about for the cost of a permission or of an effect
/// ([`Env::cost_for`](crate::control::Env::cost_for)) that cost is the only one.
pub(in crate::control::cast) fn nth<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, f): (u8, Option<FrameRef>),
    (slot, card, face): (u16, u16, u8),
    n: u8,
) -> Result<Option<(RecAt, ObjRef)>, StepError> {
    let prog = cx.env.derive.prog;
    if f.is_none()
        && let Some(at) = asked_for(cx, slot, false)
    {
        return Ok((n == 0).then_some((at, ObjRef::NONE)));
    }
    if !any(prog) || !prog.has_casting() || face == 1 && at_own_cost(prog, card, true) {
        return Ok(None);
    }
    cx.pull(ViewId::Chars)?;
    let who = (
        seat,
        header_byte(cx.g, offset_of!(SeatHeader, active)) == seat,
    );
    let spell = Cast {
        id: (card, face),
        entry: entry_as(cx, seat, (slot, face)),
        from: from(cx, slot, f),
    };
    let (mut seen, mut left) = ([None; SEEN], n);
    let found = each_way(prog, cx.g, &cx.d.view(), who, spell, |at, src, row| {
        if row.is_none() {
            let same = |s: &Option<RecAt>| s.is_some_and(|s| s.of(prog) == at.of(prog));
            if seen.iter().any(same) {
                return ControlFlow::Continue(());
            }
            if let Some(s) = seen.iter_mut().find(|s| s.is_none()) {
                *s = Some(at);
            }
        }
        if left == 0 {
            return ControlFlow::Break((at, src));
        }
        left -= 1;
        ControlFlow::Continue(())
    });
    Ok(match found {
        ControlFlow::Break(way) => Some(way),
        ControlFlow::Continue(()) => None,
    })
}

/// The cost of a permission or of an effect that the card in `slot` is asked about for now
/// ([`Env::cost_for`](crate::control::Env::cost_for)): one beside its own if `added`, else one rather than its mana cost.
fn asked_for<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    added: bool,
) -> Option<RecAt> {
    let (_, at) = cx.env.cost_for.filter(|c| c.0 == slot)?;
    let rec = at.of(cx.env.derive.prog)?;
    (rec.added() == added && rec.given_keyword() == 0).then_some(at)
}

/// The keyword whose cost the permission that the card in `slot` is asked about for now has it cast for (CR 118.9b),
/// 0 for none.
pub(super) fn using<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> u8 {
    let at = cx.env.cost_for.filter(|c| c.0 == slot);
    let rec = at.and_then(|(_, at)| at.of(cx.env.derive.prog));
    rec.map_or(0, Casting::given_keyword)
}

/// [`using`] of the cast in frame `f`, before its cost is asked about; the frame keeps it no longer.
pub(super) fn take_using<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<u8, StepError> {
    let Some(at) = of_frame(cx, f) else {
        return Ok(0);
    };
    put(cx, f, None)?;
    // Engine point (CR 118.9b): wrong, the spell is cast for any cost it has.
    if gx_state::mutant::on("permit-keyword-unread") {
        return Ok(0);
    }
    Ok(at.of(cx.env.derive.prog).map_or(0, Casting::given_keyword))
}

/// The part of the cost beside the card's own while a cast is asked about: what a permission asks for (CR 118.8), or the
/// alternative cost it is cast for ([`Env::leg_for`](crate::control::Env::leg_for)).
pub(in crate::control::cast) fn beside<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Option<Leg> {
    if let Some((_, l)) = cx.env.leg_for.filter(|l| l.0 == slot) {
        return Some(l);
    }
    let rec = asked_for(cx, slot, true)?.of(cx.env.derive.prog)?;
    (rec.alt.kind != 0).then_some(rec.alt)
}

/// The cost at `at` for the card `id`, cast as that face: where it reads the spell's mana value, that is filled in
/// (CR 202.3). The spell's X is 0, as this cost has none (CR 107.3b).
pub(in crate::control::cast) fn cost(
    prog: &dyn Program,
    at: RecAt,
    id: (u16, u8),
) -> Option<Casting> {
    let mut c = *at.of(prog)?;
    if c.of_mana_value() {
        let value = prog.face(id.0, id.1).mana_value;
        if c.alt.kind == 0 {
            c.pips[GENERIC] = value;
        } else {
            c.alt.n = value.into();
        }
    }
    Some(c)
}

/// Writes the place of a given cost into the `Cast` frame `f`, or none.
pub(super) fn put<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    at: Option<RecAt>,
) -> Result<(), StepError> {
    let to = f.at as usize;
    let place = at.map_or(Some(0), RecAt::place);
    let place = place.ok_or(StepError::OutOfRange)?;
    cx.set(to + PLACE_AT, 1, u64::from(place))?;
    cx.set(to + CARD_AT, 2, at.map_or(0, |a| u64::from(a.card)))
}

/// [`put`] into the `Cast` frame at the top.
pub(super) fn put_top<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: RecAt,
) -> Result<(), StepError> {
    let f = top_cast(cx.g).ok_or(StepError::OutOfRange)?;
    put(cx, f, Some(at))
}

/// Keeps the answers of the question that frame `f` asks, no given cost taken yet: bits of `alt_cast`'s.
pub(super) fn keep<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    ways: u16,
) -> Result<(), StepError> {
    cx.set(f.at as usize + CARD_AT, 2, ways.into())
}

/// What [`keep`] kept: 0 where no rule gives a cost, or no question stands.
pub(super) fn asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u16 {
    if of_frame(cx, f).is_some() {
        return 0;
    }
    cx.read(f.at as usize + CARD_AT, 2) as u16
}

/// Takes the cost `at` that `giver` gives for the cast of the card in `slot` as `face` in the frame `f`: the frame
/// keeps the place of the cost and the use is spent (CR 601.2b). Refuses a cost that no rule gives now.
pub(in crate::control::cast) fn take<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (seat, slot, card, face): (u8, u16, u16, u8),
    (at, giver): (RecAt, ObjRef),
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    cx.pull(ViewId::Chars)?;
    let who = (
        seat,
        header_byte(cx.g, offset_of!(SeatHeader, active)) == seat,
    );
    let spell = Cast {
        id: (card, face),
        entry: entry_as(cx, seat, (slot, face)),
        from: from(cx, slot, Some(f)),
    };
    let found = each_way(prog, cx.g, &cx.d.view(), who, spell, |a, src, row| {
        if (a, src) == (at, giver) {
            ControlFlow::Break(row)
        } else {
            ControlFlow::Continue(())
        }
    });
    let ControlFlow::Break(row) = found else {
        return Err(StepError::OutOfRange);
    };
    put(cx, f, Some(at))?;
    // Engine point (CR 118.9, 514.2): wrong, a cost for once each turn is there again.
    match row.filter(|_| !gx_state::mutant::on("given-cost-use-unspent")) {
        Some(row) => write_row(cx, giver, row),
        None => Ok(()),
    }
}

/// The given cost that the spell of the `Cast` frame `f` is cast for; `None` for any other cost.
pub(in crate::control::cast) fn of_frame<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Option<RecAt> {
    if !any(cx.env.derive.prog) {
        return None;
    }
    let at = f.at as usize;
    let place = cx.read(at + PLACE_AT, 1) as u8;
    RecAt::read(place, cx.read(at + CARD_AT, 2) as u16)
}

/// The given cost that the spell `o` of the `Cast` frame `f` is cast for ([`cost`]).
pub(in crate::control::cast) fn paid<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
) -> Option<Casting> {
    let at = of_frame(cx, f)?;
    let s = cx.g.regions().slots.get(usize::from(o.slot))?;
    cost(cx.env.derive.prog, at, (s.card, s.face))
}

/// The hybrid and Phyrexian symbols of the cost at `at`.
pub(in crate::control::cast) fn symbols(prog: &dyn Program, at: RecAt) -> &[FlexPip] {
    at.of(prog).map_or(&[], |c| c.symbols.all())
}

/// Top frame of `g` when it is a `Cast` frame.
fn top_cast<G: EmitStore>(g: &mut G) -> Option<FrameRef> {
    let r = g.regions();
    crate::control::frame_at(r.frames, r.control.used, r.control.top)
        .filter(|f| f.kind == crate::control::FrameKind::Cast)
}

/// Whether casting `arg` (`cast::operand(slot, face, cast_as)`) for `seat` would
/// auto-take a cost given by a rule (`COST_INSTEAD`, CR 118.9, 601.2b) without
/// posing an alternative-cost choice. Pure read: begins the cast on its own
/// undo mark, runs `PROPOSE` and `alt_cast::announce`, and rolls back
/// unconditionally.
pub fn would_auto_take<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    arg: u32,
) -> Result<bool, StepError> {
    if !any(cx.env.derive.prog) {
        return Ok(false);
    }
    let h = gx_state::event::emit::open_mark_logged::<J, L, G>(cx.g, cx.log)
        .map_err(StepError::Stall)?;
    let res = probe_cast(cx, seat, arg);
    crate::control::leave::back_to(cx, h)?;
    res
}

fn probe_cast<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    arg: u32,
) -> Result<bool, StepError> {
    let Ok(()) = crate::control::cast::begin::begin(cx, seat, arg) else {
        return Ok(false);
    };
    let Some(f) = top_cast(cx.g) else {
        return Ok(false);
    };
    probe_announce_given(cx, f, seat)
}

fn probe_announce_given<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    seat: u8,
) -> Result<bool, StepError> {
    crate::control::cast::run(cx, f)?;
    let Some(f) = top_cast(cx.g).filter(|t| t.at == f.at) else {
        return Ok(false);
    };
    if f.pc != crate::control::cast::stage::ANNOUNCE {
        return Ok(false);
    }
    let o = crate::control::cast::obj(cx, f);
    let Some(mut spell) = crate::control::cast::spell_for(cx, cx.env.derive.prog, f, o.slot) else {
        return Ok(false);
    };
    super::own_x(cx.g, cx.env.derive.prog, o.slot, &mut spell);
    if !super::alt_ask::alt_pending(cx, f, o) {
        return Ok(false);
    }
    if super::alt_cast::announce(cx, f, o, seat, &spell)?.is_some() {
        return Ok(false);
    }
    Ok(of_frame(cx, f).is_some())
}

#[cfg(test)]
mod tests;

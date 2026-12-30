//! `gx-core::control::activate::potential::legs::yard`: mana ability costs
//! that take cards from the activator's graveyard or put cards into it (CR
//! 118.3, 406.2, 601.2g-h, 701.61a).
//!
//! - A forage leg is read as the two legs it stands for (`costs::kw`): the
//!   exile of `n` graveyard cards, else the sacrifice of one Food ([`claim`]).
//!   Its cards are the walk's graveyard pool, so a card one leg exiles pays no
//!   other leg (CR 118.3).
//! - A `{T}` source whose graveyard leg has too few cards once the walk's held
//!   and lost ones are left out makes none of that mana, so a "tap another"
//!   leg may tap it ([`short`]).
//! - The cards a mana ability's own cost sacrifices reach the graveyard before
//!   any cost is paid (CR 601.2g-h), so a cost that exiles graveyard cards may
//!   exile them ([`to_come`]).
//!
//! Design: [05-cast-resolve.md](../../../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use gx_prog::filter::Filter;
use gx_prog::part::from;
use gx_prog::spell::{Ability, Leg, leg};
use gx_prog::spell_legs;
use gx_state::event::{Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{Buffer, ViewId};
use gx_view::repl_index::{self, filter, routine};

use super::super::{Ctx, GameStore, StepError};
use super::{Pools, Skip, claim_leg};
use crate::control::activate::bar::{self, Lost};
use crate::control::activate::question::after;
use crate::control::activate::{costs, each, mana_mask, plain, try_ready};
use crate::control::question;
use crate::exec::zone_code;
use crate::judge::How;

/// The legs forage leg `l` stands for: the exile of `l.n` graveyard cards,
/// and the sacrifice of one permanent its filter passes (CR 701.61a).
pub(crate) fn ways(l: &Leg) -> [Leg; 2] {
    let (k, any) = (spell_legs::EXILE_FROM_GRAVEYARD, Filter::ANY);
    let yard = Leg {
        kind: k,
        n: l.n,
        filter: any,
    };
    [
        yard,
        Leg {
            kind: leg::SACRIFICE,
            n: 1,
            filter: l.filter,
        },
    ]
}

/// `claim_leg` for forage leg `l`: the activations its graveyard way pays,
/// then the Food way for the rest; one activation takes one way (CR 701.61a).
#[cold]
pub(super) fn claim<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    who: (u8, u16, Option<costs::Outer>),
    (ab, l, skip, lost): (&Ability<'_>, &Leg, Skip<'_>, Option<&Lost>),
    (cap, keep, trades): (u16, bool, bool),
    pools: &mut Pools,
) -> Result<u16, StepError> {
    // The wrong engine (point `forage-mana-uncounted`) counts no forage mana.
    if cx.env.forage_off || gx_state::mutant::on("forage-mana-uncounted") {
        return Ok(0);
    }
    let [yard, food] = ways(l);
    let n = claim_leg(cx, who, (ab, &yard, skip, lost), (cap, keep, trades), pools)?;
    cx.env.forage_took |= n > 0;
    if n >= cap {
        return Ok(n);
    }
    let m = claim_leg(
        cx,
        who,
        (ab, &food, skip, lost),
        (cap - n, keep, trades),
        pools,
    )?;
    Ok(n + m)
}

/// Whether a graveyard leg of `cand`'s mana ability `ab` (an exile, or a
/// forage with no Food) has fewer cards than it takes, once the cards `skip`
/// holds (the card cast and its escape exile) and the lost ones are left out:
/// `cand` then makes none of that mana (CR 118.3, 601.2h).
pub(super) fn short<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, cand): (u8, u16),
    ab: &Ability<'_>,
    (skip, lost): (Skip<'_>, Option<&Lost>),
) -> bool {
    // The wrong engine (point `yard-source-counted-without-cards`) counts it.
    if gx_state::mutant::on("yard-source-counted-without-cards") {
        return false;
    }
    let who: costs::Who = (
        seat,
        cand,
        costs::removes_self(ab),
        None,
        ab.tap.then_some(cand),
    );
    let left = |cx: &mut Ctx<'_, '_, J, L, G, C>, l: &Leg| {
        let mut n = 0u16;
        costs::each_unordered(cx, l, who, |c| {
            let gone = lost.is_some_and(|x| bar::lost_bit(x, 0, c));
            if !gone && !skip.is_some_and(|s| s.skipped(c)) {
                n += 1;
            }
            n < l.n
        });
        n >= l.n
    };
    ab.costs.iter().any(|l| match l.kind {
        spell_legs::EXILE_FROM_GRAVEYARD => !left(cx, l),
        spell_legs::FORAGE => {
            let [yard, food] = ways(l);
            !left(cx, &yard) && !left(cx, &food)
        }
        _ => false,
    })
}

/// How many cards `seat`'s mana abilities put into its graveyard as they are
/// activated: each nontoken permanent it owns and controls with a ready mana
/// ability, no mana in its cost, that sacrifices it (CR 601.2g, 701.21a),
/// unless a replacement would change that move (CR 614.1a). Mana abilities
/// come before the costs are paid (CR 601.2h), so a cost that exiles other
/// graveyard cards (escape, CR 702.138a) may exile these.
#[cold]
#[inline(never)]
pub(crate) fn to_come<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<u16, StepError> {
    // The wrong engine (point `escape-ignores-mana-sacrifice`) counts none.
    if gx_state::mutant::on("escape-ignores-mana-sacrifice") {
        return Ok(0);
    }
    let (prog, mut n) = (cx.env.derive.prog, 0u16);
    let moves = zone_moves_replaced(cx)?;
    each(cx, seat, true, |cx, slot| {
        if !falls(cx, (seat, slot), moves) {
            return Ok(true);
        }
        let (at, mut want) = (
            plain::face_of(cx.g, &*cx.d, prog, slot),
            mana_mask(cx, slot)?,
        );
        while want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some((ab, _)) = plain::ability_in(&*cx.d, prog, at, slot, i) else {
                break;
            };
            let sacs = after::sacrifices(cx, slot, &ab);
            if sacs && ab.cost == [0; 8] && try_ready(cx, seat, slot, &ab, true)? {
                n += 1;
                break;
            }
        }
        Ok(true)
    })?;
    Ok(n)
}

/// Whether the part `l` of a cost takes cards that the payer picks in the graveyard.
pub(crate) fn digs(l: &Leg) -> bool {
    l.part().picked() && l.part().draws(from::YARD)
}

/// Whether the cost of some mana ability of `seat` gives up a permanent or discards a card, which
/// could put it into a graveyard (CR 701.21a, 701.9a). Broad: not whether it can be paid. A token that
/// gives itself up is not counted.
#[cold]
#[inline(never)]
pub(crate) fn buries<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    let (prog, mut any) = (cx.env.derive.prog, false);
    each(cx, seat, true, |cx, slot| {
        let at = plain::face_of(cx.g, &*cx.d, prog, slot);
        let mut want = mana_mask(cx, slot)?;
        // A token is no card, wherever it goes (CR 108.2b, 111.7).
        let s = cx.g.regions().slots.get(usize::from(slot));
        let card = s.is_some_and(|s| s.status & (status::TOKEN | status::COPY) == 0);
        while want != 0 && !any {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let ab = plain::ability_in(&*cx.d, prog, at, slot, i);
            let leaves =
                |l: &Leg| l.kind == spell_legs::FORAGE || question::how(l.kind) == Some(How::Leave);
            any |= ab.is_some_and(|(ab, _)| {
                ab.costs.iter().any(leaves) || card && after::sacrifices(cx, slot, &ab)
            });
        }
        Ok(!any)
    })?;
    Ok(any)
}

/// Whether the object in `slot` is a card that goes to the graveyard of `seat` when it is given
/// up: a nontoken one it owns whose move no replacement changes (CR 111.7, 404.2, 614.1a).
/// `moves` is [`zone_moves_replaced`].
pub(crate) fn falls<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    moves: bool,
) -> bool {
    let card = cx.g.regions().slots.get(usize::from(slot));
    let ours =
        card.is_some_and(|s| s.owner() == seat && s.status & (status::TOKEN | status::COPY) == 0);
    ours && !(moves && replaced(cx, (seat, slot)))
}

/// Whether some replacement effect replaces a zone move (`repl_index`).
pub(crate) fn zone_moves_replaced<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Chars)?;
    let env = &mut *cx.env;
    let idx = repl_index::pull(&*cx.g, &mut *cx.d, &env.derive.prog, &mut env.derive.work)
        .map_err(crate::control::derive_error)?;
    Ok(idx.kinds() & EventKind::ZoneMove.mask() != 0)
}

/// Whether the object in `slot` never reaches the graveyard of `seat`: an effect exiles every card
/// that would go there, and `stays` says that its source is there for the whole payment (CR 614.1a,
/// 614.6). An effect that catches some cards only, or that a player may decline, says nothing here.
pub(crate) fn never_falls<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
    stays: impl Fn(u16) -> bool,
) -> bool {
    let mut all = meets(cx, (seat, slot)).unwrap_or(repl_index::EMPTY);
    let Ok(idx) = repl_index::read(&*cx.d) else {
        return false;
    };
    while let Some(i) = repl_index::first(&all) {
        repl_index::remove(&mut all, i);
        let e = idx.entry(i);
        let every = e.routine == routine::code(routine::REDIRECT, u16::from(zone_code::EXILE))
            && e.affected_filter == filter::ANY
            && e.flags() == 0
            && e.shield == repl_index::NIL;
        if every && stays(ObjRef::from_u32(e.source).slot) {
            return true;
        }
    }
    false
}

/// Whether a replacement applies to the sacrifice of `slot` into `seat`'s
/// graveyard (CR 614.1a), as `cast::delve` probes an exile.
fn replaced<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: (u8, u16),
) -> bool {
    meets(cx, at).is_none_or(|c| !repl_index::is_empty(&c))
}

/// The replacements that apply to that move, a discard for a card in hand; `None` when the index
/// does not read.
fn meets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    (seat, slot): (u8, u16),
) -> Option<repl_index::Bits> {
    let idx = repl_index::read(&*cx.d).ok()?;
    let (inc, held) =
        cx.g.regions()
            .slots
            .get(usize::from(slot))
            .map_or((0, false), |s| {
                (s.incarnation, s.zone == zone::hand(usize::from(seat)))
            });
    let obj = ObjRef {
        slot,
        incarnation: inc,
    };
    let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
    let cause = if held {
        Cause::Discard
    } else {
        Cause::Sacrifice
    };
    let ev = Event::zone_move(0, obj.to_u32(), to, cause);
    let ch = cx.d.view();
    let prog = cx.env.derive.prog;
    Some(crate::replace::probe(
        cx.g,
        prog,
        &idx,
        &ch,
        &ev,
        &repl_index::EMPTY,
        &[],
    ))
}

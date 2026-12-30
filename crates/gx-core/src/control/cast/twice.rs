//! `gx-core::control::cast::twice`: a cast the listing's walk pays for with one thing used for two
//! costs (CR 118.3, 119.4, 601.2g, 601.2h, 702.51a; `question::twice`).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::casting::Casting;
use gx_prog::spell::{FlexPip, Pips, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::activate::Met;
use super::super::question::offered;
use super::super::question::twice::{self, Takes};
use super::super::{Ctx, GameStore, commander};
use super::{Listing, convoke, costmods, list_help, required_cost};
use crate::legal::{class, code};

/// What marks a face in the answers that a listing keeps (`Asker`) as asked about here: for this
/// object, and for every card equal to it.
const MINE: u8 = 0x40;
const TWIN: u8 = 0x80;

/// Whether the walk pays for the printed cast of face `face` of the card in `slot` only with
/// something its own cost, what helps to pay it or a mana ability takes too (CR 118.3, 119.4,
/// 702.51a; `question::twice`): the judge, asked where two could want the same thing, surely says
/// no, whichever way the cost is paid. The walk had a cost choice paid the `way`-th way.
#[cold]
#[inline(never)]
pub(super) fn counted<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    seat: u8,
    (slot, card, face): (u16, u16, u8),
    way: u8,
) -> bool {
    if !refused(cx, memo, (seat, slot, card, face), way) {
        return false;
    }
    // Another copy in the hand cannot be paid for either; a commander has a tax of its own.
    if memo.get_paid(card, face) == Some(true) && !commander::from_command(cx.g, seat, slot) {
        memo.set_paid(card, face, false);
    }
    true
}

fn refused<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    way: u8,
) -> bool {
    let prog = cx.env.derive.prog;
    let recs = prog.casting(card, face);
    let symbols = if FLEX {
        prog.flex_pips(card, face)
    } else {
        &[]
    };
    let chosen = required_cost::nth_way(recs, way);
    let paid = recs.iter().filter(|c| !c.choice()).chain(chosen);
    let legs = paid.fold(Takes::default(), |t, c| t.and(&c.alt));
    // CR 119.4, 601.2g: a cost of more life than there is yet is paid only where the search says so.
    if twice::beyond(cx.g, seat, legs.life) {
        return offered::cast(cx, seat, (slot, face, 0)) != Some(true);
    }
    let mut takes = legs.and_symbols(symbols);
    let helped = recs.iter().any(convoke::helps)
        || (MODS && memo.active.as_ref().is_some_and(|a| a.grants(prog)));
    takes.objects |= helped || recs.iter().any(Casting::delve);
    // CR 106.6: mana a mana ability costs may be mana only a creature tapped to help could make.
    let fed = fed(memo, helped);
    if !fed && !takes.shared(cx, seat, memo.met.as_ref()) {
        return false;
    }
    if symbols.is_empty() && surely(cx, memo, (seat, slot, card, face), &takes) {
        return false;
    }
    // CR 601.2f: the search is asked at the printed price, and its no holds where there is no other.
    if let Some(ok) = offered::cast(cx, seat, (slot, face, 0))
        && (ok || one_price(cx, memo, (seat, slot, card, face)))
    {
        return !ok;
    }
    if move_matters(cx, seat, memo) && !gx_state::mutant::on("listing-asks-before-the-card-moves") {
        return false;
    }
    at_each_price(cx, memo, (seat, slot, card, face), symbols)
}

/// Whether the walk pays for the cast of face `face` of the card in `slot`, from another zone than the hand or
/// for another cost than the printed one, only with something that its own cost takes too (CR 118.3, 118.9d,
/// 119.4, 601.2h): the search surely says no. `spell` has the cost of the way it is cast, `printed` whether
/// that is the printed one, and a cost choice is paid the `way`-th way.
#[cold]
#[inline(never)]
pub(super) fn elsewhere<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &Listing<MODS, FLEX>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    (spell, way, printed): (&Spell<'_>, u8, bool),
) -> bool {
    let prog = cx.env.derive.prog;
    let symbols = memo.symbols(prog, (card, face), printed);
    let own = required_cost::leg_of(prog, cx.g, (slot, face), way);
    let fed = fed(memo, false);
    if own.is_none() && symbols.is_empty() && !fed {
        return false;
    }
    let takes = own.iter().fold(Takes::default(), Takes::and);
    // CR 119.4, 601.2g: a mana ability has to give life first, for mana that the cast costs.
    let short = twice::beyond(cx.g, seat, takes.life);
    let takes = takes.and_symbols(symbols);
    if !short && !fed && !takes.shared(cx, seat, memo.met.as_ref()) || twice::count_alone() {
        return false;
    }
    let cost = (spell, symbols, way, !short);
    offered::spell(cx, seat, (slot, card, face), cost) == Some(false)
}

/// Whether a mana ability that costs mana could be paid only with what another one gives up: the walk counts
/// the mana of both, though the source is gone once the first has been paid for (CR 601.2g, 118.3). `helped`:
/// permanents help to pay for the cast.
fn fed<const MODS: bool, const FLEX: bool>(memo: &Listing<MODS, FLEX>, helped: bool) -> bool {
    // Engine point (wrong): what is given up for the mana of an ability still pays for its cost.
    let looked = memo.met.as_ref().is_some_and(Met::looked_any)
        && !gx_state::mutant::on("listing-given-up-source-still-taps");
    (helped || looked) && memo.full.as_ref().is_some_and(|s| s.coupled.len != 0)
}

/// Whether plain sources surely pay the most that the cast could cost, beside what it `takes`: then
/// nothing is asked.
fn surely<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &mut Listing<MODS, FLEX>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    takes: &Takes,
) -> bool {
    let recs = cx.env.derive.prog.casting(card, face);
    let most = at_most(cx, memo, (seat, slot, card, face), recs);
    // With no helper and no cost of its own only the mana abilities could share.
    let shares = |m: &Met| m.life_tight || m.taps_twice() || m.hears_beside_legs();
    let alone = takes.n == 0
        && takes.life == 0
        && !fed(memo, false)
        && !memo.met.as_ref().is_some_and(shares);
    if alone && memo.pays(&most, 0) {
        return true;
    }
    let others = if recs.iter().any(convoke::helps) {
        let mut set: twice::Slots = [0; _];
        let tp = convoke::TapPay::of(cx.env.derive.prog, (card, face), true, 0);
        let all = convoke::each_help(cx, tp, seat, |s, pips, _| {
            if let Some(w) = set.get_mut(usize::from(s / 32)) {
                *w |= u32::from(pips >> 7) << (s % 32);
            }
        });
        (all.is_ok().then_some(set), true)
    } else {
        let met = memo.met.as_ref();
        (met.and_then(Met::alts).copied(), false)
    };
    twice::Sure::of(cx, seat, others).pay(&most, takes.n)
}

/// Whether the targets of the cast can surely make no other price of it than the printed one (CR
/// 601.2c, 601.2f).
fn one_price<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &Listing<MODS, FLEX>,
    id: (u8, u16, u16, u8),
) -> bool {
    let Some(active) = memo.active.as_ref().filter(|_| MODS) else {
        return true;
    };
    let prices = costmods::eased::prices(cx, active, id);
    prices.is_some_and(|p| p.iter().skip(1).all(Option::is_none))
}

/// Whether the judge refuses the cast at each price that its targets could make (CR 601.2c, 601.2f).
fn at_each_price<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &Listing<MODS, FLEX>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    symbols: &[FlexPip],
) -> bool {
    // A list can be made twice, and an equal card that the judge let stand need not be asked about.
    let (mine, twin) = (
        (slot, face | MINE, false, None),
        (card, face | TWIN, false, None),
    );
    if let Some(no) = cx.env.judge.said(&mine) {
        return no;
    }
    if cx.env.judge.said(&twin).is_some() || cx.env.judge.found(slot, face) {
        return false;
    }
    let no = twice::purse(cx, seat).is_some_and(|mut purse| {
        let c = code(class::CAST, super::operand(slot, face, 0));
        let prices = match memo.active.as_ref().filter(|_| MODS) {
            Some(active) => costmods::eased::prices(cx, active, (seat, slot, card, face)),
            None => return twice::refuses(cx, seat, c, symbols, None, &mut purse),
        };
        prices.is_some_and(|p| {
            // Engine point (wrong): only the price with no such target is asked about.
            let full = gx_state::mutant::on("listing-asks-at-the-full-price-only");
            let mut prices = p.into_iter().take(if full { 1 } else { p.len() }).flatten();
            prices.all(|p| twice::refuses(cx, seat, c, symbols, Some(p), &mut purse))
        })
    });
    cx.env.judge.keep(mine, no);
    if !no {
        cx.env.judge.keep(twin, no);
    }
    no
}

/// The most mana the printed cost of the cast can come to: with either way to pay a choice of costs,
/// and every increase but no reduction (CR 601.2f, 903.8).
fn at_most<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &Listing<MODS, FLEX>,
    (seat, slot, card, face): (u8, u16, u16, u8),
    recs: &[Casting],
) -> Pips {
    let Some(s) = cx.env.derive.prog.spell(card, face) else {
        return [u8::MAX; 8];
    };
    let active = memo.active.as_ref().filter(|_| MODS);
    let who = (slot, card, face);
    let (more, ..) = costmods::apply_active(cx, active, seat, who, None, [0; 8]);
    let mut out = s.cost;
    let mut add = |p: &Pips| {
        for (o, p) in out.iter_mut().zip(p) {
            *o = o.saturating_add(*p);
        }
    };
    add(&s.additional);
    add(&more);
    recs.iter()
        .filter(|c| c.choice())
        .for_each(|c| add(&c.pips));
    if commander::from_command(cx.g, seat, slot) {
        out[7] = out[7].saturating_add(commander::tax(cx.g, slot));
    }
    out
}

/// Whether the card's move to the stack could change what a mana ability may take or what its
/// condition reads (CR 601.2a, 602.5b), where another walk stands in for the listing's own: the judge
/// reads the board with the card still in the hand.
fn move_matters<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    memo: &Listing<MODS, FLEX>,
) -> bool {
    let own = memo.shared.as_ref().map(|s| &s.1);
    own.is_some_and(|m| list_help::moved_differs(cx, seat, m).unwrap_or(true))
}

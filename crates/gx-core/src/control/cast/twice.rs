//! `gx-core::control::cast::twice`: a cast the listing's walk pays for with one thing used for two
//! costs (CR 118.3, 119.4, 601.2g, 601.2h, 702.51a; `question::twice`).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::casting::{Casting, flag as record};
use gx_prog::spell::{FlexPip, Leg, Pips, Spell};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::zone;

use super::super::activate::Met;
use super::super::question::offered;
use super::super::question::twice::{self, Takes};
use super::super::{Ctx, GameStore, commander};
use super::{Listing, Way, convoke, costmods, list_help, mode_cost, origin, required_cost};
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
    let paid = recs.iter().filter(|c| !c.choice()).chain(chosen.as_ref());
    let legs = paid.fold(Takes::default(), |t, c| t.and(&super::x_leg::least(c.alt)));
    // CR 119.4, 601.2g: a cost of more life than there is yet is paid only where the search says so.
    if twice::beyond(cx.g, seat, legs.life) {
        return offered::cast(cx, seat, (slot, face, 0), offered::With::default()) != Some(true);
    }
    let mut takes = legs.and_symbols(symbols);
    let helped = recs.iter().any(convoke::helps)
        || (MODS && memo.active.as_ref().is_some_and(|a| a.grants(prog)));
    takes.objects |= helped || recs.iter().any(Casting::delve);
    // CR 106.6: mana a mana ability costs may be mana only a creature tapped to help could make.
    let fed = fed(memo, helped) || spends_given_up(cx, seat);
    if !fed && !takes.shared(cx, seat, memo.met.as_ref()) {
        return false;
    }
    if symbols.is_empty() && surely(cx, memo, (seat, slot, card, face), &takes) {
        return false;
    }
    // CR 601.2f: the search is asked at the printed price, and its no holds where there is no other.
    if let Some(ok) = offered::cast(cx, seat, (slot, face, 0), offered::With::default())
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
    // No one asks about the rest of such a price after this.
    let last = memo.placed.is_some_and(|p| !p.kicked || !unkicked()) && !stands_down();
    let mut fed = fed(memo, false) || spends_given_up(cx, seat);
    if !last && own.is_none() && symbols.is_empty() && !fed {
        return false;
    }
    let of_way = if last {
        way_leg(cx, memo, (slot, card, face))
    } else {
        None
    };
    let mut takes = own.iter().chain(&of_way).fold(Takes::default(), Takes::and);
    if last {
        let recs = prog.casting(card, face);
        let helped = recs.iter().any(convoke::helps)
            || (MODS && memo.active.as_ref().is_some_and(|a| a.grants(prog)));
        takes.objects |= helped || recs.iter().any(Casting::delve);
        // CR 118.3: one thing given up makes mana once, whichever of two mana abilities takes it; the count has them apart.
        fed |= memo.full.as_ref().is_some_and(|s| s.coupled.len != 0)
            || memo.met.as_ref().is_some_and(Met::took_any);
    }
    // CR 119.4, 601.2g: a mana ability has to give life first, for mana that the cast costs.
    let short = twice::beyond(cx.g, seat, takes.life);
    let takes = takes.and_symbols(symbols);
    // What gives itself up for mana can be what a part takes, and energy what a mana ability costs (CR 118.3).
    let parted = last && (own.is_some() || of_way.is_some());
    let apart = !short && !fed && !parted && !takes.shared(cx, seat, memo.met.as_ref());
    if apart || twice::count_alone() {
        return false;
    }
    let cost = (spell, symbols, way, !short);
    asked(cx, seat, (slot, card, face), cost, of_way) == Some(false)
}

/// Whether the question of the whole price ([`Listing::placed`]) is not asked: a wrong engine is on whose fault it would put
/// right.
fn stands_down() -> bool {
    let own = ["kicked-cast-asked-unkicked", "hand-cast-price-unasked"];
    gx_state::mutant::any() && !gx_state::mutant::one_of(&own)
}

/// Engine point (CR 702.33d, 601.2f): wrong, a kicked cast is asked about without its kicker, and not by [`elsewhere`].
pub(super) fn unkicked() -> bool {
    gx_state::mutant::on("kicked-cast-asked-unkicked")
}

/// Whether the judge finds no price itself for a cast from the zone `z` of the board: exile, a library or another
/// player's graveyard (`question::packed` reads a hand, the caster's graveyard and the command zone).
pub(super) fn unpriced<G: GameStore>(g: &mut G, seat: u8, z: u8) -> bool {
    let n = g.regions().n;
    z == zone::exile(n)
        || (0..n)
            .any(|p| z == zone::library(p) || p != usize::from(seat) && z == zone::graveyard(p))
}

/// The part that is no mana of the cost that `memo` tests the card for, where that is another than its mana cost, or of
/// the kicker it is tested with (CR 702.33a). A face with both has the kicker's asked about by the walk alone.
fn way_leg<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &Ctx<'_, '_, J, L, G, C>,
    memo: &Listing<MODS, FLEX>,
    (_, card, face): (u16, u16, u8),
) -> Option<Leg> {
    let prog = cx.env.derive.prog;
    let rec = memo.way.and_then(|w| match w {
        Way::Alternative => origin::alt_record(prog, card, face).map(|(_, r)| *r),
        Way::Given(at, _) => origin::ruled::cost(prog, at, (card, face)),
        Way::Yard(..) => None,
    });
    let own = rec.map(|r| r.alt).filter(|l| l.kind != 0);
    own.or_else(|| {
        let p = memo.placed.filter(|p| p.kicked)?;
        origin::kick_part(prog, (card, face), &p.more)
    })
}

/// [`offered::spell`] with the part `l` of its cost too.
fn asked<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    id: (u16, u16, u8),
    cost: (&Spell<'_>, &[FlexPip], u8, bool),
    l: Option<Leg>,
) -> Option<bool> {
    // What can be tapped to pay for such a part is not read, nor one that counts X.
    if l.is_some_and(|l| convoke::helped(&l) != 0 || l.filter.reads_x()) {
        return None;
    }
    let was = core::mem::replace(&mut cx.env.leg_for, l.map(|l| (id.0, l)));
    let said = offered::spell(cx, seat, id, cost);
    cx.env.leg_for = was;
    said
}

/// Whether the cast that `memo` tests can be paid for, whichever way a choice of its costs is paid: the search is asked at
/// the price of the test ([`Listing::placed`]; CR 601.2f to 601.2h). `None` where it does not know, for a price that no one
/// test has, and where none is noted.
#[cold]
#[inline(never)]
pub(super) fn placed<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
    const MODS: bool,
    const FLEX: bool,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    memo: &Listing<MODS, FLEX>,
    (seat, slot, face): (u8, u16, u8),
) -> Option<bool> {
    let p = memo.placed.filter(|p| !p.x)?;
    // While a wrong engine is on, the count answers alone, as for a card in a hand.
    if gx_state::mutant::any() {
        return None;
    }
    let prog = cx.env.derive.prog;
    let card = cx.g.regions().slots.get(usize::from(slot))?.card;
    let recs = prog.casting(card, face);
    let special = record::FLASH_FOR | record::PER_TARGET;
    if recs.iter().any(|c| c.flags & special != 0)
        || (cx.env.has_mode_costs && mode_cost::face(prog, card, face))
    {
        return None;
    }
    let mut spell = prog.spell(card, face)?;
    (spell.cost, spell.additional) = (p.cost, p.more);
    let symbols = memo.symbols(prog, (card, face), p.printed);
    let l = way_leg(cx, memo, (slot, card, face));
    let o = required_cost::slot_obj(cx, slot);
    let there = |cx: &mut Ctx<'_, '_, J, L, G, C>, l: Option<Leg>| {
        l.is_none_or(|l| required_cost::leg_payable(cx, o, seat, &l).unwrap_or(false))
    };
    let of_way = there(cx, l);
    let ways = required_cost::ways(recs).max(1);
    let mut sure = true;
    for n in 0..ways {
        let own = required_cost::nth_way(recs, n).map(|c| required_cost::with_mana(&spell, &c));
        let leg = required_cost::leg_of(prog, cx.g, (slot, face), n);
        let own_there = there(cx, leg);
        // So many objects are not there, nor are more.
        if !own_there && n != 0 && recs.iter().any(Casting::often) {
            break;
        }
        let all = of_way && own_there;
        let cost = (own.as_ref().unwrap_or(&spell), symbols, n, all);
        let said = required_cost::as_paid(cx, slot, (recs, n), |cx| {
            asked(cx, seat, (slot, card, face), cost, l)
        });
        match said {
            Some(true) => return Some(true),
            Some(false) => {}
            None => sure = false,
        }
    }
    sure.then_some(false)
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

/// Whether a rule about how the mana may be spent could leave for a mana ability (CR 609.4b, 601.2g).
fn spends_given_up<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> bool {
    let mut some = false;
    super::spend_sources(cx, seat, |_| some = true);
    some && !super::total::spending_locked()
        && super::super::activate::buries(cx, seat).unwrap_or(true)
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
pub(super) fn at_most<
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
        .for_each(|c| add(&c.more()));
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

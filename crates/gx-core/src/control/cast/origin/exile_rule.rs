//! `gx-core::control::cast::origin::exile_rule`: what the permanents of a seat let it play from exile
//! (CR 601.3, 305.1, 607.2a, 609.4b): "you may play cards exiled with this", "you may play cards you
//! own in exile with a counter of that kind on them".
//!
//! Each is a player rule ([`kind::PLAY_FROM_EXILE`]) of a permanent, on for as long as the permanent is
//! on the battlefield and its condition holds (CR 611.3a). It writes no mark on a card: this file reads
//! the rules anew each time and answers for `exile_permit`, the one reader of permissions over cards
//! in exile, which joins them with the marks that effects leave. So the permission ends as the
//! permanent leaves, the cards stay in exile, and the permanent that comes back is a new object that
//! exiled none of them (CR 400.7).
//!
//! - The cards exiled with a permanent are the rows of its link in the pool
//!   ([`crate::exec::exiler`]), whoever owns them; the cards a filter names are asked with the
//!   player of the rule as "you" (CR 109.5).
//! - A rule of its own kind ([`kind::CAST_EXILED`]) has the player cast some spells from among the cards: its filter is
//!   asked of each face as the spell it would be (CR 601.3e), with who owns the card and what exiled it.
//! - A land is played, any other face of a card is cast (CR 305.9, 716.3): each has a bit.
//! - Several rules that name one card add up.
//!
//! Cost: a program with no such rule ([`rare::PLAY_EXILE`]) pays one test where it has some play
//! permission and nothing where it has none; else one walk of the battlefield for the seat, and one for
//! each card in exile it may concern.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md#algorithms).

use gx_prog::filter::{Candidate, FilterCx, sig};
use gx_prog::player_rule::{PlayerRule, from_exile as bit, kind};
use gx_prog::rare;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, ViewId, seat_bit};

use super::super::SlotWalk;
use super::super::costmods::filter_candidate;
use super::permit::Terms;
use super::spend::Spend;
use super::top_permit::{cost, entry_as};
use crate::control::land::land_faces;
use crate::control::player_rules::{Found, each_from};
use crate::control::{Ctx, GameStore};

/// The link of "exiled with this" on a face that tells no two of them apart; the compile makes no
/// rule on another face (`gx-compile::routine::m1p_permit`).
const LINK: u16 = 0;

/// Whether some card of the program has such a rule.
#[inline]
fn possible(prog: &dyn Program) -> bool {
    prog.has_play_permits() && prog.rare() & rare::PLAY_EXILE != 0
}

/// Whether the rule holds in the turn of `active`, its condition aside.
fn in_turn(r: &PlayerRule, seat: u8, active: u8) -> bool {
    r.n & bit::YOUR_TURN == 0 || active == seat || gx_state::mutant::on("exile-rule-any-turn")
}

/// The `nth` of these rules that `seat` has now, and where it stands.
#[cold]
#[inline(never)]
fn rule<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    nth: usize,
) -> Option<(PlayerRule, Found)> {
    // Views that can't be made now hold back the offer, as every permission's listing does.
    cx.pull(ViewId::Chars).ok()?;
    // What is listed depends on whose turn it is, and a rule's condition on more than that.
    cx.env.step_read = true;
    let active = cx.g.regions().turn_plan.active;
    let is = |r: &PlayerRule| kind::is_from_exile(r.what()) && in_turn(r, seat, active);
    nth_rule(cx, seat, nth, is)
}

/// The `nth` rule that `seat` has now and `is` takes, and where it stands; the caller pulled the
/// views. A walk holds the store, so the cards are tested between two walks and no list of rules can be full.
pub(super) fn nth_rule<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    nth: usize,
    is: impl Fn(&PlayerRule) -> bool,
) -> Option<(PlayerRule, Found)> {
    let (mut seen, mut hit) = (0, None);
    let of = |k| kind::is_from_exile(k) || k == kind::SHOWN;
    each_from(
        cx.env.derive.prog,
        cx.g,
        &cx.d.view(),
        seat,
        of,
        |r, src| {
            if is(r) {
                if seen == nth {
                    hit = Some((*r, src));
                }
                seen += 1;
            }
        },
    );
    hit
}

/// Whether rule `r` of source `src` names the card in `slot`, which `seat` would play or
/// look at.
pub(super) fn names<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (r, src): (&PlayerRule, u32),
    slot: u16,
) -> bool {
    let (prog, v, w) = (cx.env.derive.prog, cx.d.view(), cx.g.regions_ref());
    let there = w.slots.get(usize::from(slot));
    let Some(s) = there.filter(|s| s.zone == zone::exile(w.n)) else {
        return false;
    };
    let is_exiled_by = |link: u16| {
        // Engine point (CR 607.2a): wrong, reads the source slot's live incarnation instead of
        // the recorded source object (breaks once the source left the battlefield, e.g. exiled as cost).
        let source = if gx_state::mutant::on("exile-rule-seat-uses-live-incarnation") {
            let si = ObjRef::from_u32(src).slot;
            (w.slots.get(usize::from(si))).map_or(0, |s| {
                ObjRef {
                    slot: si,
                    incarnation: s.incarnation,
                }
                .to_u32()
            })
        } else {
            src
        };
        let by = gx_view::ce::linked::Asker {
            source,
            link,
            origin: crate::exec::origin(crate::chosen::choices_ref(&w), (0, source)),
        };
        crate::exec::exiled_by((w.slots, w.links, w.links_free, w.n), by, slot)
            || gx_state::mutant::on("exile-rule-ignores-link")
    };
    if r.filter.is_any() {
        // CR 607.2a: the cards this permanent exiled, and no others.
        return is_exiled_by(LINK);
    }
    if r.what() == kind::CAST_EXILED {
        // The rest of the filter is of the spell that the card is cast as ([`as_spell`]).
        return r.filter.exiled_with().is_none_or(is_exiled_by);
    }
    let Some(e) = chars::get(&v, usize::from(slot)) else {
        return false;
    };
    let obj = ObjRef {
        slot,
        incarnation: s.incarnation,
    };
    let mut c = chars::candidate(prog, &e, obj.to_u32(), &r.filter, Some(s));
    chars::fill_counters(&mut c, &r.filter, w.counter_spill, Some(s));
    if let Some(link) = r.filter.exiled_with()
        && is_exiled_by(link)
    {
        c.worn |= gx_prog::filter::atom::worn::EXILED_WITH;
    }
    let fx = FilterCx {
        controller: seat,
        ..FilterCx::default()
    };
    passes(r, &c, &fx)
}

/// Whether `c` passes the filter of rule `r`.
fn passes(r: &PlayerRule, c: &Candidate, fx: &FilterCx) -> bool {
    gx_prog::filter::test(&r.filter, c, fx) || gx_state::mutant::on("exile-rule-ignores-filter")
}

/// Whether rule `r`, which names the card in `slot` ([`names`]), lets `seat` cast it as its face `face` (CR 601.3e): where
/// the rule is of some spells alone, what the card would be as that spell passes the filter.
fn as_spell<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    r: &PlayerRule,
    (slot, face): (u16, u8),
) -> bool {
    if r.what() != kind::CAST_EXILED {
        return true;
    }
    let prog = cx.env.derive.prog;
    let entry = entry_as(cx, seat, (slot, face));
    let w = cx.g.regions();
    let Some(s) = w.slots.get(usize::from(slot)) else {
        return false;
    };
    let mut c = filter_candidate(prog, seat, (s.card, face), entry, &r.filter);
    // CR 108.3: a card stays its owner's, whoever casts it. Engine point: wrong, it is the caster's.
    if !gx_state::mutant::on("exile-rule-owner-unread") {
        let owner = seat_bit(usize::from(s.owner()));
        c.sig = c.sig & !(0xFF << sig::OWNER) | u128::from(owner) << sig::OWNER;
    }
    chars::fill_counters(&mut c, &r.filter, w.counter_spill, Some(s));
    c.worn |= gx_prog::filter::atom::worn::EXILED_WITH;
    let fx = FilterCx {
        controller: seat,
        ..FilterCx::default()
    };
    passes(r, &c, &fx)
}

/// Whether rule `r` of source `src` lets `seat` cast the card in `slot` as some face of it.
fn casts<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    (r, src): (&PlayerRule, u32),
    slot: u16,
) -> bool {
    let prog = cx.env.derive.prog;
    let card = cx.g.regions().slots.get(usize::from(slot)).map(|s| s.card);
    r.n & bit::CASTS != 0
        && names(cx, seat, (r, src), slot)
        && card.is_some_and(|c| {
            super::faced::spells_of(prog, c).any(|f| as_spell(cx, seat, r, (slot, f)))
        })
}

/// Adds to `walk` the cards in exile that `seat` may play by these rules: the lands (`lands`), or
/// those it may cast.
#[inline]
pub(in crate::control) fn slots<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    lands: bool,
    walk: &mut SlotWalk,
) {
    if possible(cx.env.derive.prog) {
        add(cx, seat, lands, walk);
    }
}

/// [`slots`] in a program with such a rule.
#[cold]
#[inline(never)]
fn add<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    lands: bool,
    walk: &mut SlotWalk,
) {
    let prog = cx.env.derive.prog;
    let mut nth = 0;
    while let Some((r, src)) = rule(cx, seat, nth) {
        nth += 1;
        // Engine point (CR 305.9): wrong, a permission to cast spells plays a land too.
        let plays = r.n & bit::LANDS != 0 || gx_state::mutant::on("exile-rule-casts-lands");
        if !(if lands { plays } else { r.n & bit::CASTS != 0 }) {
            continue;
        }
        for i in 0..cx.g.regions().slots.len() {
            let w = cx.g.regions();
            let card = (w.slots.get(i)).filter(|s| s.zone == zone::exile(w.n));
            let Some(card) = card.map(|s| s.card) else {
                continue;
            };
            let slot = i as u16;
            let fits = if lands {
                land_faces(prog, prog.features().faces, card) != 0
                    && names(cx, seat, (&r, src.obj), slot)
            } else {
                casts(cx, seat, (&r, src.obj), slot)
            };
            if fits {
                walk.insert(i as u16);
            }
        }
    }
}

/// The terms' bits of the rules that let `seat` cast the card in slot `at.0` as its face `at.1`, joined; 0 for none.
#[cold]
#[inline(never)]
fn joined<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
) -> u8 {
    let (mut all, mut nth) = (0, 0);
    while let Some((r, src)) = rule(cx, seat, nth) {
        nth += 1;
        let there = r.n & bit::CASTS != 0 && names(cx, seat, (&r, src.obj), at.0);
        if there && as_spell(cx, seat, &r, at) {
            all |= r.n;
        }
    }
    all
}

/// Whether one of these rules lets `seat` play the card in `slot` as a land (CR 305.1).
pub(super) fn plays_land<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> bool {
    let mut walk = SlotWalk::empty();
    slots(cx, seat, true, &mut walk);
    super::foretell::holds(walk, slot)
}

/// How these rules let `seat` cast the card in `slot` as its face `face`: at its own cost, or for the cost that one of
/// them names, rather than its mana cost or beside it (CR 118.8, 118.9).
#[inline]
pub(super) fn terms<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
) -> Option<Terms> {
    let prog = cx.env.derive.prog;
    if possible(prog) {
        each_terms(cx, seat, at)
    } else {
        None
    }
}

/// [`terms`] in a program with such a rule.
#[cold]
#[inline(never)]
fn each_terms<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
) -> Option<Terms> {
    let prog = cx.env.derive.prog;
    let (mut out, mut nth) = (None, 0);
    while let Some((r, src)) = rule(cx, seat, nth) {
        nth += 1;
        let there = r.n & bit::CASTS != 0 && names(cx, seat, (&r, src.obj), at.0);
        if !there || !as_spell(cx, seat, &r, at) {
            continue;
        }
        let t: &mut Terms = out.get_or_insert_default();
        match cost::of_face(prog, src.at) {
            Some(c) => t.cost = t.cost.or(Some(c)),
            None => {
                // Engine point (CR 609.4b): wrong, the cast takes the mana its cost names.
                let any = r.n & bit::ANY_MANA != 0 && !gx_state::mutant::on("exile-rule-own-mana");
                t.own = t.own.max(Some(Spend::of(any, false)));
            }
        }
    }
    out
}

/// Whether one of these rules lets `seat` cast the card in slot `at.0` as its face `at.1` as though it had flash (CR 601.3e,
/// 702.8a).
#[inline]
pub(in crate::control::cast) fn flash<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
) -> bool {
    possible(cx.env.derive.prog)
        && joined(cx, seat, at) & bit::FLASH != 0
        && !gx_state::mutant::on("exile-rule-no-flash")
}

/// Whether a standing exile permission puts a finality counter on the permanent that the card in `slot`, cast as its
/// face `face`, becomes (CR 122.1h, 614.1c): one that lets it be cast as that spell (CR 601.3e).
#[inline]
pub(in crate::control::cast) fn finality<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    at: (u16, u8),
) -> bool {
    let prog = cx.env.derive.prog;
    if !possible(prog) || gx_state::mutant::on("exile-rule-finality-dropped") {
        return false;
    }
    let mut nth = 0;
    while let Some((r, src)) = rule(cx, seat, nth) {
        nth += 1;
        let there = r.n & bit::CASTS != 0 && names(cx, seat, (&r, src.obj), at.0);
        if there && as_spell(cx, seat, &r, at) {
            let mut has = false;
            each_from(
                prog,
                cx.g,
                &cx.d.view(),
                seat,
                |k| k == kind::PLAY_LIMITED_ENTERS,
                |p, at| {
                    if at.obj == src.obj && p.n & gx_prog::player_rule::enters::FINALITY != 0 {
                        has = true;
                    }
                },
            );
            if has {
                return true;
            }
        }
    }
    false
}

//! `gx-core::control::player_rules`: the player rules of a seat that are
//! active on the battlefield, or on an emblem (CR 402.2, 305.2, 601.3e, 702.11c, 114.4).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md) ("Player rules").
//!
//! [`each`] walks the battlefield and the command zone's emblems once when `Program::has_player_rules()` is
//! true (one program flag when false), keeping phased-in permanents the seat
//! controls that have not lost all abilities (CR 613.1f, 702.26b), read
//! through `chars::ability_face` and the layer-2 controller. It hands over the
//! rules of one kind as they stand at that moment: the readers (the maximum
//! hand size, the land limit, cast timing and player hexproof) each take one
//! walk instead of scanning the battlefield again. A legal listing asks about
//! many cards and writes nothing between them: it keeps one [`Sources`], the
//! permanents whose rules are active, and each reader filters that.

use gx_prog::filter::FilterCx;
use gx_prog::player_rule::{self, PlayerRule, gate, ward};
use gx_state::event::EmitStore;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::{CeEntry, CeRecord};
use gx_state::store::d11_copy_faces::Patch;
use gx_state::zone::{self, status};
use gx_view::ce::part::{GrantedStatic, layer};
use gx_view::chars::{self, ch_flag};
use gx_view::derive::{Buffer, Program, View, ViewId};

use super::{Ctx, GameStore, StepError};

/// How many rules of a seat one walk of [`untaps_others`] or [`each_standing`] takes; more take another.
const PAGE: usize = 32;

/// Most permanents [`Sources`] holds; a seat with more is walked for each
/// question. Small, since every listing fills and copies the rows.
const MAX_SOURCES: usize = 16;

/// Sentinel face value marking `card` as a granted-static routine id
/// (`Program::granted_static`; CR 113.10, 613.1f).
pub(in crate::control) const GRANTED_FACE: u8 = u8::MAX;

/// Where a walk found a list of rules.
#[derive(Clone, Copy, Default)]
pub(crate) struct Found {
    /// The slot of the permanent, or of the source of the effect that gives the rules.
    pub(crate) slot: u16,
    /// The full `ObjRef` word of the permanent, or of the effect's source (`CeRecord::src`).
    pub(crate) obj: u32,
    /// Whether the seat controls that permanent, or is the player whom the effect gave the rules.
    pub(crate) own: bool,
    /// The card and face whose rules count ([`rules_of`]).
    pub(crate) at: (u16, u8),
    /// The timestamp of the rules (CR 613.7a, 613.7b): the permanent's or the effect's. For rules that
    /// something gives the permanent it is exact only for a hand size ([`given_since`]), the one kind
    /// whose order matters (CR 613.11).
    since: u32,
}

/// The player-rule slice of `(card, face)`, dispatching granted statics via
/// [`GRANTED_FACE`].
#[inline]
pub(in crate::control) fn rules_of(prog: &dyn Program, card: u16, face: u8) -> &[PlayerRule] {
    if face == GRANTED_FACE {
        prog.granted_static(card).map_or(&[], |g| g.player_rules)
    } else {
        prog.player_rules(card, face)
    }
}

/// Calls `f` with every rule of `kind` that `seat` has now (CR 402.2, 305.2, 601.3e, 702.11c), in
/// battlefield order: one battlefield walk, nothing at all when the program has no player rule. There is no
/// list of them that could be full: a reader adds them up, or marks what it asked, as they come. The walk is out
/// of line, so that a reader in the turn's steps pays for the flag alone in a program without a rule.
#[inline]
pub fn each<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    kind: u8,
    f: impl FnMut(&PlayerRule),
) -> Result<(), StepError> {
    if cx.env.derive.prog.has_player_rules() {
        each_now(cx, seat, kind, f)
    } else {
        Ok(())
    }
}

/// [`each`] in a program with a player rule.
#[inline(never)]
fn each_now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    kind: u8,
    f: impl FnMut(&PlayerRule),
) -> Result<(), StepError> {
    cx.pull(ViewId::Chars)?;
    each_of(cx.env.derive.prog, cx.g, &cx.d.view(), (seat, kind), f);
    Ok(())
}

/// The same walk from an already pulled `chars` view and a store: a
/// resolution reads a rule through [`crate::exec`], where no [`Ctx`] is in
/// scope. Only a program with a player rule reaches the walk.
pub(crate) fn each_of<G: EmitStore + gx_view::derive::Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    (seat, kind): (u8, u8),
    f: impl FnMut(&PlayerRule),
) {
    each_where(prog, g, v, seat, |k| k == kind, f);
}

/// How many cards at the top of a searched library may be looked at, when a rule says (CR 701.23, 614.1a):
/// the smallest of the rules that bear `seat`. The program flag `has_search_top`, built once with the
/// program, is the one test on every search; a program without such a rule walks no rules.
pub(crate) fn search_top<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    seen: &mut Option<usize>,
) -> Result<(), StepError> {
    if !cx.env.derive.prog.has_search_top() {
        return Ok(());
    }
    let mut take = |r: &PlayerRule| {
        let n = usize::from(gate::plain(r.n));
        if n > 0 {
            *seen = Some(seen.map_or(n, |m| m.min(n)));
        }
    };
    each(cx, seat, player_rule::kind::SEARCH_TOP, &mut take)?;
    // Engine point: wrong, a rule that binds the opponents also binds its own controller.
    if gx_state::mutant::on("search-top-own-too") {
        for other in 0..cx.g.regions().n as u8 {
            if other != seat {
                each(cx, other, player_rule::kind::SEARCH_TOP, &mut take)?;
            }
        }
    }
    Ok(())
}

/// Whether a rule of `kind` is about `seat` now: what it can't do (CR 101.2).
pub(crate) fn binds<G: EmitStore + gx_view::derive::Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    (seat, kind): (u8, u8),
) -> bool {
    let mut any = false;
    each_of(prog, g, v, (seat, kind), |_| any = true);
    any
}

/// [`each_of`] for every kind that `want` takes. A rule under a condition comes only while that holds
/// (CR 611.3a), after those without one.
pub(in crate::control) fn each_where<G: EmitStore + gx_view::derive::Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    seat: u8,
    want: impl Fn(u8) -> bool,
    mut f: impl FnMut(&PlayerRule),
) {
    each_from(prog, g, v, seat, want, |r, _| f(r));
}

/// [`each_where`] with where each rule was found.
#[inline]
pub(crate) fn each_from<G: EmitStore + gx_view::derive::Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    seat: u8,
    want: impl Fn(u8) -> bool,
    mut f: impl FnMut(&PlayerRule, Found),
) {
    if !prog.has_player_rules() {
        return;
    }
    let mut gated = false;
    walk_all(prog, g, v, seat, |at, list| {
        for r in list
            .iter()
            .filter(|r| want(r.what()) && bears(g, v, r, (at.slot, at.own), seat))
        {
            if gate::of(r).is_some() {
                gated = true;
            } else {
                f(r, at);
            }
        }
    });
    // The walk holds the store: a rule under a condition is asked after it.
    if gated {
        each_standing(prog, g, v, seat, want, f);
    }
}

/// The rules of [`each_from`] under a condition that holds now, [`PAGE`] of them with each walk.
#[cold]
#[inline(never)]
fn each_standing<G: EmitStore + gx_view::derive::Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    seat: u8,
    want: impl Fn(u8) -> bool,
    mut f: impl FnMut(&PlayerRule, Found),
) {
    let mut from = 0;
    loop {
        let mut rows = [(Found::default(), 0u8); PAGE];
        let (mut n, mut seen) = (0, 0usize);
        walk_all(prog, g, v, seat, |at, list| {
            let of = |r: &PlayerRule| {
                want(r.what()) && bears(g, v, r, (at.slot, at.own), seat) && gate::of(r).is_some()
            };
            for (idx, _) in list.iter().enumerate().filter(|(_, r)| of(r)) {
                if let Some(row) = seen.checked_sub(from).and_then(|k| rows.get_mut(k)) {
                    *row = (at, idx as u8);
                    n += 1;
                }
                seen += 1;
            }
        });
        for &(at, idx) in rows.iter().take(n) {
            let list = rules_of(prog, at.at.0, at.at.1);
            let Some((you, r)) = whose(v, seat, at).zip(list.get(usize::from(idx))) else {
                continue;
            };
            if stands(prog, g, v, (you, at.slot), at.at, r.n) {
                f(r, at);
            }
        }
        if n < PAGE {
            return;
        }
        from += n;
    }
}

/// The player "you" is in a rule of `seat` found at `at`: the controller of the permanent (CR 109.5).
pub(in crate::control) fn whose(v: &View<'_>, seat: u8, at: Found) -> Option<u8> {
    match at.own {
        true => Some(seat),
        false => chars::controller_at(v, usize::from(at.slot)),
    }
}

/// Whether the rule `r` of the permanent in `slot` binds `seat`, which controls that permanent if `own`
/// (CR 109.5, 102.3): for a rule about the one player the permanent names, whether that is `seat`.
#[inline]
pub(in crate::control) fn bears<G: EmitStore + ?Sized>(
    g: &G,
    v: &View<'_>,
    r: &PlayerRule,
    (slot, own): (u16, bool),
    seat: u8,
) -> bool {
    if r.names_player() {
        // Engine points (CR 303.4b, 607.2d): wrong, the rule is its controller's, or everybody's.
        if gx_state::mutant::on("named-player-is-controller") {
            return own;
        }
        named(g, v, slot) == Some(seat) || gx_state::mutant::on("named-player-is-everyone")
    } else {
        r.binds(own)
    }
}

/// The one player the permanent in `slot` names now: the player it is attached to (CR 303.4b), else the
/// controller of what it is attached to (CR 109.4), else the player it chose (CR 607.2d); `None` when none.
#[cold]
#[inline(never)]
fn named<G: EmitStore + ?Sized>(g: &G, v: &View<'_>, slot: u16) -> Option<u8> {
    let r = g.regions_ref();
    let s = r.slots.get(usize::from(slot))?;
    if let Some(seat) = gx_state::event::emit::host_seat(s.attached) {
        return Some(seat);
    }
    let host = ObjRef::from_u32(s.attached);
    if host != ObjRef::NONE {
        let at = gx_state::store::resolve(r.slots, host)?;
        return chars::controller_at(v, usize::from(at));
    }
    let source = ObjRef {
        slot,
        incarnation: s.incarnation,
    };
    let chose = crate::chosen::marks_of(&crate::chosen::choices_ref(&r), source.to_u32());
    chose.get(gx_prog::chosen::kind::PLAYER).map(|p| p as u8)
}

/// The object in `slot` now.
fn object<G: EmitStore + ?Sized>(g: &mut G, slot: u16) -> ObjRef {
    let s = g.regions().slots.get(usize::from(slot));
    ObjRef {
        slot,
        incarnation: s.map_or(0, |s| s.incarnation),
    }
}

/// Whether the condition in `n` of a rule ([`gate::takes`]) of `(card, face)` holds now, or it has
/// none: `seat` has the rule from the permanent in `slot` (CR 611.3a).
pub(in crate::control) fn stands<G: EmitStore + gx_view::derive::Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    (seat, slot): (u8, u16),
    (card, face): (u16, u8),
    n: u8,
) -> bool {
    // Engine point (CR 611.3a): wrong, a rule is there although its condition does not hold.
    if gx_state::mutant::on("permit-condition-ignored") {
        return true;
    }
    gate::index(n).is_none_or(|k| {
        use gx_prog::spell::cond::ALL_OF;
        let source = object(g, slot).to_u32();
        let mut row = |k| {
            let c = prog.repl_cond(card, face, k).map(|(c, _)| *c)?;
            // How many rows after this one hold together, or whether it holds itself.
            Some(match c.kind {
                ALL_OF => Err(c.value as u16),
                _ => Ok(crate::trigger::cond::holds_view(
                    g, v, prog, &c, seat, source,
                )),
            })
        };
        match row(k) {
            Some(Err(all)) => {
                // Engine point (CR 611.3a): wrong, a rule with several conditions asks the first alone.
                let first = gx_state::mutant::on("rule-asks-its-first-condition-alone");
                (1..=if first { 1 } else { all }).all(|i| row(k + i) == Some(Ok(true)))
            }
            one => one == Some(Ok(true)),
        }
    })
}

/// [`walk_of`] the permanents of `seat`, and of every other player too in a program with a rule that
/// binds more than its controller (`rare::WIDE_RULE`).
#[inline]
pub(in crate::control) fn walk_all<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    seat: u8,
    each: impl FnMut(Found, &[PlayerRule]),
) {
    let wide = prog.rare() & gx_prog::rare::WIDE_RULE != 0
        // Engine point (CR 109.5): wrong, a rule for every player is its controller's alone.
        && !gx_state::mutant::on("wide-rule-is-its-controllers");
    walk_of(prog, g, v, (seat, wide), each);
}

/// [`walk_of`] the permanents of `seat` alone: for a rule that binds only its controller, or a reader
/// that asks for each controller in turn.
#[inline]
pub(crate) fn walk<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    seat: u8,
    mut each: impl FnMut(u16, (u16, u8), &[PlayerRule]),
) {
    walk_of(prog, g, v, (seat, false), |at, list| {
        each(at.slot, at.at, list);
    });
}

/// Calls `each` for every effect that gives `seat` a rule ([`seat_records`]), or anyone when `wide`, then for every
/// permanent and then every emblem (CR 114.4) that `seat` controls, or that anyone does when `wide`, in zone order,
/// with where it was found and its list (never empty): phased in, the seat the layer-2 controller, its
/// abilities not all lost (CR 613.1f, 702.26b).
#[inline]
fn walk_of<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    who: (u8, bool),
    mut each: impl FnMut(Found, &[PlayerRule]),
) {
    // Compile cost: every closure that reaches the walk is a copy of all of it, thousands in a crate that
    // builds the engine for several stores. A test build compiles one copy per store and calls through a
    // pointer; a release build keeps a copy per closure, and with it the inlining.
    #[cfg(debug_assertions)]
    let each = &mut each as &mut dyn FnMut(Found, &[PlayerRule]);
    #[cfg(not(debug_assertions))]
    let each = &mut each;
    walk_in(prog, g, v, who, each);
}

/// The body of [`walk_of`].
#[inline(never)]
fn walk_in<G: EmitStore + ?Sized, F: FnMut(Found, &[PlayerRule]) + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    (seat, wide): (u8, bool),
    each: &mut F,
) {
    let r = g.regions_ref();
    let field = zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n));
    let command = zone::segment(r.order, r.zones, r.index, zone::command(r.n));
    if can_give(prog) {
        walk_effects(prog, g, (seat, wide), each);
    }
    if field.is_empty() && command.is_empty() {
        return;
    }
    let copies = chars::copies(v.ce_orders);
    let has_grants = given(prog, v);
    let mask = (!copies && !has_grants)
        .then(|| prog.card_masks().map(|m| m.player_rules))
        .flatten();
    for &si in field.iter().chain(command) {
        let Some(s) = r.slots.get(usize::from(si)) else {
            break;
        };
        // An emblem's or a conspiracy's abilities work in the command zone; a commander's there do not.
        if s.status & status::PHASED_OUT != 0
            || mask.is_some_and(|b| !gx_view::ce::part::CardMasks::has(b, s.card))
            || !(s.zone == zone::battlefield(r.n) || gx_view::emblem::commands(s, prog, r.n))
        {
            continue;
        }
        let idx = usize::from(si);
        let own = chars::controller_at(v, idx) == Some(seat);
        if !own && !wide {
            continue;
        }
        let found = |at| Found {
            slot: si,
            obj: ObjRef {
                slot: si,
                incarnation: s.incarnation,
            }
            .to_u32(),
            own,
            at,
            since: s.timestamp,
        };
        if let Some((at, list)) = own_list(prog, copies, s, v, idx) {
            each(found(at), list);
        }
        if has_grants {
            for_granted(prog, v, idx, |routine, list| {
                let mut at = found((routine, GRANTED_FACE));
                if list
                    .iter()
                    .any(|r| r.what() == player_rule::kind::HAND_SIZE)
                {
                    at.since = given_since(prog, r.slots, v, at);
                }
                each(at, list);
            });
        }
    }
    if gx_state::event::emit::patch::any_part(r.patches_free) {
        walk_merged((prog, r.patches, v), r.slots, field, (seat, wide), each);
    }
}

/// [`walk_of`] for the effects that give a player a rule ([`seat_records`]).
fn walk_effects<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    (seat, wide): (u8, bool),
    each: &mut (impl FnMut(Found, &[PlayerRule]) + ?Sized),
) {
    let r = g.regions_ref();
    // CR 611.2c: "players can't" of an effect is a rule its player has about every player. A walk of no
    // seat ([`names_walk`]) meets no effect: none is the rule of a permanent's controller (CR 109.5).
    // Engine point (CR 109.5, 611.2a): wrong, it meets each seat's as its source's controller's.
    let one = usize::from(seat) < r.n || gx_state::mutant::on("no-seat-walks-effects");
    let all = match wide && one {
        true => 0..r.n as u8,
        false => seat..seat.saturating_add(1),
    };
    for s in all {
        seat_records(prog, (r.ce, r.ce_free), s)
            .filter(|(_, _, g)| !g.player_rules.is_empty())
            .for_each(|(c, routine, g)| {
                let at = Found {
                    slot: ObjRef::from_u32(c.src).slot,
                    obj: c.src,
                    own: s == seat,
                    at: (routine, GRANTED_FACE),
                    since: c.ts,
                };
                each(at, g.player_rules);
            });
    }
}

/// [`walk_of`] for the components under the top of each merged permanent of `field` (CR 702.140e).
#[cold]
#[inline(never)]
fn walk_merged(
    (prog, patches, v): (&dyn Program, &[Patch], &View<'_>),
    slots: &[Slot],
    field: &[u16],
    (seat, wide): (u8, bool),
    each: &mut (impl FnMut(Found, &[PlayerRule]) + ?Sized),
) {
    let copies = chars::copies(v.ce_orders);
    for &si in field {
        let idx = usize::from(si);
        let own = chars::controller_at(v, idx) == Some(seat);
        let on = |s: &&Slot| s.status & status::PHASED_OUT == 0;
        let Some(s) = slots.get(idx).filter(on).filter(|_| own || wide) else {
            continue;
        };
        for (at, list) in lower_lists(prog, (copies, patches), s, v, idx) {
            let found = Found {
                slot: si,
                obj: ObjRef {
                    slot: si,
                    incarnation: s.incarnation,
                }
                .to_u32(),
                own,
                at,
                since: s.timestamp,
            };
            each(found, list);
        }
    }
}

/// The rules the permanent or emblem `s` in slot `idx` has of its own now, with the card and face they
/// are on: `None` when it has none or lost its abilities (CR 613.1f).
#[inline(always)]
fn own_list<'p>(
    prog: &'p dyn Program,
    copies: bool,
    s: &gx_state::store::d01_store_identity_zones::Slot,
    v: &View<'_>,
    idx: usize,
) -> Option<((u16, u8), &'p [PlayerRule])> {
    if !keeps_rules(s, v, idx) {
        return None;
    }
    let at = chars::ability_face(prog, copies, s, v.chars, idx)?;
    let list = chars::rules_active(prog, s.ctl_base, at, prog.player_rules(at.0, at.1));
    (!list.is_empty()).then_some((at, list))
}

/// Whether the object `s` in slot `idx` has not lost its abilities (CR 613.1f).
#[inline(always)]
fn keeps_rules(s: &Slot, v: &View<'_>, idx: usize) -> bool {
    (chars::flags_at(v.chars, idx) & ch_flag::LOST_ALL == 0
        || gx_state::mutant::on("player-rule-ignores-layer-six"))
        && !(gx_state::event::emit::class_level(s.ctl_base) > 1
            && gx_state::mutant::on("class-unbarred-lapses"))
}

/// [`own_list`] of each component under the top of a merged permanent (CR 702.140e).
#[cold]
fn lower_lists<'p>(
    prog: &'p dyn Program,
    (copies, patches): (bool, &'p [Patch]),
    s: &Slot,
    v: &View<'_>,
    idx: usize,
) -> impl Iterator<Item = ((u16, u8), &'p [PlayerRule])> + use<'p> {
    let (level, keeps) = (s.ctl_base, keeps_rules(s, v, idx));
    chars::lower_ability_faces(prog, (copies, patches), s, v.chars, idx)
        .filter(move |_| keeps)
        .map(move |at| {
            let list = chars::rules_active(prog, level, at, prog.player_rules(at.0, at.1));
            (at, list)
        })
        .filter(|(_, list)| !list.is_empty())
}

/// The static abilities about players that effects give `seat` now (CR 611.2a, 611.2c): the record of
/// the effect, the routine and what it says. An effect is the player's, not its source's: it stands
/// until its duration ends, whatever becomes of the object that made it.
pub(in crate::control) fn seat_records<'p, 'c>(
    prog: &'p dyn Program,
    of: (&'c [CeRecord], &'c [u32]),
    seat: u8,
) -> impl Iterator<Item = (&'c CeRecord, u16, GrantedStatic<'p>)> + use<'p, 'c> {
    seat_records_at(prog, of, seat).map(|(_, x)| x)
}

/// [`seat_records`], each with its index among the records of effects.
pub(in crate::control) fn seat_records_at<'p, 'c>(
    prog: &'p dyn Program,
    (ce, free): (&'c [CeRecord], &'c [u32]),
    seat: u8,
) -> impl Iterator<Item = (usize, (&'c CeRecord, u16, GrantedStatic<'p>))> + use<'p, 'c> {
    let none = super::step::none_used(free, ce.len());
    let live = move |k: usize| free.get(k / 32).is_some_and(|w| w & 1 << (k % 32) == 0);
    let recs = ce.iter().enumerate().take(if none { 0 } else { ce.len() });
    // Wrong on purpose under the mutant: the rule is the effect's controller's.
    let whose = |c: &CeRecord| match gx_state::mutant::on("seat-rule-is-its-makers") {
        true => i16::from(c.controller()),
        false => c.regs[2],
    };
    recs.filter(move |(k, c)| {
        gx_state::event::emit::record_layer(c) == layer::PLAYER
            && whose(c) == i16::from(seat)
            && live(*k)
            && !gx_state::event::emit::dur::asleep(c.dur_kind)
    })
    .filter_map(move |(k, c)| {
        let routine = prog.part(c.routine, c.part)?.arg as u16;
        Some((k, (c, routine, prog.granted_static(routine)?)))
    })
}

/// Whether an effect gives some seat a static ability now ([`seat_records`]).
pub(in crate::control) fn seats_have(
    prog: &dyn Program,
    (ce, free): (&[CeRecord], &[u32]),
) -> bool {
    let live = |k: usize| free.get(k / 32).is_some_and(|w| w & 1 << (k % 32) == 0);
    can_give(prog)
        && !super::step::none_used(free, ce.len())
        && ce.iter().enumerate().any(|(k, c)| {
            gx_state::event::emit::record_layer(c) == layer::PLAYER
                && live(k)
                && !gx_state::event::emit::dur::asleep(c.dur_kind)
        })
}

/// The effect that has `seat` skip their combat phases now (CR 500.11, 611.2a, 614.10): its index among the records
/// of effects, and whether it is about the next one alone. One of those is used up before one about each of them.
pub(in crate::control) fn skips_combat<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Option<(usize, bool)> {
    let prog = cx.env.derive.prog;
    // Engine point (CR 614.10): the wrong engine reads no such effect.
    if !can_give(prog) || gx_state::mutant::on("combat-skip-of-an-effect-unread") {
        return None;
    }
    let r = cx.g.regions();
    let mut found = None;
    for (k, (_, _, g)) in seat_records_at(prog, (r.ce, r.ce_free), seat) {
        for rule in g.player_rules {
            use player_rule::skip;
            if rule.what() == player_rule::kind::SKIP_STEP
                && skip::step(rule.n) == super::step::id::BEGIN_COMBAT
            {
                let once = rule.n & skip::ONCE != 0;
                if once {
                    return Some((k, true));
                }
                found = found.or(Some((k, false)));
            }
        }
    }
    found
}

/// Who chooses which creatures of `seat` block, and how (CR 509.1a, 101.1): the maker of the newest live
/// effect of another player that says so, while they are in the game; else `seat` (ruling of 2014-11-24). The
/// rule of a permanent names the attacking player, the active one (CR 506.2), and is as old as the permanent.
pub(in crate::control) fn decides_blocks<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> u8 {
    let (prog, live) = (cx.env.derive.prog, cx.live_mask());
    let mut standing = None::<(u32, u8)>;
    if prog.has_player_rules() {
        let (v, active) = (cx.d.view(), super::step::active(cx.g));
        let of = |k| k == player_rule::kind::DECIDES_BLOCKS;
        each_from(prog, cx.g, &v, seat, of, |r, at| {
            // An effect's is its maker's own, asked below.
            if r.kind & player_rule::whom::MASK == player_rule::whom::EACH {
                standing = standing.max(Some((at.since, active)));
            }
        });
    }
    let r = cx.g.regions();
    // Engine point (CR 509.1a): wrong, the player whose creatures they are chooses.
    if gx_state::mutant::on("block-chooser-unread") {
        return seat;
    }
    if !seats_have(prog, (r.ce, r.ce_free)) {
        return standing.map_or(seat, |(_, s)| s);
    }
    let others = (0..r.n as u8).filter(|&s| s != seat && live & (1 << s) != 0);
    let made = others.flat_map(|s| {
        let says = move |x: &GrantedStatic<'_>| {
            let mut rules = x.player_rules.iter();
            rules.any(|p| p.what() == player_rule::kind::DECIDES_BLOCKS)
        };
        seat_records(prog, (r.ce, r.ce_free), s)
            .filter(move |(_, _, x)| says(x))
            .map(move |(c, ..)| (c.ts, s))
    });
    // Engine point (ruling of 2014-11-24): wrong, the first effect stands and not the last.
    let newest = match gx_state::mutant::on("block-chooser-is-the-first") {
        true => made.min(),
        false => made.max().max(standing),
    };
    newest.map_or(seat, |(_, s)| s)
}

/// Whether the program has a static to give that is no layer part: a rule about a player, or a way
/// to cast its card (CR 113.10).
#[inline]
pub(crate) fn can_give(prog: &dyn Program) -> bool {
    prog.side_flags() & gx_prog::side::flag(gx_prog::side::GIVEN_RULES) != 0
}

/// Whether some object may be given a static that is a rule about its controller (CR 113.10): a
/// program whose given statics have none, and a board that gives none, answers from one bit.
#[inline]
pub(in crate::control) fn given(prog: &dyn Program, v: &View<'_>) -> bool {
    can_give(prog) && chars::granted_high_water(v.chars_spill) != 0
}

/// Whether a static that is a rule about a player may be given now, to some player or to some
/// object (CR 611.2a, 113.10): no walk of the battlefield.
pub(in crate::control) fn gives_now<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
) -> bool {
    if !can_give(prog) {
        return false;
    }
    let r = g.regions_ref();
    chars::granted_high_water(v.chars_spill) != 0
        || !super::step::none_used(r.ce_free, r.ce.len())
            && r.ce.iter().enumerate().any(|(k, c)| {
                let free = |w: &u32| w & 1 << (k % 32) != 0;
                gx_state::event::emit::record_layer(c) == layer::PLAYER
                    && !gx_state::event::emit::dur::asleep(c.dur_kind)
                    && !r.ce_free.get(k / 32).is_none_or(free)
            })
}

/// Whether a rule that says something can't be done ([`gx_prog::player_rule::bans`]) may stand now, printed
/// or given (CR 101.2, 611.2a, 113.10): the one question before any walk for such a rule. The flag of a
/// program with a ban ([`may_ban`]) is also set by an effect that may give one, so it alone does not say that
/// there is something to find. The caller has pulled `chars`.
#[inline]
pub(crate) fn ban_now<G: EmitStore + ?Sized>(prog: &dyn Program, g: &G, v: &View<'_>) -> bool {
    let rare = prog.rare();
    rare & gx_prog::rare::PRINTED_BAN != 0
        || rare & gx_prog::rare::CAST_BAN != 0 && gives_now(prog, g, v)
}

/// Calls `each` for every granted static on slot `idx` that carries player rules.
pub(in crate::control) fn for_granted(
    prog: &dyn Program,
    v: &View<'_>,
    idx: usize,
    mut each: impl FnMut(u16, &[PlayerRule]),
) {
    let Some(ch) = chars::get(v, idx).filter(|c| c.granted != 0) else {
        return;
    };
    for routine in chars::granted_routines(v.chars_spill, ch.spill, ch.granted) {
        let glist = prog
            .granted_static(routine)
            .map_or(&[][..], |g| g.player_rules);
        // Engine point (CR 113.10): wrong, a rule of the player that an object is given is no rule.
        if !glist.is_empty() && !gx_state::mutant::on("given-player-rule-unread") {
            each(routine, glist);
        }
    }
}

/// One permanent whose player rules are active: its slot, and the card and face
/// they are read from.
#[derive(Clone, Copy, Default)]
pub(crate) struct Source {
    /// The permanent's slot.
    pub(crate) slot: u16,
    /// `Program::player_rules(card, face)` are its rules.
    pub(crate) card: u16,
    /// Their face.
    pub(crate) face: u8,
    /// How many of them work, from the first (CR 717.2a, 720.3c; [`chars::rules_active`]), and [`OTHERS`].
    working: u8,
}

/// The bit of [`Source::working`] that says that the seat does not control the permanent
/// (`PlayerRule::binds`). Not a field: every listing copies the rows.
const OTHERS: u8 = 1 << 7;

/// The permanents whose player rules a seat has, of every kind, in
/// battlefield order: one walk, for a caller with several questions about one
/// board. It stays right until the store is written.
#[derive(Clone, Copy)]
pub(crate) struct Sources {
    rows: [Source; MAX_SOURCES],
    n: u8,
    over: bool,
}

impl Sources {
    /// Whether no permanent with a player rule was found (and the table did not overflow).
    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.n == 0 && !self.over
    }

    /// Each active rule with its source and its place in the source's list,
    /// in battlefield order; `None` when the seat has more such permanents
    /// than fit, and the caller must walk for itself.
    pub(crate) fn rules<'a>(
        &'a self,
        prog: &'a dyn Program,
    ) -> Option<impl Iterator<Item = (Source, usize, &'a PlayerRule)>> {
        let rows = self.rows.get(..usize::from(self.n))?;
        (!self.over).then(|| {
            rows.iter().flat_map(move |s| {
                let list = rules_of(prog, s.card, s.face).iter().enumerate();
                let list = list.take(usize::from(s.working & !OTHERS));
                list.filter(|(_, r)| r.binds(s.working & OTHERS == 0))
                    .map(move |(i, r)| (*s, i, r))
            })
        })
    }
}

/// The [`Sources`] of `seat` now: one battlefield walk, none at all when the
/// program has no player rule.
pub(crate) fn sources<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<Sources, StepError> {
    let mut out = Sources {
        rows: [Source::default(); MAX_SOURCES],
        n: 0,
        over: false,
    };
    let prog = cx.env.derive.prog;
    if !prog.has_player_rules() {
        return Ok(out);
    }
    cx.pull(ViewId::Chars)?;
    walk_all(
        prog,
        cx.g,
        &cx.d.view(),
        seat,
        |Found {
             slot,
             own,
             at: (card, face),
             ..
         },
         list| {
            if !own && !list.iter().any(|r| r.binds(own)) {
                return;
            }
            match out.rows.get_mut(usize::from(out.n)) {
                Some(row) => {
                    let whose = if own { 0 } else { OTHERS };
                    *row = Source {
                        slot,
                        card,
                        face,
                        working: whose | list.len().min(usize::from(!OTHERS)) as u8,
                    };
                    out.n += 1;
                }
                None => out.over = true,
            }
        },
    );
    Ok(out)
}

/// The maximum hand size of `seat` now, `base` without a rule about it; `None` when it has none (CR 402.2).
///
/// The rules apply in the order of their timestamps (CR 613.11): the latest that sets it, to a number
/// or to none, takes away what came before, and what a later one adds or takes away counts from there.
/// One flag in a program without a rule about players.
#[inline]
pub fn hand_size<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    base: i32,
) -> Result<Option<i32>, StepError> {
    if cx.env.derive.prog.has_player_rules() {
        cx.pull(ViewId::Chars)?;
        Ok(hand_size_now(cx, seat, base))
    } else {
        Ok(Some(base))
    }
}

/// [`hand_size`] in a program with a rule about players, `chars` up to date.
#[inline(never)]
fn hand_size_now<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    base: i32,
) -> Option<i32> {
    use player_rule::kind::{HAND_SIZE, HAND_SIZE_IS, HAND_SIZE_LESS};
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    // Engine point (CR 402.2): wrong, a maximum that is only changed is none.
    let changed = gx_state::mutant::on("changed-hand-size-is-none");
    let adds = |r: &PlayerRule| r.what() == HAND_SIZE && r.n != 0 && !changed;
    let of = |k| matches!(k, HAND_SIZE | HAND_SIZE_IS | HAND_SIZE_LESS);
    // Engine point (CR 613.11): wrong, the oldest rule that sets it is the one that counts.
    let oldest = gx_state::mutant::on("oldest-hand-size-counts");
    let (mut sum, mut changes, mut last) = (0, false, None::<(PlayerRule, Found)>);
    each_from(prog, cx.g, &v, seat, of, |r, at| {
        if adds(r) {
            sum += i32::from(r.n as i8);
            changes = true;
            return;
        }
        if last.is_none_or(|(_, was)| (at.since >= was.since) != oldest) {
            last = Some((*r, at));
        }
    });
    let Some((r, at)) = last else {
        return Some(base + sum);
    };
    let set = match r.what() {
        HAND_SIZE_IS => i32::from(gate::plain(r.n)),
        HAND_SIZE_LESS => {
            let (you, source) = (whose(&v, seat, at)?, object(cx.g, at.slot).to_u32());
            let (c, _) = prog.repl_cond(at.at.0, at.at.1, gate::index(r.n)?)?;
            let n = crate::trigger::cond::number_view(cx.g, &v, prog, c, (you, source));
            i32::from(gate::plain(r.n)) - n
        }
        _ => return None,
    };
    // CR 107.1b: a number less than zero is zero here.
    let set = set.max(0);
    if !changes {
        return Some(set);
    }
    // Engine point (CR 613.11): wrong, what an earlier rule adds counts too.
    let every = gx_state::mutant::on("earlier-hand-size-change-counts");
    let mut later = 0;
    each_from(
        prog,
        cx.g,
        &v,
        seat,
        |k| k == HAND_SIZE,
        |r, x| {
            if adds(r) && (every || x.since > at.since) {
                later += i32::from(r.n as i8);
            }
        },
    );
    Some(set + later)
}

/// The timestamp of rules that a static gives the permanent at `at` (CR 613.7a): the permanent's, or
/// the giver's if that is later. An attachment gives it only to what it is on.
#[cold]
fn given_since(
    prog: &dyn Program,
    slots: &[gx_state::store::d01_store_identity_zones::Slot],
    v: &View<'_>,
    at: Found,
) -> u32 {
    // Engine point (CR 613.7a): wrong, a rule is as old as the permanent that was given it.
    if gx_state::mutant::on("given-rule-is-as-old-as-its-permanent") {
        return at.since;
    }
    let on = |e: &CeEntry| {
        let giver = usize::from(ObjRef::from_u32(e.src).slot);
        let host = slots.get(giver).map_or(0, |s| s.attached);
        host == 0 || ObjRef::from_u32(host).slot == at.slot
    };
    let gives = |e: &CeEntry| {
        gx_view::ce::part_of(prog, e.routine, e.part)
            .is_some_and(|p| p.op == gx_view::ce::part::Op::GrantStatic && p.arg as u16 == at.at.0)
    };
    let by = gx_view::ce::entries(v).filter(|e| gives(e) && on(e));
    by.map(|e| e.ts)
        .max()
        .map_or(at.since, |ts| ts.max(at.since))
}

/// Whether a program has a rule that a player can't play lands (CR 101.2, 305.2), printed or given: one
/// flag, asked at each listing.
#[inline]
pub(super) fn may_ban_lands(prog: &dyn Program) -> bool {
    prog.rare() & gx_prog::rare::WIDE_RULE != 0
}

/// Whether some rule of `kind` names the object in slot `si` now: its [`PlayerRule::filter`] passes the
/// object, read with the controller of the permanent that has the rule as "you" (CR 109.5). For
/// [`player_rule::kind::CANT_BE_COUNTERED`], [`player_rule::kind::NO_LEGEND_RULE`] and
/// [`player_rule::kind::ACTIVATES_HASTY`]; one flag test in a program with none. The caller has pulled `chars`.
#[inline]
pub(crate) fn names_object<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    kind: u8,
    si: usize,
) -> bool {
    prog.rare() & gx_prog::rare::WIDE_RULE != 0 && names_walk(prog, g, v, kind, si, |_, _, _| true)
}

/// Whether the summoning-sick creature in slot `si` pays `{T}` and `{Q}` all the same: a rule has its abilities
/// activated as though it had haste (CR 302.6, 609.4). The caller has pulled `chars`.
#[cold]
#[inline(never)]
pub(in crate::control) fn activates_hasty<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    si: usize,
) -> bool {
    // Engine point (CR 609.4): wrong, a summoning-sick creature waits all the same.
    names_object(prog, g, v, player_rule::kind::ACTIVATES_HASTY, si)
        && !gx_state::mutant::on("abilities-as-though-hasty-unread")
}

/// The permanent whose rule is the only one for which [`activates_hasty`] holds of the object in slot `si`: once it
/// leaves, the creature waits as any other (CR 302.6, 611.3b). `None` with no such rule, with more, or with one that
/// an effect gave a player, which does not leave (CR 611.2a). The caller has pulled `chars`.
#[cold]
#[inline(never)]
pub(in crate::control) fn hasty_by<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    si: usize,
) -> Option<u16> {
    if prog.rare() & gx_prog::rare::WIDE_RULE == 0 {
        return None;
    }
    let found = core::cell::Cell::new((None, 0u8));
    let kind = player_rule::kind::ACTIVATES_HASTY;
    names_walk(prog, g, v, kind, si, |_, (_, face), cx| {
        let by = (face != GRANTED_FACE).then_some(cx.source as u16);
        found.set((by, found.get().1.saturating_add(1)));
        true
    });
    let (by, n) = found.get();
    by.filter(|_| n == 1)
}

/// Whether some [`player_rule::kind::CANT_BE_COUNTERED`] rule protects the spell in slot `si`
/// against being countered by `by_obj` (CR 101.2, 701.6a). A rule with
/// [`player_rule::BY_SPELL_COLOURS`] only blocks spells (not abilities) whose colours intersect
/// `r.n & 0x1F`. The caller has pulled `chars`.
pub(crate) fn cant_be_countered<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    si: usize,
    by_obj: u32,
) -> bool {
    let kind = player_rule::kind::CANT_BE_COUNTERED;
    if prog.rare() & gx_prog::rare::WIDE_RULE == 0 && !can_give(prog) {
        return false;
    }
    let slots = g.regions_ref().slots;
    let by_spell_colours = gx_state::store::resolve(slots, ObjRef::from_u32(by_obj))
        .and_then(|bsi| {
            let bsi = usize::from(bsi);
            let s = slots.get(bsi)?;
            (s.stack_source == 0).then(|| chars::get(v, bsi).map(|e| chars::colours(&e)))
        })
        .flatten();
    names_walk(prog, g, v, kind, si, |r, _, _| {
        if r.n & player_rule::BY_SPELL_COLOURS == 0 {
            return true;
        }
        // Engine point (CR 101.2, 701.6a): wrong, blocks countering by any spell or ability.
        if gx_state::mutant::on("cant-be-countered-by-spells-blocks-all") {
            return true;
        }
        by_spell_colours.is_some_and(|c| c & (r.n & 0x1F) != 0)
    })
}

/// Whether some [`player_rule::kind::CANT_BE_COUNTERED`] rule is about abilities too (CR 101.2, 701.6a):
/// asked as an ability would be countered. The caller has pulled `chars`.
pub(crate) fn abilities_stay<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    si: usize,
) -> bool {
    let kind = player_rule::kind::CANT_BE_COUNTERED;
    prog.rare() & gx_prog::rare::WIDE_RULE != 0
        && names_walk(prog, g, v, kind, si, |r, _, _| {
            // Engine point (CR 701.6a): wrong, the rule is about spells alone.
            r.n == player_rule::NOR_ABILITIES
                && !gx_state::mutant::on("no-countering-is-of-spells-alone")
        })
}

/// Whether a [`player_rule::kind::TARGETABLE_DESPITE`] rule of seat `by` lets its spells and abilities target the
/// permanent in slot `si` as though it didn't have hexproof (CR 609.4, 702.11b). Asked only once hexproof has
/// said no, as the target is chosen and again as the spell resolves (CR 608.2b).
#[cold]
#[inline(never)]
pub(crate) fn despite_hexproof<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    si: usize,
    by: u8,
) -> bool {
    let kind = player_rule::kind::TARGETABLE_DESPITE;
    (prog.rare() & gx_prog::rare::WIDE_RULE != 0 || can_give(prog))
        && names_walk(prog, g, v, kind, si, |r, _, cx| {
            // Engine point (CR 109.5, 609.4): wrong, every player's spells and abilities have the rule.
            let of_all = gx_state::mutant::on("despite-hexproof-for-everyone");
            // Engine point (CR 609.4): wrong, a rule for everybody is its controller's alone.
            let all = r.n == player_rule::DESPITE_BY_ALL
                && !gx_state::mutant::on("despite-hexproof-of-all-is-yours");
            passes_over(r, false) && (cx.controller == by || all || of_all)
        })
}

/// Whether the rule `r` passes over the hexproof of `players`, or else of permanents.
fn passes_over(r: &PlayerRule, players: bool) -> bool {
    // Engine point (CR 609.4): wrong, hexproof stands.
    (r.n == player_rule::DESPITE_PLAYERS) == players
        && !gx_state::mutant::on("despite-hexproof-unread")
}

/// Whether some [`player_rule::kind::CANT_BE_TARGETED`] rule names the object in slot `si`, a card in a
/// graveyard when `yard`, and passes what would target it, or some live effect says it of a permanent
/// ([`crate::target::ban::by_effect`]): `by` is given the filter of that and the permanent with the rule,
/// or the effect, as its [`gx_prog::filter::FilterCx`] (CR 115.1, 109.5). The caller has pulled
/// `chars` and asked `rare::TARGET_BAN`.
pub(crate) fn guards_target<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    (si, yard): (usize, bool),
    by: impl Fn(&gx_prog::filter::Filter, &gx_prog::filter::FilterCx) -> bool,
) -> bool {
    use player_rule::{guard, kind};
    let printed = names_walk(
        prog,
        g,
        v,
        kind::CANT_BE_TARGETED,
        si,
        |r, (card, face), cx| {
            (r.n & guard::GRAVEYARDS != 0) == yard
                && prog
                    .repl_cond(card, face, guard::index(r.n))
                    .is_some_and(|(c, _)| by(&c.filter, cx))
        },
    );
    printed || !yard && crate::target::ban::by_effect(prog, g, v, si, &by)
}

/// Whether a [`player_rule::kind::CANT_ACTIVATE`] rule keeps `seat` from activating `ab`
/// of the object in slot `si`, a card in a hand or a graveyard too (CR 101.2, 602.5). The caller has
/// pulled `chars` and asked [`may_ban`].
#[cold]
#[inline(never)]
pub(in crate::control) fn unusable<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    (seat, si): (u8, usize),
    ab: &gx_prog::spell::Ability<'_>,
) -> bool {
    use player_rule::{kind, unusable};
    // A ban on mana abilities is a flag of the permanent, which each payment reads.
    if ab.mana {
        return chars::cant_activate(v, si, true);
    }
    if !ban_now(prog, g, v) {
        return false;
    }
    names_walk(prog, g, v, kind::CANT_ACTIVATE, si, |r, _, cx| {
        // Engine point (CR 602.5): wrong, a ban finds no ability.
        let slot = ObjRef::from_u32(cx.source).slot;
        bears(g, v, r, (slot, cx.controller == seat), seat)
            && !gx_state::mutant::on("activation-ban-unread")
            && (r.n & unusable::IN_COMBAT == 0 || in_combat(g))
            && (r.n & unusable::YOUR_TURN == 0 || own_turn(g, cx.controller))
            && match unusable::which(r.n) {
                unusable::NOT_MANA => !ab.mana,
                unusable::LOYALTY => is_loyalty(ab),
                // Engine point (CR 606.1): wrong, a loyalty ability is no exception.
                unusable::NOT_MANA_OR_LOYALTY => {
                    !ab.mana
                        && (!is_loyalty(ab) || gx_state::mutant::on("loyalty-ban-exception-unread"))
                }
                unusable::CYCLING => ab.zone & super::activate::hand::CYCLING != 0,
                unusable::POWER_UP => {
                    prog.ability_sort(ab.effect.routine) == gx_prog::spell::ability_sort::POWER_UP
                }
                _ => false,
            }
    })
}

/// Whether `ab` is a loyalty ability (CR 606.1).
fn is_loyalty(ab: &gx_prog::spell::Ability<'_>) -> bool {
    (ab.costs.iter()).any(|l| l.part().does == gx_prog::part::Does::Loyalty)
}

/// Whether it is the turn of `seat` (CR 102.1).
fn own_turn<G: EmitStore + ?Sized>(g: &G, seat: u8) -> bool {
    // Engine point (CR 102.1): wrong, a ban during its controller's turn holds in every turn.
    g.regions_ref().turn_plan.active == seat || gx_state::mutant::on("own-turn-ban-always")
}

/// Whether it is the combat phase (CR 506.1).
fn in_combat<G: EmitStore + ?Sized>(g: &G) -> bool {
    use super::step::id;
    // Engine point (CR 506.1): wrong, a ban during combat holds all the time.
    (id::BEGIN_COMBAT..=id::END_COMBAT).contains(&g.regions_ref().turn_plan.cursor)
        || gx_state::mutant::on("combat-ban-always")
}

/// Whether a program can have a rule that says something can't be done
/// ([`gx_prog::player_rule::bans`]): one flag test.
#[inline]
pub(in crate::control) fn may_ban(prog: &dyn Program) -> bool {
    prog.rare() & gx_prog::rare::CAST_BAN != 0
}

/// Whether a [`player_rule::kind::CANT_CREW`] rule with the `n` of `cost` names the object in slot `si` (CR 101.2,
/// 702.122d, 702.196b):
/// [`ban_now`] asked first. The caller has pulled `chars`.
#[inline]
pub(in crate::control) fn cant_pay_part<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    (cost, si): (u8, usize),
) -> bool {
    // Engine points (CR 702.122d, 702.196b): wrong, every creature may crew, or be beamed up.
    let unread = || match cost {
        player_rule::unpaid::CREW => gx_state::mutant::on("crew-ban-unread"),
        _ => gx_state::mutant::on("beam-up-ban-unread"),
    };
    ban_now(prog, g, v)
        && names_walk(prog, g, v, player_rule::kind::CANT_CREW, si, |r, _, _| {
            r.n == cost
        })
        && !unread()
}

/// The layer-7 power of the object in slot `si`, or its toughness where a rule says so, counters and pumps
/// included (CR 613.4c), as a leg of kind `kind` sums it; 0 for an object with no power (CR 208.5). An
/// object that crews or saddles as though its power were greater adds that to either number (CR 609.4,
/// 702.122a, 702.171a); a cost of total power that is neither's takes no such rule, nor does one of a
/// permanent in slot `host` that is no Vehicle or no Mount. The caller has pulled `chars`.
pub fn tapped_power<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    (si, host, kind): (usize, usize, u8),
) -> i64 {
    use player_rule::taps_as::{GREATER, MORE, cost};
    let cost = cost(kind);
    let ruled = cost != 0 && may_ban(prog);
    let own = if ruled && taps_as(prog, g, v, (si, host), cost) {
        chars::toughness(v, si)
    } else {
        chars::power(v, si)
    };
    let greater = ruled && taps_as(prog, g, v, (si, host), cost | GREATER);
    i64::from(own.unwrap_or(0)) + if greater { MORE } else { 0 }
}

/// Whether a rule with low bits `n` serves a cost of `cost` as `greater` says:
/// the same cost, or any under the wrong engine, and the same `GREATER` bit.
fn reports(n: u8, cost: u8, greater: u8, either: bool) -> bool {
    use player_rule::taps_as::{CREW, GREATER, SADDLE};
    let low = n & (CREW | SADDLE);
    (low == cost || either) && n & GREATER == greater
}

/// The number a station cost puts on its permanent when the creature in slot `si`
/// is tapped (CR 702.184a, 702.184c): its toughness where a rule says the creature
/// stations using its toughness, else its power. The caller has pulled `chars`.
pub fn station_power<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    si: usize,
) -> i16 {
    let Some(e) = chars::get(v, si) else {
        return 0;
    };
    let slots = g.regions_ref().slots;
    let Some(slot) = slots.get(si) else {
        return 0;
    };
    let obj = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    };
    station_power_of(prog, g, v, obj.to_u32(), &e, Some(slot))
}

/// [`station_power`] of an object that has left, from its held last-known entry `e`.
pub fn station_power_lki<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    obj: u32,
    e: &gx_state::store::d06_layers::ChEntry,
) -> i16 {
    station_power_of(prog, g, v, obj, e, None)
}

/// The one place station's number asks its static rule (CR 702.184c).
fn station_power_of<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    obj: u32,
    e: &gx_state::store::d06_layers::ChEntry,
    slot: Option<&Slot>,
) -> i16 {
    use gx_state::mutant;
    let kind = player_rule::kind::TAPS_AS;
    let unread = mutant::on("station-toughness-unread");
    let ignores_power = mutant::on("station-toughness-condition-ignored");
    let uses_toughness = !unread
        && names_walk_on(
            prog,
            g,
            v,
            (kind, obj, 0, ignores_power),
            e,
            slot,
            |r, _, _| reports(r.n, player_rule::taps_as::STATION, 0, false),
        );
    chars::size_of(e, uses_toughness)
}

/// Whether a rule says of the object in slot `si` what `how`, a cost of [`player_rule::taps_as`], says as it
/// is tapped for that cost (CR 702.122a, 702.171a): that its toughness counts for its power, or, with
/// `GREATER`, that it is as though the power were greater (CR 609.4). Such a rule names what is crewed or
/// saddled so: the permanent in slot `host` has to be that. The caller has pulled `chars` and asked
/// [`may_ban`].
#[cold]
#[inline(never)]
fn taps_as<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    (si, host): (usize, usize),
    how: u8,
) -> bool {
    use gx_state::mutant;
    use player_rule::taps_as::{CREW, GREATER, SADDLE};
    let kind = player_rule::kind::TAPS_AS;
    let (cost, greater) = (how & (CREW | SADDLE), how & GREATER);
    // Engine points: wrong, the rule is not read (CR 702.122a), or of one cost serves the other too.
    let (unread, either) = if greater == 0 {
        (
            mutant::on("tap-by-toughness-unread"),
            mutant::on("tap-by-toughness-for-either-cost"),
        )
    } else {
        (
            mutant::on("crew-bonus-ignored"),
            mutant::on("tap-bonus-for-either-cost"),
        )
    };
    let says = |n: u8| reports(n, cost, greater, either);
    // Engine point (CR 609.4): wrong, a rule of crewing Vehicles or saddling Mounts counts for whatever has
    // the ability.
    let any = mutant::on("tap-rule-for-any-host");
    let whom = chars::get(v, host).zip(g.regions_ref().slots.get(host).copied());
    let serves = |r: &PlayerRule, (card, face), cx: &gx_prog::filter::FilterCx| {
        let row = prog.repl_cond(card, face, player_rule::taps_as::host(r.n));
        any || whom.zip(row).is_some_and(|((e, slot), (c, _))| {
            let o = ObjRef {
                slot: host as u16,
                incarnation: slot.incarnation,
            };
            let of = chars::candidate(prog, &e, o.to_u32(), &c.filter, Some(&slot));
            gx_prog::filter::test(&c.filter, &of, cx)
        })
    };
    ban_now(prog, g, v)
        && names_walk(prog, g, v, kind, si, |r, at, cx| {
            says(r.n) && serves(r, at, cx)
        })
        && !unread
}

/// How the filter of rule `r` of the permanent `source` reads an object: `you` controls that permanent.
fn names_cx<G: EmitStore + ?Sized>(
    g: &G,
    r: &PlayerRule,
    you: u8,
    source: ObjRef,
) -> gx_prog::filter::FilterCx {
    let regions = g.regions_ref();
    let mut cx = gx_prog::filter::FilterCx {
        controller: you,
        source: source.to_u32(),
        attached: crate::trigger::attached_of_slot(regions.slots, usize::from(source.slot)),
        ..Default::default()
    };
    // CR 607.2d: what was chosen for the permanent with the rule.
    if r.filter.reads_chosen() && !gx_state::mutant::on("object-rule-reads-no-choice") {
        let from = crate::chosen::choices_ref(&regions);
        crate::chosen::set_cx(&mut cx, crate::chosen::marks_of(&from, source.to_u32()));
    }
    cx
}

/// Whether a [`player_rule::kind::LOYALTY_GRANT`] rule gives `seat` the freedom `may`
/// ([`gx_prog::player_rule::loyalty`]) with the loyalty abilities of the permanent in `slot` now (CR 606.3). Asked only
/// once the ordinary limit has said no, so it costs nothing where that lets the ability be activated, and one
/// flag in a program without such a rule. The caller has pulled `chars`.
#[inline]
pub(in crate::control) fn loyalty_may<G: EmitStore + gx_view::derive::Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    at: (u8, u16),
    may: u8,
) -> bool {
    loyalty_times(prog, g, v, at, may) > 0
}

/// How many rules give the freedom [`loyalty_may`] asks for: a program without such a rule pays one flag.
#[inline]
pub(in crate::control) fn loyalty_times<G: EmitStore + gx_view::derive::Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    at: (u8, u16),
    may: u8,
) -> u16 {
    if prog.has_loyalty_grants() {
        loyalty_given(prog, g, v, at, may)
    } else {
        0
    }
}

/// [`loyalty_times`] in a program with such a rule.
#[cold]
#[inline(never)]
fn loyalty_given<G: EmitStore + gx_view::derive::Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    (seat, slot): (u8, u16),
    may: u8,
) -> u16 {
    let si = usize::from(slot);
    let (Some(e), Some(s)) = (chars::get(v, si), g.regions().slots.get(si).copied()) else {
        return 0;
    };
    let obj = ObjRef {
        slot,
        incarnation: s.incarnation,
    };
    // Engine points (CR 606.3): wrong, one freedom is every freedom, or it is of every permanent.
    let (either, all) = (
        gx_state::mutant::on("loyalty-freedoms-are-one"),
        gx_state::mutant::on("loyalty-freedom-is-of-every-walker"),
    );
    let mut times = 0;
    // The walk holds the store, so it only finds the `k`th such rule; there are one or two.
    for k in 0.. {
        let (mut seen, mut found) = (0u32, None);
        each_from(
            prog,
            g,
            v,
            seat,
            |x| x == player_rule::kind::LOYALTY_GRANT,
            |r, src| {
                if gate::plain(r.n) == may || either {
                    if seen == k {
                        found = Some((*r, src.slot));
                    }
                    seen += 1;
                }
            },
        );
        let Some((r, src)) = found else {
            break;
        };
        let source = object(g, src);
        let cx = names_cx(g, &r, seat, source);
        let c = chars::candidate(prog, &e, obj.to_u32(), &r.filter, Some(&s));
        times += u16::from(all || gx_prog::filter::test(&r.filter, &c, &cx));
    }
    times
}

/// Whether some rule of `kind` whose filter passes the object in slot `si` also passes `also`, which is
/// given the rule, the card and face it is on and how its source reads a filter.
#[cold]
#[inline(never)]
fn names_walk<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    kind: u8,
    si: usize,
    also: impl Fn(&PlayerRule, (u16, u8), &gx_prog::filter::FilterCx) -> bool,
) -> bool {
    let slots = g.regions_ref().slots;
    let (Some(e), Some(slot)) = (chars::get(v, si), slots.get(si).copied()) else {
        return false;
    };
    let obj = ObjRef {
        slot: si as u16,
        incarnation: slot.incarnation,
    };
    let cast = g.regions_ref().facts.get(si).copied().unwrap_or(0);
    names_walk_on(
        prog,
        g,
        v,
        (kind, obj.to_u32(), cast, false),
        &e,
        Some(&slot),
        also,
    )
}

/// [`names_walk`] of the object `obj`, whose entry is `e` (live, or its last-known
/// copy) and whose live slot is `slot`, if any.
fn names_walk_on<G: EmitStore + ?Sized>(
    prog: &dyn Program,
    g: &G,
    v: &View<'_>,
    (kind, obj, cast, any_filter): (u8, u32, u64, bool),
    e: &gx_state::store::d06_layers::ChEntry,
    slot: Option<&Slot>,
    also: impl Fn(&PlayerRule, (u16, u8), &gx_prog::filter::FilterCx) -> bool,
) -> bool {
    // Engine point (CR 101.2, 704.5j): wrong, no rule names an object.
    if gx_state::mutant::on("object-rule-unread") {
        return false;
    }
    let slots = g.regions_ref().slots;
    let mut hit = false;
    let mut judge = |r: &PlayerRule, at, you, source| {
        // Engine point (CR 109.5): wrong, "you" is the object's own controller.
        let you = if gx_state::mutant::on("object-rule-is-its-objects") {
            e.controller()
        } else {
            you
        };
        let cx = names_cx(g, r, you, source);
        let mut c = chars::candidate(prog, e, obj, &r.filter, slot);
        // CR 601.2a, 707.10: a spell its controller cast, no copy. Engine point: wrong, a copy counts.
        c.was_cast = if !r.filter.reads_was_cast() {
            0
        } else if gx_state::mutant::on("copied-spell-counts-as-cast") {
            2
        } else {
            gx_state::facts::was_cast_code(cast)
        };
        hit |= (any_filter || gx_prog::filter::test(&r.filter, &c, &cx)) && also(r, at, &cx);
    };
    // No seat's own rules: the walk is of every permanent.
    walk_of(
        prog,
        g,
        v,
        (u8::MAX, true),
        |Found { slot: src, at, .. }, list| {
            for r in list.iter().filter(|r| r.what() == kind) {
                let Some(you) = chars::controller_at(v, usize::from(src)) else {
                    continue;
                };
                let source = ObjRef {
                    slot: src,
                    incarnation: slots.get(usize::from(src)).map_or(0, |s| s.incarnation),
                };
                judge(r, at, you, source);
            }
        },
    );
    // Engine point (CR 611.2a): wrong, a rule that an effect gives a player names no object.
    let read = !gx_state::mutant::on("activation-ban-of-an-effect-unread");
    let r = g.regions_ref();
    if read && seats_have(prog, (r.ce, r.ce_free)) {
        for seat in 0..r.n as u8 {
            // CR 611.2a, 611.2c: "you" is the player whom the effect gave the rule.
            for (c, routine, x) in seat_records(prog, (r.ce, r.ce_free), seat) {
                for rule in x.player_rules.iter().filter(|r| r.what() == kind) {
                    judge(rule, (routine, GRANTED_FACE), seat, ObjRef::from_u32(c.src));
                }
            }
        }
    }
    hit
}

/// Whether `seat` has any rule of `kind` now.
pub fn any<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    kind: u8,
) -> Result<bool, StepError> {
    let mut any = false;
    each(cx, seat, kind, |_| any = true)?;
    Ok(any)
}

/// Calls `each` with the slot of every permanent of `seat` that its controller may choose not to
/// untap (CR 502.3, 611.3a). No walk for a program without a player rule.
pub(crate) fn keep_tapped<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    mut each: impl FnMut(u16),
) -> Result<(), StepError> {
    let prog = cx.env.derive.prog;
    if !prog.has_player_rules() {
        return Ok(());
    }
    cx.pull(ViewId::Chars)?;
    walk(prog, cx.g, &cx.d.view(), seat, |slot, _, list| {
        if list
            .iter()
            .any(|r| r.kind == player_rule::kind::KEEP_TAPPED)
        {
            each(slot);
        }
    });
    Ok(())
}

/// Whether `seat` has a rule that untaps permanents of its own in each other player's untap step
/// (CR 502.3), whichever they are and whether or not its condition holds now.
pub(crate) fn untaps_in_others<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
) -> Result<bool, StepError> {
    any(cx, seat, player_rule::kind::UNTAP_OTHERS)
}

/// Whether a program can have an [`UNTAP_LIMIT`](player_rule::kind::UNTAP_LIMIT) at all: two flag tests.
#[inline]
pub(in crate::control) fn may_limit_untaps(prog: &dyn Program) -> bool {
    prog.rare() & gx_prog::rare::WIDE_RULE != 0 || can_give(prog)
}

/// Whether a rule of `seat` untaps its permanent `o` in each other player's untap step (CR 502.3):
/// one whose filter `o` passes, that always holds or whose condition holds now (CR 611.3a).
pub(crate) fn untaps_others<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    o: ObjRef,
) -> Result<bool, StepError> {
    cx.pull(ViewId::Chars)?;
    let mut from = 0;
    loop {
        let (names, n) = untaps_page(cx, seat, o, from);
        // Engine point (CR 502.3): wrong, only the first rules of a seat are read.
        if names || n < PAGE || gx_state::mutant::on("untap-others-first-rules-only") {
            return Ok(names);
        }
        from += n;
    }
}

/// [`untaps_others`] of the at most [`PAGE`] rules of the seat after its first `from`, and how
/// many there were: a seat may have any number, one on each of its permanents.
fn untaps_page<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    o: ObjRef,
    from: usize,
) -> (bool, usize) {
    let kind = player_rule::kind::UNTAP_OTHERS;
    let prog = cx.env.derive.prog;
    let mut rows = [(0u16, 0u16, 0u8, 0u8); PAGE];
    let (mut n, mut seen) = (0, 0usize);
    let v = cx.d.view();
    walk(prog, cx.g, &v, seat, |slot, (card, face), list| {
        for (idx, _) in list.iter().enumerate().filter(|(_, r)| r.kind == kind) {
            if let Some(row) = seen.checked_sub(from).and_then(|k| rows.get_mut(k)) {
                *row = (slot, card, face, idx as u8);
                n += 1;
            }
            seen += 1;
        }
    });
    let names = rows.iter().take(n).any(|&(slot, card, face, idx)| {
        let Some(rule) = rules_of(prog, card, face).get(usize::from(idx)) else {
            return false;
        };
        let r = cx.g.regions();
        let Some(s) = r.slots.get(usize::from(slot)) else {
            return false;
        };
        let source = u32::from(slot) | u32::from(s.incarnation) << 16;
        let fcx = FilterCx {
            controller: seat,
            source,
            ..FilterCx::EMPTY
        };
        // Engine point (CR 502.3): wrong, which permanents the rule names is not looked at.
        let named = gx_state::mutant::on("untap-others-any-permanent")
            || super::combat::passes_in(&r, (&v, prog), &rule.filter, o, &fcx);
        named
            && (rule.n == 0
                || prog
                    .repl_cond(card, face, u16::from(rule.n) - 1)
                    .is_some_and(|(c, _)| {
                        crate::trigger::cond::holds_view(cx.g, &v, prog, c, seat, source)
                    }))
    });
    (names, n)
}

/// Whether a keyword of seat `to` keeps spells and abilities of seat `by` whose qualities are those of
/// the object `q` names from targeting it: hexproof, an opponent's (CR 702.11c); shroud, any (CR 702.18a); protection, one
/// with the quality (CR 702.16b).
#[inline]
pub fn warded<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    to: u8,
    by: u8,
    q: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> u32,
) -> Result<bool, StepError> {
    // CR 702.11c, 611.2a: an effect that gave the seat hexproof until end of
    // turn left a row (`marks::link::TURN_RULE`). `has_player_rules` also
    // holds for a program with such an effect, so this one flag read ends the
    // test for a program with neither, as it did before the turn rule.
    if !cx.env.derive.prog.has_player_rules() {
        return Ok(false);
    }
    warded_by_rule(cx, to, by, q)
}

/// [`warded`] in a program with a rule for players: out of line, for a target list asks it of each player.
#[cold]
#[inline(never)]
fn warded_by_rule<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    to: u8,
    by: u8,
    q: impl FnOnce(&mut Ctx<'_, '_, J, L, G, C>) -> u32,
) -> Result<bool, StepError> {
    let prog = cx.env.derive.prog;
    // Its own: shroud and protection alone keep them off.
    if to == by {
        cx.pull(ViewId::Chars)?;
        if !ban_now(prog, cx.g, &cx.d.view()) {
            return Ok(false);
        }
    }
    let mut hexproof = to != by && prog.has_turn_rules() && turn_hexproof(cx.g, to);
    let (mut off, mut asks) = (false, false);
    each(
        cx,
        to,
        player_rule::kind::HEXPROOF,
        |r| match player_rule::gate::plain(r.n) {
            ward::HEXPROOF => hexproof |= to != by,
            ward::SHROUD => off |= !gx_state::mutant::on("player-shroud-unread"),
            _ => asks = true,
        },
    )?;
    // CR 609.4, 702.11c: as though the opponents of `by` didn't have hexproof.
    if hexproof && !off {
        let mut despite = false;
        let kind = player_rule::kind::TARGETABLE_DESPITE;
        each(cx, by, kind, |r| despite |= passes_over(r, true))?;
        off = !despite;
    }
    if off || !asks {
        return Ok(off);
    }
    let q = q(cx);
    let from = crate::target::source_entry(cx, q)?;
    let (prog, v) = (cx.env.derive.prog, cx.d.view());
    // CR 702.16k, 113.8: an ability is its controller's too, whoever controls its source, and so is a card
    // that is being cast (CR 601.2a).
    Ok(protects(prog, cx.g, &v, to, from.as_ref()) || protects_from_player(prog, cx.g, &v, to, by))
}

/// Whether seat `to` has protection from the object `from`, its entry and reference (CR 702.16a); with
/// none, no more is known of it than that it is an object (CR 702.16j). The caller has pulled `chars`
/// and asked [`ban_now`].
pub(crate) fn protects<G: EmitStore + gx_view::derive::Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    to: u8,
    from: Option<&(gx_state::store::d06_layers::ChEntry, u32)>,
) -> bool {
    let cx = gx_prog::filter::FilterCx {
        controller: to,
        ..Default::default()
    };
    let mut hit = false;
    each_of(prog, g, v, (to, player_rule::kind::HEXPROOF), |r| {
        hit |= is_protection(r)
            && match from {
                Some((e, o)) => gx_prog::filter::test(
                    &r.filter,
                    &chars::candidate(prog, e, *o, &r.filter, None),
                    &cx,
                ),
                None => r.filter.n == 0,
            };
    });
    hit
}

/// Whether the rule `r` gives its player protection from what its filter says (CR 702.16a).
fn is_protection(r: &PlayerRule) -> bool {
    // Engine point (CR 702.16b, 702.16c, 702.16e): wrong, no player is protected.
    player_rule::gate::plain(r.n) == ward::PROTECTION
        && !gx_state::mutant::on("player-protection-unread")
}

/// Whether seat `to` has protection from the player `by` (CR 702.16k): only a quality that names players
/// alone speaks of them.
#[cold]
fn protects_from_player<G: EmitStore + gx_view::derive::Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    to: u8,
    by: u8,
) -> bool {
    let cx = FilterCx {
        controller: to,
        ..Default::default()
    };
    let mut hit = false;
    each_of(prog, g, v, (to, player_rule::kind::HEXPROOF), |r| {
        hit |= is_protection(r)
            && r.filter.is_of_player()
            && chars::is_theirs(prog, &r.filter, by, &cx);
    });
    hit
}

/// The seats with protection from the object `from` (CR 702.16c), as a mask: none, unasked, in a program
/// where no player can have it.
pub(crate) fn protected_seats<G: EmitStore + gx_view::derive::Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &View<'_>,
    from: &(gx_state::store::d06_layers::ChEntry, u32),
) -> u8 {
    if !ban_now(prog, g, v) {
        return 0;
    }
    let n = g.regions().n.min(8) as u8;
    (0..n)
        .filter(|&s| protects(prog, g, v, s, Some(from)))
        .fold(0, |m, s| m | 1 << s)
}

/// Whether an effect gave seat `to` hexproof for this turn (CR 702.11c, 611.2a).
#[cold]
#[inline(never)]
fn turn_hexproof<G: EmitStore + ?Sized>(g: &mut G, to: u8) -> bool {
    // Wrong on purpose under a mutant: the rule is never read.
    if gx_state::mutant::on("turn-hexproof-ignored") {
        return false;
    }
    // Wrong on purpose under a mutant: the row's seat is ignored, so a grant
    // to one seat covers all.
    let seat = if gx_state::mutant::on("turn-hexproof-any-seat") {
        (0..8u8).find(|&s| crate::marks::turn_rule::sum(g, s, player_rule::kind::HEXPROOF) > 0)
    } else {
        Some(to)
    };
    seat.is_some_and(|s| crate::marks::turn_rule::sum(g, s, player_rule::kind::HEXPROOF) > 0)
}

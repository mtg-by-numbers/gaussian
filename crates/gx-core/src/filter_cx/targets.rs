//! Earlier targets of the same spell or ability, read by a later target's
//! filter (CR 115.3, 601.2c, 608.2b).
//!
//! Cast, activate and trigger each write a target to the stack object (a
//! `StackWord` into its targets run) as it is chosen, before the next spec's
//! candidates are listed, so the context reads them back from there: at
//! choice, and on resolution, where the relation compares the objects chosen.

use gx_prog::filter::host_ref::HostRef;
use gx_prog::filter::{ALL_CREATURE_SUBTYPE, Filter, FilterCx, OBJECT_SUBTYPE_CELLS, atom, cmp};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_view::chars::count;
use gx_view::derive::Buffer as _;

use crate::control::{Ctx, GameStore, StepError, cast};
use crate::exec::SEAT_LIMIT;

/// Fills the chosen earlier targets `f` reads into `fx` from the stack object
/// `q`. A target not chosen yet, and a player (the relation compares objects),
/// stay 0, which matches nothing. Before the spell is on the stack `q` holds no
/// run, so every entry is 0 (castability sets them itself, see
/// `control::cast::candidates::feasible`).
pub(super) fn fill<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &Filter,
    fx: &mut FilterCx,
    q: u32,
) -> Result<(), StepError> {
    if q == 0 {
        return Ok(());
    }
    let chosen = chosen_of(cx.g, q, fx.targets.len());
    set_targets(cx.g, &*cx.d, f, fx, &chosen);
    set_alike(cx, f, fx, true);
    // CR 108.4a, 608.2b: a card that left a graveyard since it was chosen was its owner's, and
    // its slot keeps the owner wherever the card goes. Engine point: it says nobody's.
    // Two targets "controlled by different players" are permanents: the one that left has no
    // controller, so the one still there breaks no rule. Engine point: its owner stands for one.
    let apart = f.alike().is_none()
        && f.pair_rule(fx.target_battlefield).is_some()
        && !gx_state::mutant::on("gone-target-keeps-its-owner");
    if f.reads_target_controller()
        && !apart
        && !gx_state::mutant::on("gone-target-shares-no-player")
    {
        for (to, &t) in fx.target_seats.iter_mut().zip(&fx.targets) {
            if t != 0
                && *to == gx_prog::filter::NO_TARGET_SEAT
                && let Some(s) = (cx.g.regions().slots).get(usize::from(ObjRef::from_u32(t).slot))
            {
                *to = s.owner();
            }
        }
    }
    Ok(())
}

/// Fills what an [`ALIKE`](atom::ALIKE) atom compares with, the first target of the word: its
/// creature types into `fx.event_ref` ([`set_targets`] fills its card types). With `gone`, a first
/// target that has left has what any other has: the two shared a type while both were there, and
/// the one that is left stays a legal target (CR 608.2b, 608.2h). Of creature types it has those it
/// last had, where they were kept ([`crate::act::left_types`]).
/// Characteristics must be pulled.
pub(crate) fn set_alike<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: &Filter,
    fx: &mut FilterCx,
    gone: bool,
) {
    let Some(a) = f.alike() else {
        return;
    };
    let k = usize::from(a.value as u8);
    let t = fx.targets.get(k).copied().unwrap_or(0);
    let left =
        t != 0 && gx_state::store::resolve(cx.g.regions().slots, ObjRef::from_u32(t)).is_none();
    if left {
        let any = gone && a.cmp == cmp::EQ;
        if let Some(s) = fx.sigs.get_mut(k) {
            *s = if any { !0 } else { 0 };
        }
        let kept = (any && a.value & atom::OF_CREATURE_TYPE != 0)
            .then(|| crate::act::left_types::of(cx.g, t))
            .flatten();
        fx.event_ref = HostRef {
            obj: if any { t } else { 0 },
            creature_types: kept.unwrap_or([ALL_CREATURE_SUBTYPE; OBJECT_SUBTYPE_CELLS]),
            name: 0,
            sig: 0,
        };
        return;
    }
    if a.value & atom::OF_CREATURE_TYPE != 0 {
        let e = target_chars(cx.g, &*cx.d, t);
        let prog = cx.env.derive.prog;
        fx.event_ref = e.map_or(HostRef::EMPTY, |e| super::event_ref::of(prog, t, &e));
    }
}

/// Whether the targets of a word that `spec`, its later place, sets against the first by a type or
/// their controllers ([`Filter::pair_rule`]) are both there and break its rule (CR 601.2c,
/// 608.2b): `v` is this one, and `targets` hold the first. Characteristics must be pulled.
pub(crate) fn unlike<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &gx_prog::spell::Target,
    targets: &[u32],
    v: u32,
) -> bool {
    let Some(a) = spec.pair_rule() else {
        return false;
    };
    let first = targets.get(usize::from(a.value as u8)).copied();
    let (Some(_), Some(si)) = (first.and_then(|t| there(cx, t)), there(cx, v)) else {
        return false;
    };
    apart(
        cx,
        a,
        targets,
        (v, si),
        false,
        spec.zones & (1 << crate::exec::zone_code::BATTLEFIELD) != 0,
    )
}

/// Whether the first target of a word whose targets must share a creature type is there and shares
/// none with `v`, its later one, as that last was (CR 608.2b, 608.2h): the word is the same for both,
/// so this is [`unlike`] with the two in each other's places. Characteristics must be pulled.
pub(crate) fn unlike_left<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    spec: &gx_prog::spell::Target,
    targets: &[u32; 8],
    v: u32,
) -> bool {
    // Engine point (CR 608.2h): wrong, only a first target that left is compared as it last was.
    if !(spec.filter.shares_creature_type() || spec.filter.reads_target_controller())
        || gx_state::mutant::on("left-second-target-not-compared")
    {
        return false;
    }
    let Some(a) = spec.pair_rule() else {
        return false;
    };
    let mut ts = *targets;
    let Some(first) = ts.get_mut(usize::from(a.value as u8)) else {
        return false;
    };
    let first = core::mem::replace(first, v);
    let gone = (SEAT_LIMIT..crate::exec::UNCHOSEN).contains(&v) && there(cx, v).is_none();
    match there(cx, first) {
        Some(si) if gone => apart(
            cx,
            a,
            &ts,
            (first, si),
            true,
            spec.zones & (1 << crate::exec::zone_code::BATTLEFIELD) != 0,
        ),
        _ => false,
    }
}

/// The slot of target `t`, if it is an object that is still there.
fn there<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    t: u32,
) -> Option<usize> {
    (SEAT_LIMIT..crate::exec::UNCHOSEN)
        .contains(&t)
        .then(|| gx_state::store::resolve(cx.g.regions().slots, ObjRef::from_u32(t)))
        .flatten()
        .map(usize::from)
}

/// Whether object `v` in slot `si` breaks the rule `a` against the target of `targets` it names; with
/// `gone` that one may have left ([`set_alike`]).
fn apart<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &gx_prog::filter::Atom,
    targets: &[u32],
    (v, si): (u32, usize),
    gone: bool,
    bf: bool,
) -> bool {
    let mut f = Filter::ANY;
    f.atoms[0] = gx_prog::filter::Atom {
        clauses: 0xff,
        ..*a
    };
    f.atoms_n = 1;
    let f = f.with_reads();
    let mut fx = FilterCx {
        target_battlefield: bf,
        ..Default::default()
    };
    set_targets(cx.g, &*cx.d, &f, &mut fx, targets);
    set_alike(cx, &f, &mut fx, gone);
    let slot = cx.g.regions().slots.get(si);
    let c = gx_view::chars::get(&cx.d.view(), si)
        .map(|e| gx_view::chars::candidate(cx.env.derive.prog, &e, v, &f, slot));
    c.is_some_and(|c| !gx_prog::filter::test(&f, &c, &fx))
}

/// [`fill`] for a routine's filter, as the effect applies (CR 608.2b, 608.2h):
/// the targets of the resolving stack object `q`, read only by a filter that
/// names one ("each other permanent than target 0", CR 115.3).
pub(crate) fn fill_resolving<
    G: gx_state::event::EmitStore + ?Sized,
    D: gx_view::derive::Buffer + ?Sized,
>(
    g: &mut G,
    d: &D,
    f: &Filter,
    fx: &mut FilterCx,
    q: u32,
) {
    if f.needs & gx_prog::filter::needs::TARGETS == 0
        || q == 0
        || gx_state::mutant::on("resolving-targets-unread")
    {
        return;
    }
    let chosen = chosen_of(g, q, fx.targets.len());
    set_targets(g, d, f, fx, &chosen);
}

/// The targets of stack object `q` as the run holds them: an object, a seat
/// (below [`SEAT_LIMIT`]) or `UNCHOSEN` ([`set_targets`] reads each).
fn chosen_of<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, q: u32, n: usize) -> [u32; 8] {
    cast::targets_of(g, ObjRef::from_u32(q), n)
}

/// The one place a filter's earlier targets are set: `fx.targets` and the name
/// ids `fx.names` of the same objects (CR 115.3, 201.2a), so a name filter can
/// never read targets without their names. Characteristics must be pulled.
pub(crate) fn set_targets<
    G: gx_state::event::EmitStore + ?Sized,
    D: gx_view::derive::Buffer + ?Sized,
>(
    g: &mut G,
    d: &D,
    f: &Filter,
    fx: &mut FilterCx,
    targets: &[u32],
) {
    for (to, &v) in fx.targets.iter_mut().zip(targets) {
        // A player, or a target not chosen yet, is no object (CR 115.3): 0.
        *to = if v < SEAT_LIMIT || v == crate::exec::UNCHOSEN {
            0
        } else {
            v
        };
    }
    // CR 108.3, 115.1: a target that is a player names its seat, for a filter
    // that reads the owner it chose; every other entry names none.
    for (to, &v) in fx.target_seats.iter_mut().zip(targets) {
        *to = u8::try_from(v)
            .ok()
            .filter(|&s| u32::from(s) < SEAT_LIMIT && !gx_state::mutant::on("target-owner-unread"))
            .unwrap_or(gx_prog::filter::NO_TARGET_SEAT);
    }
    // CR 109.4, 115.1: a filter that reads the controller the target chose.
    if gx_state::mutant::on("target-controller-unread")
        && f.atoms
            .iter()
            .take(usize::from(f.atoms_n))
            .any(|a| a.kind == gx_prog::filter::atom::CONTROLLER_TARGET_PLAYER)
    {
        fx.target_seats = [gx_prog::filter::NO_TARGET_SEAT; gx_prog::filter::MAX_TARGET_REFS];
    }
    fill_controllers(g, d, f, fx);
    fill_hosts(g, f, fx);
    fill_names(g, d, f, fx);
    fill_props(g, d, f, fx);
}

/// Sets each operand that is a property of an earlier target ([`Operand::of_target`]): what that
/// object has now, or as it last existed when the resolving object moved it (CR 115.3, 608.2b,
/// 608.2h). With none chosen, or one that has left, no object passes (CR 601.2c).
///
/// [`Operand::of_target`]: gx_prog::filter::Operand::of_target
fn fill_props<G: gx_state::event::EmitStore + ?Sized, D: gx_view::derive::Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    f: &Filter,
    fx: &mut FilterCx,
) {
    for (i, o) in f.ops.iter().take(usize::from(f.ops_n)).enumerate() {
        let Some(k) = o.of_target() else {
            continue;
        };
        let t = fx.targets.get(usize::from(k)).copied().unwrap_or(0);
        let e = (t != 0).then(|| target_chars(g, d, t)).flatten();
        let n = e.map_or(gx_prog::filter::X_DEAD, |e| {
            // Engine point (CR 601.2c): wrong, the earlier target's number is taken for 0.
            if gx_state::mutant::on("target-prop-reads-zero") {
                return 0;
            }
            let least = i32::from(gx_prog::filter::X_DEAD) + 1;
            count::prop_of(&e, o.prop).clamp(least, i32::from(i16::MAX)) as i16
        });
        *(if i == 0 { &mut fx.x } else { &mut fx.x1 }) = n;
    }
}

/// Fills `fx.target_hosts` for a filter with a [`TARGET_HOST`] atom: the host
/// each live target is attached to, or the last-known one of a target that
/// left (CR 301.5, 303.4, 608.2h). An unattached target, a player and a target
/// not chosen yet leave 0.
///
/// [`TARGET_HOST`]: gx_prog::filter::atom::TARGET_HOST
fn fill_hosts<G: gx_state::event::EmitStore + ?Sized>(g: &mut G, f: &Filter, fx: &mut FilterCx) {
    if !f
        .atoms
        .iter()
        .take(usize::from(f.atoms_n))
        .any(|a| a.kind == gx_prog::filter::atom::TARGET_HOST)
    {
        return;
    }
    for (to, t) in fx.target_hosts.iter_mut().zip(fx.targets) {
        *to = 0;
        if t == 0 {
            continue;
        }
        let live = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(t)).is_some();
        *to = if live {
            crate::trigger::attached_of(g.regions().slots, t)
        } else {
            crate::act::lki::held_lki_host(g, None, t).unwrap_or(0)
        };
    }
}

/// Fills `fx.target_seats` with the controller of each target that is an object, for a
/// filter that reads it (CR 109.4, 608.2h): now, or as it last existed.
fn fill_controllers<G: gx_state::event::EmitStore + ?Sized, D: gx_view::derive::Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    f: &Filter,
    fx: &mut FilterCx,
) {
    if !f.reads_target_controller() {
        return;
    }
    let bf = gx_state::zone::battlefield(g.regions().n);
    // Of two targets "controlled by different players" one that left has no controller (see [`fill`]).
    let apart = f
        .pair_rule(false)
        .is_some_and(|a| a.kind == atom::CONTROLLER_TARGET_PLAYER);
    let bf_target = fx.target_battlefield && !apart;
    for (to, &t) in fx.target_seats.iter_mut().zip(&fx.targets) {
        if t == 0 {
            continue;
        }
        let (live, in_slot) = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(t))
            .and_then(|si| g.regions().slots.get(usize::from(si)))
            .map_or((false, None), |s| (s.zone == bf, Some(s.controller())));
        let ctl = if bf_target && !live {
            crate::act::left_types::controller_of(g, t)
        } else if let Some(e) = target_chars(g, d, t) {
            Some(e.controller())
        } else if in_slot.is_some() {
            in_slot
        } else {
            (!apart)
                .then(|| crate::act::left_types::controller_of(g, t))
                .flatten()
        };
        if let Some(v) = ctl {
            *to = v;
        }
    }
}

/// The characteristics of target `t` now, or as it last existed when the resolving
/// object moved it (CR 608.2h); `None` for one gone with no row.
fn target_chars<G: gx_state::event::EmitStore + ?Sized, D: gx_view::derive::Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    t: u32,
) -> Option<gx_state::store::d06_layers::ChEntry> {
    match gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(t)) {
        Some(si) => gx_view::chars::get(&d.view(), usize::from(si)),
        None if gx_state::mutant::on("departed-target-shares-nothing") => None,
        None => crate::act::lki::held_lki(g, None, t),
    }
}

/// Fills `fx.names` with the name ids of the targets in `fx.targets`, for a
/// filter that compares names (CR 201.2a), and `fx.sigs` with their low signature
/// words, for one that compares colours or card types (CR 105.2, 205.2a). A target the
/// resolving object moved is read as it last existed (CR 608.2h), from the row its frame
/// holds; a player, or an object gone with no row, leaves 0, which matches nothing.
/// Test-only wrong engine: a target that left has no name, colour or card type.
fn fill_names<G: gx_state::event::EmitStore + ?Sized, D: gx_view::derive::Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    f: &Filter,
    fx: &mut FilterCx,
) {
    let (names, sigs) = (
        f.reads_name() && !gx_state::mutant::on("shares-name-unread"),
        f.reads_shared() && !gx_state::mutant::on("shares-sig-unread"),
    );
    if !names && !sigs {
        return;
    }
    for (i, &t) in fx.targets.iter().enumerate() {
        let (mut name, mut sig) = (0, 0);
        if t >= SEAT_LIMIT
            && let Some(e) = target_chars(g, d, t)
        {
            (name, sig) = (e.name, u128::from_le_bytes(e.signature) as u32);
        }
        if names && let Some(n) = fx.names.get_mut(i) {
            *n = name;
        }
        if sigs && let Some(s) = fx.sigs.get_mut(i) {
            *s = sig;
        }
    }
}

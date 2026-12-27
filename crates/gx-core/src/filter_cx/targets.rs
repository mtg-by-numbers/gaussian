//! Earlier targets of the same spell or ability, read by a later target's
//! filter (CR 115.3, 601.2c, 608.2b).
//!
//! Cast, activate and trigger each write a target to the stack object (a
//! `StackWord` into its targets run) as it is chosen, before the next spec's
//! candidates are listed, so the context reads them back from there: at
//! choice, and on resolution, where the relation compares the objects chosen.

use gx_prog::filter::{Filter, FilterCx};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;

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
    // CR 108.4a, 608.2b: a card that left a graveyard since it was chosen was its owner's, and
    // its slot keeps the owner wherever the card goes. Engine point: it says nobody's.
    if f.reads_target_controller() && !gx_state::mutant::on("gone-target-shares-no-player") {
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
    for (to, &t) in fx.target_seats.iter_mut().zip(&fx.targets) {
        if t != 0
            && let Some(e) = target_chars(g, d, t)
        {
            *to = e.controller();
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

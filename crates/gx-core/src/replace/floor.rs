//! `gx-core::replace::floor`: "damage that would reduce your life total to less than N reduces it to N
//! instead" (CR 614.1, 120.3a, 120.4c), a player rule of the kind
//! [`DAMAGE_FLOOR`](kind::DAMAGE_FLOOR).
//!
//! It changes what the damage does, not the damage: the `DamageDealt` row stays whole, for lifelink,
//! commander damage and "is dealt damage" (CR 120.3f, 903.10a), and only its `LoseLife` row is less. Loss
//! and payment of life that no damage caused stay as they are. The batch is asked last, once nothing else
//! would replace a row of it: whatever makes a loss or a gain larger, the player may apply first (CR 616.1).
//!
//! Damage dealt at once is one event against one life total (CR 510.2, 120.3a): all its losses of life count,
//! and all its gains (CR 120.4d), wherever in the batch they stand. Of several floors the highest one that is
//! not above the life total holds; damage never raises a life total that is lower already. A floor of 0 is
//! that no damage takes life.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::derive::{Buffer, Program, Source, ViewId};

use super::{PullCx, ReplError, Rows};
use crate::control::player_rules;
use gx_prog::player_rule::{gate, kind};

/// The life total of `seat`.
fn life<G: EmitStore + ?Sized>(g: &mut G, seat: u8) -> i32 {
    let s = g.regions().seats.get(usize::from(seat));
    s.map_or(0, |s| s.life)
}

/// Makes the losses of life of a batch with damage, all final, what the floors of the seats let that damage
/// take; a loss of which nothing is left goes.
#[inline]
pub(super) fn settle<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    if !pcx.prog.has_player_rules() {
        return Ok(());
    }
    let mut asked = 0u8;
    let mut at = 0;
    while let Some(ev) = rows.rows().get(at).copied() {
        at += 1;
        let bit = 1u8.checked_shl(ev.seat().into()).unwrap_or(0);
        if ev.kind == K::LoseLife as u8 && asked & bit == 0 {
            asked |= bit;
            // Rows go at or behind this one alone.
            at -= usize::from(hold(g, d, pcx, rows, &ev)?);
        }
    }
    Ok(())
}

/// Holds the damage of the batch of `first`, the first loss of life of its seat, against the seat's floor.
/// Whether the row `first` itself is gone.
#[cold]
#[inline(never)]
fn hold<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    first: &Event,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let have = life(g, first.seat());
    pcx.pull(&*g, d, ViewId::Chars)?;
    let Some(floor) = of_seat(pcx.prog, g, &d.view(), (first.seat(), have)) else {
        return Ok(false);
    };
    // What the damage may take: what is above the floor, with what the batch gives the player and without
    // what it takes from them otherwise.
    let mut left = i64::from(have) - i64::from(floor);
    for e in rows.rows().iter().filter(|e| e.seat() == first.seat()) {
        // Engine point (CR 120.4d): wrong, a gain in the same event is not seen.
        if e.kind == K::GainLife as u8 && !gx_state::mutant::on("life-floor-leaves-gains-out") {
            left += i64::from(e.b);
        } else if e.kind == K::LoseLife as u8 && !of_damage(rows.rows(), e) {
            left -= i64::from(e.b);
        }
    }
    let (mut at, mut gone, mut before) = (0, false, false);
    while let Some(e) = rows.rows().get(at).copied() {
        at += 1;
        if e.kind != K::LoseLife as u8 || e.seat() != first.seat() {
            continue;
        }
        let nth = core::mem::replace(&mut before, true);
        if !of_damage(rows.rows(), &e) {
            continue;
        }
        let take = i64::from(e.b).min(left.max(0));
        // Engine point (CR 510.2): wrong, each source is held against the whole life total.
        if !gx_state::mutant::on("life-floor-for-each-source") {
            left -= take;
        }
        if take == 0 {
            at -= 1;
            rows.remove(at);
            gone |= !nth;
        } else if let Some(row) = rows.ev.get_mut(at - 1) {
            *row = e.with_b(take as u32);
        }
    }
    Ok(gone)
}

/// Engine point (CR 119.2): wrong, any loss of life stops at the floor.
#[inline]
pub(super) fn any_loss() -> bool {
    gx_state::mutant::on("life-floor-stops-any-loss")
}

/// Whether the loss `ev` is the result of a damage row of `all` (CR 120.3a).
fn of_damage(all: &[Event], ev: &Event) -> bool {
    any_loss()
        || all
            .iter()
            .any(|e| e.kind == K::DamageDealt as u8 && (e.a, e.b) == (ev.a, u32::from(ev.seat())))
}

/// The highest floor of `seat` now that is not above its life total `have` (CR 611.3a), over every total
/// when no damage takes life from it.
fn of_seat<G: EmitStore + Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    (seat, have): (u8, i32),
) -> Option<i32> {
    let mut best = None;
    player_rules::each_of(prog, g, v, (seat, kind::DAMAGE_FLOOR), |r| {
        // CR 120.3a: 0 is the floor of whom no damage makes lose life, wherever their total is.
        let at = match gate::plain(r.n) {
            // Engine point: wrong, such damage takes life down to 0.
            0 if !gx_state::mutant::on("harmless-damage-takes-life") => i32::MAX,
            n => i32::from(n),
        };
        if at <= have || at == i32::MAX {
            best = best.max(Some(at));
        }
    });
    best
}

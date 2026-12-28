//! `gx-core::replace::floor`: "damage that would reduce your life total to less than N reduces it to N
//! instead" (CR 614.1, 120.3a, 120.4c), a player rule of the kind
//! [`DAMAGE_FLOOR`](kind::DAMAGE_FLOOR).
//!
//! It changes what the damage does, not the damage: the `DamageDealt` row stays whole, for lifelink,
//! commander damage and "is dealt damage" (CR 120.3f, 903.10a), and only its `LoseLife` row is less. Loss
//! and payment of life that no damage caused stay as they are. The row is asked last, once nothing else
//! would replace it: whatever makes a loss larger, the player may apply first (CR 616.1).
//!
//! Damage dealt at once is one event against one life total (CR 510.2, 120.3a), so what the earlier rows of
//! the batch take counts. Of several floors the highest one that is not above the life total holds; damage
//! never raises a life total that is lower already.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::derive::{Buffer, Program, Source, ViewId};

use super::{PullCx, ReplError, Rows};
use crate::control::player_rules;
use gx_prog::player_rule::{gate, kind};

/// No floor is higher: `n` holds it in five bits.
const MOST: i32 = 31;

/// The life total of `seat`.
fn life<G: EmitStore + ?Sized>(g: &mut G, seat: u8) -> i32 {
    let s = g.regions().seats.get(usize::from(seat));
    s.map_or(0, |s| s.life)
}

/// Whether `ev` is a loss of life a floor could make less: near enough to the end, in a program with
/// player rules.
#[inline]
pub(super) fn may_hold<G: EmitStore + ?Sized>(g: &mut G, prog: &dyn Program, ev: &Event) -> bool {
    ev.kind == K::LoseLife as u8
        && prog.has_player_rules()
        && i64::from(life(g, ev.seat())) - i64::from(ev.b) < i64::from(MOST)
}

/// Makes the loss of life at `cursor` what the floor of its seat lets damage take; `false` when nothing is
/// left and the row is gone.
#[cold]
#[inline(never)]
pub(super) fn settle<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    cursor: usize,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let ev = *rows.ev.get(cursor).ok_or(ReplError::Staging)?;
    let done = rows.ev.get(..cursor).unwrap_or(&[]);
    // Engine point (CR 119.2): wrong, any loss of life stops at the floor.
    if !of_damage(done, &ev) && !gx_state::mutant::on("life-floor-stops-any-loss") {
        return Ok(true);
    }
    let have = life(g, ev.seat());
    pcx.pull(&*g, d, ViewId::Chars)?;
    let Some(at) = of_seat(pcx.prog, g, &d.view(), (ev.seat(), have)) else {
        return Ok(true);
    };
    let same = |e: &&Event| e.kind == ev.kind && e.batch == ev.batch && e.seat() == ev.seat();
    // Engine point (CR 510.2): wrong, each source is held against the whole life total.
    let gone = match gx_state::mutant::on("life-floor-for-each-source") {
        true => 0,
        false => done.iter().filter(same).map(|e| i64::from(e.b)).sum(),
    };
    let left = (i64::from(have) - i64::from(at) - gone).max(0);
    if i64::from(ev.b) <= left {
        return Ok(true);
    }
    if left == 0 {
        rows.remove(cursor);
        return Ok(false);
    }
    if let Some(e) = rows.ev.get_mut(cursor) {
        *e = ev.with_b(left as u32);
    }
    Ok(true)
}

/// Whether the loss `ev` is the result of a damage row of `done` (CR 120.3a).
fn of_damage(done: &[Event], ev: &Event) -> bool {
    done.iter().any(|e| {
        e.kind == K::DamageDealt as u8
            && (e.batch, e.a, e.b) == (ev.batch, ev.a, u32::from(ev.seat()))
    })
}

/// The highest floor of `seat` now that is not above its life total `have` (CR 611.3a).
fn of_seat<G: EmitStore + Source + ?Sized>(
    prog: &dyn Program,
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    (seat, have): (u8, i32),
) -> Option<i32> {
    let mut best = None;
    player_rules::each_of(prog, g, v, (seat, kind::DAMAGE_FLOOR), |r| {
        let at = i32::from(gate::plain(r.n));
        if at <= have {
            best = best.max(Some(at));
        }
    });
    best
}

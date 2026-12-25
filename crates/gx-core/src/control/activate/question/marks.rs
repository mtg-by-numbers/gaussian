//! `gx-core::control::activate::question::marks`: how often the counters on a source pay for a mana
//! ability that removes some as its cost and has no `{T}` (CR 118.3, 122.1, 601.2g, 602.2b).
//!
//! All such abilities of one source spend from the same counters, so they share one limit
//! ([`LIMIT`]). What the play's own cost removes from that source is not there for them. The limit is
//! not told where another mana ability of the source puts counters on it, or removes some and can be
//! used once.
//!
//! Design: [05-cast-resolve.md](../../../../../../docs/hld/05-cast-resolve.md), "The judge".

use gx_prog::spell::{Ability, Leg, leg};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::{Ctx, GameStore, ability_of, costs, mana_mask};
use super::{Asked, NO_LIMIT, Skip, Use, after, left};

/// The name of the limit that the counters on a source are ([`Asked::join`]).
const LIMIT: u32 = 2 << 16;

/// Whether the cost of `ab` removes counters from its source.
fn removes(ab: &Ability<'_>) -> bool {
    ab.costs.iter().any(|l| l.kind == leg::REMOVE_COUNTERS_SELF)
}

/// Notes that the play's own cost has part `l`, which removes counters from its source, `me` in `a`.
pub(super) fn own(l: &Leg, me: u32, a: &mut Asked) {
    let (n, kind) = costs::amount_kind(l.n);
    let (_, had, was) = a.unmarked;
    let kind = if had == 0 || was == kind { kind } else { 0 };
    a.unmarked = (me, had.saturating_add(n.into()), kind);
}

/// Limits `u`, a use of `ab` of the object in `slot`, to what the counters there pay for, if its cost
/// removes some without a `{T}`: the name of its limit then (else `limit`), or `None` where it is not
/// told.
pub(super) fn limit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
    ab: &Ability<'_>,
    (u, limit): (&mut Use, u32),
    a: &mut Asked,
) -> Result<Option<u32>, Skip> {
    if u.tap || !removes(ab) {
        return Ok(Some(limit));
    }
    // Engine point (wrong): nobody knows how often.
    let unread = gx_state::mutant::on("judge-counter-removal-unread");
    if unread || u.leaves || others(cx, slot)? {
        return Ok(None);
    }
    let me = 1u32 << (u.obj & 31);
    let (at, n, kind) = a.unmarked;
    // Engine point (wrong): the counters the play itself takes pay for the mana too.
    let own = at & me != 0 && !gx_state::mutant::on("judge-own-counters-pay-twice");
    let spent = if own { n } else { 0 };
    let mut legs = ab
        .costs
        .iter()
        .filter(|l| l.kind == leg::REMOVE_COUNTERS_SELF);
    // Of another kind they may be there all the same: a yes without them holds, a no does not.
    if own && !legs.all(|l| costs::amount_kind(l.n).1 == kind) {
        a.left |= left::LEG;
    }
    let (times, _) = costs::remove_reps(cx, slot, ab, spent.into());
    // 255 has a meaning of its own ([`NO_LIMIT`]), and 0 says that nothing else limits it.
    let (times, most) = (
        times.min(254) as u8,
        if u.most == 0 { NO_LIMIT } else { u.most },
    );
    // Engine point (wrong): one counter pays for any number of activations.
    let endless = gx_state::mutant::on("judge-counter-removal-endless");
    u.most = most.min(if endless { 254 } else { times });
    a.marked |= me;
    Ok(Some(LIMIT))
}

impl Asked {
    /// Whether `u` removes counters of which the play's own cost needs every one that is left: to
    /// activate it loses the payment.
    pub(in crate::control) fn owes_marks(&self, u: &Use) -> bool {
        let both = self.marked & self.unmarked.0;
        u.most == 0 && !u.tap && !u.leaves && both >> (u.obj & 31) & 1 != 0
    }
}

/// Whether a mana ability of the object in `slot` puts counters on it, or removes some
/// beside a `{T}` or the loss of that object.
fn others<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    slot: u16,
) -> Result<bool, Skip> {
    let (prog, mut want) = (cx.env.derive.prog, mana_mask(cx, slot)?);
    while want != 0 {
        let i = want.trailing_zeros() as u8;
        want &= want - 1;
        let Some(ab) = ability_of(cx.g, &*cx.d, prog, slot, i).filter(|ab| ab.mana) else {
            continue;
        };
        let once = ab.tap || costs::removes_self(&ab);
        let puts = ab.costs.iter().any(|l| l.kind == leg::ADD_COUNTERS_SELF) || after::puts(&ab);
        if puts || once && removes(&ab) {
            return Ok(true);
        }
    }
    Ok(false)
}

//! Attacks and blocks of the `heuristic` baseline (CR 508, 509).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! are tabled in [`super`].
//!
//! Attackers and blockers are posed one creature at a time (D16), so each
//! call here names one declaration or `done`.

use gx_compile::layout::types::CREATURE;
use gx_core::legal::class;
use gx_encode::view::{Act, MAX_SEATS, Named, Options, Place};
use gx_encode::{Pending, SeatView};
use gx_state::zone::status;
use gx_view::chars;

use super::rows::{Row, Rows};
use super::{Memory, first};
use crate::Ctx;

/// Combat rows the block memory covers.
const ROWS: u32 = 64;

/// The listed attacker slots the block memory covers, one bit each (the same
/// 64 as [`ROWS`]).
const SLOTS: usize = 64;

/// The damage creature `r` deals in combat: its power, or its toughness when a
/// rule says so, never below 0 (CR 510.1a, 510.1c). The engine's own read.
fn attacker_power(r: &Row) -> i32 {
    chars::combat_damage(i32::from(r.power), i32::from(r.toughness), r.by_toughness) as i32
}

/// Whether a blocker of `power` kills an attacker of `toughness` that is
/// carrying `damage` marked damage (CR 509.1, 704.5g).
fn kills_attacker(power: i32, toughness: i16, damage: u16) -> bool {
    let left = i32::from(toughness).saturating_sub(i32::from(damage));
    power > 0 && power >= left
}

/// The opponent a combat attacks: the lowest-index seat at the lowest life in
/// `lives` (indexed by relative seat, `None` a seat with no attack listed).
/// The declaration ordinal is accepted and ignored: one answer per combat,
/// the same on every declaration (CR 508.1, 119.1).
fn tied_opponent(lives: &[Option<i32>], _cx_ordinal: u32) -> Option<u8> {
    let low = lives.iter().flatten().copied().min()?;
    lives
        .iter()
        .position(|l| *l == Some(low))
        .and_then(|i| u8::try_from(i).ok())
}

/// Whether `r` is a creature on the battlefield that `seat` controls.
fn controls(r: &Row, seat: u8) -> bool {
    r.place == Place::Battlefield && r.controller == seat && r.types & CREATURE != 0
}

/// The row a name points at, if the seat lists it as an object.
fn listed(rows: &Rows<'_, '_>, n: Named) -> Option<Row> {
    match n {
        Named::Object(at) => rows.get(at),
        _ => None,
    }
}

/// Attack declaration: attack the lowest-index opponent among those at the
/// lowest life; attack with a creature when no untapped creature of that
/// opponent can block it and survive or none can block it and kill it, or
/// when the attackers' total power is lethal for that opponent (CR 508.1,
/// 119.1, 510.1a). Else `done`.
///
/// The whole board the rules read is taken once ([`Rows`]), never once per
/// option; the opponent is chosen without a draw, so every declaration in a
/// combat names the same seat.
pub(super) fn attack(v: &SeatView<'_>, p: &Pending<'_>, cx: &Ctx) -> Option<usize> {
    let pending: Pending<'_> = *p;
    let o = v.options(&pending).ok()?;
    let rows = Rows::new(v);
    let done = first(p, class::DONE);
    // One pass over the list: the life of each live seat an attack names.
    let mut lives = [None; MAX_SEATS];
    for a in o.iter() {
        let Named::Seat(r) = a.target else { continue };
        if a.class != class::ATTACK || r == 0 {
            continue;
        }
        if let Some(cell) = lives.get_mut(usize::from(r)) {
            let f = v.seat_facts(r);
            if !f.left && cell.is_none() {
                *cell = Some(f.life);
            }
        }
    }
    let Some(t) = tied_opponent(&lives, cx.ordinal) else {
        return done;
    };
    let low = v.seat_facts(t).life;
    // The power already declared plus the power still listed at `t`.
    let declared: i32 = rows
        .iter()
        .filter(|r| controls(r, 0) && r.status & status::ATTACKING != 0)
        .map(|r| attacker_power(&r))
        .sum();
    let offered: i32 = o
        .iter()
        .filter(|a| a.class == class::ATTACK && a.target == Named::Seat(t))
        .map(|a| listed(&rows, a.subject).map_or(0, |r| attacker_power(&r)))
        .sum();
    let lethal = declared + offered >= low;
    let pick = o.iter().position(|a| {
        a.class == class::ATTACK
            && a.target == Named::Seat(t)
            && (lethal || listed(&rows, a.subject).is_some_and(|b| safe(&rows, b, t)))
    });
    pick.or(done)
}

/// Whether attacker `a` is safe from seat `t`: it deals damage, and no
/// untapped creature of `t` could block it and survive, or none could block
/// it and kill it (CR 509.1, 510.1a, 704.5g, 120.3).
pub(super) fn safe(rows: &Rows<'_, '_>, a: Row, t: u8) -> bool {
    let p = attacker_power(&a);
    if p == 0 {
        return false;
    }
    let blockers = || {
        rows.iter().filter(move |b| {
            controls(b, t) && b.status & (status::TAPPED | status::PHASED_OUT) == 0
        })
    };
    !blockers().any(|b| i32::from(b.toughness) > p)
        || !blockers().any(|b| kills_attacker(attacker_power(&b), a.toughness, a.damage))
}

/// The damage still unblocked: the sum of `powers` over the slots that are
/// not `blocked` (CR 509.1).
fn unblocked(powers: &[i32], blocked: &[bool]) -> i32 {
    powers
        .iter()
        .zip(blocked)
        .filter(|(_, done)| !**done)
        .map(|(p, _)| *p)
        .sum()
}

/// Whether a decision leaves the `DeclareBlockers` decision, so the block
/// memory is empty again (CR 500.8, 509.1).
pub(super) fn row_resets(kind_is_block: bool) -> bool {
    !kind_is_block
}

/// Whether blocker `blk` lives through the damage attacker `atk` deals it:
/// its toughness less its marked damage, against a power never below 0
/// (CR 510.1a, 704.5g).
fn survives(blk: Row, atk: Row) -> bool {
    i32::from(blk.toughness).saturating_sub(i32::from(blk.damage)) > attacker_power(&atk)
}

/// Whether block option `a` kills its own attacker and survives it
/// (CR 509.1, 510.1a, 704.5g). False when either creature is unlisted.
fn kills(rows: &Rows<'_, '_>, a: &Act) -> bool {
    let (Some(blk), Some(atk)) = (listed(rows, a.subject), listed(rows, a.attacker)) else {
        return false;
    };
    survives(blk, atk) && kills_attacker(attacker_power(&blk), atk.toughness, atk.damage)
}

/// The lethal chump block: among open options, the attacker with the greatest
/// power (ties: first listed), and for that attacker the blocker with the
/// least power (ties: first listed).
fn chump(rows: &Rows<'_, '_>, o: &Options<'_, '_>, open: impl Fn(&Act) -> bool) -> Option<usize> {
    let power = |n: Named| listed(rows, n).map_or(0, |r| attacker_power(&r));
    let mut target: Option<(i32, i32)> = None;
    for a in o.iter().filter(|a| open(a)) {
        let ap = power(a.attacker);
        if target.is_none_or(|(p, _)| ap > p) {
            target = Some((ap, a.value));
        }
    }
    let (_, row) = target?;
    let mut best: Option<(i32, usize)> = None;
    for (i, a) in o
        .iter()
        .enumerate()
        .filter(|(_, a)| open(a) && a.value == row)
    {
        let w = power(a.subject);
        if best.is_none_or(|(x, _)| w < x) {
            best = Some((w, i));
        }
    }
    best.map(|(_, i)| i)
}

/// Block declaration (CR 509.1, 120.3, 119.1): block with a creature that
/// survives and kills the attacker the option names; otherwise, only while
/// the damage still unblocked is lethal, block the biggest open attacker with
/// the weakest blocker for it. Else `done`.
///
/// Blocks are judged against the attacker each option names; the unblocked
/// damage is the distinct attackers named by the open rows, minus the ones
/// this seat has already blocked this combat.
pub(super) fn block(m: &mut Memory, v: &SeatView<'_>, p: &Pending<'_>, _cx: &Ctx) -> Option<usize> {
    let pending: Pending<'_> = *p;
    let o = v.options(&pending).ok()?;
    let rows = Rows::new(v);
    let row_of = |a: &Act| u32::try_from(a.value).ok().filter(|&r| r < ROWS);
    let open =
        |a: &Act| a.class == class::BLOCK && row_of(a).is_some_and(|r| m.blocked >> r & 1 == 0);
    // The attacking force, in one pass: one power per distinct attacker the
    // open rows name, and the slots this seat has already blocked.
    let mut powers = [0i32; SLOTS];
    let mut blocked = [false; SLOTS];
    for a in o.iter().filter(|a| open(a)) {
        let Named::Object(at) = a.attacker else {
            continue;
        };
        let Some(slot) = powers.get_mut(usize::from(at)) else {
            continue;
        };
        *slot = listed(&rows, a.attacker).map_or(0, |r| attacker_power(&r));
        blocked[usize::from(at)] = m.blocked_atk >> at & 1 == 1;
    }
    let lethal = unblocked(&powers, &blocked) >= v.seat_facts(0).life;
    let pick = o
        .iter()
        .position(|a| open(&a) && kills(&rows, &a))
        .or_else(|| lethal.then(|| chump(&rows, &o, open)).flatten());
    match pick {
        Some(i) => {
            if let Some(a) = o.get(i) {
                if let Some(r) = row_of(&a) {
                    m.blocked |= 1 << r;
                }
                if let Named::Object(at) = a.attacker
                    && let Some(bit) = 1u64.checked_shl(u32::from(at))
                {
                    m.blocked_atk |= bit;
                }
            }
            Some(i)
        }
        None => first(p, class::DONE),
    }
}

#[cfg(test)]
mod tests {
    use super::{attacker_power, kills_attacker, row_resets, tied_opponent, unblocked};
    use crate::heuristic::rows::Row;
    use gx_encode::view::Place;

    /// A battlefield creature of `power` and `toughness`.
    fn row(power: i16, toughness: i16, by_toughness: bool) -> Row {
        Row {
            place: Place::Battlefield,
            controller: 0,
            status: 0,
            damage: 0,
            types: 0,
            power,
            toughness,
            by_toughness,
        }
    }

    /// CR 510.1c: a creature under the rule deals its toughness, so a 0/5 is
    /// 5 damage; one without the rule still deals its power.
    #[test]
    fn a_toughness_creature_deals_its_toughness() {
        assert_eq!(
            attacker_power(&row(0, 5, true)),
            5,
            "a 0/5 under the rule deals 5 (CR 510.1c)"
        );
        assert_eq!(
            attacker_power(&row(0, 5, false)),
            0,
            "a 0/5 without it deals 0 (CR 510.1a)"
        );
    }

    /// CR 509.1: the unblocked sum counts every distinct attacker the open
    /// rows name, not as many as there are rows (or eight).
    #[test]
    fn nine_attackers_are_all_counted() {
        let powers = [2; 9];
        assert_eq!(
            unblocked(&powers, &[false; 9]),
            18,
            "nine attackers of power 2 leave 18 damage unblocked (CR 509.1)"
        );
    }

    /// CR 509.1: an attacker this seat has already blocked is out of the sum.
    #[test]
    fn a_blocked_attacker_is_out_of_the_sum() {
        let powers = [2, 3];
        assert_eq!(
            unblocked(&powers, &[false, true]),
            2,
            "only the unblocked attacker's power counts (CR 509.1)"
        );
    }

    /// CR 500.8: the block memory is the combat's, so a new combat (which
    /// poses a `DeclareAttackers` decision first) starts with none of it.
    #[test]
    fn leaving_the_block_decision_empties_the_memory() {
        assert!(
            !row_resets(true),
            "a second block decision in the same combat keeps the rows (CR 509.1)"
        );
        assert!(
            row_resets(false),
            "a DeclareAttackers decision empties the block memory (CR 500.8)"
        );
    }

    /// CR 510.1a: negative power deals 0 damage, so the lethal sum counts 0.
    #[test]
    fn negative_power_deals_no_damage() {
        assert_eq!(
            attacker_power(&row(-2, 3, false)),
            0,
            "a creature with -2 power deals 0 damage (CR 510.1a)"
        );
    }

    /// CR 704.5g: marked damage counts, so a 2-power blocker kills a 2/3 that
    /// already carries one damage.
    #[test]
    fn marked_damage_makes_a_blocker_lethal() {
        assert!(
            kills_attacker(2, 3, 1),
            "2 damage is lethal on a 3-toughness attacker carrying 1 marked damage (CR 704.5g)"
        );
    }

    /// CR 508.1: a combat names one opponent, the same on every declaration.
    #[test]
    fn one_opponent_per_combat_whatever_the_ordinal() {
        let lives = [None, Some(9), Some(9), Some(14)];
        assert_eq!(
            tied_opponent(&lives, 3),
            Some(1),
            "the lowest-index tied opponent (CR 508.1)"
        );
        assert_eq!(
            tied_opponent(&lives, 4),
            Some(1),
            "the same opponent on the next declaration (CR 508.1)"
        );
    }
}

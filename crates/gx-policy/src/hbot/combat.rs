//! The combat frame of `hbot` (HB5): the combat math the attacker stage
//! ([`super::attack`]) and the blocker stage ([`super::block`]) share.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! are gorge's block simulation and the commander clock
//! (`bots/botpolicy/combat.go` `blockCombat`, `killBlockCost`, `canBlockLike`
//! and `closesClock`), written here once over the creature-only census
//! [`super::board::Creature`].
//!
//! | Rule | Answer | Reason | CR |
//! |---|---|---|---|
//! | damage | a creature's power, never below zero | a negative power deals no damage | 510.1a |
//! | marking | toughness less marked damage | damage accumulates until the cleanup step clears it | 119.6 |
//! | block legality | untapped, phased in, and flying only against flying or reach | the engine's `CanBlock`, approximated the way gorge's `canBlockLike` does | 509.1b, 702.9b |
//! | first strike | first and double strikers deal in an earlier step; a creature killed then deals nothing in the regular step | the earlier step is a separate damage step | 702.7, 510.4 |
//! | double strike | a double striker deals in both steps | it has first strike and also deals in the regular step | 702.4 |
//! | deathtouch | any damage from a deathtouch source is lethal | deathtouch marks lethal damage with any amount | 702.2b |
//! | indestructible | lethal damage and deathtouch do not destroy it | indestructible ignores destroy and lethal damage | 702.12b |
//! | trample | the power past every blocker's remaining toughness reaches the defender | trample assigns excess damage to the player | 702.19b |
//! | commander clock | a commander's power plus its tally against a seat reaching 21 | a seat loses at 21 commander damage from one commander | 903.10a |
//!
//! A block list is simulated as gorge's `blockCombat` does: the attacker
//! assigns lethal damage to each blocker in order and the last absorbs the
//! rest, then every blocker alive in that step deals its power back. Gorge's
//! block-risk read models damage this way because it only asks who dies; a
//! real declaration's assignment order is the attacker's, which the walk
//! cannot see anyway. Double strike is honoured here (gorge's in-walk block
//! read drops it): the brief's block risk names it, and a double striker
//! that kills its blocker in the first-strike step does not take the hit
//! back.
//!
//! The commander clock reads [`gx_encode::view::SeatFacts::commander_damage`],
//! the largest tally one commander has against that seat (CR 903.10a). The
//! seat view does not say which commander dealt it, so where one seat has two
//! commanders the clock compares against the larger tally; these decks give
//! every seat one commander, where the two are the same number.

use gx_encode::view::SeatFacts;
use gx_encode::{Pending, SeatView};
use gx_state::zone::status;
use gx_view::chars::{self, kw};

use super::Memory;
use super::board::{Board, Creature};

/// The commander damage a seat loses at (CR 903.10a).
pub(super) const COMMANDER_LOSS: i32 = 21;

/// The blocker rows a damage simulation covers (the board's creature cap).
const BLOCKERS: usize = 64;

/// Whether `c` has every keyword in `mask` (CR 702, `gx_view::chars::has`).
pub(super) fn has(c: &Creature, mask: u64) -> bool {
    c.keywords & mask == mask
}

/// Whether `c` has any keyword in `mask`.
pub(super) fn has_any(c: &Creature, mask: u64) -> bool {
    c.keywords & mask != 0
}

/// The damage a creature deals: its power, or its toughness when a rule says
/// so, never below zero (CR 510.1a, 510.1c). The engine's own read.
pub(super) fn power(c: &Creature) -> i32 {
    chars::combat_damage(i32::from(c.power), i32::from(c.toughness), c.by_toughness) as i32
}

/// How much more damage `c` can take: its toughness less marked damage
/// (CR 119.6, 704.5g).
pub(super) fn rem_tough(c: &Creature) -> i32 {
    i32::from(c.toughness) - i32::from(c.damage)
}

/// Gorge's `pt()`: power plus toughness, the proxy for what a creature is
/// worth. Deliberately crude; only a trade's cost is read from it.
pub(super) fn worth(c: &Creature) -> i32 {
    i32::from(c.power) + i32::from(c.toughness)
}

/// Whether `b` can block `a`: untapped and phased in (CR 509.1b), and a
/// flying attacker needs a flying or reach blocker (CR 702.9b).
pub(super) fn can_block(a: &Creature, b: &Creature) -> bool {
    if b.status & (status::TAPPED | status::PHASED_OUT) != 0 {
        return false;
    }
    !has(a, kw::FLYING) || has_any(b, kw::FLYING | kw::REACH)
}

/// Whether `c` is struck down: damage at least its remaining toughness, or
/// deathtouch, unless it is indestructible (CR 702.2b, 702.12b, 704.5g).
fn destroyed(c: &Creature, taken: i32, deathtouched: bool) -> bool {
    !has(c, kw::INDESTRUCTIBLE) && (deathtouched || taken >= rem_tough(c))
}

/// One damage-assignment round: `power` dealt to the live blockers in order,
/// every one before the last capped at what it still needs, the last live one
/// absorbing the rest. Returns the damage each took, plus deathtouch marks.
fn assign(
    power: i32,
    block: &[Creature],
    taken: &mut [i32; BLOCKERS],
    dead: &[bool; BLOCKERS],
    dt: &mut [bool; BLOCKERS],
    deathtouch: bool,
) {
    let n = block.len().min(BLOCKERS);
    let last = (0..n).rev().find(|&i| !dead[i]);
    let mut left = power;
    for i in 0..n {
        if left <= 0 {
            break;
        }
        if dead[i] {
            continue;
        }
        let need = (rem_tough(&block[i]) - taken[i]).max(0);
        let give = if Some(i) == last || left <= need {
            left
        } else {
            need
        };
        if give > 0 {
            taken[i] = taken[i].saturating_add(give);
            if deathtouch {
                dt[i] = true;
            }
        }
        left -= give;
    }
}

/// The engine's combat-damage model for attacker `a` against an ordered block
/// list (CR 510.1, 510.2, 702.2, 702.4, 702.7, 702.12, 702.19): whether `a`
/// dies, and a mask of the blockers that die, bits by position in `block`.
///
/// First and double strikers deal in the first-strike step; a creature killed
/// in that step deals nothing in the regular one (CR 510.4). Double strikers
/// deal in both. Deathtouch marks any damage lethal, indestructible ignores
/// both, and the attacker's excess damage is the caller's business
/// ([`trample_overflow`]).
#[allow(clippy::needless_range_loop)] // the index is the damage array's key
pub(super) fn block_combat(a: &Creature, block: &[Creature]) -> (bool, u64) {
    let n = block.len().min(BLOCKERS);
    let block = &block[..n];
    let mut taken = [0i32; BLOCKERS];
    let mut dt = [false; BLOCKERS];
    let mut dead_fs = [false; BLOCKERS];
    let mut a_taken = 0i32;
    let mut a_dt = false;
    let a_ds = has(a, kw::DOUBLE_STRIKE);
    let a_fs = has(a, kw::FIRST_STRIKE) || a_ds;
    let a_deathtouch = has(a, kw::DEATHTOUCH);
    let any_fs = a_fs
        || block
            .iter()
            .any(|b| has_any(b, kw::FIRST_STRIKE | kw::DOUBLE_STRIKE));
    let a_dead = |a_taken: i32, a_dt: bool| destroyed(a, a_taken, a_dt);
    let dead_now = |i: usize, taken: &[i32; BLOCKERS], dt: &[bool; BLOCKERS]| {
        destroyed(&block[i], taken[i], dt[i])
    };
    // A creature's hit-back, from the blockers that deal in this step.
    let hit = |i: usize, a_taken: &mut i32, a_dt: &mut bool| {
        if power(&block[i]) > 0 {
            *a_taken = a_taken.saturating_add(power(&block[i]));
            if has(&block[i], kw::DEATHTOUCH) {
                *a_dt = true;
            }
        }
    };
    if any_fs {
        if a_fs {
            assign(power(a), block, &mut taken, &dead_fs, &mut dt, a_deathtouch);
        }
        for i in 0..n {
            if has_any(&block[i], kw::FIRST_STRIKE | kw::DOUBLE_STRIKE) {
                hit(i, &mut a_taken, &mut a_dt);
            }
        }
        if a_dead(a_taken, a_dt) {
            let mut mask = 0u64;
            for i in 0..n {
                if dead_now(i, &taken, &dt) {
                    mask |= 1 << i;
                }
            }
            return (true, mask);
        }
        for i in 0..n {
            dead_fs[i] = dead_now(i, &taken, &dt);
        }
        // The regular step: the attacker (unless a first striker already
        // dealt) and every blocker still alive and not held to the first
        // step.
        if !a_fs || a_ds {
            assign(power(a), block, &mut taken, &dead_fs, &mut dt, a_deathtouch);
        }
        for i in 0..n {
            if dead_fs[i] || has(&block[i], kw::FIRST_STRIKE) && !has(&block[i], kw::DOUBLE_STRIKE)
            {
                continue;
            }
            hit(i, &mut a_taken, &mut a_dt);
        }
    } else {
        assign(power(a), block, &mut taken, &dead_fs, &mut dt, a_deathtouch);
        for i in 0..n {
            hit(i, &mut a_taken, &mut a_dt);
        }
    }
    let mut mask = 0u64;
    for i in 0..n {
        if dead_now(i, &taken, &dt) {
            mask |= 1 << i;
        }
    }
    (a_dead(a_taken, a_dt), mask)
}

/// Whether `blocker` kills `attacker` in a lone block (CR 509.1, 510.1a,
/// 704.5g, 702.7). The block rules read [`block_combat`] directly, for its
/// death mask as well as this bit.
#[allow(dead_code)]
pub(super) fn kills(blocker: &Creature, attacker: &Creature) -> bool {
    block_combat(attacker, core::slice::from_ref(blocker)).0
}

/// The power trample carries past a block list (CR 702.19b): the attacker's
/// power past the remaining toughness of every blocker, zero without trample.
/// HB6's chump-block bookkeeping reads it.
pub(super) fn trample_overflow(a: &Creature, block: &[Creature]) -> i32 {
    if !has_any(a, kw::TRAMPLE) {
        return 0;
    }
    let need: i32 = block.iter().map(|b| rem_tough(b).max(0)).sum();
    (power(a) - need).max(0)
}

/// The cheapest of two costs.
fn cheaper(best: Option<i32>, cost: i32) -> Option<i32> {
    Some(best.map_or(cost, |b| b.min(cost)))
}

/// The defender's creatures that may block `a`, by position.
fn legal_blockers(def: &[Creature], a: &Creature) -> ([usize; BLOCKERS], usize) {
    let mut can = [0usize; BLOCKERS];
    let mut n = 0usize;
    for (i, b) in def.iter().enumerate() {
        if n < BLOCKERS && can_block(a, b) {
            can[n] = i;
            n += 1;
        }
    }
    (can, n)
}

/// A lone blocker that kills `a` and dies. Menace makes a lone block illegal
/// (CR 702.110b).
fn lone_cost(can: &[usize], def: &[Creature], a: &Creature) -> Option<i32> {
    if has(a, kw::MENACE) {
        return None;
    }
    let mut best = None;
    for &i in can {
        let (a_dead, mask) = block_combat(a, core::slice::from_ref(&def[i]));
        if a_dead && mask & 1 != 0 {
            best = cheaper(best, worth(&def[i]));
        }
    }
    best
}

/// Order the legal blockers cheapest first, then by position, so the prefix
/// the defender leads with is deterministic.
fn sort_cheapest(can: &mut [usize], def: &[Creature]) {
    for k in 1..can.len() {
        let mut j = k;
        while j > 0 {
            let (x, y) = (can[j - 1], can[j]);
            let (wx, wy) = (worth(&def[x]), worth(&def[y]));
            if wx < wy || (wx == wy && x <= y) {
                break;
            }
            can.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// The cheapest cheapest-first prefix that kills `a`, or `None`. The whole
/// scan is kept only when a first or double striker can end the fight early
/// (CR 702.7, 702.4); otherwise the first killing prefix is the cheapest.
fn prefix_cost(can: &mut [usize], def: &[Creature], a: &Creature) -> Option<i32> {
    let menace = has(a, kw::MENACE);
    let first_strike = has_any(a, kw::FIRST_STRIKE | kw::DOUBLE_STRIKE)
        || can
            .iter()
            .any(|&i| has_any(&def[i], kw::FIRST_STRIKE | kw::DOUBLE_STRIKE));
    let mut team = [Creature::default(); BLOCKERS];
    let mut sum = 0i32;
    let mut best = None;
    for k in 1..=can.len() {
        sum = sum.saturating_add(power(&def[can[k - 1]]));
        if (menace && k < 2) || sum < rem_tough(a) {
            continue;
        }
        for j in 0..k {
            team[j] = def[can[j]];
        }
        let (a_dead, mask) = block_combat(a, &team[..k]);
        if !a_dead {
            continue;
        }
        let mut cost = 0i32;
        for (j, &b) in can[..k].iter().enumerate() {
            if mask & (1 << j) != 0 {
                cost = cost.saturating_add(worth(&def[b]));
            }
        }
        best = cheaper(best, cost);
        if !first_strike {
            break;
        }
    }
    best
}

/// The defender's cheapest block that kills `a`, as the summed worth of the
/// creatures it loses, or `None` when no legal block kills it
/// (gorge's `killBlockCost`). A lone blocker that trades is simulated first;
/// then cheapest-first prefixes of every legal blocker whose power reaches
/// the attacker's remaining toughness.
pub(super) fn kill_block_cost(def: &[Creature], a: &Creature) -> Option<i32> {
    let (mut can, n) = legal_blockers(def, a);
    if n == 0 {
        return None;
    }
    let lone = lone_cost(&can[..n], def, a);
    sort_cheapest(&mut can[..n], def);
    match (lone, prefix_cost(&mut can[..n], def, a)) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (x, y) => x.or(y),
    }
}

/// Whether an unblocked swing from commander `c` takes `defender` to the 21
/// commander damage it loses at (CR 903.10a).
pub(super) fn closes_clock(c: &Creature, defender: &SeatFacts) -> bool {
    c.commander
        && power(c) > 0
        && i32::from(defender.commander_damage).saturating_add(power(c)) >= COMMANDER_LOSS
}

/// The listed attacker the attacker stage picks, or `None` when no rule
/// answers.
pub(super) fn choose(
    v: &SeatView<'_>,
    p: &Pending<'_>,
    b: &Board,
    m: &mut Memory,
) -> Option<usize> {
    super::attack::choose(v, p, b, m)
}

#[cfg(test)]
mod tests {
    use super::{COMMANDER_LOSS, block_combat, kills, power, rem_tough, trample_overflow};
    use crate::hbot::board::Creature;
    use gx_view::chars::kw;

    /// A creature with the given power, toughness and keywords.
    fn cre(power: i16, toughness: i16, keywords: u64) -> Creature {
        Creature {
            power,
            toughness,
            keywords,
            ..Creature::default()
        }
    }

    /// CR 510.1c: a 0/5 under the rule deals 5, and kills a 3/5 blocker.
    #[test]
    fn a_toughness_creature_deals_its_toughness() {
        let a = Creature {
            by_toughness: true,
            ..cre(0, 5, 0)
        };
        assert_eq!(power(&a), 5, "a 0/5 under the rule deals 5 (CR 510.1c)");
        assert_eq!(power(&cre(0, 5, 0)), 0, "a 0/5 without it deals 0");
        let (dead, _) = block_combat(&cre(1, 5, 0), core::slice::from_ref(&a));
        assert!(dead, "5 damage kills a 1/5 attacker (CR 510.1c)");
    }

    /// CR 510.1a: negative power deals no damage, so a 0/5 blocker is unhurt
    /// by a -2/2 attacker.
    #[test]
    fn negative_power_deals_nothing() {
        let a = cre(-2, 2, 0);
        let b = cre(0, 5, 0);
        let (dead, mask) = block_combat(&a, core::slice::from_ref(&b));
        assert!(!dead && mask == 0, "no damage is dealt (CR 510.1a)");
        assert_eq!(rem_tough(&b), 5);
    }

    /// CR 702.7: a first-strike blocker kills a 2/2 before it deals its own
    /// damage, so the block both kills and survives.
    #[test]
    fn first_strike_kills_before_the_hit_back() {
        let atk = cre(2, 2, 0);
        let blk = cre(2, 2, kw::FIRST_STRIKE);
        assert!(kills(&blk, &atk), "the first striker kills it (CR 702.7)");
        let (dead, mask) = block_combat(&atk, core::slice::from_ref(&blk));
        assert!(dead, "the attacker dies");
        assert_eq!(mask, 0, "the blocker never took the hit back");
    }

    /// CR 702.2b: one deathtouch damage kills a 5/5.
    #[test]
    fn deathtouch_kills_with_one_damage() {
        let atk = cre(1, 1, kw::DEATHTOUCH);
        let blk = cre(0, 5, 0);
        let (dead, mask) = block_combat(&atk, core::slice::from_ref(&blk));
        assert!(!dead, "the 0-power blocker deals nothing back");
        assert_eq!(mask, 1, "the deathtouch attacker kills it (CR 702.2b)");
    }

    /// CR 702.12b: an indestructible blocker is not destroyed by lethal
    /// damage.
    #[test]
    fn indestructible_survives_lethal_damage() {
        let atk = cre(5, 5, 0);
        let blk = cre(0, 1, kw::INDESTRUCTIBLE);
        let (dead, mask) = block_combat(&atk, core::slice::from_ref(&blk));
        assert!(!dead, "the 5/5 kills no attacker");
        assert_eq!(mask, 0, "the indestructible blocker lives (CR 702.12b)");
    }

    /// CR 702.19b: a trampling 5/5 past a 2/2 carries 3 to the player.
    #[test]
    fn trample_carries_the_excess() {
        let atk = cre(5, 5, kw::TRAMPLE);
        let blk = cre(2, 2, 0);
        assert_eq!(trample_overflow(&atk, core::slice::from_ref(&blk)), 3);
        let plain = cre(5, 5, 0);
        assert_eq!(trample_overflow(&plain, core::slice::from_ref(&blk)), 0);
    }

    /// CR 903.10a: the clock is the tally plus this swing against 21, and a
    /// creature that is not a commander never closes it.
    #[test]
    fn the_commander_clock_reads_the_tally() {
        use gx_encode::view::SeatFacts;
        let cmdr = Creature {
            power: 5,
            toughness: 5,
            commander: true,
            ..Creature::default()
        };
        let mut f = SeatFacts {
            commander_damage: 16,
            ..SeatFacts::default()
        };
        assert!(
            super::closes_clock(&cmdr, &f),
            "16 + 5 reaches {COMMANDER_LOSS} (CR 903.10a)"
        );
        f.commander_damage = 15;
        assert!(!super::closes_clock(&cmdr, &f), "15 + 5 is 20");
        let plain = cre(5, 5, 0);
        f.commander_damage = 20;
        assert!(!super::closes_clock(&plain, &f), "not a commander");
    }
}

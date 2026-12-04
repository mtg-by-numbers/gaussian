//! The combat math the `hbot_attack.rs` rules restate: damage assignment,
//! the block simulation, deathtouch, first and double strike, indestructible
//! and the cheapest killing block. A test support module, never compiled into
//! `gx-policy`.

use gx_state::zone::status;
use gx_view::chars::kw;

/// The creatures one board list holds.
pub(crate) const CREATURES: usize = 64;

/// One battlefield creature, read from the view.
#[derive(Clone, Copy, Default)]
pub(crate) struct Cre {
    pub(crate) at: u16,
    pub(crate) controller: u8,
    pub(crate) status: u16,
    pub(crate) power: i16,
    pub(crate) toughness: i16,
    pub(crate) damage: u16,
    pub(crate) keywords: u64,
    pub(crate) commander: bool,
}

// ---- the combat math, restated from the rules ----------------------------

pub(crate) fn power(c: &Cre) -> i32 {
    i32::from(c.power).max(0)
}

pub(crate) fn rem_tough(c: &Cre) -> i32 {
    i32::from(c.toughness) - i32::from(c.damage)
}

pub(crate) fn worth(c: &Cre) -> i32 {
    i32::from(c.power) + i32::from(c.toughness)
}

pub(crate) fn has(c: &Cre, mask: u64) -> bool {
    c.keywords & mask == mask
}

pub(crate) fn can_block(a: &Cre, b: &Cre) -> bool {
    b.status & (status::TAPPED | status::PHASED_OUT) == 0
        && (!has(a, kw::FLYING) || b.keywords & (kw::FLYING | kw::REACH) != 0)
}

pub(crate) fn destroyed(c: &Cre, taken: i32, dt: bool) -> bool {
    !has(c, kw::INDESTRUCTIBLE) && (dt || taken >= rem_tough(c))
}

pub(crate) fn assign(
    p: i32,
    block: &[Cre],
    taken: &mut [i32; CREATURES],
    dead: &[bool; CREATURES],
    dt: &mut [bool; CREATURES],
    deathtouch: bool,
) {
    let n = block.len().min(CREATURES);
    let last = (0..n).rev().find(|&i| !dead[i]);
    let mut left = p;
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
            taken[i] += give;
            if deathtouch {
                dt[i] = true;
            }
        }
        left -= give;
    }
}

/// Whether `a` dies and which blockers die (bits by position), CR 510.1,
/// 510.2, 702.2, 702.4, 702.7, 702.12.
#[allow(clippy::needless_range_loop)] // the index is the damage array's key
pub(crate) fn block_combat(a: &Cre, block: &[Cre]) -> (bool, u64) {
    let n = block.len().min(CREATURES);
    let block = &block[..n];
    let mut taken = [0i32; CREATURES];
    let mut dt = [false; CREATURES];
    let mut dead_fs = [false; CREATURES];
    let (mut a_taken, mut a_dt) = (0i32, false);
    let a_ds = has(a, kw::DOUBLE_STRIKE);
    let a_fs = has(a, kw::FIRST_STRIKE) || a_ds;
    let any_fs = a_fs
        || block
            .iter()
            .any(|b| b.keywords & (kw::FIRST_STRIKE | kw::DOUBLE_STRIKE) != 0);
    let a_dead = |taken: i32, dt: bool| destroyed(a, taken, dt);
    let live = |i: usize, taken: &[i32; CREATURES], dt: &[bool; CREATURES]| {
        !destroyed(&block[i], taken[i], dt[i])
    };
    let hit = |i: usize, taken: &mut i32, dt: &mut bool| {
        if power(&block[i]) > 0 {
            *taken += power(&block[i]);
            if has(&block[i], kw::DEATHTOUCH) {
                *dt = true;
            }
        }
    };
    if any_fs {
        if a_fs {
            assign(
                power(a),
                block,
                &mut taken,
                &dead_fs,
                &mut dt,
                has(a, kw::DEATHTOUCH),
            );
        }
        for i in 0..n {
            if block[i].keywords & (kw::FIRST_STRIKE | kw::DOUBLE_STRIKE) != 0 {
                hit(i, &mut a_taken, &mut a_dt);
            }
        }
        if a_dead(a_taken, a_dt) {
            let mut mask = 0u64;
            for i in 0..n {
                if !live(i, &taken, &dt) {
                    mask |= 1 << i;
                }
            }
            return (true, mask);
        }
        for i in 0..n {
            dead_fs[i] = !live(i, &taken, &dt);
        }
        if !a_fs || a_ds {
            assign(
                power(a),
                block,
                &mut taken,
                &dead_fs,
                &mut dt,
                has(a, kw::DEATHTOUCH),
            );
        }
        for i in 0..n {
            if dead_fs[i]
                || (has(&block[i], kw::FIRST_STRIKE) && !has(&block[i], kw::DOUBLE_STRIKE))
            {
                continue;
            }
            hit(i, &mut a_taken, &mut a_dt);
        }
    } else {
        assign(
            power(a),
            block,
            &mut taken,
            &dead_fs,
            &mut dt,
            has(a, kw::DEATHTOUCH),
        );
        for i in 0..n {
            hit(i, &mut a_taken, &mut a_dt);
        }
    }
    let mut mask = 0u64;
    for i in 0..n {
        if !live(i, &taken, &dt) {
            mask |= 1 << i;
        }
    }
    (a_dead(a_taken, a_dt), mask)
}

/// The defender's cheapest block that kills `a`, or `None` (AR3).
pub(crate) fn kill_block_cost(def: &[Cre], a: &Cre) -> Option<i32> {
    let mut can = [0usize; CREATURES];
    let mut n = 0;
    for (i, b) in def.iter().enumerate() {
        if can_block(a, b) && n < CREATURES {
            can[n] = i;
            n += 1;
        }
    }
    if n == 0 {
        return None;
    }
    let menace = has(a, kw::MENACE);
    let mut best: Option<i32> = None;
    let mut consider = |c: i32| best = Some(best.map_or(c, |b: i32| b.min(c)));
    if !menace {
        for &i in &can[..n] {
            let (dead, mask) = block_combat(a, core::slice::from_ref(&def[i]));
            if dead && mask & 1 != 0 {
                consider(worth(&def[i]));
            }
        }
    }
    for k in 1..n {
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
    let first_strike = a.keywords & (kw::FIRST_STRIKE | kw::DOUBLE_STRIKE) != 0
        || can[..n]
            .iter()
            .any(|&i| def[i].keywords & (kw::FIRST_STRIKE | kw::DOUBLE_STRIKE) != 0);
    let mut team = [Cre::default(); CREATURES];
    let mut sum = 0i32;
    for k in 1..=n {
        let i = can[k - 1];
        sum += power(&def[i]);
        if (menace && k < 2) || sum < rem_tough(a) {
            continue;
        }
        for j in 0..k {
            team[j] = def[can[j]];
        }
        let (dead, mask) = block_combat(a, &team[..k]);
        if !dead {
            continue;
        }
        let mut cost = 0i32;
        for (j, &b) in can[..k].iter().enumerate() {
            if mask & (1 << j) != 0 {
                cost += worth(&def[b]);
            }
        }
        consider(cost);
        if !first_strike {
            break;
        }
    }
    best
}

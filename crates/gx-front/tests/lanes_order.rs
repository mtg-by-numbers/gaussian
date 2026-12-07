//! The lane registry (`lower/lanes.rs`) is generated from the files under `lanes/` and
//! `lanes/ORDER` (tools/gen/lanes.py): lanes are asked in `ALL` order and the first answer
//! wins, so the order is semantic and a new lane must not move an old one.

gx_alloc::install!();

use gx_front::lower::cache::LOWER_SOURCES;
use gx_front::lower::lanes::ALL;

/// The lanes in the order they were asked when the registry was hand-kept (frozen once).
const TODAY: &str = "\
    m1_l17 m1_l19 m1_l21 m1_l22 m1_l25 m1_r7 m1_s1 m1_s4 m1_s5 m1_s7 m1_s10 m1_s11 m1_t2 \
    m1_t3 m1_t4 m1_t5 m1_t7 m1_t8 m1_t10 m1_t12 m1_t13 m1_t14b m1_t15 m1_t16 m1_counters \
    m1_state m1_thisway m1_z4 m1_z6 m1_z8 m1_movetarget m1_z9 m1_z10 m1_z12 m1_z13 m1_z14 \
    core_link core_word core_copy core_trig core_value m1p_impulse m1p_look m1p_reveal \
    m1p_permit m1p_raid m1p_history sb_draws m1p_copytok m1p_created m1p_dmgrepl \
    m1p_zonerepl m1p_loyalty m1p_combat m1p_counters m1p_kw m1p_fight m1p_addcost \
    m1p_costred m1p_mana m1p_subject m1p_targets m1p_delayed m1p_small m1p_count m1p_choose \
    m1p_yard sb_colour sb_ctype sb_trig sb_delayed m1p_behold sb_counts sb_remove sb_split";

/// The text of `lanes/<name>` in the hashed lowering sources.
fn source(name: &str) -> &'static str {
    LOWER_SOURCES
        .iter()
        .find(|(n, _)| *n == name)
        .map_or("", |s| s.1)
}

fn names() -> Vec<&'static str> {
    ALL.iter().map(|l| l.name).collect()
}

/// `ALL` is `ORDER`, then every other file directly under `lanes/` by name.
#[test]
fn all_is_order_then_the_rest_by_name() {
    let mut want: Vec<&str> = source("lanes/ORDER")
        .lines()
        .filter(|l| !l.is_empty())
        .collect();
    let mut rest: Vec<&str> = LOWER_SOURCES
        .iter()
        .filter_map(|(n, _)| n.strip_prefix("lanes/")?.strip_suffix(".rs"))
        .filter(|n| !n.contains('/') && !want.contains(n))
        .collect();
    rest.sort_unstable();
    want.extend(rest);
    assert_eq!(names(), want);
}

/// ORDER is frozen: a new lane adds only its file and is asked after these.
#[test]
fn the_frozen_lanes_keep_today_s_order() {
    let today: Vec<&str> = TODAY.split_whitespace().collect();
    assert_eq!(&names()[..today.len()], &today[..]);
    assert_eq!(
        source("lanes/ORDER").split_whitespace().collect::<Vec<_>>(),
        today
    );
}

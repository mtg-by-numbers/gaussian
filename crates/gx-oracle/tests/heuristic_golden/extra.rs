//! Additional mulligan, priority, choose, and misc golden vector cases.

use gx_oracle::canon::{
    PermFacts, REF_NONE, act, created_ref, dealt_ref, kind, owner_flag, pack, seat_ref, step,
    view_types,
};

use super::cases::{HeuristicCase, case, mull_opening_view, sorted};
use super::extra_combat::push_extra_combat_cases;
use super::view::{base_view, bf_row, cf};

const SEED: u64 = 0x2a;

pub fn push_extra_cases(out: &mut Vec<HeuristicCase>) {
    extra_mulligan(out);
    extra_priority_main(out);
    extra_priority_other(out);
    push_extra_combat_cases(out);
    extra_choose_and_misc(out);
}

fn extra_mulligan(out: &mut Vec<HeuristicCase>) {
    use view_types as ty;

    let keep = pack(act::KEEP, 0, 0, 0, 0);
    let mull = pack(act::MULLIGAN, 0, 0, 0, 0);

    // 6 lands, 0 mulligans -> MULLIGAN.
    let mut m6 = mull_opening_view();
    m6.hand = (17..23)
        .map(|r| cf(r, 0, ty::LAND))
        .chain([cf(23, 3, ty::CREATURE)])
        .collect();
    out.push(case(
        "mull-six-lands",
        SEED,
        kind::MULLIGAN,
        0,
        sorted(vec![keep, mull]),
        m6,
    ));

    // Seat 1 answering, 2 lands -> KEEP.
    let mut m2 = mull_opening_view();
    m2.seat = 1;
    m2.proj.priority = 1;
    m2.hand = vec![
        cf(dealt_ref(1, 1), 0, ty::LAND),
        cf(dealt_ref(1, 2), 0, ty::LAND),
        cf(dealt_ref(1, 3), 2, ty::CREATURE),
        cf(dealt_ref(1, 4), 3, ty::SORCERY),
        cf(dealt_ref(1, 5), 4, ty::ARTIFACT),
        cf(dealt_ref(1, 6), 5, ty::ENCHANTMENT),
        cf(dealt_ref(1, 7), 1, ty::INSTANT),
    ];
    out.push(case(
        "mull-two-lands-seat1",
        SEED,
        kind::MULLIGAN,
        0,
        sorted(vec![keep, mull]),
        m2,
    ));

    // Seat 2 answering, 5 lands -> KEEP.
    let mut m5 = mull_opening_view();
    m5.seat = 2;
    m5.proj.priority = 2;
    m5.hand = (1..=5)
        .map(|p| cf(dealt_ref(2, p), 0, ty::LAND))
        .chain([
            cf(dealt_ref(2, 6), 2, ty::CREATURE),
            cf(dealt_ref(2, 7), 4, ty::SORCERY),
        ])
        .collect();
    out.push(case(
        "mull-five-lands-seat2",
        SEED,
        kind::MULLIGAN,
        0,
        sorted(vec![keep, mull]),
        m5,
    ));
}

fn extra_priority_main(out: &mut Vec<HeuristicCase>) {
    use view_types as ty;

    let pass = pack(act::PASS, 0, 0, 0, 0);

    // Postcombat main casts highest-mv non-instant and ignores ACTIVATE.
    let mut post = base_view();
    post.proj.step = step::POSTCOMBAT_MAIN;
    post.hand = vec![
        cf(17, 2, ty::CREATURE),
        cf(18, 5, ty::ARTIFACT),
        cf(19, 7, ty::INSTANT),
    ];
    out.push(case(
        "prio-postcombat-cast",
        SEED,
        kind::PRIORITY,
        0,
        sorted(vec![
            pass,
            pack(act::CAST, 17, 0, 0, owner_flag(Some(0))),
            pack(act::CAST, 18, 0, 0, owner_flag(Some(0))),
            pack(act::CAST, 19, 0, 0, owner_flag(Some(0))),
            pack(act::ACTIVATE, 20, 0, 0, owner_flag(Some(0))),
        ]),
        post,
    ));

    // Main phase with only ACTIVATE -> PASS (never ACTIVATE).
    out.push(case(
        "prio-never-activate",
        SEED,
        kind::PRIORITY,
        0,
        sorted(vec![
            pass,
            pack(act::ACTIVATE, 20, 0, 0, owner_flag(Some(0))),
            pack(act::ACTIVATE, 21, 0, 1, owner_flag(Some(0))),
        ]),
        base_view(),
    ));

    // Created ref cast with no facts -> fact (0, 0), lacks INSTANT -> casts on main.
    out.push(case(
        "prio-created-no-facts",
        SEED,
        kind::PRIORITY,
        0,
        sorted(vec![
            pass,
            pack(act::CAST, created_ref(4), 0, 0, owner_flag(Some(0))),
        ]),
        base_view(),
    ));
}

fn extra_priority_other(out: &mut Vec<HeuristicCase>) {
    use view_types as ty;

    let pass = pack(act::PASS, 0, 0, 0, 0);

    // Own end step passes even with an instant.
    let mut own_end = base_view();
    own_end.proj.step = step::END;
    own_end.hand = vec![cf(18, 3, ty::INSTANT)];
    out.push(case(
        "prio-own-end-pass",
        SEED,
        kind::PRIORITY,
        0,
        sorted(vec![pass, pack(act::CAST, 18, 0, 0, owner_flag(Some(0)))]),
        own_end,
    ));

    // Opponent main phase passes even with an instant.
    let mut opp_main = base_view();
    opp_main.proj.active = 1;
    opp_main.hand = vec![cf(18, 3, ty::INSTANT)];
    out.push(case(
        "prio-opp-main-pass",
        SEED,
        kind::PRIORITY,
        0,
        sorted(vec![pass, pack(act::CAST, 18, 0, 0, owner_flag(Some(0)))]),
        opp_main,
    ));

    // Opponent end step passes when only non-instant is castable.
    let mut opp_end_ni = base_view();
    opp_end_ni.proj.step = step::END;
    opp_end_ni.proj.active = 1;
    opp_end_ni.hand = vec![cf(17, 4, ty::CREATURE)];
    out.push(case(
        "prio-opp-end-noninstant",
        SEED,
        kind::PRIORITY,
        0,
        sorted(vec![pass, pack(act::CAST, 17, 0, 0, owner_flag(Some(0)))]),
        opp_end_ni,
    ));

    // Seat 3 answering on opponent's end step, tie between two mv-3 instants -> lowest index.
    let mut seat3_end = base_view();
    seat3_end.seat = 3;
    seat3_end.proj.priority = 3;
    seat3_end.proj.active = 0;
    seat3_end.proj.step = step::END;
    let r1 = dealt_ref(3, 1);
    let r2 = dealt_ref(3, 2);
    seat3_end.hand = vec![cf(r1, 3, ty::INSTANT), cf(r2, 3, ty::INSTANT)];
    out.push(case(
        "prio-seat3-opp-end-tie",
        SEED,
        kind::PRIORITY,
        0,
        sorted(vec![
            pass,
            pack(act::CAST, r1, 0, 0, owner_flag(Some(3))),
            pack(act::CAST, r2, 0, 0, owner_flag(Some(3))),
        ]),
        seat3_end,
    ));
}

fn extra_choose_and_misc(out: &mut Vec<HeuristicCase>) {
    use view_types as ty;

    // CHOOSE skips dead opponent seat, self seat, and non-creature artifact -> picks opp creature.
    let mut ch_skip = base_view();
    ch_skip.proj.seats[1].life = 5;
    ch_skip.proj.seats[1].lost = 1;
    ch_skip.add_row(
        bf_row(150, 1, 0, 0),
        PermFacts {
            power: 0,
            toughness: 0,
            types: ty::ARTIFACT,
            keywords: 0,
            status: 0,
            combat: REF_NONE,
        },
    );
    ch_skip.add_cre(280, 2, 3, 3);
    out.push(case(
        "choose-dead-seat-and-noncreature",
        SEED,
        kind::CHOOSE,
        0x3000_1200_0000_0001,
        sorted(vec![
            pack(act::TARGET, 0, seat_ref(0), 0, 0),
            pack(act::TARGET, 0, seat_ref(1), 0, 0),
            pack(act::TARGET, 0, 150, 0, owner_flag(Some(1))),
            pack(act::TARGET, 0, 280, 0, owner_flag(Some(2))),
        ]),
        ch_skip,
    ));

    // CHOOSE with only self seat and non-creature permanent -> no rule matches -> 0.
    let mut ch_none = base_view();
    ch_none.add_row(
        bf_row(150, 1, 0, 0),
        PermFacts {
            power: 0,
            toughness: 0,
            types: ty::ENCHANTMENT,
            keywords: 0,
            status: 0,
            combat: REF_NONE,
        },
    );
    out.push(case(
        "choose-no-match-fallback",
        SEED,
        kind::CHOOSE,
        0,
        sorted(vec![
            pack(act::TARGET, 0, seat_ref(0), 0, 0),
            pack(act::TARGET, 0, 150, 0, owner_flag(Some(1))),
        ]),
        ch_none,
    ));

    // ORDER always answers 0.
    out.push(case(
        "order-always-zero",
        SEED,
        kind::ORDER,
        0,
        sorted(vec![
            pack(act::ORDER, 20, 0, 0, owner_flag(Some(0))),
            pack(act::ORDER, 21, 0, 0, owner_flag(Some(0))),
            pack(act::ORDER, 21, 0, 1, owner_flag(Some(0))),
        ]),
        base_view(),
    ));

    // Empty options always answers 0.
    out.push(case(
        "empty-options",
        SEED,
        kind::PRIORITY,
        0,
        vec![],
        base_view(),
    ));

    // Unknown decision kind answers 0.
    out.push(case(
        "unknown-kind-zero",
        SEED,
        99,
        0,
        sorted(vec![pack(act::YES, 0, 0, 0, 0), pack(act::NO, 0, 0, 0, 0)]),
        base_view(),
    ));
}

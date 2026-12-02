//! Additional attack and block golden vector cases for `heuristic.tsv`.

use gx_oracle::canon::{
    PermFacts, act, dealt_ref, kind, owner_flag, pack, seat_ref, step, view_kw, view_status,
};

use crate::cases::{HeuristicCase, case, sorted};
use crate::view::{OwnedView, base_view, bf_row, cre_perm, pick, std_seat};

const SEED: u64 = 0x2a;

pub fn push_extra_combat_cases(out: &mut Vec<HeuristicCase>) {
    extra_attack_keywords(out);
    extra_attack_misc(out);
    extra_block(out);
}

fn atk_opts(c: u16, seats: &[u8]) -> Vec<u64> {
    let mut v: Vec<u64> = seats
        .iter()
        .map(|&s| pack(act::ATTACK, c, seat_ref(s), 0, 0))
        .collect();
    v.push(pack(act::NO_ATTACK, c, 0, 0, 0));
    sorted(v)
}

fn atk_base() -> OwnedView {
    let mut v = base_view();
    v.proj.turn = 5;
    v.proj.step = step::DECLARE_ATTACKERS;
    v.set_lives(&[40, 30, 20, 25]);
    v
}

fn extra_attack_keywords(out: &mut Vec<HeuristicCase>) {
    use view_kw as kw;
    use view_status as st;

    let opts = atk_opts(20, &[1, 2, 3]);

    // Flying attacker ignores ground 4/4 -> safe -> ATTACK.
    let mut fly_safe = atk_base();
    fly_safe.add_row(
        bf_row(20, 0, 0, 0),
        PermFacts {
            keywords: kw::FLYING,
            ..cre_perm(2, 2)
        },
    );
    fly_safe.add_cre(280, 2, 4, 4);
    out.push(case(
        "atk-flying-safe",
        SEED,
        kind::ATTACK,
        0,
        opts.clone(),
        fly_safe,
    ));

    // Flying attacker stopped by REACH 4/4 -> unsafe -> NO_ATTACK.
    let mut fly_reach = atk_base();
    fly_reach.add_row(
        bf_row(20, 0, 0, 0),
        PermFacts {
            keywords: kw::FLYING,
            ..cre_perm(2, 2)
        },
    );
    fly_reach.add_row(
        bf_row(280, 2, 0, 0),
        PermFacts {
            keywords: kw::REACH,
            ..cre_perm(4, 4)
        },
    );
    out.push(case(
        "atk-flying-vs-reach",
        SEED,
        kind::ATTACK,
        0,
        opts.clone(),
        fly_reach,
    ));

    // Flying attacker stopped by FLYING 4/4 -> unsafe -> NO_ATTACK.
    let mut fly_fly = atk_base();
    fly_fly.add_row(
        bf_row(20, 0, 0, 0),
        PermFacts {
            keywords: kw::FLYING,
            ..cre_perm(2, 2)
        },
    );
    fly_fly.add_row(
        bf_row(280, 2, 0, 0),
        PermFacts {
            keywords: kw::FLYING,
            ..cre_perm(4, 4)
        },
    );
    out.push(case(
        "atk-flying-vs-flying",
        SEED,
        kind::ATTACK,
        0,
        opts.clone(),
        fly_fly,
    ));

    // Deathtouch 1/1 attacks safely into 4/4.
    let mut dt_atk = atk_base();
    dt_atk.add_row(
        bf_row(20, 0, 0, 0),
        PermFacts {
            keywords: kw::DEATHTOUCH,
            ..cre_perm(1, 1)
        },
    );
    dt_atk.add_cre(280, 2, 4, 4);
    out.push(case(
        "atk-deathtouch-attacker",
        SEED,
        kind::ATTACK,
        0,
        opts.clone(),
        dt_atk,
    ));

    // Blocker 1/6 with DEATHTOUCH survives 5/5 and kills it -> NO_ATTACK.
    let mut dt_blk = atk_base();
    dt_blk.add_cre(20, 0, 5, 5);
    dt_blk.add_row(
        bf_row(280, 2, 0, 0),
        PermFacts {
            keywords: kw::DEATHTOUCH,
            ..cre_perm(1, 6)
        },
    );
    out.push(case(
        "atk-deathtouch-blocker",
        SEED,
        kind::ATTACK,
        0,
        opts.clone(),
        dt_blk,
    ));

    // Friendly DEFENDER 5/5 does not count toward lethal -> NO_ATTACK.
    let mut def = atk_base();
    def.set_lives(&[40, 30, 6, 25]);
    def.add_cre(20, 0, 2, 2);
    def.add_row(
        bf_row(21, 0, 0, 0),
        PermFacts {
            keywords: kw::DEFENDER,
            ..cre_perm(5, 5)
        },
    );
    def.add_cre(280, 2, 4, 4);
    out.push(case(
        "atk-defender-not-lethal",
        SEED,
        kind::ATTACK,
        0,
        opts.clone(),
        def,
    ));

    // Friendly SICK + HASTE 4/4 counts toward lethal (2 + 4 >= 6) -> ATTACK.
    let mut haste = atk_base();
    haste.set_lives(&[40, 30, 6, 25]);
    haste.add_cre(20, 0, 2, 2);
    haste.add_row(
        bf_row(21, 0, 0, 0),
        PermFacts {
            keywords: kw::HASTE,
            status: st::SICK,
            ..cre_perm(4, 4)
        },
    );
    haste.add_cre(280, 2, 4, 4);
    out.push(case(
        "atk-haste-sick-lethal",
        SEED,
        kind::ATTACK,
        0,
        opts,
        haste,
    ));
}

fn extra_attack_misc(out: &mut Vec<HeuristicCase>) {
    let opts = atk_opts(20, &[1, 2, 3]);

    // Zero-power creature does not attack even into an open board.
    let mut z = atk_base();
    z.add_cre(20, 0, 0, 4);
    out.push(case(
        "atk-zero-power",
        SEED,
        kind::ATTACK,
        0,
        opts.clone(),
        z,
    ));

    // Damage on blocker lowers rt (4/4 with 1 damage -> rt 3), so 3/3 trades -> ATTACK.
    let mut dmg = atk_base();
    dmg.add_cre(20, 0, 3, 3);
    dmg.add_row(bf_row(280, 2, 0, 1), cre_perm(4, 4));
    out.push(case(
        "atk-damage-lowers-rt",
        SEED,
        kind::ATTACK,
        0,
        opts.clone(),
        dmg,
    ));

    // Tapped 4/4 blocker is ignored -> safe -> ATTACK.
    let mut tap = atk_base();
    tap.add_cre(20, 0, 2, 2);
    tap.add_row(bf_row(280, 2, 1, 0), cre_perm(4, 4));
    out.push(case(
        "atk-tapped-blocker-ignored",
        SEED,
        kind::ATTACK,
        0,
        opts.clone(),
        tap,
    ));

    // Dead opponent with lowest life is skipped in focus selection.
    let mut dead = atk_base();
    dead.set_lives(&[40, 5, 20, 25]);
    dead.proj.seats[1].lost = 1;
    dead.add_cre(20, 0, 3, 3);
    out.push(case(
        "atk-dead-lowest-life-skipped",
        SEED,
        kind::ATTACK,
        0,
        opts,
        dead,
    ));

    // 8-seat focus draw: seat 2 answering, seats 0, 4, 5, 7 tied at 15 (seat 6 dead at 10).
    let mut eight = base_view();
    eight.seat = 2;
    eight.proj.turn = 7;
    eight.proj.step = step::DECLARE_ATTACKERS;
    eight.proj.active = 2;
    eight.proj.priority = 2;
    eight.proj.seats = (0..8).map(|_| std_seat(30, 5, 90, 8)).collect();
    for (s, life) in [
        (0, 15),
        (1, 22),
        (2, 12),
        (3, 28),
        (4, 15),
        (5, 15),
        (6, 10),
        (7, 15),
    ] {
        eight.proj.seats[s].life = life;
    }
    eight.proj.seats[6].lost = 1;
    let c2 = dealt_ref(2, 4);
    eight.add_cre(c2, 2, 3, 3);
    out.push(case(
        "atk-eight-seat-focus",
        0x1234_5678_9abc_def0,
        kind::ATTACK,
        0,
        atk_opts(c2, &[0, 1, 3, 4, 5, 6, 7]),
        eight,
    ));
}

fn blk_base() -> OwnedView {
    let mut v = base_view();
    v.proj.turn = 6;
    v.proj.step = step::DECLARE_BLOCKERS;
    v.proj.active = 1;
    v
}

fn extra_block(out: &mut Vec<HeuristicCase>) {
    use view_kw as kw;
    use view_status as st;

    let blk_20 = sorted(vec![
        pack(act::BLOCK, 20, 150, 0, owner_flag(Some(0))),
        pack(act::NO_BLOCK, 20, 0, 0, owner_flag(Some(0))),
    ]);

    // Blocker 1/4 with DEATHTOUCH survives 3/3 and kills it -> BLOCK.
    let mut blk_dt = blk_base();
    blk_dt.add_row(
        bf_row(20, 0, 0, 0),
        PermFacts {
            keywords: kw::DEATHTOUCH,
            ..cre_perm(1, 4)
        },
    );
    blk_dt.add_row(
        bf_row(150, 1, 1, 0),
        PermFacts {
            status: st::ATTACKING,
            combat: 0,
            ..cre_perm(3, 3)
        },
    );
    out.push(case(
        "blk-deathtouch-blocker",
        SEED,
        kind::BLOCK,
        0,
        blk_20.clone(),
        blk_dt,
    ));

    // Attacker 1/1 with DEATHTOUCH kills 5/5 blocker -> NO_BLOCK.
    let mut atk_dt = blk_base();
    atk_dt.add_cre(20, 0, 5, 5);
    atk_dt.add_row(
        bf_row(150, 1, 1, 0),
        PermFacts {
            keywords: kw::DEATHTOUCH,
            status: st::ATTACKING,
            combat: 0,
            ..cre_perm(1, 1)
        },
    );
    out.push(case(
        "blk-deathtouch-attacker",
        SEED,
        kind::BLOCK,
        0,
        blk_20.clone(),
        atk_dt,
    ));

    // Blocker 3/3 with 1 damage (rt 2) does not survive 2/2 -> NO_BLOCK.
    let mut blk_dmg = blk_base();
    blk_dmg.add_row(bf_row(20, 0, 0, 1), cre_perm(3, 3));
    blk_dmg.add_row(
        bf_row(150, 1, 1, 0),
        PermFacts {
            status: st::ATTACKING,
            combat: 0,
            ..cre_perm(2, 2)
        },
    );
    out.push(case(
        "blk-damage-lowers-rt",
        SEED,
        kind::BLOCK,
        0,
        blk_20,
        blk_dmg,
    ));

    // Incoming excludes attackers already in declared -> 3 < life 5 -> NO_BLOCK.
    let mut blk_dec = blk_base();
    blk_dec.proj.seats[0].life = 5;
    blk_dec.add_cre(20, 0, 1, 1);
    blk_dec.add_cre(21, 0, 1, 1);
    blk_dec.add_row(
        bf_row(150, 1, 1, 0),
        PermFacts {
            status: st::ATTACKING,
            combat: 0,
            ..cre_perm(4, 4)
        },
    );
    blk_dec.add_row(
        bf_row(151, 1, 1, 0),
        PermFacts {
            status: st::ATTACKING,
            combat: 0,
            ..cre_perm(3, 3)
        },
    );
    blk_dec.declared = vec![pick(20, 150)];
    out.push(case(
        "blk-chump-skips-declared",
        SEED,
        kind::BLOCK,
        0,
        sorted(vec![
            pack(act::BLOCK, 21, 150, 0, owner_flag(Some(0))),
            pack(act::BLOCK, 21, 151, 0, owner_flag(Some(0))),
            pack(act::NO_BLOCK, 21, 0, 0, owner_flag(Some(0))),
        ]),
        blk_dec,
    ));

    // Seat 1 answering, lethal incoming (3 + 5 >= 5) -> chump-blocks highest power (5/5).
    let mut blk_s1 = base_view();
    blk_s1.seat = 1;
    blk_s1.proj.turn = 6;
    blk_s1.proj.step = step::DECLARE_BLOCKERS;
    blk_s1.proj.active = 2;
    blk_s1.proj.priority = 1;
    blk_s1.proj.seats[1].life = 5;
    let b1 = dealt_ref(1, 4);
    let a1 = dealt_ref(2, 4);
    let a2 = dealt_ref(2, 5);
    blk_s1.add_cre(b1, 1, 1, 1);
    blk_s1.add_row(
        bf_row(a1, 2, 1, 0),
        PermFacts {
            status: st::ATTACKING,
            combat: 1,
            ..cre_perm(3, 3)
        },
    );
    blk_s1.add_row(
        bf_row(a2, 2, 1, 0),
        PermFacts {
            status: st::ATTACKING,
            combat: 1,
            ..cre_perm(5, 5)
        },
    );
    out.push(case(
        "blk-chump-highest-power-seat1",
        SEED,
        kind::BLOCK,
        0,
        sorted(vec![
            pack(act::BLOCK, b1, a1, 0, owner_flag(Some(1))),
            pack(act::BLOCK, b1, a2, 0, owner_flag(Some(1))),
            pack(act::NO_BLOCK, b1, 0, 0, owner_flag(Some(1))),
        ]),
        blk_s1,
    ));
}

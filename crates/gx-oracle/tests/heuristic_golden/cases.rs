//! Worked golden vector cases (H1–H18) and TSV formatter for `heuristic.tsv`.

use std::fmt::Write as _;

use gx_oracle::canon::{
    PermFacts, canon_heuristic, kind, sort_options, step, view_kw, view_status, view_types,
};
use gx_oracle::trace::parse_options_into;

use crate::extra::push_extra_cases;
use crate::view::{OwnedView, base_view, bf_row, cf, cre_perm, pick, std_seat};

const SEED: u64 = 0x2a;

pub struct HeuristicCase {
    pub name: &'static str,
    pub seed: u64,
    pub kind: u8,
    pub purpose: u64,
    pub options: Vec<u64>,
    pub view: OwnedView,
}

fn parse_opts(raw: &str) -> Vec<u64> {
    let mut buf = [0u64; 32];
    let n = parse_options_into(raw, &mut buf).expect("valid options");
    buf[..n].to_vec()
}

pub fn sorted(mut opts: Vec<u64>) -> Vec<u64> {
    sort_options(&mut opts);
    opts
}

pub fn case(
    name: &'static str,
    seed: u64,
    dec_kind: u8,
    purpose: u64,
    options: Vec<u64>,
    view: OwnedView,
) -> HeuristicCase {
    HeuristicCase {
        name,
        seed,
        kind: dec_kind,
        purpose,
        options,
        view,
    }
}

pub fn mull_opening_view() -> OwnedView {
    let mut v = base_view();
    v.proj.turn = 0;
    v.proj.step = step::UNTAP;
    v.proj.seats = (0..4).map(|_| std_seat(40, 7, 92, 4)).collect();
    v
}

fn worked_mull_and_prio(out: &mut Vec<HeuristicCase>) {
    use view_types as ty;

    let mull_opts = "0100000000000000,0200000000000000";

    // H1: 3 lands -> KEEP.
    let mut h1 = mull_opening_view();
    h1.hand = vec![
        cf(17, 0, ty::LAND),
        cf(18, 0, ty::LAND),
        cf(19, 0, ty::LAND),
        cf(20, 2, ty::CREATURE),
        cf(21, 3, ty::SORCERY),
        cf(22, 1, ty::INSTANT),
        cf(23, 5, ty::CREATURE),
    ];
    out.push(case(
        "H1",
        SEED,
        kind::MULLIGAN,
        0,
        parse_opts(mull_opts),
        h1,
    ));

    // H2: 1 land, 0 mulligans -> MULLIGAN. H3: H2 with mulligans 1 -> KEEP.
    let mut h2 = mull_opening_view();
    h2.hand = vec![
        cf(17, 0, ty::LAND),
        cf(18, 4, ty::CREATURE),
        cf(19, 6, ty::CREATURE),
        cf(20, 2, ty::CREATURE),
        cf(21, 3, ty::SORCERY),
        cf(22, 1, ty::INSTANT),
        cf(23, 5, ty::CREATURE),
    ];
    let mut h3 = h2.clone();
    h3.mulligans = 1;
    out.push(case(
        "H2",
        SEED,
        kind::MULLIGAN,
        0,
        parse_opts(mull_opts),
        h2,
    ));
    out.push(case(
        "H3",
        SEED,
        kind::MULLIGAN,
        0,
        parse_opts(mull_opts),
        h3,
    ));

    // H4: main phase land beats spells.
    let mut h4 = base_view();
    h4.hand = vec![
        cf(17, 2, ty::CREATURE),
        cf(19, 4, ty::SORCERY),
        cf(20, 0, ty::LAND),
    ];
    out.push(case(
        "H4",
        SEED,
        kind::PRIORITY,
        0,
        parse_opts("0000000000000000,1000140000000001,3000110000000001,3000130000000001"),
        h4,
    ));

    // H5: castable commander ties sorcery at mv 4, skips instant mv 6.
    let mut h5 = base_view();
    h5.proj.command = vec![16];
    h5.hand = vec![
        cf(17, 2, ty::CREATURE),
        cf(18, 6, ty::INSTANT),
        cf(19, 4, ty::SORCERY),
    ];
    h5.castable = vec![cf(16, 4, ty::CREATURE)];
    out.push(case(
        "H5",
        SEED,
        kind::PRIORITY,
        0,
        parse_opts(
            "0000000000000000,3000100000000001,3000110000000001,3000120000000001,3000130000000001",
        ),
        h5,
    ));

    // H6: opponent end step casts highest-mv instant.
    let mut h6 = base_view();
    h6.proj.step = step::END;
    h6.proj.active = 2;
    h6.hand = vec![
        cf(17, 2, ty::CREATURE),
        cf(18, 6, ty::INSTANT),
        cf(21, 1, ty::INSTANT),
    ];
    out.push(case(
        "H6",
        SEED,
        kind::PRIORITY,
        0,
        parse_opts("0000000000000000,3000120000000001,3000150000000001"),
        h6,
    ));

    // H7: non-empty stack always passes.
    let mut h7 = base_view();
    h7.proj.stack = vec![150];
    h7.hand = vec![cf(18, 6, ty::INSTANT)];
    out.push(case(
        "H7",
        SEED,
        kind::PRIORITY,
        0,
        parse_opts("0000000000000000,3000120000000001"),
        h7,
    ));
}

fn worked_attack_and_block(out: &mut Vec<HeuristicCase>) {
    use view_kw as kw;
    use view_status as st;

    let atk_opts = "7000140001000000,7000140002000000,7000140003000000,7100140000000000";

    // H8: attack focus tiebreak (seats 2 and 3 at 25 -> draw picks 3), safe attack.
    let mut h8 = base_view();
    h8.proj.turn = 5;
    h8.proj.step = step::DECLARE_ATTACKERS;
    h8.set_lives(&[40, 30, 25, 25]);
    h8.add_cre(20, 0, 3, 3);
    h8.add_cre(280, 2, 2, 2);
    h8.add_cre(410, 3, 1, 1);
    out.push(case("H8", SEED, kind::ATTACK, 0, parse_opts(atk_opts), h8));

    // H9: unsafe attack into 4/4 -> NO_ATTACK.
    let mut h9 = base_view();
    h9.proj.turn = 5;
    h9.proj.step = step::DECLARE_ATTACKERS;
    h9.set_lives(&[40, 30, 20, 25]);
    h9.add_cre(20, 0, 3, 3);
    h9.add_cre(280, 2, 4, 4);
    h9.add_cre(410, 3, 1, 1);
    out.push(case("H9", SEED, kind::ATTACK, 0, parse_opts(atk_opts), h9));

    // H10: lethal attack overrides unsafe 4/4 (sick 2/2 excluded, 3+1 >= 3).
    let mut h10 = base_view();
    h10.proj.turn = 5;
    h10.proj.step = step::DECLARE_ATTACKERS;
    h10.set_lives(&[40, 30, 3, 25]);
    h10.add_cre(20, 0, 3, 3);
    h10.add_row(
        bf_row(21, 0, 0, 0),
        PermFacts {
            status: st::SICK,
            ..cre_perm(2, 2)
        },
    );
    h10.add_cre(22, 0, 1, 1);
    h10.add_cre(280, 2, 4, 4);
    out.push(case(
        "H10",
        SEED,
        kind::ATTACK,
        0,
        parse_opts(atk_opts),
        h10,
    ));

    // H11: profitable block (3/3 eats 2/2, avoids 5/5).
    let mut h11 = base_view();
    h11.proj.turn = 6;
    h11.proj.step = step::DECLARE_BLOCKERS;
    h11.proj.active = 1;
    h11.add_cre(20, 0, 3, 3);
    h11.add_row(
        bf_row(150, 1, 1, 0),
        PermFacts {
            status: st::ATTACKING,
            combat: 0,
            ..cre_perm(5, 5)
        },
    );
    h11.add_row(
        bf_row(151, 1, 1, 0),
        PermFacts {
            status: st::ATTACKING,
            combat: 0,
            ..cre_perm(2, 2)
        },
    );
    out.push(case(
        "H11",
        SEED,
        kind::BLOCK,
        0,
        parse_opts("8000140096000001,8000140097000001,f000000000000000"),
        h11,
    ));

    // H12: chump block lethal incoming.
    let mut h12 = base_view();
    h12.proj.turn = 6;
    h12.proj.step = step::DECLARE_BLOCKERS;
    h12.proj.active = 1;
    h12.proj.seats[0].life = 4;
    h12.add_cre(20, 0, 1, 1);
    h12.add_row(
        bf_row(150, 1, 1, 0),
        PermFacts {
            status: st::ATTACKING,
            combat: 0,
            ..cre_perm(5, 5)
        },
    );
    out.push(case(
        "H12",
        SEED,
        kind::BLOCK,
        0,
        parse_opts("8000140096000001,f000000000000000"),
        h12,
    ));

    // H13: skip attacker already in declared.
    let mut h13 = base_view();
    h13.proj.turn = 6;
    h13.proj.step = step::DECLARE_BLOCKERS;
    h13.proj.active = 1;
    h13.add_cre(20, 0, 3, 3);
    h13.add_cre(21, 0, 3, 3);
    h13.add_row(
        bf_row(150, 1, 1, 0),
        PermFacts {
            status: st::ATTACKING,
            combat: 0,
            ..cre_perm(2, 2)
        },
    );
    h13.declared = vec![pick(20, 150)];
    out.push(case(
        "H13",
        SEED,
        kind::BLOCK,
        0,
        parse_opts("8000150096000001,f000000000000000"),
        h13,
    ));

    // H14: skip attacker with MENACE.
    let mut h14 = base_view();
    h14.proj.turn = 6;
    h14.proj.step = step::DECLARE_BLOCKERS;
    h14.proj.active = 1;
    h14.add_cre(20, 0, 3, 3);
    h14.add_row(
        bf_row(150, 1, 1, 0),
        PermFacts {
            keywords: kw::MENACE,
            status: st::ATTACKING,
            combat: 0,
            ..cre_perm(2, 2)
        },
    );
    out.push(case(
        "H14",
        SEED,
        kind::BLOCK,
        0,
        parse_opts("8000140096000001,f000000000000000"),
        h14,
    ));
}

fn worked_choose(out: &mut Vec<HeuristicCase>) {
    // H15: target lowest-life live opponent seat.
    let mut h15 = base_view();
    h15.set_lives(&[40, 30, 20, 25]);
    out.push(case(
        "H15",
        SEED,
        kind::CHOOSE,
        0,
        parse_opts("9000000000000000,9000000001000000,9000000002000000,9000000003000000"),
        h15,
    ));

    // H16: target highest-power opponent creature.
    let mut h16 = base_view();
    h16.add_cre(20, 0, 2, 2);
    h16.add_cre(150, 1, 3, 3);
    h16.add_cre(280, 2, 5, 1);
    out.push(case(
        "H16",
        SEED,
        kind::CHOOSE,
        0,
        parse_opts("9000000014000001,9000000096000002,9000000118000003"),
        h16,
    ));

    // H17: target highest-power own creature when no opponent creature listed.
    let mut h17 = base_view();
    h17.add_cre(20, 0, 2, 2);
    h17.add_cre(21, 0, 4, 4);
    out.push(case(
        "H17",
        SEED,
        kind::CHOOSE,
        0,
        parse_opts("9000000014000001,9000000015000001"),
        h17,
    ));

    // H18: non-TARGET choose -> 0.
    out.push(case(
        "H18",
        SEED,
        kind::CHOOSE,
        0,
        parse_opts("a000000000000000,a100000000000000"),
        base_view(),
    ));
}

pub fn cases() -> Vec<HeuristicCase> {
    let mut out = Vec::new();
    worked_mull_and_prio(&mut out);
    worked_attack_and_block(&mut out);
    worked_choose(&mut out);
    push_extra_cases(&mut out);
    out
}

pub fn format_heuristic_tsv() -> String {
    let mut s = String::from(
        "# Golden vectors for canon-heuristic (crates/gx-oracle/src/canon/heuristic.rs).\n\
         # Rewriting this file (GX_WRITE_GOLDEN=1) is an owner-visible contract change.\n\
         # Columns: name seed kind purpose options view_hash expected view_json\n",
    );
    for c in cases() {
        let (view_hash, expected) = c.view.with_bot_view(|v| {
            (
                v.hash(),
                canon_heuristic(v, &c.options, c.kind, c.purpose, c.seed),
            )
        });
        let opts: Vec<String> = c.options.iter().map(|o| format!("{o:016x}")).collect();
        let _ = writeln!(
            s,
            "{}\t{:016x}\t{}\t{:016x}\t{}\t{:016x}\t{}\t{}",
            c.name,
            c.seed,
            c.kind,
            c.purpose,
            opts.join(","),
            view_hash,
            expected,
            c.view.to_json(),
        );
    }
    s
}

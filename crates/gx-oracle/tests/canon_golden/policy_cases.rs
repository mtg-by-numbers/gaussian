//! Golden vector cases for `policy.tsv` and `options.tsv`.

use std::fmt::Write as _;

use gx_oracle::canon::{
    CanonCtx, CanonFixed, CanonPolicy, CanonRandom, act, created_ref, dealt_ref, kind,
    options_hash, owner_flag, pack, seat_ref, sort_options, step,
};

pub struct PolicyRow {
    pub policy: &'static str,
    pub reset: bool,
    pub cx: CanonCtx,
    pub kind: u8,
    pub purpose: u64,
    pub options: Vec<u64>,
}

fn base_cx(seat: u8, turn: u16, st: u8, active: u8, stack_empty: bool) -> CanonCtx {
    CanonCtx {
        seed: 0x0000_0000_0000_002a,
        seat,
        k: 0,
        turn,
        step: st,
        active,
        stack_empty,
        live: 0b0000_1111,
        commanders: [1, 1, 1, 1, 0, 0, 0, 0],
    }
}

fn sorted(mut opts: Vec<u64>) -> Vec<u64> {
    sort_options(&mut opts);
    opts
}

fn p_row(
    policy: &'static str,
    reset: bool,
    cx: CanonCtx,
    dec_kind: u8,
    purpose: u64,
    opts: Vec<u64>,
) -> PolicyRow {
    PolicyRow {
        policy,
        reset,
        cx,
        kind: dec_kind,
        purpose,
        options: sorted(opts),
    }
}

fn fixed_mulligan_and_precombat(out: &mut Vec<PolicyRow>) {
    let pass = pack(act::PASS, 0, 0, 0, 0);
    let keep = pack(act::KEEP, 0, 0, 0, 0);
    let mull = pack(act::MULLIGAN, 0, 0, 0, 0);
    let land0 = pack(act::PLAY_LAND, dealt_ref(0, 2), 0, 0, owner_flag(Some(0)));
    let land1 = pack(act::PLAY_LAND, dealt_ref(0, 5), 0, 0, owner_flag(Some(0)));
    let cmd0 = pack(act::CAST, dealt_ref(0, 0), 0, 0, owner_flag(Some(0)));
    let spell0 = pack(act::CAST, dealt_ref(0, 3), 0, 0, owner_flag(Some(0)));
    let act0 = pack(act::ACTIVATE, dealt_ref(0, 4), 0, 0, owner_flag(Some(0)));

    let cx = base_cx(0, 0, step::UNTAP, 0, true);
    out.push(p_row(
        "fixed",
        true,
        cx,
        kind::MULLIGAN,
        0,
        vec![keep, mull],
    ));
    out.push(p_row("fixed", true, cx, kind::MULLIGAN, 0, vec![mull]));

    let pre = base_cx(0, 1, step::PRECOMBAT_MAIN, 0, true);
    out.push(p_row(
        "fixed",
        true,
        pre,
        kind::PRIORITY,
        0,
        vec![pass, land1, land0, cmd0, spell0],
    ));
    out.push(p_row(
        "fixed",
        true,
        pre,
        kind::PRIORITY,
        0,
        vec![pass, cmd0, spell0, act0],
    ));
    out.push(p_row(
        "fixed",
        true,
        pre,
        kind::PRIORITY,
        0,
        vec![pass, spell0, act0],
    ));
    out.push(p_row("fixed", true, pre, kind::PRIORITY, 0, vec![pass]));
    let mut partner_cx = pre;
    partner_cx.commanders[0] = 2;
    let cmd_partner = pack(act::CAST, dealt_ref(0, 1), 0, 0, owner_flag(Some(0)));
    out.push(p_row(
        "fixed",
        true,
        partner_cx,
        kind::PRIORITY,
        0,
        vec![pass, cmd_partner, spell0],
    ));
    let other_cmd = pack(act::CAST, dealt_ref(1, 0), 0, 0, owner_flag(Some(1)));
    out.push(p_row(
        "fixed",
        true,
        pre,
        kind::PRIORITY,
        0,
        vec![pass, other_cmd],
    ));

    let pre_stack = base_cx(0, 1, step::PRECOMBAT_MAIN, 0, false);
    out.push(p_row(
        "fixed",
        true,
        pre_stack,
        kind::PRIORITY,
        0,
        vec![pass, land0, cmd0],
    ));
    let opp_turn = base_cx(0, 1, step::PRECOMBAT_MAIN, 1, true);
    out.push(p_row(
        "fixed",
        true,
        opp_turn,
        kind::PRIORITY,
        0,
        vec![pass, land0, cmd0, spell0],
    ));
    let upkeep = base_cx(0, 1, step::UPKEEP, 0, true);
    out.push(p_row(
        "fixed",
        true,
        upkeep,
        kind::PRIORITY,
        0,
        vec![pass, spell0, act0],
    ));
    let end_step = base_cx(0, 1, step::END, 0, true);
    out.push(p_row(
        "fixed",
        true,
        end_step,
        kind::PRIORITY,
        0,
        vec![pass, spell0, act0],
    ));
}

fn fixed_postcombat(out: &mut Vec<PolicyRow>) {
    let pass = pack(act::PASS, 0, 0, 0, 0);
    let spell0 = pack(act::CAST, dealt_ref(0, 3), 0, 0, owner_flag(Some(0)));
    let spell1 = pack(act::CAST, dealt_ref(0, 7), 0, 0, owner_flag(Some(0)));
    let act0 = pack(act::ACTIVATE, dealt_ref(0, 4), 0, 0, owner_flag(Some(0)));
    let act1 = pack(act::ACTIVATE, dealt_ref(0, 6), 0, 1, owner_flag(Some(0)));

    let post = base_cx(0, 2, step::POSTCOMBAT_MAIN, 0, true);
    out.push(p_row(
        "fixed",
        true,
        post,
        kind::PRIORITY,
        0,
        vec![pass, spell1, spell0, act0],
    ));
    out.push(p_row(
        "fixed",
        true,
        post,
        kind::PRIORITY,
        0,
        vec![pass, act1, act0],
    ));
    out.push(p_row(
        "fixed",
        false,
        post,
        kind::PRIORITY,
        0,
        vec![pass, act1, act0],
    ));
    out.push(p_row(
        "fixed",
        false,
        post,
        kind::PRIORITY,
        0,
        vec![pass, act1, act0],
    ));
    out.push(p_row(
        "fixed",
        false,
        post,
        kind::PRIORITY,
        0,
        vec![pass, act1, act0],
    ));
    out.push(p_row(
        "fixed",
        false,
        post,
        kind::PRIORITY,
        0,
        vec![pass, act1, act0],
    ));
    let post_t3 = base_cx(0, 3, step::POSTCOMBAT_MAIN, 0, true);
    out.push(p_row(
        "fixed",
        false,
        post_t3,
        kind::PRIORITY,
        0,
        vec![pass, act0],
    ));
    let post_stack = base_cx(0, 3, step::POSTCOMBAT_MAIN, 0, false);
    out.push(p_row(
        "fixed",
        true,
        post_stack,
        kind::PRIORITY,
        0,
        vec![pass, spell0, act0],
    ));
    let post_opp = base_cx(0, 3, step::POSTCOMBAT_MAIN, 2, true);
    out.push(p_row(
        "fixed",
        true,
        post_opp,
        kind::PRIORITY,
        0,
        vec![pass, spell0, act0],
    ));
}

fn fixed_combat(out: &mut Vec<PolicyRow>) {
    let atk_cx = base_cx(1, 4, step::DECLARE_ATTACKERS, 1, true);
    let cr = dealt_ref(1, 5);
    let a0 = pack(act::ATTACK, cr, seat_ref(0), 0, 0);
    let a1 = pack(act::ATTACK, cr, seat_ref(1), 0, 0);
    let a2 = pack(act::ATTACK, cr, seat_ref(2), 0, 0);
    let a3 = pack(act::ATTACK, cr, seat_ref(3), 0, 0);
    let apw = pack(act::ATTACK, cr, dealt_ref(2, 9), 0, owner_flag(Some(2)));
    let no_atk = pack(act::NO_ATTACK, cr, 0, 0, 0);

    out.push(p_row(
        "fixed",
        true,
        atk_cx,
        kind::ATTACK,
        0,
        vec![a0, a2, a3, no_atk],
    ));
    let mut dead0 = atk_cx;
    dead0.live = 0b0000_1110;
    out.push(p_row(
        "fixed",
        true,
        dead0,
        kind::ATTACK,
        0,
        vec![a0, a2, a3, no_atk],
    ));
    out.push(p_row(
        "fixed",
        true,
        atk_cx,
        kind::ATTACK,
        0,
        vec![a1, a3, no_atk],
    ));
    let mut only_pw = atk_cx;
    only_pw.live = 0b0000_0010;
    out.push(p_row(
        "fixed",
        true,
        only_pw,
        kind::ATTACK,
        0,
        vec![apw, no_atk],
    ));
    out.push(p_row(
        "fixed",
        true,
        atk_cx,
        kind::ATTACK,
        0,
        vec![apw, no_atk],
    ));
    out.push(p_row("fixed", true, atk_cx, kind::ATTACK, 0, vec![no_atk]));

    let blk_cx = base_cx(2, 4, step::DECLARE_BLOCKERS, 1, true);
    let blkr = dealt_ref(2, 3);
    let b0 = pack(act::BLOCK, blkr, dealt_ref(1, 5), 0, owner_flag(Some(2)));
    let b1 = pack(act::BLOCK, blkr, dealt_ref(1, 8), 0, owner_flag(Some(2)));
    let no_blk = pack(act::DONE, 0, 0, 0, 0);
    out.push(p_row(
        "fixed",
        true,
        blk_cx,
        kind::BLOCK,
        0,
        vec![b0, b1, no_blk],
    ));
    out.push(p_row(
        "fixed",
        true,
        blk_cx,
        kind::BLOCK,
        0,
        vec![b0, no_blk],
    ));
    out.push(p_row("fixed", true, blk_cx, kind::BLOCK, 0, vec![no_blk]));
}

fn fixed_choose_and_order(out: &mut Vec<PolicyRow>) {
    let ch_cx = base_cx(1, 5, step::PRECOMBAT_MAIN, 1, false);
    let purp = pack(act::CAST, dealt_ref(1, 2), 0, 0, owner_flag(Some(1)));
    let t_s0 = pack(act::TARGET, 0, seat_ref(0), 0, 0);
    let t_s1 = pack(act::TARGET, 0, seat_ref(1), 0, 0);
    let t_s2 = pack(act::TARGET, 0, seat_ref(2), 0, 0);
    let t_own = pack(act::TARGET, 0, dealt_ref(1, 4), 0, owner_flag(Some(1)));
    let t_opp = pack(act::TARGET, 0, dealt_ref(3, 2), 0, owner_flag(Some(3)));
    let t_tok = pack(act::TARGET, 0, created_ref(0), 0, owner_flag(Some(2)));
    out.push(p_row(
        "fixed",
        true,
        ch_cx,
        kind::CHOOSE,
        purp,
        vec![t_s1, t_s2, t_opp, t_own],
    ));
    out.push(p_row(
        "fixed",
        true,
        ch_cx,
        kind::CHOOSE,
        purp,
        vec![t_s0, t_s2, t_opp],
    ));
    out.push(p_row(
        "fixed",
        true,
        ch_cx,
        kind::CHOOSE,
        purp,
        vec![t_s1, t_own, t_opp],
    ));
    out.push(p_row(
        "fixed",
        true,
        ch_cx,
        kind::CHOOSE,
        purp,
        vec![t_own, t_tok],
    ));
    out.push(p_row(
        "fixed",
        true,
        ch_cx,
        kind::CHOOSE,
        purp,
        vec![t_s1, t_own],
    ));
    let m0 = pack(act::MODE, 0, 0, 0, 0);
    let m1 = pack(act::MODE, 0, 0, 1, 0);
    out.push(p_row(
        "fixed",
        true,
        ch_cx,
        kind::CHOOSE,
        purp,
        vec![m0, m1],
    ));
    let n0 = pack(act::NUMBER, 0, 0, 0, 0);
    let n3 = pack(act::NUMBER, 0, 0, 3, 0);
    out.push(p_row(
        "fixed",
        true,
        ch_cx,
        kind::CHOOSE,
        purp,
        vec![n0, n3],
    ));
    let y = pack(act::YES, 0, 0, 0, 0);
    let no = pack(act::NO, 0, 0, 0, 0);
    out.push(p_row("fixed", true, ch_cx, kind::CHOOSE, purp, vec![y, no]));
    let pk0 = pack(act::PICK, dealt_ref(1, 6), 0, 0, owner_flag(Some(1)));
    let pk1 = pack(act::PICK, dealt_ref(1, 9), 0, 0, owner_flag(Some(1)));
    let dn = pack(act::DONE, 0, 0, 0, 0);
    out.push(p_row(
        "fixed",
        true,
        ch_cx,
        kind::CHOOSE,
        purp,
        vec![pk0, pk1, dn],
    ));
    out.push(p_row("fixed", true, ch_cx, kind::CHOOSE, purp, vec![dn]));

    let o0 = pack(act::ORDER, dealt_ref(1, 1), 0, 0, owner_flag(Some(1)));
    let o1 = pack(act::ORDER, dealt_ref(1, 3), 0, 0, owner_flag(Some(1)));
    let o2 = pack(act::ORDER, dealt_ref(1, 3), 0, 1, owner_flag(Some(1)));
    out.push(p_row(
        "fixed",
        true,
        ch_cx,
        kind::ORDER,
        0,
        vec![o0, o1, o2],
    ));
    out.push(p_row("fixed", true, ch_cx, kind::ORDER, 0, vec![o1, o2]));
    // Three instances of one ability of one source (grain rule 6): x runs 0, 1, 2
    // in the ascending seat, then object ref, each instance's event names.
    let o3 = pack(act::ORDER, dealt_ref(1, 3), 0, 2, owner_flag(Some(1)));
    out.push(p_row("fixed", true, ch_cx, kind::ORDER, 0, vec![o1, o2, o3]));
    out.push(p_row("fixed", true, ch_cx, kind::ORDER, 0, vec![o2, o3]));
}

fn random_cases(out: &mut Vec<PolicyRow>) {
    let seeds = [
        0x0000_0000_0000_0000,
        0x0000_0000_0000_0001,
        0xdead_beef_cafe_f00d,
        0xffff_ffff_ffff_ffff,
    ];
    let ks = [0u32, 1, 7, 42, 1000];
    let counts = [1usize, 2, 3, 5, 10];
    for (idx, (&s, &k)) in seeds.iter().zip(ks.iter()).enumerate() {
        for seat in 0u8..4 {
            let dec_kind = ((idx * 4 + usize::from(seat)) % 6) as u8;
            let n = counts[(idx + usize::from(seat)) % counts.len()];
            let mut opts = Vec::with_capacity(n);
            for j in 0..n {
                opts.push(pack(
                    act::PICK,
                    dealt_ref(seat, j as u8),
                    0,
                    0,
                    owner_flag(Some(seat)),
                ));
            }
            let mut cx = base_cx(seat, 1 + idx as u16, step::PRECOMBAT_MAIN, seat, true);
            cx.seed = s;
            cx.k = k + u32::from(seat);
            out.push(p_row("random", true, cx, dec_kind, 0, opts));
        }
    }
    for dec_kind in 0u8..6 {
        for rep in 0u32..2 {
            let seat = (dec_kind + rep as u8) % 4;
            let n = 4 + usize::from(dec_kind) + rep as usize;
            let mut opts = Vec::with_capacity(n);
            for j in 0..n {
                opts.push(pack(act::MODE, 0, 0, j as u16, 0));
            }
            let mut cx = base_cx(seat, 2, step::POSTCOMBAT_MAIN, seat, true);
            cx.seed = 0x1234_5678_9abc_def0;
            cx.k = 100 + u32::from(dec_kind) * 10 + rep;
            out.push(p_row("random", true, cx, dec_kind, 0, opts));
        }
    }
}

pub fn format_policy_tsv() -> String {
    let mut rows = Vec::new();
    fixed_mulligan_and_precombat(&mut rows);
    fixed_postcombat(&mut rows);
    fixed_combat(&mut rows);
    fixed_choose_and_order(&mut rows);
    random_cases(&mut rows);

    let mut s = String::from(
        "# Golden vectors for CanonFixed and CanonRandom (crates/gx-oracle/src/canon.rs).\n\
         # Rewriting this file (GX_WRITE_GOLDEN=1) is an owner-visible contract change.\n\
         # Columns: policy reset seed seat k turn step active stack_empty live commanders kind purpose options expected\n",
    );
    let mut fixed = CanonFixed::new();
    let mut rand = CanonRandom::new();
    for row in rows {
        let got = match row.policy {
            "fixed" => {
                if row.reset {
                    fixed.reset(row.cx.seed, row.cx.seat);
                }
                fixed.pick(&row.options, row.kind, row.purpose, &row.cx)
            }
            "random" => {
                if row.reset {
                    rand.reset(row.cx.seed, row.cx.seat);
                }
                rand.pick(&row.options, row.kind, row.purpose, &row.cx)
            }
            other => panic!("unknown policy {other}"),
        };
        let cmds: Vec<String> = row.cx.commanders.iter().map(|c| c.to_string()).collect();
        let opts: Vec<String> = row.options.iter().map(|o| format!("{o:016x}")).collect();
        let _ = writeln!(
            s,
            "{}\t{}\t{:016x}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:016x}\t{}\t{}",
            row.policy,
            u8::from(row.reset),
            row.cx.seed,
            row.cx.seat,
            row.cx.k,
            row.cx.turn,
            row.cx.step,
            row.cx.active,
            u8::from(row.cx.stack_empty),
            row.cx.live,
            cmds.join(","),
            row.kind,
            row.purpose,
            opts.join(","),
            got,
        );
    }
    s
}

pub fn format_options_tsv() -> String {
    let pass = pack(act::PASS, 0, 0, 0, 0);
    let keep = pack(act::KEEP, 0, 0, 0, 0);
    let mull = pack(act::MULLIGAN, 0, 0, 0, 0);
    let lists = vec![
        vec![],
        vec![pass],
        sorted(vec![keep, mull]),
        sorted(vec![
            pass,
            pack(act::PLAY_LAND, dealt_ref(0, 1), 0, 0, owner_flag(Some(0))),
        ]),
        sorted(vec![
            pass,
            pack(act::CAST, dealt_ref(0, 0), 0, 0, owner_flag(Some(0))),
            pack(act::CAST, dealt_ref(0, 3), 0, 1, owner_flag(Some(0))),
        ]),
        sorted(vec![
            pass,
            pack(act::ACTIVATE, dealt_ref(1, 2), 0, 0, owner_flag(Some(1))),
            pack(act::ACTIVATE, dealt_ref(1, 2), 0, 1, owner_flag(Some(1))),
        ]),
        sorted(vec![
            pack(act::ATTACK, dealt_ref(2, 4), seat_ref(0), 0, 0),
            pack(act::ATTACK, dealt_ref(2, 4), seat_ref(1), 0, 0),
            pack(act::ATTACK, dealt_ref(2, 4), seat_ref(3), 0, 0),
            pack(act::NO_ATTACK, dealt_ref(2, 4), 0, 0, 0),
        ]),
        sorted(vec![
            pack(
                act::BLOCK,
                dealt_ref(3, 5),
                dealt_ref(2, 4),
                0,
                owner_flag(Some(3)),
            ),
            pack(act::DONE, 0, 0, 0, 0),
        ]),
        sorted(vec![
            pack(act::TARGET, 0, seat_ref(0), 0, 0),
            pack(act::TARGET, 0, dealt_ref(1, 3), 0, owner_flag(Some(1))),
            pack(act::TARGET, 0, created_ref(0), 0, owner_flag(Some(2))),
        ]),
        sorted(vec![
            pack(act::MODE, 0, 0, 0, 0),
            pack(act::MODE, 0, 0, 1, 0),
            pack(act::MODE, 0, 0, 2, 0),
        ]),
        sorted(vec![
            pack(act::NUMBER, 0, 0, 0, 0),
            pack(act::NUMBER, 0, 0, 5, 0),
        ]),
        sorted(vec![pack(act::YES, 0, 0, 0, 0), pack(act::NO, 0, 0, 0, 0)]),
        sorted(vec![
            pack(act::PICK, dealt_ref(0, 2), 0, 0, owner_flag(Some(0))),
            pack(act::PICK, dealt_ref(0, 5), 0, 0, owner_flag(Some(0))),
            pack(act::DONE, 0, 0, 0, 0),
        ]),
        sorted(vec![
            pack(act::ORDER, dealt_ref(1, 1), 0, 0, owner_flag(Some(1))),
            pack(act::ORDER, dealt_ref(1, 1), 0, 1, owner_flag(Some(1))),
        ]),
        sorted(vec![
            pack(act::CAST, created_ref(7), 0, 0, owner_flag(Some(3))),
            pass,
        ]),
        vec![u64::MAX],
    ];
    let mut s = String::from(
        "# Golden vectors for options_hash (FNV-1a 64 over sorted u64 LE bytes).\n\
         # Rewriting this file (GX_WRITE_GOLDEN=1) is an owner-visible contract change.\n\
         # Columns: options hash\n",
    );
    for list in lists {
        let h = options_hash(&list);
        let opts: Vec<String> = list.iter().map(|o| format!("{o:016x}")).collect();
        let _ = writeln!(s, "{}\t{:016x}", opts.join(","), h);
    }
    s
}

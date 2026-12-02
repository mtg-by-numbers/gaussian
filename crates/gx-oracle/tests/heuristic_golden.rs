//! Golden-vector and property tests for `canon_heuristic`.
//!
//! Setting `GX_WRITE_GOLDEN=1` rewrites `tools/xengine/parity/golden/heuristic.tsv`.
//! Changing it is an owner-visible contract change: the Rust and Go copies must
//! agree with every row.

gx_alloc::install!();

#[path = "heuristic_golden/view.rs"]
mod view;

#[path = "heuristic_golden/extra.rs"]
mod extra;

#[path = "heuristic_golden/extra_combat.rs"]
mod extra_combat;

#[path = "heuristic_golden/cases.rs"]
mod cases;

use std::path::Path;

use gx_oracle::canon::{
    CANON_HEURISTIC, FOCUS_SALT, act, canon_heuristic, created_ref, dealt_ref, owner_flag, pack,
    seat_ref, seed, sort_options,
};
use gx_oracle::trace::{parse_hex64, parse_options_into};

const HEURISTIC_GOLDEN: &str = include_str!("../../../tools/xengine/parity/golden/heuristic.tsv");

fn maybe_write_golden(rel: &str, content: &str) -> bool {
    if std::env::var_os("GX_WRITE_GOLDEN").as_deref() == Some(std::ffi::OsStr::new("1")) {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tools/xengine/parity/golden")
            .join(rel);
        std::fs::write(&path, content).expect("write golden file");
        true
    } else {
        false
    }
}

#[test]
fn constants_match_contract() {
    assert_eq!(CANON_HEURISTIC, "canon-heuristic");
    assert_eq!(FOCUS_SALT, u64::from_be_bytes(*b"tiebreak"));
    assert_eq!(seed::draw(0x1234_5678_9abc_def0, 2, 7, FOCUS_SALT, 4), 3);
}

#[test]
fn worked_vectors_by_value() {
    let want: [(&str, u16, &str); 18] = [
        ("H1", 0, "a6c47f0a07474b57"),
        ("H2", 1, "52ef0963ae10c9f1"),
        ("H3", 0, "8813f10d6508a396"),
        ("H4", 1, "a2ee2988d040694c"),
        ("H5", 1, "14078e887a2abee3"),
        ("H6", 1, "1392a6540c7fefa2"),
        ("H7", 0, "f47861a1e65f21fe"),
        ("H8", 2, "e9e51a5a7735c965"),
        ("H9", 3, "6636ba5290473674"),
        ("H10", 1, "78f47da9326c7724"),
        ("H11", 1, "c8639448df406dec"),
        ("H12", 0, "ad97f7426947ede4"),
        ("H13", 1, "faa6b1eb93970ee0"),
        ("H14", 1, "7a499d68b1cd23c0"),
        ("H15", 2, "46e34d7a519bc25d"),
        ("H16", 2, "7b2c907aa1f7f99c"),
        ("H17", 1, "2460332c6e275b75"),
        ("H18", 0, "65a793acd6357e5a"),
    ];
    let all = cases::cases();
    for (name, expected, want_hash) in want {
        let c = all
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("missing worked vector {name}"));
        let hash = c.view.hash();
        assert_eq!(format!("{hash:016x}"), want_hash, "{name} view_hash");
        let got = c
            .view
            .with_bot_view(|v| canon_heuristic(v, &c.options, c.kind, c.purpose, c.seed));
        assert_eq!(got, expected, "{name} expected");
    }
}

#[test]
fn heuristic_golden_vectors() {
    let generated = cases::format_heuristic_tsv();
    if maybe_write_golden("heuristic.tsv", &generated) {
        return;
    }
    assert_eq!(
        generated, HEURISTIC_GOLDEN,
        "heuristic.tsv drifted (set GX_WRITE_GOLDEN=1 for an intentional contract change)"
    );

    let all = cases::cases();
    let mut rows = 0usize;
    let mut seen_kinds = [false; 6];
    for line in HEURISTIC_GOLDEN
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 8, "heuristic.tsv column count: {line}");
        let name = cols[0];
        let row_seed = parse_hex64(cols[1]).expect("seed");
        let dec_kind: u8 = cols[2].parse().expect("kind");
        let purpose = parse_hex64(cols[3]).expect("purpose");
        let mut opts = [0u64; 32];
        let n = parse_options_into(cols[4], &mut opts).expect("options");
        let view_hash = parse_hex64(cols[5]).expect("view_hash");
        let expected: u16 = cols[6].parse().expect("expected");
        let view_json = cols[7];

        let c = &all[rows];
        assert_eq!(c.name, name);
        assert_eq!(c.view.hash(), view_hash, "{name} view_hash");
        assert_eq!(c.view.to_json(), view_json, "{name} view_json");
        let got = c
            .view
            .with_bot_view(|v| canon_heuristic(v, &opts[..n], dec_kind, purpose, row_seed));
        assert_eq!(got, expected, "{name} expected");
        if usize::from(dec_kind) < seen_kinds.len() {
            seen_kinds[usize::from(dec_kind)] = true;
        }
        rows += 1;
    }
    assert!(rows >= 40, "expected >= 40 heuristic rows, got {rows}");
    assert_eq!(rows, all.len());
    assert!(
        seen_kinds.iter().all(|&b| b),
        "all 6 decision kinds covered"
    );
}

#[test]
fn extra_cases_expected_answers() {
    let want: &[(&str, u16)] = &[
        ("mull-six-lands", 1),
        ("mull-two-lands-seat1", 0),
        ("mull-five-lands-seat2", 0),
        ("prio-postcombat-cast", 2),
        ("prio-never-activate", 0),
        ("prio-own-end-pass", 0),
        ("prio-opp-main-pass", 0),
        ("prio-opp-end-noninstant", 0),
        ("prio-created-no-facts", 1),
        ("prio-seat3-opp-end-tie", 1),
        ("atk-zero-power", 3),
        ("atk-flying-safe", 1),
        ("atk-flying-vs-reach", 3),
        ("atk-flying-vs-flying", 3),
        ("atk-deathtouch-attacker", 1),
        ("atk-deathtouch-blocker", 3),
        ("atk-defender-not-lethal", 3),
        ("atk-haste-sick-lethal", 1),
        ("atk-damage-lowers-rt", 1),
        ("atk-tapped-blocker-ignored", 1),
        ("atk-dead-lowest-life-skipped", 1),
        ("atk-eight-seat-focus", 6),
        ("blk-deathtouch-blocker", 0),
        ("blk-deathtouch-attacker", 1),
        ("blk-damage-lowers-rt", 1),
        ("blk-chump-skips-declared", 2),
        ("blk-chump-highest-power-seat1", 1),
        ("choose-dead-seat-and-noncreature", 3),
        ("choose-no-match-fallback", 0),
        ("order-always-zero", 0),
        ("empty-options", 0),
        ("unknown-kind-zero", 0),
    ];
    let all = cases::cases();
    for &(name, expected) in want {
        let c = all
            .iter()
            .find(|c| c.name == name)
            .unwrap_or_else(|| panic!("missing case {name}"));
        let got = c
            .view
            .with_bot_view(|v| canon_heuristic(v, &c.options, c.kind, c.purpose, c.seed));
        assert_eq!(got, expected, "{name}");
    }
}

#[test]
fn property_answer_in_bounds() {
    const ACTS: [u8; 18] = [
        act::PASS,
        act::KEEP,
        act::MULLIGAN,
        act::PLAY_LAND,
        act::CAST,
        act::ACTIVATE,
        act::ORDER,
        act::ATTACK,
        act::NO_ATTACK,
        act::BLOCK,
        act::NO_BLOCK,
        act::TARGET,
        act::MODE,
        act::NUMBER,
        act::YES,
        act::NO,
        act::PICK,
        act::DONE,
    ];
    const ROOT: u64 = 0x51a7_c0de_f00d_beef;
    const TAG_PROP: u64 = 0x7072_6f70_7465_7374;

    let all = cases::cases();
    for (vi, c) in all.iter().enumerate() {
        let mut ref_pool = vec![
            seat_ref(0),
            seat_ref(1),
            seat_ref(2),
            seat_ref(3),
            dealt_ref(0, 0),
            dealt_ref(0, 4),
            dealt_ref(1, 6),
            created_ref(0),
        ];
        for b in &c.view.proj.battlefield {
            ref_pool.push(b.obj_ref);
        }
        for h in &c.view.hand {
            ref_pool.push(h.card);
        }
        for ca in &c.view.castable {
            ref_pool.push(ca.card);
        }

        c.view.with_bot_view(|v| {
            let mut buf = [0u64; 16];
            for trial in 0u64..200 {
                let st = seed::stream(ROOT, TAG_PROP, (vi as u64) * 1000 + trial);
                let len = 1 + seed::reduce(st, 16) as usize;
                let mut h = st;
                for slot in &mut buf[..len] {
                    h = seed::splitmix64(h);
                    let a_kind = ACTS[seed::reduce(h, ACTS.len() as u32) as usize];
                    h = seed::splitmix64(h);
                    let a = ref_pool[seed::reduce(h, ref_pool.len() as u32) as usize];
                    h = seed::splitmix64(h);
                    let b = ref_pool[seed::reduce(h, ref_pool.len() as u32) as usize];
                    h = seed::splitmix64(h);
                    let x = (h & 3) as u16;
                    let flags = owner_flag(Some(((h >> 8) & 7) as u8));
                    *slot = pack(a_kind, a, b, x, flags);
                }
                sort_options(&mut buf[..len]);
                let dec_kind = (trial % 7) as u8;
                let gseed = seed::splitmix64(h);
                let ans = canon_heuristic(v, &buf[..len], dec_kind, h, gseed);
                assert!(
                    usize::from(ans) < len,
                    "view {} trial {trial} kind {dec_kind}: answer {ans} >= len {len}",
                    c.name
                );
            }
        });
    }
}

#[test]
fn canon_heuristic_does_not_allocate() {
    let all = cases::cases();
    for c in &all {
        c.view.with_bot_view(|v| {
            let _guard = gx_alloc::check::arm();
            let _ = canon_heuristic(v, &c.options, c.kind, c.purpose, c.seed);
        });
    }
}

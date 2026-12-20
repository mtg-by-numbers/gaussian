//! Golden-vector and contract tests for `gx_oracle::canon` and `gx_oracle::trace`.
//!
//! Setting `GX_WRITE_GOLDEN=1` rewrites the golden files under
//! `tools/xengine/parity/golden/`. Changing any golden file is an owner-visible
//! contract change: every engine adapter (Rust and Go) must agree with them.

gx_alloc::install!();

#[path = "canon_golden/policy_cases.rs"]
mod policy_cases;
#[path = "canon_golden/proj_cases.rs"]
mod proj_cases;

use std::path::Path;

use gx_oracle::canon::{
    BattlefieldEntry, CanonCtx, CanonFixed, CanonPolicy, CanonRandom, MAX_SEATS, Projection,
    REF_NONE, ROLLING_INIT, SeatProjection, StartGame, StartParseError, act, created_ref,
    dealt_pos, dealt_ref, dealt_seat, flag_owner, fnv1a64, is_created_ref, is_dealt_ref,
    is_seat_ref, kind, options_hash, owner_flag, pack, rolling, seat_ref, seed, sort_options, step,
    unpack,
};
use gx_oracle::trace::{
    DecisionRec, EndRec, ExceptionClass, ExceptionRec, Header, OptionsRec, PoolRec,
    ProjectionBytesRec, Record, SyncRec, TRACE_VERSION, TraceError, ViewMode, ZonesRec,
    is_digest_line, parse_hex_bytes_into, parse_hex64, parse_line, parse_options_into,
};

const POLICY_GOLDEN: &str = include_str!("../../../tools/xengine/parity/golden/policy.tsv");
const PROJECTION_GOLDEN: &str = include_str!("../../../tools/xengine/parity/golden/projection.tsv");
const OPTIONS_GOLDEN: &str = include_str!("../../../tools/xengine/parity/golden/options.tsv");
const SEED_GOLDEN: &str = include_str!("../../gx-policy/golden/seed.tsv");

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
fn policy_golden_vectors() {
    let generated = policy_cases::format_policy_tsv();
    if maybe_write_golden("policy.tsv", &generated) {
        return;
    }
    assert_eq!(
        generated, POLICY_GOLDEN,
        "policy.tsv drifted (set GX_WRITE_GOLDEN=1 for an intentional contract change)"
    );

    // Also parse the committed TSV back and evaluate every row independently.
    let mut fixed = CanonFixed::new();
    let mut rand = CanonRandom::new();
    let mut count = 0usize;
    let mut seen_kinds = [false; 6];
    let mut seen_fixed = false;
    let mut seen_random = false;
    for line in POLICY_GOLDEN
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 15, "policy.tsv column count: {line}");
        let policy = cols[0];
        let reset = cols[1] == "1";
        let mut commanders = [0u8; MAX_SEATS];
        for (i, tok) in cols[10].split(',').enumerate() {
            commanders[i] = tok.parse().expect("cmd");
        }
        let cx = CanonCtx {
            seed: parse_hex64(cols[2]).expect("seed"),
            seat: cols[3].parse().expect("seat"),
            k: cols[4].parse().expect("k"),
            turn: cols[5].parse().expect("turn"),
            step: cols[6].parse().expect("step"),
            active: cols[7].parse().expect("active"),
            stack_empty: cols[8] == "1",
            live: cols[9].parse().expect("live"),
            commanders,
        };
        let dec_kind: u8 = cols[11].parse().expect("kind");
        let purpose = parse_hex64(cols[12]).expect("purpose");
        let mut opts = [0u64; 32];
        let n = parse_options_into(cols[13], &mut opts).expect("options");
        let expected: u16 = cols[14].parse().expect("expected");
        let got = match policy {
            "fixed" => {
                seen_fixed = true;
                if reset {
                    fixed.reset(cx.seed, cx.seat);
                }
                fixed.pick(&opts[..n], dec_kind, purpose, &cx)
            }
            "random" => {
                seen_random = true;
                if reset {
                    rand.reset(cx.seed, cx.seat);
                }
                rand.pick(&opts[..n], dec_kind, purpose, &cx)
            }
            other => panic!("unknown policy {other}"),
        };
        assert_eq!(got, expected, "row {count}: {line}");
        seen_kinds[usize::from(dec_kind)] = true;
        count += 1;
    }
    assert!(count >= 60, "expected >= 60 policy rows, got {count}");
    assert!(seen_fixed && seen_random, "both policies covered");
    assert!(
        seen_kinds.iter().all(|&b| b),
        "all 6 decision kinds covered"
    );
}

#[test]
fn projection_golden_vectors() {
    let generated = proj_cases::format_projection_tsv();
    if maybe_write_golden("projection.tsv", &generated) {
        return;
    }
    assert_eq!(
        generated, PROJECTION_GOLDEN,
        "projection.tsv drifted (set GX_WRITE_GOLDEN=1 for an intentional contract change)"
    );
    let mut rows = 0usize;
    for line in PROJECTION_GOLDEN
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 3, "projection.tsv column count");
        let mut buf = [0u8; 4096];
        let n = parse_hex_bytes_into(cols[1], &mut buf).expect("bytes hex");
        let want_hash = parse_hex64(cols[2]).expect("hash");
        assert_eq!(fnv1a64(&buf[..n]), want_hash, "row {rows} fnv1a64 mismatch");
        rows += 1;
    }
    assert_eq!(rows, 12, "expected 12 projection rows");
}

#[test]
fn options_golden_vectors() {
    let generated = policy_cases::format_options_tsv();
    if maybe_write_golden("options.tsv", &generated) {
        return;
    }
    assert_eq!(
        generated, OPTIONS_GOLDEN,
        "options.tsv drifted (set GX_WRITE_GOLDEN=1 for an intentional contract change)"
    );
    let mut rows = 0usize;
    for line in OPTIONS_GOLDEN
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(cols.len(), 2, "options.tsv column count");
        let mut opts = [0u64; 32];
        let n = parse_options_into(cols[0], &mut opts).expect("options");
        let want = parse_hex64(cols[1]).expect("hash");
        assert_eq!(options_hash(&opts[..n]), want, "row {rows}");
        rows += 1;
    }
    assert!(rows >= 16, "expected >= 16 options rows");
}

#[test]
fn seeding_matches_gx_policy_golden_vectors() {
    let parse_0x = |s: &str| -> u64 {
        let h = s.strip_prefix("0x").expect("0x prefix");
        u64::from_str_radix(h, 16).expect("hex")
    };
    let mut checked = 0usize;
    for line in SEED_GOLDEN
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
    {
        let r: Vec<&str> = line.split_whitespace().collect();
        match r.as_slice() {
            ["tag", _, _] => {}
            ["decision", g, s, o, ss, ds] => {
                let (g, o, seat) = (parse_0x(g), parse_0x(o), s.parse::<u8>().expect("seat"));
                assert_eq!(seed::seat_seed(g, seat), parse_0x(ss));
                assert_eq!(seed::decision_seed(g, seat, o), parse_0x(ds));
                checked += 1;
            }
            ["child", p, t, out] => {
                assert_eq!(seed::child(parse_0x(p), parse_0x(t)), parse_0x(out));
                checked += 1;
            }
            ["stream", p, t, j, out] => {
                assert_eq!(
                    seed::stream(parse_0x(p), parse_0x(t), parse_0x(j)),
                    parse_0x(out)
                );
                checked += 1;
            }
            ["draw", g, s, o, salt, bound, out] => {
                let seat: u8 = s.parse().expect("seat");
                let bound: u32 = bound.parse().expect("bound");
                let got = seed::draw(parse_0x(g), seat, parse_0x(o), parse_0x(salt), bound);
                assert_eq!(u64::from(got), parse_0x(out));
                checked += 1;
            }
            other => panic!("unexpected seed.tsv row: {other:?}"),
        }
    }
    assert!(
        checked >= 50,
        "checked {checked} rows from gx-policy/golden/seed.tsv"
    );
}

#[test]
fn refs_actions_and_rolling() {
    assert!(is_seat_ref(seat_ref(0)));
    assert!(is_seat_ref(seat_ref(7)));
    assert!(!is_seat_ref(8));
    let r = dealt_ref(3, 42);
    assert!(is_dealt_ref(r));
    assert_eq!(dealt_seat(r), Some(3));
    assert_eq!(dealt_pos(r), Some(42));
    assert_eq!(dealt_seat(seat_ref(0)), None);
    let c = created_ref(5);
    assert!(is_created_ref(c));
    assert!(!is_created_ref(REF_NONE));

    let code = pack(
        act::ATTACK,
        dealt_ref(2, 7),
        seat_ref(1),
        0x1234,
        owner_flag(Some(2)),
    );
    let u = unpack(code);
    assert_eq!(
        (u.act, u.a, u.b, u.x, flag_owner(u.flags)),
        (act::ATTACK, dealt_ref(2, 7), 1, 0x1234, Some(2))
    );
    assert_eq!(flag_owner(owner_flag(None)), None);

    let d = rolling(rolling(ROLLING_INIT, b"D\t0\t0"), b"S\t0\t0");
    assert_eq!(d, fnv1a64(b"D\t0\t0\nS\t0\t0\n"));
}

#[test]
fn start_game_parse_and_roundtrip() {
    let line = r#"{"schema":1,"game":7,"seed":123456789,"first":2,"life":40,"seats":[{"deck":"deck_a.txt","commanders":[0],"hand":[1,2,3],"library":[4,5]},{"deck":"deck_b.txt","library":[9,8],"hand":[7],"commanders":[6]}]}"#;
    let g = StartGame::parse(line).expect("parse start line");
    assert_eq!(
        (g.schema, g.game, g.seed, g.first, g.life, g.seat_count),
        (1, 7, 123456789, 2, 40, 2)
    );
    assert_eq!(g.seats()[0].deck(), "deck_a.txt");
    assert_eq!(g.seats()[0].commanders(), &[0]);
    assert_eq!(g.seats()[0].hand(), &[1, 2, 3]);
    assert_eq!(g.seats()[0].library(), &[4, 5]);
    assert_eq!(g.seats()[0].all_cards(), &[0, 1, 2, 3, 4, 5]);
    assert_eq!(g.seats()[1].all_cards(), &[6, 7, 9, 8]);

    let mut out = String::new();
    g.write(&mut out).expect("write");
    let g2 = StartGame::parse(&out).expect("reparse");
    assert_eq!(g, g2);

    assert_eq!(
        StartGame::parse(r#"{"schema":2,"game":0,"seed":0,"first":0,"life":40,"seats":[]}"#),
        Err(StartParseError::UnsupportedSchema)
    );
    assert_eq!(
        StartGame::parse(r#"{"schema":1,"game":0}"#),
        Err(StartParseError::MissingField)
    );
}

#[test]
fn trace_format_and_parse_roundtrip() {
    let mut buf = String::new();
    let hdr = Header {
        engine: "gaussian",
        commit: "267d4a88",
        policy: "canon-fixed",
        view: ViewMode::Masked,
        start: "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
        seats: 4,
        ..Header::default()
    };
    hdr.write(&mut buf).unwrap();
    assert!(buf.contains("view=masked"));
    assert!(buf.contains("trace=2"));
    assert_eq!(hdr.trace, TRACE_VERSION);
    assert_eq!(parse_line(&buf), Ok(Record::Header(hdr)));

    // Trace v1 header without `trace=` parses as `trace: 1`.
    let v1 = "# engine=gaussian commit=267d4a88 policy=canon-fixed view=masked start=0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef seats=4";
    assert_eq!(
        parse_line(v1),
        Ok(Record::Header(Header { trace: 1, ..hdr }))
    );

    buf.clear();
    let hdr_c = Header {
        view: ViewMode::Clairvoyant,
        ..hdr
    };
    hdr_c.write(&mut buf).unwrap();
    assert!(buf.contains("view=clairvoyant"));
    assert_eq!(parse_line(&buf), Ok(Record::Header(hdr_c)));

    buf.clear();
    let d = DecisionRec {
        game: 3,
        k: 12,
        seat: 1,
        kind: kind::PRIORITY,
        purpose: 0,
        n: 4,
        options_hash: 0x0123_4567_89ab_cdef,
        chosen: 2,
        action: pack(act::PASS, 0, 0, 0, 0),
    };
    d.write(&mut buf).unwrap();
    assert!(is_digest_line(&buf));
    assert_eq!(parse_line(&buf), Ok(Record::Decision(d)));

    buf.clear();
    let s = SyncRec {
        game: 3,
        k: 12,
        projection_hash: 0xfedc_ba98_7654_3210,
    };
    s.write(&mut buf).unwrap();
    assert!(is_digest_line(&buf));
    assert_eq!(parse_line(&buf), Ok(Record::Sync(s)));

    buf.clear();
    let e = EndRec {
        game: 3,
        winner: -1,
        turns: 15,
        canonical_decisions: 120,
        native_decisions: 145,
        elided: 25,
    };
    e.write(&mut buf).unwrap();
    assert!(is_digest_line(&buf));
    assert_eq!(parse_line(&buf), Ok(Record::End(e)));

    for cls in [
        ExceptionClass::Chance,
        ExceptionClass::Stall,
        ExceptionClass::Unencodable,
        ExceptionClass::Error,
    ] {
        buf.clear();
        let x = ExceptionRec {
            game: 3,
            k: 13,
            class: cls,
            detail: "note",
        };
        x.write(&mut buf).unwrap();
        assert!(!is_digest_line(&buf));
        assert_eq!(parse_line(&buf), Ok(Record::Exception(x)));
    }

    buf.clear();
    let opts = [pack(act::PASS, 0, 0, 0, 0), pack(act::KEEP, 0, 0, 0, 0)];
    OptionsRec {
        game: 3,
        k: 12,
        options: &opts,
    }
    .write(&mut buf)
    .unwrap();
    if let Ok(Record::OptionsRaw {
        game: 3,
        k: 12,
        raw,
    }) = parse_line(&buf)
    {
        let mut dst = [0u64; 4];
        let n = parse_options_into(raw, &mut dst).unwrap();
        assert_eq!(&dst[..n], &opts);
    } else {
        panic!("expected OptionsRaw");
    }

    buf.clear();
    let raw_bytes = [0x01u8, 0x23, 0xab, 0xff];
    ProjectionBytesRec {
        game: 3,
        k: 12,
        bytes: &raw_bytes,
    }
    .write(&mut buf)
    .unwrap();
    if let Ok(Record::ProjectionRaw {
        game: 3,
        k: 12,
        raw,
    }) = parse_line(&buf)
    {
        let mut dst = [0u8; 8];
        let n = parse_hex_bytes_into(raw, &mut dst).unwrap();
        assert_eq!(&dst[..n], &raw_bytes);
    } else {
        panic!("expected ProjectionRaw");
    }

    buf.clear();
    let pool = PoolRec {
        game: 3,
        k: 12,
        pools: "000000\t010000,r000100",
    };
    pool.write(&mut buf).unwrap();
    assert!(!is_digest_line(&buf));
    assert_eq!(parse_line(&buf), Ok(Record::Pool(pool)));

    buf.clear();
    let zones = ZonesRec {
        game: 3,
        k: 12,
        zones: "1,2,5;a,4001\t;",
    };
    zones.write(&mut buf).unwrap();
    assert!(!is_digest_line(&buf));
    assert_eq!(parse_line(&buf), Ok(Record::Zones(zones)));

    assert_eq!(parse_line(""), Err(TraceError::EmptyLine));
    assert_eq!(parse_line("Z\t0"), Err(TraceError::UnknownTag));
    assert_eq!(parse_hex64("000000000000000G"), Err(TraceError::InvalidHex));
}

#[test]
fn hot_paths_do_not_allocate() {
    let start_line = r#"{"schema":1,"game":0,"seed":1,"first":0,"life":40,"seats":[{"deck":"d0","commanders":[0],"hand":[1],"library":[2]}]}"#;
    let trace_line = "D\t0\t1\t0\t0\t0000000000000000\t2\t0123456789abcdef\t0\t0000000000000000";
    let mut opts = [
        pack(act::CAST, dealt_ref(0, 0), 0, 0, owner_flag(Some(0))),
        pack(act::PASS, 0, 0, 0, 0),
    ];
    let dmg = [0u16; 1];
    let seats = [SeatProjection {
        life: 40,
        lost: 0,
        poison: 0,
        hand_count: 7,
        library_count: 92,
        commander_tax: 0,
        commander_damage: &dmg,
    }];
    let bf = [BattlefieldEntry {
        obj_ref: dealt_ref(0, 1),
        controller: 0,
        tapped: 0,
        damage: 0,
        plus_one: 0,
        minus_one: 0,
        loyalty: 0,
        attached_to: REF_NONE,
    }];
    let proj = Projection {
        turn: 1,
        step: step::PRECOMBAT_MAIN,
        active: 0,
        priority: 0,
        seats: &seats,
        graveyard: &[],
        exile: &[],
        command: &[],
        battlefield: &bf,
        stack: &[],
    };
    let mut out_bytes = [0u8; 256];
    let cx = CanonCtx {
        seed: 1,
        seat: 0,
        k: 0,
        turn: 1,
        step: step::PRECOMBAT_MAIN,
        active: 0,
        stack_empty: true,
        live: 0b1111,
        commanders: [1, 1, 1, 1, 0, 0, 0, 0],
    };
    let mut fixed = CanonFixed::new();
    let mut rand = CanonRandom::new();
    let mut opt_buf = [0u64; 4];
    let mut hex_buf = [0u8; 8];

    let _guard = gx_alloc::check::arm();
    sort_options(&mut opts);
    let _ = options_hash(&opts);
    let _ = fixed.pick(&opts, kind::PRIORITY, 0, &cx);
    let _ = rand.pick(&opts, kind::PRIORITY, 0, &cx);
    let _ = proj.bytes(&mut out_bytes);
    let _ = proj.hash();
    let _ = rolling(ROLLING_INIT, trace_line.as_bytes());
    let _ = StartGame::parse(start_line).unwrap();
    let _ = parse_line(trace_line).unwrap();
    let _ = parse_line("Y\t0\t1\t000000\t010000,r000100").unwrap();
    let _ = parse_line("L\t0\t1\t1,2;a,b\t;").unwrap();
    let _ = parse_options_into("0000000000000000,0100000000000000", &mut opt_buf).unwrap();
    let _ = parse_hex_bytes_into("0123abcd", &mut hex_buf).unwrap();
}

#[test]
fn trace_v2_obs_records_do_not_change_rolling_hash() {
    let base_lines = [
        "# engine=gaussian commit=267d4a88 policy=canon-fixed view=masked start=0000000000000000000000000000000000000000000000000000000000000001 seats=4 trace=2",
        "S\t0\t0\t0123456789abcdef",
        "D\t0\t0\t0\t1\t0000000000000000\t2\t1111222233334444\t0\t0100000000000000",
        "D\t0\t1\t1\t0\t0000000000000000\t3\t5555666677778888\t1\t1000120000000001",
        "S\t0\t1\tfedcba9876543210",
        "E\t0\t0\t5\t2\t2\t0",
    ];
    let obs_lines = [
        "A\t0\t0\theuristic\t0123456789abcdef\t0\t0\t1",
        "V\t0\t0\t1\t1\t12000\t8000\t16384\t16384\t16384\t16384",
        "Q\t0\t0\t64\t64\t40\t6\t256\t32\t4\t0\t0\t0123456789abcdef",
        "K\t0\t0\t0\t0\t0100000000000000\t48\t24576\t32768",
        "W\t0\t0\t10911\t244000\t12",
        "R\t0\t0\t0\t0,1,2,0",
        "H\t0\t0\tfirst\t0\t0\t1",
        "T\t0\t0\t42190",
    ];
    for line in obs_lines {
        assert!(
            !is_digest_line(line),
            "observability line must never enter rolling digest: {line}"
        );
    }

    let hash_trace = |lines: &[&str]| -> u64 {
        lines.iter().fold(ROLLING_INIT, |acc, &line| {
            if is_digest_line(line) {
                rolling(acc, line.as_bytes())
            } else {
                acc
            }
        })
    };

    let mut with_obs = Vec::with_capacity(base_lines.len() + obs_lines.len());
    with_obs.extend_from_slice(&base_lines[..3]);
    with_obs.extend_from_slice(&obs_lines);
    with_obs.extend_from_slice(&base_lines[3..]);

    let h_without = hash_trace(&base_lines);
    let h_with = hash_trace(&with_obs);
    assert_ne!(h_without, ROLLING_INIT);
    assert_eq!(h_with, h_without);
}

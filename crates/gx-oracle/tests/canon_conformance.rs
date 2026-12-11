//! The canonical decision conformance fixtures (`tools/xengine/parity/golden/decisions.tsv`):
//! every row's symbolic options pack, in ascending order, to the bytes the row states, and hash
//! to the D record's `options-hash` it states. The adapters' own tests read the same rows (the
//! xengine example's `canon_conformance_tests.rs`, gorge-side `canon_conformance_test.go`).
//!
//! Design: [26 policies](../../../docs/hld/26-policies.md#canonical-decisions); the codes are the module
//! docs of `gx_oracle::canon`. A failing row is a contract change: the spec, the fixture and both
//! adapters move in one pull request.

gx_alloc::install!();

use std::collections::BTreeSet;

use gx_oracle::canon::{
    act, flag_owner, is_seat_ref, kind, options_hash, owner_flag, pack, sort_options, unpack,
};
use gx_oracle::trace::parse_hex64;

const FIXTURE: &str = include_str!("../../../tools/xengine/parity/golden/decisions.tsv");

/// `flags` bit 4 of a `CAST`: the cast pays its one kicker. The contract fixes the bit here;
/// `gx_oracle::canon::FLAG_KICKED` (#2583) names it, and must equal this value.
const KICKED: u8 = 0x10;

/// Every action name and decision kind of the contract, with its byte.
#[rustfmt::skip]
const ACTS: &[(&str, u8)] = &[
    ("PASS", act::PASS), ("KEEP", act::KEEP), ("MULLIGAN", act::MULLIGAN),
    ("PLAY_LAND", act::PLAY_LAND), ("SPECIAL", act::SPECIAL), ("CAST", act::CAST), ("ACTIVATE", act::ACTIVATE),
    ("ORDER", act::ORDER), ("ATTACK", act::ATTACK), ("NO_ATTACK", act::NO_ATTACK),
    ("BLOCK", act::BLOCK), ("TARGET", act::TARGET),
    ("MODE", act::MODE), ("NUMBER", act::NUMBER), ("YES", act::YES), ("NO", act::NO),
    ("PICK", act::PICK), ("TOP", act::TOP), ("BOTTOM", act::BOTTOM),
    ("GRAVEYARD", act::GRAVEYARD), ("NEXT_ON_TOP", act::NEXT_ON_TOP), ("ASSIGN", act::ASSIGN),
    ("PAY", act::PAY), ("DECLINE", act::DECLINE), ("REPLACE", act::REPLACE), ("DONE", act::DONE),
];
#[rustfmt::skip]
const KINDS: &[(&str, u8)] = &[
    ("PRIORITY", kind::PRIORITY), ("MULLIGAN", kind::MULLIGAN), ("ATTACK", kind::ATTACK),
    ("BLOCK", kind::BLOCK), ("CHOOSE", kind::CHOOSE), ("ORDER", kind::ORDER),
    ("ARRANGE", kind::ARRANGE), ("DIVISION", kind::DIVISION), ("UNLESS", kind::UNLESS),
    ("REPLACE", kind::REPLACE),
];

/// Which operand names the object whose owner `flags` carries: `b` for these acts, `a` for the
/// rest (canon.rs "Canonical action").
const OWNER_IN_B: &[u8] = &[act::TARGET, act::ATTACK, act::ASSIGN];

/// Acts whose `flags` carry no owner although `a` names an object: a creature that does not
/// attack (both adapters write `0`; the spec's "Flags" section).
const NO_OWNER: &[u8] = &[act::NO_ATTACK];

fn num(s: &str) -> u32 {
    match s.strip_prefix("0x") {
        Some(h) => u32::from_str_radix(h, 16).expect("hex operand"),
        None => s.parse().expect("decimal operand"),
    }
}

/// Packs one symbolic action, `NAME [a=R] [b=R] [x=N] [own=S] [kicked]`, checking that the
/// owner is stated exactly when the operand that carries it names an object.
fn symbolic(s: &str, row: &str) -> u64 {
    let mut it = s.split_whitespace();
    let name = it.next().expect("action name");
    let code = ACTS
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("{row}: unknown action {name}"))
        .1;
    let (mut a, mut b, mut x, mut own, mut kicked) = (0u16, 0u16, 0u16, None, false);
    for kv in it {
        if kv == "kicked" {
            kicked = true;
            continue;
        }
        let (k, v) = kv
            .split_once('=')
            .unwrap_or_else(|| panic!("{row}: bad operand {kv}"));
        let v = num(v);
        match k {
            "a" => a = v as u16,
            "b" => b = v as u16,
            "x" => x = v as u16,
            "own" => own = Some(v as u8),
            _ => panic!("{row}: unknown operand {k}"),
        }
    }
    assert!(
        !kicked || code == act::CAST,
        "{row}: only a CAST carries the kicked bit"
    );
    let carrier = if OWNER_IN_B.contains(&code) { b } else { a };
    let names_object = !NO_OWNER.contains(&code) && carrier != 0 && !is_seat_ref(carrier);
    assert_eq!(
        own.is_some(),
        names_object,
        "{row}: {s}: flags carry an owner exactly when the operand names an object"
    );
    let flags = owner_flag(own) | if kicked { KICKED } else { 0 };
    let packed = pack(code, a, b, x, flags);
    let u = unpack(packed);
    assert_eq!((u.act, u.x), (code, x), "{row}: {s} round trip");
    assert_eq!(flag_owner(u.flags), own, "{row}: {s} owner round trip");
    packed
}

#[test]
fn every_fixture_row_packs_to_its_stated_bytes() {
    let mut ids = BTreeSet::new();
    let mut acts_seen = BTreeSet::new();
    let mut kinds_seen = BTreeSet::new();
    let mut rows = 0usize;
    for line in FIXTURE
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let c: Vec<&str> = line.split('\t').collect();
        assert_eq!(c.len(), 9, "decisions.tsv column count: {line}");
        let id = c[0];
        assert!(ids.insert(id), "duplicate fixture id {id}");
        let k = KINDS
            .iter()
            .find(|(n, _)| *n == c[1])
            .unwrap_or_else(|| panic!("{id}: unknown kind {}", c[1]))
            .1;
        kinds_seen.insert(k);
        if c[2] != "0" {
            let p = unpack(symbolic(c[2], id));
            assert!(
                [act::CAST, act::ACTIVATE, act::ORDER].contains(&p.act),
                "{id}: a purpose is a CAST, ACTIVATE or ORDER (grain rule 10)"
            );
            assert_eq!((p.b, p.x), (0, 0), "{id}: a purpose names its object only");
        }
        let mut opts: Vec<u64> = c[3].split(';').map(|s| symbolic(s.trim(), id)).collect();
        sort_options(&mut opts);
        assert!(
            opts.len() >= 2,
            "{id}: a one-option decision is elided, never posed"
        );
        assert!(
            opts.windows(2).all(|w| w[0] < w[1]),
            "{id}: two options share one canonical action"
        );
        for &o in &opts {
            acts_seen.insert(unpack(o).act);
        }
        let want: Vec<u64> = c[4]
            .split(',')
            .map(|h| parse_hex64(h).expect("expected hex"))
            .collect();
        let got_hex: Vec<String> = opts.iter().map(|o| format!("{o:016x}")).collect();
        assert_eq!(opts, want, "{id}: options pack to {}", got_hex.join(","));
        assert_eq!(
            options_hash(&opts),
            parse_hex64(c[5]).expect("hash hex"),
            "{id}: options-hash"
        );
        rows += 1;
    }
    // A new action or kind is a contract change: it needs a row here first.
    for (n, a) in ACTS {
        assert!(acts_seen.contains(a), "no fixture row uses {n}");
    }
    for (n, k) in KINDS {
        assert!(kinds_seen.contains(k), "no fixture row poses kind {n}");
    }
    assert!(rows >= 25, "decisions.tsv shrank to {rows} rows");
}

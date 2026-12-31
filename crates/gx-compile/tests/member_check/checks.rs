//! Helpers and regression tests for `member_check` (#7692).
//!
//! No per-card baseline list and no older-card shape suppression (`GX_MEMBER_OLD` is disallowed):
//! `member_check` is a hand tool of the integrator that accepts harmless findings only by an
//! explicit CR-cited rule in `HARMLESS`, `DEFAULTS`, or `same_meaning`.

use super::runner::{
    Collector, IdsMode, RunConfig, RunSummary, evaluate_batch, is_truthy, require_ids,
    resolve_wanted,
};
use super::*;
use gx_front::lower::index::Index;

/// `v` without the member or item at `way`.
pub(super) fn without(v: &Value, way: &[Step]) -> Value {
    let mut out = v.clone();
    let (last, up) = way.split_last().expect("not the root");
    match (at_mut(&mut out, up), last) {
        (Value::Obj(ms), Step::Member(i)) => drop(ms.remove(*i)),
        (Value::Arr(a), Step::Item(i)) => drop(a.remove(*i)),
        _ => unreachable!("the way was read from this tree"),
    }
    out
}

/// Other legal values for `v`, which sits at `path`.
pub(super) fn others(v: &Value, path: &str, seen: &Seen) -> Vec<Value> {
    let mut out = match v {
        Value::Bool(b) => return vec![Value::Bool(!b)],
        Value::Int(i) => vec![Value::Int(i.checked_add(1).unwrap_or_else(|| i - 1))],
        Value::Uint(u) => vec![Value::Uint(u.checked_add(1).unwrap_or_else(|| u - 1))],
        _ => Vec::new(),
    };
    let same = kind(v);
    let found = seen.get(path).into_iter().flatten();
    out.extend(found.filter(|o| kind(o) != same).take(SWAPS).cloned());
    out
}

/// Whether `v` says something by which one it is: a word, a number, a flag or a tagged value.
pub(super) fn word(v: &Value) -> bool {
    match v {
        Value::Obj(ms) => ms.len() == 1 || v.get("kind").is_some(),
        Value::Arr(_) | Value::Null => false,
        _ => true,
    }
}

/// The first 160 characters of `v`.
pub(super) fn one_line(v: &Value) -> String {
    format!("{}", Short(v)).chars().take(160).collect()
}

/// A value on one line.
struct Short<'a>(&'a Value);

impl std::fmt::Display for Short<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self.0 {
            Value::Null => write!(f, "null"),
            Value::Bool(b) => write!(f, "{b}"),
            Value::Int(i) => write!(f, "{i}"),
            Value::Uint(u) => write!(f, "{u}"),
            Value::Num(n) => write!(f, "{n}"),
            Value::Str(s) => write!(f, "{s:?}"),
            Value::Arr(a) => {
                write!(f, "[")?;
                a.iter().try_for_each(|v| write!(f, "{},", Short(v)))?;
                write!(f, "]")?;
                Ok(())
            }
            Value::Obj(ms) => {
                write!(f, "{{")?;
                ms.iter()
                    .try_for_each(|(k, v)| write!(f, "{k}:{},", Short(v)))?;
                write!(f, "}}")
            }
        }
    }
}

/// Rejects `GX_MEMBER_OLD`: shapes are accepted only by an explicit CR-cited rule in
/// `HARMLESS`, `DEFAULTS`, or `same_meaning`, never because an older card already shows them.
pub(super) fn reject_old_shape_suppression(has_old: bool) -> Result<(), &'static str> {
    if has_old {
        Err(
            "GX_MEMBER_OLD is disallowed: accept a shape only by a CR-cited rule in HARMLESS, DEFAULTS, or same_meaning",
        )
    } else {
        Ok(())
    }
}

fn synthetic_rec(id: &str, json: &str) -> FaceRec {
    FaceRec {
        oracle_id: id.to_owned(),
        face_index: 0,
        layout: "normal".to_owned(),
        pool: true,
        status: "unique".to_owned(),
        readings: 1,
        card: gx_front::json::parse(json.as_bytes()).expect("valid json"),
        printed_pt: "Absent".to_owned(),
        name: "Stand-In Card".to_owned(),
        meld: None,
    }
}

/// Loads one sample card's [`FaceRec`] records through the byte-range [`Index`] without decoding
/// the whole release (falling back to a release scan only in read-only in-memory index mode).
fn sample_faces(rel: &ogram::Release, idx: &Index, id: &str) -> Vec<FaceRec> {
    if let Some(recs) = idx.faces_of(id).expect("indexed faces decode") {
        return recs;
    }
    let mut out = Vec::new();
    rel.faces(|r, _| {
        if r.pool && r.oracle_id == id {
            out.push(r.clone());
        }
    })
    .expect("the faces decode");
    out.sort_by_key(|r| r.face_index);
    out
}

#[test]
fn a_member_is_dropped_and_swapped_where_it_sits() {
    let v = gx_front::json::parse(br#"{"a":{"b":["x","y"]},"c":"z"}"#).expect("json");
    let way = [Step::Member(0), Step::Member(0), Step::Item(0)];
    let less = gx_front::json::parse(br#"{"a":{"b":["y"]},"c":"z"}"#).expect("json");
    assert_eq!(without(&v, &way), less);
    let mut seen = Seen::new();
    collect(&v, "", &mut seen);
    assert_eq!(
        others(&Value::Str("x".into()), ".a.b[]", &seen),
        [Value::Str("y".into())]
    );
}

/// Two findings on the same card at the same unindexed path but different array positions must
/// produce distinct keys and printed lines so neither can mask the other.
#[test]
fn distinct_positions_do_not_mask_each_other() {
    let rec = synthetic_rec(
        "34f9c2a9-ca7c-4a02-aec5-e8f407d09580",
        r#"{"ops":[{"note":"first"},{"keep":true},{"note":"second"}]}"#,
    );
    let seen = Seen::new();
    let (found, _, _) = check_with(
        vec![rec],
        &seen,
        false,
        |_| {},
        |recs| {
            let ops = recs[0].card.get("ops")?.arr()?;
            let keeps = ops.iter().filter(|o| o.get("keep").is_some()).count();
            Some(format!("ops:{}:{keeps}", ops.len()))
        },
    )
    .expect("compiles");
    let notes: Vec<&Found> = found.iter().filter(|f| f.path == "ops[].note").collect();
    assert_eq!(notes.len(), 2, "expected both positions: {notes:?}");
    let keys: BTreeSet<_> = notes.iter().map(|f| f.key()).collect();
    assert_eq!(keys.len(), 2, "keys must include array index");
    assert_eq!(notes[0].pos, "ops[0].note");
    assert_eq!(notes[1].pos, "ops[2].note");
    assert!(notes[0].line.contains("ops[0].note"));
    assert!(notes[1].line.contains("ops[2].note"));
}

#[test]
fn single_element_union_has_same_meaning() {
    let v = |s: &str| gx_front::json::parse(s.as_bytes()).expect("json");
    let single = v(r#"{"args":1,"kind":"Selected"}"#);
    let union_one = v(r#"{"args":[{"args":1,"kind":"Selected"}],"kind":"Union"}"#);
    let union_two =
        v(r#"{"args":[{"args":1,"kind":"Selected"},{"args":2,"kind":"Selected"}],"kind":"Union"}"#);
    assert!(same_meaning(&union_one, &[], &union_one, &single));
    assert!(same_meaning(&single, &[], &single, &union_one));
    assert!(!same_meaning(&union_two, &[], &union_two, &single));
}

/// Cards seen in a library are those still there; on the battlefield, or of another look, they are not
/// the same words (CR 400.7).
#[test]
fn seen_cards_still_in_their_zone_have_same_meaning() {
    let v = |s: &str| gx_front::json::parse(s.as_bytes()).expect("json");
    let within = |n: u8, zone: &str| {
        v(&format!(
            r#"{{"args":{{"objects":{{"args":{n},"kind":"Observed"}},"zone":"{zone}"}},"kind":"InZone"}}"#
        ))
    };
    let seen = v(r#"{"args":0,"kind":"Observed"}"#);
    let there = within(0, "Library");
    assert!(same_meaning(&seen, &[], &seen, &there));
    assert!(same_meaning(&there, &[], &there, &seen));
    for other in [within(1, "Library"), within(0, "Battlefield")] {
        assert!(!same_meaning(&seen, &[], &seen, &other));
    }
}

#[test]
fn up_to_targets_match_any_number_only_against_the_distributed_amount() {
    let parse = |s: &str| gx_front::json::parse(s.as_bytes()).expect("json");
    let build = |count: &str, amount: &str| {
        parse(&format!(
            r#"{{"targets":[{{"count":{{"UpTo":{{"args":{count},"kind":"Constant"}}}},"distribute":{{"args":{{"args":{amount},"kind":"Constant"}},"kind":"DistributionUpTo"}}}}]}}"#
        ))
    };
    let way = [Step::Member(0), Step::Item(0), Step::Member(0)];
    let count_at = |tree: &Value| {
        tree.get("targets").unwrap().arr().unwrap()[0]
            .get("count")
            .unwrap()
            .clone()
    };
    let any = Value::Str("AnyNumber".into());
    let same = build("5", "5");
    let count = count_at(&same);
    assert!(same_meaning(&same, &way, &count, &any));
    assert!(same_meaning(&same, &way, &any, &count));
    let different = build("2", "5");
    let count = count_at(&different);
    assert!(!same_meaning(&different, &way, &count, &any));
    assert!(!same_meaning(&different, &way, &any, &count));
    let unreadable = parse(
        r#"{"targets":[{"count":{"UpTo":{"args":5,"kind":"Constant"}},"distribute":{"kind":"DistributionUpTo"}}]}"#,
    );
    let count = count_at(&unreadable);
    assert!(!same_meaning(&unreadable, &way, &count, &any));
}

#[test]
fn life_gain_measure_is_the_same_only_for_existence_and_zero() {
    let parse = |s: &str| gx_front::json::parse(s.as_bytes()).expect("json");
    let build = |comparison: &str, n: i32| {
        let json = r#"{"condition":{"kind":"Compare","args":{"left":{"kind":"EventHistory","args":{"event":{"Player":{"event":"GainsLife"}},"measure":"Occurrences","window":"ThisTurn"}},"test":{"kind":"Compare","args":{"comparison":"@C@","value":{"kind":"Constant","args":@N@}}}}}}"#
            .replace("@C@", comparison)
            .replace("@N@", &n.to_string());
        parse(&json)
    };
    let way = [
        Step::Member(0),
        Step::Member(1),
        Step::Member(0),
        Step::Member(1),
        Step::Member(1),
    ];
    let measure = |tree: &Value| {
        let left = tree
            .get("condition")
            .unwrap()
            .get("args")
            .unwrap()
            .get("left")
            .unwrap();
        left.get("args").unwrap().get("measure").unwrap().clone()
    };
    let total = Value::Str("TotalAmount".into());
    for (comparison, n) in [
        ("GreaterOrEqual", 1),
        ("Less", 1),
        ("Greater", 0),
        ("LessOrEqual", 0),
        ("Equal", 0),
    ] {
        let tree = build(comparison, n);
        let m = measure(&tree);
        assert!(
            same_meaning(&tree, &way, &m, &total),
            "accepted {comparison} {n}"
        );
        assert!(
            same_meaning(&tree, &way, &total, &m),
            "accepted reversed {comparison} {n}"
        );
    }
    for (comparison, n) in [
        ("GreaterOrEqual", 2),
        ("Less", 2),
        ("Greater", 1),
        ("LessOrEqual", 1),
        ("Equal", 1),
        ("NotEqual", 0),
    ] {
        let tree = build(comparison, n);
        let m = measure(&tree);
        assert!(
            !same_meaning(&tree, &way, &m, &total),
            "rejected {comparison} {n}"
        );
        assert!(
            !same_meaning(&tree, &way, &total, &m),
            "rejected reversed {comparison} {n}"
        );
    }
}

#[test]
fn skips_member_consumed_with_reason() {
    let rec = synthetic_rec(
        "11111111-1111-1111-1111-111111111111",
        r#"{"flavor_note":"ignored","value":3}"#,
    );
    let seen = Seen::new();
    let (found, _, _) = check_with(
        vec![rec],
        &seen,
        false,
        |r| {
            if let Some(note) = r.card.get("flavor_note") {
                fields::consume(note, "CR 207.2 synthetic consumed note");
            }
        },
        |recs| {
            let v = recs[0].card.get("value")?.int()?;
            Some(format!("val:{v}"))
        },
    )
    .expect("compiles");
    assert!(
        found.is_empty(),
        "consumed member must not be reported: {:?}",
        found.iter().map(|f| &f.line).collect::<Vec<_>>()
    );
}

#[test]
fn integer_bounds_do_not_overflow() {
    let seen = Seen::new();
    for v in [
        Value::Uint(0),
        Value::Uint(u64::MAX),
        Value::Int(i64::MIN),
        Value::Int(i64::MAX),
    ] {
        let out = others(&v, ".n", &seen);
        assert_eq!(out.len(), 1);
        assert_ne!(out[0], v);
    }
}

#[test]
fn old_shape_suppression_is_refused() {
    assert!(reject_old_shape_suppression(true).is_err());
    assert!(reject_old_shape_suppression(false).is_ok());
}

/// Every yes/no (`Value::Bool`) member must be tried both ways (`false -> true` and
/// `true -> false`) so a dropped `regeneration: false` (CR 701.19c) or `preventable: false`
/// (CR 615.12) is caught rather than skipped as blank.
#[test]
fn yes_no_member_is_tried_both_ways() {
    let seen = Seen::new();
    let destroy_false = synthetic_rec(
        "22222222-2222-2222-2222-222222222222",
        r#"{"op":{"kind":"Destroy","regeneration":false}}"#,
    );
    let destroy_true = synthetic_rec(
        "33333333-3333-3333-3333-333333333333",
        r#"{"op":{"kind":"Destroy","regeneration":true}}"#,
    );
    let damage_false = synthetic_rec(
        "44444444-4444-4444-4444-444444444444",
        r#"{"op":{"kind":"DealDamage","preventable":false}}"#,
    );

    // Clean reader: `regeneration: false` produces no finding; `regeneration: true` is a `drop`
    // accepted by DEFAULTS (CR 701.19c).
    let clean_destroy = |recs: &[FaceRec]| {
        let op = recs[0].card.get("op")?;
        let kind = op.get("kind")?.str()?;
        let regen = match op.get("regeneration") {
            Some(Value::Bool(b)) => *b,
            _ => true,
        };
        Some(format!("{kind}:regen={regen}"))
    };
    let (found, _, _) = check_with(
        vec![destroy_false.clone()],
        &seen,
        false,
        |_| {},
        clean_destroy,
    )
    .expect("compiles");
    assert!(found.is_empty(), "clean regeneration:false: {found:?}");
    let (found, _, quiet) = check_with(
        vec![destroy_true.clone()],
        &seen,
        false,
        |_| {},
        clean_destroy,
    )
    .expect("compiles");
    assert!(found.is_empty(), "clean regeneration:true: {found:?}");
    assert_eq!(quiet, 1, "regeneration:true default counted as quiet");

    // Dropped-flag mutant (ignores `regeneration`): caught on BOTH `false` and `true` as `inert`.
    let dropped_destroy = |recs: &[FaceRec]| {
        let kind = recs[0].card.get("op")?.get("kind")?.str()?;
        Some(format!("{kind}:regen=true"))
    };
    let (found, _, _) = check_with(
        vec![destroy_false.clone()],
        &seen,
        false,
        |_| {},
        dropped_destroy,
    )
    .expect("compiles");
    assert_eq!(found.len(), 1, "dropped regeneration:false: {found:?}");
    assert_eq!(found[0].class, "inert");
    assert_eq!(found[0].pos, "op.regeneration");

    let (found, _, _) =
        check_with(vec![destroy_true], &seen, false, |_| {}, dropped_destroy).expect("compiles");
    assert_eq!(
        found.len(),
        1,
        "inert regeneration:true must not be hidden by DEFAULTS: {found:?}"
    );
    assert_eq!(found[0].class, "inert");
    assert_eq!(found[0].pos, "op.regeneration");

    // Presence-only mutant (refuses missing key, ignores bool value): caught as `swap`.
    let swap_destroy = |recs: &[FaceRec]| {
        let op = recs[0].card.get("op")?;
        let kind = op.get("kind")?.str()?;
        if !matches!(op.get("regeneration"), Some(Value::Bool(_))) {
            return None;
        }
        Some(format!("{kind}:regen=true"))
    };
    let (found, _, _) =
        check_with(vec![destroy_false], &seen, false, |_| {}, swap_destroy).expect("compiles");
    assert_eq!(found.len(), 1, "swapped regeneration:false: {found:?}");
    assert_eq!(found[0].class, "swap");
    assert_eq!(found[0].pos, "op.regeneration");

    // Dropped `preventable: false` (CR 615.12): caught as `inert`.
    let dropped_damage = |recs: &[FaceRec]| {
        let kind = recs[0].card.get("op")?.get("kind")?.str()?;
        Some(format!("{kind}:preventable=true"))
    };
    let (found, _, _) =
        check_with(vec![damage_false], &seen, false, |_| {}, dropped_damage).expect("compiles");
    assert_eq!(found.len(), 1, "dropped preventable:false: {found:?}");
    assert_eq!(found[0].class, "inert");
    assert_eq!(found[0].pos, "op.preventable");
}

/// Real-reader regression test for #7692 using a tiny targeted sample loaded through [`Index`]
/// (keeping runtime <= 2 s instead of scanning all ~27k cards):
///
/// 1. `pick-at-random-dropped` drops `AtRandom` inside `gx_front::lower::lanes::pick_set`.
///    The real `member_check` catches the drop directly on `1e36a42f`, where removing `constraints`
///    still routes through `pick_set`. On `b01465ea`, the toggle flips `at_random: true -> false`
///    in `lower::judge`, while removing `constraints` makes `choose_act` intercept and refuse it.
/// 2. `destroy-drops-regeneration` drops `regeneration: false` (CR 701.19c) inside
///    `gx_front::lower::ability::destroy`. Trying yes/no words both ways catches it on `96ce2403`.
#[test]
fn real_at_random_and_regeneration_mutants_are_caught() {
    const CAUGHT: &str = "1e36a42f-58e2-49bc-8c14-7f75e1d8ef98";
    const SHADOWED: &str = "b01465ea-cab9-4a59-81a6-8db4648b89f4";
    const NO_REGEN: &str = "96ce2403-4607-440a-92ae-80aceb458c5d";
    let Some(dir) = ogram::default_dir() else {
        assert!(
            std::env::var_os("GX_ORACLE_REQUIRE").is_none(),
            "{}",
            ogram::ABSENT
        );
        eprintln!(
            "real_at_random_and_regeneration_mutants_are_caught: SKIP: {}",
            ogram::ABSENT
        );
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let idx = Index::open(&rel).expect("the lowered index opens");
    let caught_recs = sample_faces(&rel, &idx, CAUGHT);
    let shadowed_recs = sample_faces(&rel, &idx, SHADOWED);
    let noregen_recs = sample_faces(&rel, &idx, NO_REGEN);
    assert!(!caught_recs.is_empty(), "expected {CAUGHT} in release");
    assert!(!shadowed_recs.is_empty(), "expected {SHADOWED} in release");
    assert!(!noregen_recs.is_empty(), "expected {NO_REGEN} in release");

    let schema = Schema::new(&rel.schema).expect("the schema");
    let seen = Seen::new();
    let is_at_random = |f: &Found| {
        f.id == CAUGHT
            && (f.path.ends_with(".constraints") || f.path.ends_with(".constraints[]"))
            && f.line.contains("AtRandom")
    };

    let (clean, _, _) = gx_front::toggle::with(None, || {
        check(&schema, caught_recs.clone(), &[], &seen).expect("compiles cleanly")
    });
    assert!(
        !clean.iter().any(is_at_random),
        "clean reader must not ignore AtRandom: {:?}",
        clean.iter().map(|f| &f.line).collect::<Vec<_>>()
    );

    let (mutant, _, _) = gx_front::toggle::with(Some("pick-at-random-dropped"), || {
        check(&schema, caught_recs, &[], &seen).expect("compiles with mutant")
    });
    let hit: Vec<&Found> = mutant.iter().filter(|f| is_at_random(f)).collect();
    assert_eq!(
        hit.len(),
        1,
        "expected AtRandom mutant to be caught once on {CAUGHT}, got: {:?}",
        mutant.iter().map(|f| &f.line).collect::<Vec<_>>()
    );
    assert!(
        hit[0].pos.contains('['),
        "printed position must include array index: {}",
        hit[0].line
    );

    // Verify `pick-at-random-dropped` also flips `at_random` on `b01465ea` via `lower::judge`.
    let clean_ir = gx_front::toggle::with(None, || {
        format!(
            "{:?}",
            lower::judge(&schema, &shadowed_recs[0])
                .expect("clean")
                .card
                .abilities
        )
    });
    let mutant_ir = gx_front::toggle::with(Some("pick-at-random-dropped"), || {
        format!(
            "{:?}",
            lower::judge(&schema, &shadowed_recs[0])
                .expect("mutant")
                .card
                .abilities
        )
    });
    assert!(clean_ir.contains("at_random: true"), "clean IR: {clean_ir}");
    assert!(
        mutant_ir.contains("at_random: false"),
        "mutant IR: {mutant_ir}"
    );

    // Verify dropped `regeneration: false` (CR 701.19c) is caught on real card `96ce2403`.
    let is_regen = |f: &Found| f.id == NO_REGEN && f.path.ends_with(".regeneration");
    let (clean_nr, _, _) = gx_front::toggle::with(None, || {
        check(&schema, noregen_recs.clone(), &[], &seen).expect("compiles cleanly")
    });
    assert!(
        !clean_nr.iter().any(is_regen),
        "clean reader must not ignore regeneration:false on {NO_REGEN}: {:?}",
        clean_nr.iter().map(|f| &f.line).collect::<Vec<_>>()
    );
    let (mutant_nr, _, _) = gx_front::toggle::with(Some("destroy-drops-regeneration"), || {
        check(&schema, noregen_recs, &[], &seen).expect("compiles with mutant")
    });
    let regen_hit: Vec<&Found> = mutant_nr.iter().filter(|f| is_regen(f)).collect();
    assert_eq!(
        regen_hit.len(),
        1,
        "expected regeneration:false mutant to be caught once on {NO_REGEN}, got: {:?}",
        mutant_nr.iter().map(|f| &f.line).collect::<Vec<_>>()
    );
    assert_eq!(regen_hit[0].class, "inert");
    assert!(
        regen_hit[0].pos.contains('['),
        "printed position must include array index: {}",
        regen_hit[0].line
    );
}

fn synthetic_eval(recs: &[FaceRec]) -> Option<String> {
    let v = recs[0].card.get("value")?.int()?;
    Some(format!("val:{v}"))
}

fn run_synthetic(
    mode: IdsMode<'_>,
    skip: &BTreeSet<String>,
    pool: &[FaceRec],
    fail: bool,
) -> (RunSummary, Result<(), String>) {
    let (asked_explicit, wanted) = resolve_wanted(mode, skip);
    let mut collector = Collector::new(&wanted);
    if !wanted.is_empty() {
        for r in pool {
            collector.push(r);
        }
    }
    let (faces, missing, seen) = collector.finish();
    evaluate_batch(
        &faces,
        &seen,
        missing,
        RunConfig {
            asked_explicit,
            fail,
            threads: 1,
        },
        |recs, s| check_with(recs, s, false, |_| {}, synthetic_eval),
    )
}

/// With `GX_MEMBER_FAIL`, an explicitly asked id that is absent from the release pool must fail
/// even when other asked cards compile cleanly.
#[test]
fn fail_when_asked_id_not_in_release() {
    const PRESENT: &str = "11111111-1111-1111-1111-111111111111";
    const NON_POOL: &str = "22222222-2222-2222-2222-222222222222";
    const MISSING_FULL: &str = "99999999-9999-9999-9999-999999999999";
    const MISSING_PREFIX: &str = "deadbeef";
    let mut non_pool = synthetic_rec(NON_POOL, r#"{"value":2}"#);
    non_pool.pool = false;
    let pool = [synthetic_rec(PRESENT, r#"{"value":1}"#), non_pool];
    let skip = BTreeSet::new();

    // Mixed batch: one card compiles cleanly, three asked ids are missing from the release pool.
    let asked = vec![
        PRESENT[..8].to_owned(),
        NON_POOL.to_owned(),
        MISSING_FULL.to_owned(),
        MISSING_PREFIX.to_owned(),
    ];
    let (summary, verdict) = run_synthetic(IdsMode::Explicit(&asked), &skip, &pool, true);
    assert_eq!(summary.compiled, 1);
    assert_eq!(summary.missing, vec![NON_POOL, MISSING_FULL, MISSING_PREFIX]);
    let err = verdict.expect_err("GX_MEMBER_FAIL must fail when an asked id is not in release");
    assert!(err.contains("not in release"), "{err}");
    assert!(err.contains(NON_POOL), "{err}");
    assert!(err.contains(MISSING_FULL), "{err}");
    assert!(err.contains(MISSING_PREFIX), "{err}");

    // Without GX_MEMBER_FAIL, missing ids are reported without failing.
    let (_, ok) = run_synthetic(IdsMode::Explicit(&asked), &skip, &pool, false);
    assert!(ok.is_ok(), "unexpected error without GX_MEMBER_FAIL: {ok:?}");

    // Control: when every asked id is in the release and compiles cleanly, GX_MEMBER_FAIL passes.
    let ok_asked = vec![PRESENT[..8].to_owned()];
    let (summary, verdict) = run_synthetic(IdsMode::Explicit(&ok_asked), &skip, &pool, true);
    assert_eq!(summary.compiled, 1);
    assert!(summary.missing.is_empty());
    assert!(verdict.is_ok(), "expected clean pass: {verdict:?}");
}

/// With `GX_MEMBER_FAIL`, an explicitly asked card that is in the release but fails to compile
/// must fail even when another asked card compiles cleanly.
#[test]
fn fail_when_asked_card_does_not_compile() {
    const GOOD: &str = "33333333-3333-3333-3333-333333333333";
    const BAD: &str = "44444444-4444-4444-4444-444444444444";
    let pool = [
        synthetic_rec(GOOD, r#"{"value":1}"#),
        // Missing `value` makes `synthetic_eval` return `None` (refused / does not compile).
        synthetic_rec(BAD, r#"{"unsupported":true}"#),
    ];
    let skip = BTreeSet::new();
    let asked = vec![GOOD.to_owned(), BAD.to_owned()];

    let (summary, verdict) = run_synthetic(IdsMode::Explicit(&asked), &skip, &pool, true);
    assert_eq!(summary.found_cards, 2);
    assert_eq!(summary.compiled, 1);
    assert!(summary.missing.is_empty());
    assert_eq!(summary.refused, vec![BAD]);
    let err = verdict.expect_err("GX_MEMBER_FAIL must fail when an asked card does not compile");
    assert!(err.contains("do not compile"), "{err}");
    assert!(err.contains(BAD), "{err}");

    // Without GX_MEMBER_FAIL, refused cards are reported without failing.
    let (_, ok) = run_synthetic(IdsMode::Explicit(&asked), &skip, &pool, false);
    assert!(ok.is_ok(), "unexpected error without GX_MEMBER_FAIL: {ok:?}");

    // In `--new` (`IdsMode::All`), an uncompilable lowerable card does not fail the run as long as
    // at least one new card compiles and has no findings.
    let (_, all_ok) = run_synthetic(IdsMode::All(&asked), &skip, &pool, true);
    assert!(all_ok.is_ok(), "--new with 1 compiled card must pass: {all_ok:?}");
}

/// With `GX_MEMBER_FAIL`, checking 0 cards must fail in both explicit (`--ids`) and `--new`
/// (`IdsMode::All` + `GX_MEMBER_SKIP`) modes.
#[test]
fn fail_when_zero_cards_checked_including_new_mode() {
    const EXISTING: &str = "55555555-5555-5555-5555-555555555555";
    const REFUSED: &str = "66666666-6666-6666-6666-666666666666";
    let pool = [
        synthetic_rec(EXISTING, r#"{"value":1}"#),
        synthetic_rec(REFUSED, r#"{"unsupported":true}"#),
    ];

    // `--new` mode when census.ids already skips every card in `all`: 0 found, 0 checked.
    let all_ids = vec![EXISTING.to_owned()];
    let skip_all: BTreeSet<String> = [EXISTING.to_owned()].into_iter().collect();
    let (summary, verdict) = run_synthetic(IdsMode::All(&all_ids), &skip_all, &pool, true);
    assert_eq!(summary.found_cards, 0);
    assert_eq!(summary.compiled, 0);
    let err = verdict.expect_err("--new with 0 unskipped cards must fail under GX_MEMBER_FAIL");
    assert!(err.contains("0 cards checked"), "{err}");

    // `--new` mode when unskipped lowerable cards exist but none compile: 1 found, 0 checked.
    let all_with_refused = vec![EXISTING.to_owned(), REFUSED.to_owned()];
    let (summary, verdict) =
        run_synthetic(IdsMode::All(&all_with_refused), &skip_all, &pool, true);
    assert_eq!(summary.found_cards, 1);
    assert_eq!(summary.compiled, 0);
    assert_eq!(summary.refused, vec![REFUSED]);
    let err = verdict.expect_err("--new with 0 compiled cards must fail under GX_MEMBER_FAIL");
    assert!(err.contains("0 cards checked"), "{err}");

    // Explicit `--ids` with an empty id file: 0 found, 0 checked.
    let empty: Vec<String> = Vec::new();
    let no_skip = BTreeSet::new();
    let (summary, verdict) = run_synthetic(IdsMode::Explicit(&empty), &no_skip, &pool, true);
    assert_eq!(summary.compiled, 0);
    let err = verdict.expect_err("empty --ids must fail under GX_MEMBER_FAIL");
    assert!(err.contains("0 cards checked"), "{err}");

    // Without GX_MEMBER_FAIL, 0 checked cards does not fail.
    let (_, ok) = run_synthetic(IdsMode::All(&all_ids), &skip_all, &pool, false);
    assert!(ok.is_ok(), "unexpected error without GX_MEMBER_FAIL: {ok:?}");
}

/// For boolean fields whose default is `false`, written `false` equals omitted (`drop` is quiet),
/// while `true` against not written, `inert` `false`, and `false` against not written on a
/// default-`true` field (`.regeneration`, CR 701.19c) all remain findings.
#[test]
fn default_false_equals_absent_but_true_vs_absent_is_a_finding() {
    let seen = Seen::new();
    let flag_false = synthetic_rec(
        "77777777-7777-7777-7777-777777777777",
        r#"{"op":{"kind":"Enter","tapped":false}}"#,
    );
    let flag_true = synthetic_rec(
        "88888888-8888-8888-8888-888888888888",
        r#"{"op":{"kind":"Enter","tapped":true}}"#,
    );
    let regen_false = synthetic_rec(
        "99999999-9999-9999-9999-999999999999",
        r#"{"op":{"kind":"Destroy","regeneration":false}}"#,
    );

    // Clean default-false reader: `tapped: false` equals omitted (`drop` quiet); `tapped: true`
    // differs from omitted (no finding, 0 quiet).
    let clean_default_false = |recs: &[FaceRec]| {
        let op = recs[0].card.get("op")?;
        let kind = op.get("kind")?.str()?;
        let tapped = matches!(op.get("tapped"), Some(Value::Bool(true)));
        Some(format!("{kind}:tapped={tapped}"))
    };
    let (found, _, quiet) = check_with(
        vec![flag_false.clone()],
        &seen,
        false,
        |_| {},
        clean_default_false,
    )
    .expect("compiles");
    assert!(found.is_empty(), "default-false drop should be quiet: {found:?}");
    assert_eq!(quiet, 1, "default-false drop counted as quiet");

    let (found, _, quiet) = check_with(
        vec![flag_true.clone()],
        &seen,
        false,
        |_| {},
        clean_default_false,
    )
    .expect("compiles");
    assert!(found.is_empty(), "clean tapped:true: {found:?}");
    assert_eq!(quiet, 0);

    // Buggy reader treating absent as `true` (so `true` == omitted, while `false` differs ->
    // `drop` on `true`): `true` against not written MUST still be a finding.
    let buggy_absent_is_true = |recs: &[FaceRec]| {
        let op = recs[0].card.get("op")?;
        let kind = op.get("kind")?.str()?;
        let tapped = !matches!(op.get("tapped"), Some(Value::Bool(false)));
        Some(format!("{kind}:tapped={tapped}"))
    };
    let (found, _, _) = check_with(
        vec![flag_true.clone()],
        &seen,
        false,
        |_| {},
        buggy_absent_is_true,
    )
    .expect("compiles");
    assert_eq!(
        found.len(),
        1,
        "true against not written must still be a finding: {found:?}"
    );
    assert_eq!(found[0].class, "drop");
    assert_eq!(found[0].pos, "op.tapped");

    // Buggy reader ignoring `tapped` completely: `inert` MUST still be a finding on `false` too.
    let ignored = |recs: &[FaceRec]| {
        let kind = recs[0].card.get("op")?.get("kind")?.str()?;
        Some(format!("{kind}:tapped=false"))
    };
    let (found, _, _) =
        check_with(vec![flag_false], &seen, false, |_| {}, ignored).expect("compiles");
    assert_eq!(found.len(), 1, "inert false must still be a finding: {found:?}");
    assert_eq!(found[0].class, "inert");
    assert_eq!(found[0].pos, "op.tapped");

    let (found, _, _) =
        check_with(vec![flag_true], &seen, false, |_| {}, ignored).expect("compiles");
    assert_eq!(found.len(), 1, "inert true must still be a finding: {found:?}");
    assert_eq!(found[0].class, "inert");
    assert_eq!(found[0].pos, "op.tapped");

    // Default-true field (`.regeneration`, CR 701.19c): a buggy reader that defaults omitted to
    // `false` (`drop` on `false`) MUST still be a finding.
    let buggy_regen_defaults_false = |recs: &[FaceRec]| {
        let op = recs[0].card.get("op")?;
        let kind = op.get("kind")?.str()?;
        let regen = matches!(op.get("regeneration"), Some(Value::Bool(true)));
        Some(format!("{kind}:regen={regen}"))
    };
    let (found, _, _) = check_with(
        vec![regen_false],
        &seen,
        false,
        |_| {},
        buggy_regen_defaults_false,
    )
    .expect("compiles");
    assert_eq!(
        found.len(),
        1,
        "false vs absent on default-true field must remain a finding: {found:?}"
    );
    assert_eq!(found[0].class, "drop");
    assert_eq!(found[0].pos, "op.regeneration");
}

/// With `GX_MEMBER_FAIL=1` set and `GX_MEMBER_IDS` unset or empty, the hand tool must fail
/// instead of printing `SKIP` and passing.
#[test]
fn fail_when_fail_flag_set_without_ids() {
    use std::ffi::OsStr;

    assert!(!is_truthy(None));
    assert!(!is_truthy(Some(OsStr::new(""))));
    assert!(!is_truthy(Some(OsStr::new("0"))));
    assert!(is_truthy(Some(OsStr::new("1"))));
    assert!(is_truthy(Some(OsStr::new("true"))));

    // Plain `cargo test` (fail = false) skips cleanly when GX_MEMBER_IDS is unset or blank.
    assert_eq!(require_ids(None, false), Ok(None));
    assert_eq!(require_ids(Some(""), false), Ok(None));
    assert_eq!(require_ids(Some("   "), false), Ok(None));

    // With GX_MEMBER_FAIL=1 (fail = true), unset or blank GX_MEMBER_IDS must error.
    for raw in [None, Some(""), Some("   ")] {
        let err = require_ids(raw, true)
            .expect_err("GX_MEMBER_FAIL=1 without GX_MEMBER_IDS must fail");
        assert!(err.contains(FAIL), "{err}");
        assert!(err.contains(IDS), "{err}");
    }

    // With GX_MEMBER_IDS set, returns the trimmed value.
    assert_eq!(require_ids(Some("all"), true), Ok(Some("all".to_owned())));
}

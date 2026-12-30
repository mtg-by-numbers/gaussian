//! Lowering of per-object this-turn history candidate filters
//! (`EnteredThisTurn`, `WasDealtDamageThisTurn`, `AttackedThisTurn`, and
//! `DealtDamageThisTurn`, positive and negated) in `gx-front`
//! (CR 115.1, 120.2a, 120.3, 120.3d, 400.7, 403.4, 508.6, 608.2h, 701.15a;
//! #3607).

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::fields;
use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::lower::filter::filter;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::filter::Filter;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn cond_wrap(inner: &str, neg: bool) -> Value {
    let body = if neg {
        format!(r#"{{"args":{inner},"kind":"Not"}}"#)
    } else {
        inner.to_owned()
    };
    json(&format!(r#"{{"args":{body},"kind":"Condition"}}"#))
}

fn history_cmp(event: &str, measure: &str, window: &str, cmp: &str, n: i32) -> String {
    format!(
        r#"{{"args":{{"left":{{"args":{{"event":{event},"measure":{measure:?},"window":{window:?}}},"kind":"EventHistory"}},"test":{{"args":{{"comparison":{cmp:?},"value":{{"args":{n},"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}}"#
    )
}

const ETB_EV: &str = r#"{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Candidate"},"kind":"SameObject"},"to":"Battlefield"}}"#;
const DMG_EV: &str = r#"{"Damage":{"grouping":"SourceRecipient","kind":"Any","recipients":{"Objects":{"args":{"kind":"Candidate"},"kind":"SameObject"}},"source_kind":"Any","sources":{"kind":"Any"},"subject":"Recipient"}}"#;
const ATK_EV: &str = r#"{"Object":{"event":"Attacks","objects":{"args":{"kind":"Candidate"},"kind":"SameObject"}}}"#;
const DEALT_EV: &str = r#"{"Damage":{"grouping":"SourceRecipient","kind":"Any","recipients":"Any","source_kind":"Permanent","sources":{"args":{"kind":"Candidate"},"kind":"SameObject"},"subject":"Source"}}"#;

/// CR 400.7, 403.4, 120.3: positive and negated `EnteredThisTurn` and
/// `WasDealtDamageThisTurn` lower cleanly with zero unread fields.
#[test]
fn entered_and_damaged_this_turn_lower_and_read_all_fields() {
    let cases = [
        (
            cond_wrap(&history_cmp(ETB_EV, "Occurrences", "ThisTurn", "GreaterOrEqual", 1), false),
            Filter::EnteredThisTurn,
        ),
        (
            cond_wrap(&history_cmp(ETB_EV, "Occurrences", "ThisTurn", "GreaterOrEqual", 1), true),
            Filter::Not(Box::new(Filter::EnteredThisTurn)),
        ),
        (
            cond_wrap(&history_cmp(DMG_EV, "Occurrences", "ThisTurn", "GreaterOrEqual", 1), false),
            Filter::WasDealtDamageThisTurn,
        ),
        (
            cond_wrap(&history_cmp(DMG_EV, "Occurrences", "ThisTurn", "GreaterOrEqual", 1), true),
            Filter::Not(Box::new(Filter::WasDealtDamageThisTurn)),
        ),
        (
            cond_wrap(
                &history_cmp(
                    r#"{"Damage":{"grouping":"SourceRecipient","kind":"Any","recipients":{"Objects":{"args":{"kind":"Candidate"},"kind":"SameObject"}},"source_kind":"Permanent","sources":{"args":{"kind":"Source"},"kind":"SameObject"},"subject":"Recipient"}}"#,
                    "Occurrences",
                    "ThisTurn",
                    "GreaterOrEqual",
                    1,
                ),
                false,
            ),
            Filter::WasDealtDamageBy(gx_ir::filter::ObjRef::Source),
        ),
    ];
    for (v, want) in cases {
        let (res, ledger) = fields::armed(&v, || filter(&v));
        assert_eq!(res.expect("history filter lowers"), want);
        let unread = ledger.unread(&v);
        assert!(unread.is_empty(), "unread fields: {unread:?}");
    }
}

/// Out-of-scope `ZoneChange` and `Damage` candidate-history trees stay refused.
#[test]
fn out_of_scope_candidate_history_shapes_refuse() {
    let bad = [
        // Wrong window, measure, comparison, or threshold.
        cond_wrap(&history_cmp(ETB_EV, "Occurrences", "ThisGame", "GreaterOrEqual", 1), false),
        cond_wrap(&history_cmp(ETB_EV, "TotalAmount", "ThisTurn", "GreaterOrEqual", 1), false),
        cond_wrap(&history_cmp(ETB_EV, "Occurrences", "ThisTurn", "Equal", 1), false),
        cond_wrap(&history_cmp(ETB_EV, "Occurrences", "ThisTurn", "GreaterOrEqual", 2), false),
        cond_wrap(&history_cmp(DMG_EV, "TotalAmount", "ThisTurn", "GreaterOrEqual", 4), false),
        // ZoneChange with non-null `from`, wrong `to`, or non-Candidate `objects`.
        cond_wrap(
            &history_cmp(
                r#"{"ZoneChange":{"from":"Graveyard","objects":{"args":{"kind":"Candidate"},"kind":"SameObject"},"to":"Battlefield"}}"#,
                "Occurrences",
                "ThisTurn",
                "GreaterOrEqual",
                1,
            ),
            false,
        ),
        cond_wrap(
            &history_cmp(
                r#"{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Candidate"},"kind":"SameObject"},"to":"Graveyard"}}"#,
                "Occurrences",
                "ThisTurn",
                "GreaterOrEqual",
                1,
            ),
            false,
        ),
        cond_wrap(
            &history_cmp(
                r#"{"ZoneChange":{"from":null,"objects":{"args":{"kind":"Source"},"kind":"SameObject"},"to":"Battlefield"}}"#,
                "Occurrences",
                "ThisTurn",
                "GreaterOrEqual",
                1,
            ),
            false,
        ),
        // Damage restricted by kind, source, or subject.
        cond_wrap(
            &history_cmp(
                r#"{"Damage":{"grouping":"SourceRecipient","kind":"Noncombat","recipients":{"Objects":{"args":{"kind":"Candidate"},"kind":"SameObject"}},"source_kind":"Any","sources":{"kind":"Any"},"subject":"Recipient"}}"#,
                "Occurrences",
                "ThisTurn",
                "GreaterOrEqual",
                1,
            ),
            false,
        ),
        cond_wrap(
            &history_cmp(
                r#"{"Damage":{"grouping":"SourceRecipient","kind":"Any","recipients":{"Objects":{"args":{"kind":"Candidate"},"kind":"SameObject"}},"source_kind":"Any","sources":{"args":{"kind":"Source"},"kind":"SameObject"},"subject":"Recipient"}}"#,
                "Occurrences",
                "ThisTurn",
                "GreaterOrEqual",
                1,
            ),
            false,
        ),
        // Out-of-scope Object and source-Damage shapes stay refused:
        // two attacks this combat, a block of any turn, non-Candidate Object, TotalAmount,
        // Combat-only damage, non-Any recipients, non-Permanent source_kind.
        cond_wrap(
            &history_cmp(ATK_EV, "Occurrences", "ThisCombat", "GreaterOrEqual", 2),
            false,
        ),
        cond_wrap(
            &history_cmp(
                r#"{"Object":{"event":"Blocks","objects":{"args":{"kind":"Candidate"},"kind":"SameObject"}}}"#,
                "Occurrences",
                "ThisGame",
                "GreaterOrEqual",
                1,
            ),
            false,
        ),
        cond_wrap(
            &history_cmp(
                r#"{"Object":{"event":"Attacks","objects":{"args":{"kind":"Source"},"kind":"SameObject"}}}"#,
                "Occurrences",
                "ThisTurn",
                "GreaterOrEqual",
                1,
            ),
            false,
        ),
        cond_wrap(
            &history_cmp(DEALT_EV, "TotalAmount", "ThisTurn", "GreaterOrEqual", 3),
            false,
        ),
        cond_wrap(
            &history_cmp(
                r#"{"Damage":{"grouping":"SourceRecipient","kind":"Combat","recipients":"Any","source_kind":"Permanent","sources":{"args":{"kind":"Candidate"},"kind":"SameObject"},"subject":"Source"}}"#,
                "Occurrences",
                "ThisTurn",
                "GreaterOrEqual",
                1,
            ),
            false,
        ),
        cond_wrap(
            &history_cmp(
                r#"{"Damage":{"grouping":"SourceRecipient","kind":"Any","recipients":"Any","source_kind":"Any","sources":{"args":{"kind":"Candidate"},"kind":"SameObject"},"subject":"Source"}}"#,
                "Occurrences",
                "ThisTurn",
                "GreaterOrEqual",
                1,
            ),
            false,
        ),
        // Negated ThisCombat attack-controller is not lowered.
        cond_wrap(
            &history_cmp(
                r#"{"Attack":{"attackers":{"args":{"kind":"Candidate"},"kind":"SameObject"},"by":null,"defenders":{"Players":{"args":{"kind":"AbilityController"},"kind":"One"}}}}"#,
                "Occurrences",
                "ThisCombat",
                "GreaterOrEqual",
                1,
            ),
            true,
        ),
    ];
    for v in &bad {
        assert!(filter(v).is_err(), "expected refusal for {v:?}");
    }
}

/// CR 115.1, 120.3, 403.4, 608.2h: real pool faces for positive and negated
/// `EnteredThisTurn` and `WasDealtDamageThisTurn` lower through `Index::open`,
/// while pair-relation and PR-4 faces stay refused.
#[test]
fn release_entered_and_damaged_this_turn_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("turn_history_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let cases = [
        // Positive EnteredThisTurn (target, zone-set, activation-limit, trigger-target).
        ("a86f9b53-ff44-4b08-a8e9-beef73595de1", "EnteredThisTurn"),
        ("534e74f6-52f4-4824-9178-cce5e4bcbcc2", "EnteredThisTurn"),
        ("5502741a-e3b9-454e-8121-4360a6db6750", "EnteredThisTurn"),
        ("483a0caa-e912-41e9-aaa3-bcea9369ec06", "EnteredThisTurn"),
        // Negated EnteredThisTurn (intervening-if, zone-set).
        ("3e61d7c4-263f-4077-bdbc-d79020f2a479", "Not(EnteredThisTurn)"),
        ("8c70980b-3c38-4624-8f19-5e29d271acf5", "Not(EnteredThisTurn)"),
        // Positive WasDealtDamageThisTurn (target, zone-set, activated-target).
        ("0a56a33b-033f-4398-8dc1-e531be059710", "WasDealtDamageThisTurn"),
        ("1432db6a-9466-48f6-9011-60728c437608", "WasDealtDamageThisTurn"),
        ("16774611-c004-4383-b4e1-4a43a9b1f4aa", "WasDealtDamageThisTurn"),
        ("8426bdb6-b002-4d27-9eaf-d7f8353aa7e8", "WasDealtDamageThisTurn"),
        ("c1157d79-38ea-4a88-b346-7b12614ff78a", "WasDealtDamageThisTurn"),
        // Negated WasDealtDamageThisTurn (If ObjectMatches after Destroy).
        ("df7500e8-76b4-49b3-a427-9a28ffa14637", "Not(WasDealtDamageThisTurn)"),
        // Source-shape damage pair (dies trigger reading creature damaged by source this turn).
        ("031ddf1e-afcf-4b09-8859-4df0f0ab5dcf", "WasDealtDamageBy(Source)"),
        // Pair shapes: a dying creature's damagers, and what the equipped creature damaged.
        ("d16976b8-4eda-4415-bc16-c20d958b6f59", "WasDealtDamageBy(AttachedToSource)"),
        ("e0165326-f1a6-4fc0-94c1-4b33f24d36f5", "DealtDamageTo(EventSubject)"),
        // Who was tapped to crew or saddle what (CR 702.122c, 702.171c), said from either side.
        ("2a4b42b3-6a95-41e1-9741-b35723d8da73", "Crewed(Saddle, EventSubject)"),
        ("aeb9a2e6-ad11-4e2c-81d0-caf279d31ece", "Crewed(Crew, Source)"),
        ("570cb560-c246-4652-b230-ab34f966c78a", "CrewedBy(Crew, Source)"),
        // Player shape: a target that dealt damage to the controller this turn.
        ("37f5d022-2989-4b44-9bca-dc6b606afe10", "DealtDamageToPlayer"),
    ];
    for (id, needle) in cases {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(dbg.contains(needle), "{id}: expected {needle} in {dbg}");
    }
    // The face whose arrival change previously refused now lowers with `DealtDamageToPlayer`.
    let unlocked = "c0ebc1df-51ea-413b-bb88-7666a53ad783";
    let lowered = ix
        .lower_one(unlocked)
        .expect("lookup ok")
        .unwrap_or_else(|| panic!("{unlocked} should lower"));
    assert!(format!("{:?}", lowered.card.abilities).contains("DealtDamageToPlayer"));
}

/// CR 508.6, 120.2a, 115.1: positive and negated `AttackedThisTurn` and
/// `DealtDamageThisTurn` lower cleanly with zero unread fields.
#[test]
fn attacked_and_dealt_damage_this_turn_lower_and_read_all_fields() {
    let cases = [
        (
            cond_wrap(&history_cmp(ATK_EV, "Occurrences", "ThisTurn", "GreaterOrEqual", 1), false),
            Filter::AttackedThisTurn,
        ),
        (
            cond_wrap(&history_cmp(ATK_EV, "Occurrences", "ThisTurn", "GreaterOrEqual", 1), true),
            Filter::Not(Box::new(Filter::AttackedThisTurn)),
        ),
        (
            cond_wrap(&history_cmp(DEALT_EV, "Occurrences", "ThisTurn", "GreaterOrEqual", 1), false),
            Filter::DealtDamageThisTurn,
        ),
        (
            cond_wrap(&history_cmp(DEALT_EV, "Occurrences", "ThisTurn", "GreaterOrEqual", 1), true),
            Filter::Not(Box::new(Filter::DealtDamageThisTurn)),
        ),
    ];
    for (v, want) in cases {
        let (res, ledger) = fields::armed(&v, || filter(&v));
        assert_eq!(res.expect("history filter lowers"), want);
        let unread = ledger.unread(&v);
        assert!(unread.is_empty(), "unread fields: {unread:?}");
    }
}

/// CR 508.6, 120.2a, 115.1: real pool faces for positive and negated
/// `AttackedThisTurn` and positive `DealtDamageThisTurn` lower through
/// `Index::open`.
#[test]
fn release_attacked_and_dealt_damage_this_turn_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("turn_history_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    let cases = [
        // Positive AttackedThisTurn (Aura-granted trigger, intervening-if triggers).
        ("5726c4b1-0613-4724-b1fc-2e7f398bf1af", "AttackedThisTurn"),
        ("a066eeb1-61fc-448b-bbab-650d672652ad", "AttackedThisTurn"),
        ("c7031047-5109-482f-b2e9-14800b9279bf", "AttackedThisTurn"),
        // Negated AttackedThisTurn (zone count, intervening-if trigger).
        ("42e55b84-8250-441d-a09e-7c61bf7661cc", "Not(AttackedThisTurn)"),
        ("a468f6ab-c0a8-4295-8b01-7147d3f889b4", "Not(AttackedThisTurn)"),
        // Positive DealtDamageThisTurn (additional-cost sacrifice, targets, zone-set, ETB target).
        ("5483f787-7aca-4efe-a39a-ea29f8c07f0d", "DealtDamageThisTurn"),
        ("6c29add6-8524-4a33-9f2e-f792032dd6cd", "DealtDamageThisTurn"),
        ("aeca0661-8b71-4085-81e9-bb0884fc9831", "DealtDamageThisTurn"),
        ("bd9ab645-d8ed-4cdd-8d8e-53383b5501ba", "DealtDamageThisTurn"),
        ("e85567e8-1102-4d44-a15b-d5f1fdef8465", "DealtDamageThisTurn"),
    ];
    for (id, needle) in cases {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(dbg.contains(needle), "{id}: expected {needle} in {dbg}");
    }
    // Transform back face with negated AttackedThisTurn intervening-if trigger.
    let dfc = ix
        .lower_one("8662c9be-2244-4ea3-bf80-31a117f40a59")
        .expect("dfc lookup ok")
        .expect("8662c9be-2244-4ea3-bf80-31a117f40a59 should lower");
    let back_dbg = format!("{:?}", dfc.faces);
    assert!(
        back_dbg.contains("Not(AttackedThisTurn)"),
        "expected Not(AttackedThisTurn) on back face: {back_dbg}"
    );
}

/// CR 120.3a, 510.2, 102.2: "the candidate dealt damage to a player this turn"
/// lowers to `DealtDamageToPlayer` for you or an opponent (any damage or combat
/// only), to their `AnyOf` for every player, and refuses any other recipient.
#[test]
fn player_damage_this_turn_lowers_by_relation_and_kind() {
    use gx_ir::filter::Relation;
    let ev = |kind: &str, players: &str| {
        format!(
            r#"{{"Damage":{{"grouping":"SourceRecipient","kind":"{kind}","recipients":{{"Players":{players}}},"source_kind":"Permanent","sources":{{"args":{{"kind":"Candidate"}},"kind":"SameObject"}},"subject":"Source"}}}}"#
        )
    };
    let me = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
    let opp = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
    let all = r#"{"kind":"All"}"#;
    let to = |players, combat| Filter::DealtDamageToPlayer { players, combat };
    let cases = [
        ("Any", me, to(Relation::You, false)),
        ("Combat", me, to(Relation::You, true)),
        ("Any", opp, to(Relation::Opponent, false)),
        ("Combat", opp, to(Relation::Opponent, true)),
        ("Any", all, Filter::AnyOf(vec![to(Relation::You, false), to(Relation::Opponent, false)])),
        ("Combat", all, Filter::AnyOf(vec![to(Relation::You, true), to(Relation::Opponent, true)])),
    ];
    for (kind, players, want) in cases {
        let v = cond_wrap(&history_cmp(&ev(kind, players), "Occurrences", "ThisTurn", "GreaterOrEqual", 1), false);
        let (res, ledger) = fields::armed(&v, || filter(&v));
        assert_eq!(res.expect("player damage lowers"), want, "{kind} {players}");
        assert!(ledger.unread(&v).is_empty(), "unread fields: {:?}", ledger.unread(&v));
    }
    // Another kind or another player set stays refused.
    for (kind, players) in [
        ("Noncombat", me),
        ("Any", r#"{"args":{"kind":"EventSubject"},"kind":"One"}"#),
        ("Any", r#"{"args":{"kind":"Target"},"kind":"One"}"#),
    ] {
        let v = cond_wrap(&history_cmp(&ev(kind, players), "Occurrences", "ThisTurn", "GreaterOrEqual", 1), false);
        assert!(filter(&v).is_err(), "{kind} {players} must refuse");
    }
}

/// CR 122.6, 102.2: "counters were put on the candidate this turn" lowers to `CountersPut` by who
/// put them and whether only +1/+1 counters count, its negation too; any other history of
/// counters refuses.
#[test]
fn counters_put_this_turn_lower_by_who_and_kind() {
    use gx_ir::filter::Relation;
    let ev = |by: &str, change: &str, kind: &str| {
        format!(r#"{{"Counters":{{"by":{by},"change":"{change}","kind":{kind},"objects":{CAND}}}}}"#)
    };
    let batch = |e: &str, per: &str| {
        format!(r#"{{"Batch":{{"count":null,"event":{e},"including":null,"per":"{per}"}}}}"#)
    };
    let me = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
    let opp = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
    let plus = r#"{"PowerToughness":[1,1]}"#;
    let put = |by, plus_one| Filter::CountersPut { by, plus_one };
    let read = |ev: &str, measure: &str, n: i32, neg: bool| {
        let v = cond_wrap(&history_cmp(ev, measure, "ThisTurn", "GreaterOrEqual", n), neg);
        let (res, ledger) = fields::armed(&v, || filter(&v));
        if res.is_ok() {
            assert!(ledger.unread(&v).is_empty(), "unread fields: {:?}", ledger.unread(&v));
        }
        res
    };
    for (by, who) in [(me, Some(Relation::You)), (opp, Some(Relation::Opponent)), ("null", None)] {
        for (kind, plus_one) in [(plus, true), ("null", false)] {
            let e = ev(by, "Put", kind);
            assert_eq!(read(&e, "Occurrences", 1, false), Ok(put(who, plus_one)));
            assert_eq!(read(&e, "Occurrences", 1, true), Ok(Filter::Not(Box::new(put(who, plus_one)))));
            assert_eq!(read(&batch(&e, "Subject"), "TotalAmount", 1, false), Ok(put(who, plus_one)));
        }
    }
    let e = ev(me, "Put", "null");
    for (tree, measure, n) in [
        (e.clone(), "Occurrences", 2),
        (e.clone(), "TotalAmount", 1),
        (batch(&e, "Whole"), "TotalAmount", 1),
        (ev(me, "Removed", "null"), "Occurrences", 1),
        (ev(me, "Put", r#"{"PowerToughness":[-1,-1]}"#), "Occurrences", 1),
        (ev(r#"{"args":{"kind":"EventSubject"},"kind":"One"}"#, "Put", "null"), "Occurrences", 1),
    ] {
        assert_eq!(read(&tree, measure, n, false), Err("shape:candidate counters this turn".into()), "{tree}");
    }
}

/// The refusals of the filter `Condition` whose condition is `cond` (CR 115.1).
fn refusals(cond: &str) -> Vec<String> {
    vec![filter(&cond_wrap(cond, false)).expect_err("refuses")]
}

const CAND: &str = r#"{"args":{"kind":"Candidate"},"kind":"SameObject"}"#;
const SUBJ: &str = r#"{"args":{"kind":"EventSubject"},"kind":"SameObject"}"#;

/// CR 109.1, 115.1, 509.1h, 506.4: every candidate tree the engine does not
/// lower refuses under one fixed form name, never as the bare kind.
#[test]
fn candidate_conditions_refuse_by_form_name() {
    let pair = |ev: &str, w: &str| {
        history_cmp(&format!(r#"{{"Pair":{{"event":"{ev}","objects":{CAND},"others":{SUBJ}}}}}"#), "Occurrences", w, "GreaterOrEqual", 1)
    };
    let obj = |ev: &str, w: &str| {
        history_cmp(&format!(r#"{{"Object":{{"event":"{ev}","objects":{CAND}}}}}"#), "Occurrences", w, "GreaterOrEqual", 1)
    };
    // The other of the two is any creature of a kind, not one object.
    let kinds = |ev: &str, w: &str| {
        let ev = format!(r#"{{"Pair":{{"event":"{ev}","objects":{CAND},"others":{{"args":"Blue","kind":"Color"}}}}}}"#);
        history_cmp(&ev, "Occurrences", w, "GreaterOrEqual", 1)
    };
    let twice = |ev: &str, w: &str| {
        history_cmp(&format!(r#"{{"Object":{{"event":"{ev}","objects":{CAND}}}}}"#), "Occurrences", w, "GreaterOrEqual", 2)
    };
    let dmg = |kind: &str, src: &str, measure: &str, w: &str| {
        let ev = format!(
            r#"{{"Damage":{{"grouping":"SourceRecipient","kind":"{kind}","recipients":{{"Objects":{CAND}}},"source_kind":"Permanent","sources":{src},"subject":"Recipient"}}}}"#
        );
        history_cmp(&ev, measure, w, "GreaterOrEqual", 1)
    };
    let mana = r#"{"args":{"comparison":"Equal","value":{"args":3,"kind":"Constant"}},"kind":"Compare"}"#;
    let mana = format!(
        r#"{{"args":{{"left":{{"args":{{"aggregation":"Count","filter":{{"colors":null,"snow":false}},"object":{{"kind":"Candidate"}}}},"kind":"ManaSpent"}},"test":{mana}}},"kind":"Compare"}}"#
    );
    let counters = history_cmp(
        &format!(r#"{{"Counters":{{"by":null,"change":"Put","kind":"Any","objects":{CAND}}}}}"#),
        "Occurrences",
        "ThisTurn",
        "GreaterOrEqual",
        1,
    );
    let cast = history_cmp(&format!(r#"{{"Spell":{{"event":"Cast","objects":{CAND}}}}}"#), "Occurrences", "ThisTurn", "GreaterOrEqual", 1);
    let cases = [
        (kinds("BecomesBlockedBy", "ThisTurn"), "block pair this turn"),
        (kinds("Blocks", "ThisTurn"), "block pair this turn"),
        (pair("Crews", "ThisGame"), "crewed or saddled"),
        (pair("Saddles", "ThisCombat"), "crewed or saddled"),
        (twice("Blocks", "ThisCombat"), "attacked or blocked this combat"),
        (dmg("Any", SUBJ, "Occurrences", "ThisTurn"), "damage pair"),
        (dmg("Any", CAND, "Occurrences", "ThisGame"), "damage this game"),
        (mana, "mana spent"),
        (dmg("Any", CAND, "TotalAmount", "ThisTurn"), "damage amount"),
        (dmg("Noncombat", CAND, "Occurrences", "ThisTurn"), "damage kind"),
        (cast, "cast this turn"),
        (counters, "counters this turn"),
        (kinds("BecomesBlockedBy", "ThisCombat"), "blocked by this combat"),
        (obj("Fights", "ThisTurn"), "other"),
        // A lowered event with a wrong count is `other`.
        (history_cmp(ETB_EV, "Occurrences", "ThisTurn", "GreaterOrEqual", 2), "other"),
    ];
    for (tree, name) in cases {
        let e = refusals(&tree);
        let want = format!("shape:candidate {name}");
        assert!(e.contains(&want), "{name}: {e:?}");
        assert!(!e.iter().any(|x| x == "ObjectFilter::Condition"), "{name}: {e:?}");
    }
}

/// CR 508.1, 509.1g, 509.1h: what the candidate did in combat, this turn or in this combat, alone or with one
/// object; the pair is read from either side.
#[test]
fn what_a_candidate_did_in_combat_lowers() {
    use gx_ir::filter::{CombatHistory as H, ObjRef};
    const SRC: &str = r#"{"args":{"kind":"Source"},"kind":"SameObject"}"#;
    let read = |ev: String, w: &str| {
        filter(&cond_wrap(&history_cmp(&ev, "Occurrences", w, "GreaterOrEqual", 1), false))
    };
    let one = |ev: &str| format!(r#"{{"Object":{{"event":"{ev}","objects":{CAND}}}}}"#);
    let pair = |ev: &str, a: &str, b: &str| {
        format!(r#"{{"Pair":{{"event":"{ev}","objects":{a},"others":{b}}}}}"#)
    };
    let is = |did, this_combat, with| Ok(Filter::CombatHistory(H { did, this_combat, with }));
    let it = Some(ObjRef::Source);
    assert_eq!(read(one("Blocks"), "ThisTurn"), is(H::BLOCKED, false, None));
    assert_eq!(read(one("Blocks"), "ThisCombat"), is(H::BLOCKED, true, None));
    assert_eq!(read(one("Attacks"), "ThisCombat"), is(H::ATTACKED, true, None));
    assert_eq!(read(one("BecomesBlocked"), "ThisTurn"), is(H::WAS_BLOCKED, false, None));
    assert_eq!(read(pair("Blocks", CAND, SRC), "ThisTurn"), is(H::BLOCKED, false, it));
    assert_eq!(read(pair("BecomesBlockedBy", CAND, SRC), "ThisCombat"), is(H::WAS_BLOCKED, true, it));
    assert_eq!(read(pair("Blocks", SRC, CAND), "ThisTurn"), is(H::WAS_BLOCKED, false, it));
    assert_eq!(read(pair("BecomesBlockedBy", SRC, CAND), "ThisTurn"), is(H::BLOCKED, false, it));
}

/// CR 702.154c, 404.1, 506.1: `ObjectFilter::History` for "enlisted a creature this combat" and
/// "put into a graveyard this combat" lowers cleanly with zero unread fields and refuses other
/// filters or windows.
#[test]
fn object_filter_history_this_combat_lowers_and_refuses_others() {
    use gx_ir::filter::CombatHistory as H;
    let enlisted = json(
        r#"{"kind":"History","args":{"event":{"Enlisted":{"kind":"CardType","args":"Creature"}},"window":"ThisCombat"}}"#,
    );
    let yard = json(r#"{"kind":"History","args":{"event":"PutIntoGraveyard","window":"ThisCombat"}}"#);
    let cases = [
        (enlisted, H { did: H::ENLISTED, this_combat: true, with: None }),
        (yard, H { did: H::PUT_IN_YARD, this_combat: true, with: None }),
    ];
    for (v, want) in cases {
        let (res, ledger) = fields::armed(&v, || filter(&v));
        assert_eq!(res.expect("history filter lowers"), Filter::CombatHistory(want));
        assert!(ledger.unread(&v).is_empty(), "unread fields: {:?}", ledger.unread(&v));
    }
    for bad in [
        r#"{"kind":"History","args":{"event":{"Enlisted":{"kind":"CardType","args":"Artifact"}},"window":"ThisCombat"}}"#,
        r#"{"kind":"History","args":{"event":{"Enlisted":{"kind":"CardType","args":"Creature"}},"window":"ThisTurn"}}"#,
        r#"{"kind":"History","args":{"event":"PutIntoGraveyard","window":"ThisGame"}}"#,
        r#"{"kind":"History","args":{"event":"PutIntoGraveyard","window":"ThisCombat","extra":1}}"#,
    ] {
        assert!(filter(&json(bad)).is_err(), "expected refusal for {bad}");
    }
}

/// CR 702.154c, 404.1, 506.1: real pool faces for "enlisted a creature this combat" (32620b26)
/// and "wasn't put into your graveyard this combat" (159098f1) lower through `Index::open`.
#[test]
fn release_enlisted_and_put_in_yard_this_combat_cards_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("turn_history_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let ix = Index::open(&rel).expect("lowered cache index");
    for id in [
        "32620b26-10b9-47a7-bfa7-ca590ab5fa50",
        "159098f1-172f-408e-a962-86763a29a8e1",
    ] {
        let lowered = ix
            .lower_one(id)
            .unwrap_or_else(|e| panic!("lower_one({id}) failed: {e:?}"))
            .unwrap_or_else(|| panic!("{id} should lower"));
        let dbg = format!("{:?}", lowered.card.abilities);
        assert!(dbg.contains("CombatHistory"), "{id}: expected CombatHistory in {dbg}");
    }
}

/// A condition that is not about the candidate keeps the kind.
#[test]
fn non_candidate_condition_keeps_the_kind() {
    let tree = r#"{"args":{"action":{"Revealed":{"args":"Dragon","kind":"Subtype"}},"player":{"kind":"AbilityController"}},"kind":"AsCast"}"#;
    let e = refusals(tree);
    assert!(e.iter().any(|x| x == "ObjectFilter::Condition"), "{e:?}");
    assert!(!e.iter().any(|x| x.starts_with("shape:candidate")), "{e:?}");
}

/// CR 109.1: real pool faces name their form; a face with a condition not
/// about the candidate keeps the kind.
#[test]
fn release_candidate_condition_names() {
    let Some(dir) = ogram::default_dir() else {
        println!("turn_history_filter: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let cases = [
        ("7ce28a3c-5f93-4434-918e-1e74f9fc71d8", "shape:candidate block pair this turn"),
        ("0e676904-17c3-40f2-9b5b-eb29cacc336f", "shape:candidate other"),
        ("7237d607-2613-4786-96d6-55792c2e02b9", "shape:additional cost parts"),
    ];
    for (id, want) in cases {
        let mut seen = 0;
        rel.faces(|f, _| {
            if f.oracle_id != id || !f.pool || f.layout != "normal" || f.status != "unique" {
                return;
            }
            seen += 1;
            let why = lower::judge(&schema, f).expect_err(id);
            assert!(why.iter().any(|x| x == want), "{id}: {why:?}");
        })
        .expect("faces");
        assert!(seen > 0, "{id} is not in the release");
    }
}

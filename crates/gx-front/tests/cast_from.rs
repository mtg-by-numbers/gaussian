//! Lowering for "if you cast it (from your hand)" (CR 601.2a, 603.4).
//!
//! An `ObjectMatches` of the source against `ObjectFilter::Cast` lowers to
//! `Cond::SourceCast(zone)`, its `Not` to `Not(SourceCast)`; a test of
//! another object, another caster or another zone refuses by name.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::flow;
use gx_front::lower::index::Index;
use gx_front::ogram::{self, Release};
use gx_ir::ability::Ability;
use gx_ir::effect::Effect;
use gx_ir::ability::Step;
use gx_ir::filter::{PlayerRef, Zone};
use gx_ir::flow::Cond;

/// Real creature with an enters trigger "if you cast it from your hand".
const FROM_HAND: &str = "3c2aec69-ffd9-4a34-888c-58adbbb99bb5";
/// Real creature with an enters trigger "if you cast it".
const CAST_AT_ALL: &str = "23270e4a-a222-4ffb-a946-d0e20d665187";
/// Real sorcery whose body asks "if this spell was cast from a graveyard".
const FROM_GRAVEYARD: &str = "7a5ff4d4-27b7-47d4-ba88-970c63c4e3fb";
/// Real instant whose body asks "if this spell was cast from exile".
const FROM_EXILE: &str = "99915b5a-5092-4900-8824-6de2aab1b2c1";
/// Real enchantment testing "if you cast it" of the event's creature, not of itself.
const OTHER_OBJECT: &str = "bbdb731d-c533-48ef-b82a-cf1a8ba36208";

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

const ALL: &str = r#"{"kind":"All"}"#;

fn test(object: &str, filter: &str) -> Value {
    let s = format!(
        r#"{{"kind":"ObjectMatches","args":{{"object":{{"kind":"{object}"}},"filter":{filter}}}}}"#
    );
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn cast(by: &str, from: &str) -> String {
    format!(r#"{{"kind":"Cast","args":{{"by":{by},"from":{from}}}}}"#)
}

fn players(who: &str, zone: &str) -> String {
    format!(r#"{{"Players":{{"players":{who},"zone":"{zone}"}}}}"#)
}

#[test]
fn a_cast_test_of_the_source_lowers_to_source_cast() {
    assert!(flow::KINDS.contains(&"ObjectFilter::Cast"));
    fn lower(by: &str, from: &str) -> Result<Cond, String> {
        flow::condition(&test("Source", &cast(by, from)))
    }
    assert_eq!(lower(YOU, "null"), Ok(Cond::SourceCast(None)));
    assert_eq!(lower("null", "null"), Ok(Cond::SourceCast(None)));
    assert_eq!(
        lower(YOU, &players(YOU, "Hand")),
        Ok(Cond::SourceCast(Some(Zone::Hand)))
    );
    assert_eq!(
        lower("null", &players(r#"{"kind":"All"}"#, "Graveyard")),
        Ok(Cond::SourceCast(Some(Zone::Graveyard)))
    );
    assert_eq!(
        lower("null", r#"{"Shared":"Exile"}"#),
        Ok(Cond::SourceCast(Some(Zone::Exile)))
    );
    let not = format!(r#"{{"kind":"Not","args":{}}}"#, cast("null", "null"));
    assert_eq!(
        flow::condition(&test("Source", &not)),
        Ok(Cond::Not(Box::new(Cond::SourceCast(None))))
    );
}

#[test]
fn another_object_caster_or_zone_refuses_by_name() {
    let c = cast(YOU, "null");
    assert_eq!(
        flow::condition(&test("EventSubject", &c)),
        Err("shape:cast test of another object".to_owned())
    );
    let other = r#"{"kind":"OthersThan","args":{"kind":"AbilityController"}}"#;
    assert_eq!(
        flow::condition(&test("Source", &cast(other, "null"))),
        Err("shape:cast by another player".to_owned())
    );
    assert_eq!(
        flow::condition(&test("Source", &cast(YOU, &players(YOU, "Library")))),
        Err("shape:cast from zone".to_owned())
    );
    assert_eq!(
        flow::condition(&test("Source", &cast(YOU, r#"{"Shared":"Battlefield"}"#))),
        Err("shape:cast from zone".to_owned())
    );
}

/// Real creature whose body asks "if you cast it during your main phase".
const MAIN_PHASE: &str = "97435e03-2fff-4fe0-8fa9-69ab0a046a33";

fn main_phase_cond() -> Cond {
    Cond::All(vec![
        Cond::SourceCast(None),
        Cond::ActivePlayerIs(PlayerRef::You),
        Cond::Any(vec![
            Cond::DuringStep(Step::PrecombatMain),
            Cond::DuringStep(Step::PostcombatMain),
        ]),
    ])
}

#[test]
fn a_main_phase_cast_test_of_the_source_lowers_to_cast_your_turn_main() {
    let st = r#"{"kind":"State","args":"CastDuringOwnMainPhase"}"#;
    assert_eq!(flow::condition(&test("Source", st)), Ok(main_phase_cond()));
    let not = format!(r#"{{"kind":"Not","args":{st}}}"#);
    assert_eq!(
        flow::condition(&test("Source", &not)),
        Ok(Cond::Not(Box::new(main_phase_cond())))
    );
    // Another object than the source refuses by name.
    let other = format!(
        r#"{{"kind":"ObjectMatches","args":{{"object":{{"kind":"Target","args":{{"slot":0,"index":0}}}},"filter":{st}}}}}"#
    );
    assert_eq!(
        flow::condition(&parse(other.as_bytes()).expect("parses")),
        Err("shape:cast test of another object".to_owned())
    );
}

#[test]
fn a_real_main_phase_face_lowers() {
    let Some(dir) = ogram::default_dir() else {
        println!("cast_from: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    let abs = lowered(&ix, MAIN_PHASE).expect("lowers");
    let want = main_phase_cond();
    assert!(
        abs.iter().any(|a| format!("{a:?}").contains(&format!("{want:?}"))),
        "{abs:?}"
    );
}

/// The lowered face of `oid`, or its refusal.
fn lowered(ix: &Index, oid: &str) -> Option<Vec<Ability>> {
    ix.lower_one(oid).expect("lower_one succeeds").map(|l| l.card.abilities)
}

#[test]
fn real_cast_from_faces_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("cast_from: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    for oid in [FROM_HAND, CAST_AT_ALL, FROM_GRAVEYARD, FROM_EXILE] {
        assert!(lowered(&ix, oid).is_some(), "{oid} refused");
    }
    let has = |oid, f: &dyn Fn(&Ability) -> bool| {
        let abs = lowered(&ix, oid).expect("lowers");
        assert!(abs.iter().any(f), "{oid}: {abs:?}");
    };
    let trig = |want| {
        move |a: &Ability| matches!(a, Ability::Triggered { body, .. }
            if matches!(body.effects.first(), Some(Effect::Intervening(Cond::SourceCast(z))) if *z == want))
    };
    let spell = |want| {
        move |a: &Ability| matches!(a, Ability::Spell(b)
            if matches!(b.effects.first(), Some(Effect::If { cond: Cond::SourceCast(z), .. }) if *z == want))
    };
    has(FROM_HAND, &trig(Some(Zone::Hand)));
    has(CAST_AT_ALL, &trig(None));
    has(FROM_GRAVEYARD, &spell(Some(Zone::Graveyard)));
    has(FROM_EXILE, &spell(Some(Zone::Exile)));
    // The test of the event's creature is not the source's: it keeps refusing.
    assert!(lowered(&ix, OTHER_OBJECT).is_none());
}

/// Real creature: "Spells you cast from your graveyard cost {1} less to cast."
const YARD_ONE_LESS: &str = "2c1d288a-22ea-482c-947e-f3ab04172da0";
/// Real creature: "Spells you cast from your graveyard cost {1} less to cast."
const YARD_ONE_LESS_LORD: &str = "1f65c853-5262-4b75-b324-1fe0c165170d";

#[test]
fn a_cost_reduction_of_spells_cast_from_your_graveyard_lowers() {
    use gx_ir::costred::Who;
    use gx_ir::filter::{Filter, Relation};
    let Some(dir) = ogram::default_dir() else {
        println!("cast_from: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    for oid in [YARD_ONE_LESS, YARD_ONE_LESS_LORD] {
        let abs = lowered(&ix, oid).unwrap_or_else(|| panic!("{oid} refused"));
        let m = abs
            .iter()
            .find_map(|a| match a {
                Ability::CostMod(m) => Some(m),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{oid}: {abs:?}"));
        assert_eq!(m.who, Who::You);
        assert_eq!(m.pips, vec![(None, 1)]);
        let f = format!("{:?}", m.spells);
        assert!(f.contains("CastFrom(Graveyard)"), "{f}");
        assert!(f.contains(&format!("{:?}", Filter::Owner(Relation::You))), "{f}");
    }
}

/// Real creature: "Spells you cast have affinity for artifacts."
const AFFINITY_ALL: &str = "c4175a34-70bb-47e5-8406-efdc4d2cd079";
/// Real artifact creature: "Artifact creature spells you cast have affinity for artifacts."
const AFFINITY_ARTIFACT_CREATURE: &str = "ebcd864a-b7dd-4330-89e1-80576a9437ec";
/// Real creature: "Instant and sorcery spells you cast have affinity for creatures."
const AFFINITY_SPELLS: &str = "fbb04a21-e513-4317-aac8-fa6df91c3438";
/// Real creature: "Enchantment spells you cast have affinity for Auras" (a subtype).
const AFFINITY_SUBTYPE: &str = "9bdc1e63-1cf9-4ddb-a7d5-f2a2eb91bdfd";

#[test]
fn a_static_granting_affinity_for_a_type_lowers_to_a_counted_reduction() {
    use gx_ir::costred::{Scale, Who};
    use gx_ir::filter::CardType;
    let Some(dir) = ogram::default_dir() else {
        println!("cast_from: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("pinned release opens");
    let ix = Index::open(&rel).expect("lowered index opens");
    for (oid, t) in [
        (AFFINITY_ALL, CardType::Artifact),
        (AFFINITY_ARTIFACT_CREATURE, CardType::Artifact),
        (AFFINITY_SPELLS, CardType::Creature),
    ] {
        let abs = lowered(&ix, oid).unwrap_or_else(|| panic!("{oid} refused"));
        let m = abs
            .iter()
            .find_map(|a| match a {
                Ability::CostMod(m) => Some(m),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{oid}: {abs:?}"));
        assert_eq!((m.who, m.scale.clone()), (Who::You, Scale::PerControlled(t)), "{oid}");
        assert_eq!(m.pips, vec![(None, 1)], "{oid}");
        assert!(!m.increase, "{oid}");
    }
    // A subtype is not a card type: refused by name, never counted as a type.
    assert!(lowered(&ix, AFFINITY_SUBTYPE).is_none());
}

#[test]
fn a_static_granting_convoke_lowers() {
    use gx_ir::costred::{Scale, Who};
    let Some(dir) = ogram::default_dir() else { return };
    let ix = Index::open(&Release::open(&dir).expect("release")).expect("index");
    for (oid, scale) in [
        ("02dbb6f8-ef84-4156-87dc-34033e64fdb7", Scale::GrantConvoke),
        ("5675ac63-b69b-41b9-a7ed-4085a4e431b2", Scale::GrantConvoke),
    ] {
        let abs = lowered(&ix, oid).unwrap_or_else(|| panic!("{oid} refused"));
        let Some(Ability::CostMod(m)) = abs.iter().find(|a| matches!(a, Ability::CostMod(_)))
        else {
            panic!("{oid}: {abs:?}");
        };
        assert_eq!(
            (m.who, m.scale.clone(), m.pips.is_empty(), m.increase),
            (Who::You, scale, true, false),
            "{oid}"
        );
    }
}

#[test]
fn a_static_granting_improvise_lowers() {
    use gx_ir::costred::{Scale, Who};
    let Some(dir) = ogram::default_dir() else { return };
    let ix = Index::open(&Release::open(&dir).expect("release")).expect("index");
    for oid in [
        "78b2b68d-6e27-49f3-8373-6e19faf6f679",
        "df3d5b86-7b75-4df9-8985-7159cde12261",
    ] {
        let abs = lowered(&ix, oid).unwrap_or_else(|| panic!("{oid} refused"));
        let Some(Ability::CostMod(m)) = abs.iter().find(|a| matches!(a, Ability::CostMod(_)))
        else {
            panic!("{oid}: {abs:?}");
        };
        assert_eq!(
            (m.who, m.scale.clone(), m.pips.is_empty(), m.increase),
            (Who::You, Scale::GrantImprovise, true, false),
            "{oid}"
        );
    }
}

/// CR 601.2a, 707.10: `CasterOf(Candidate)` on a source cast condition lowers
/// to `SourceCast(Some(Hand))` when positive and requires `SourceCast(None)`
/// beside `Not(SourceCast(Some(Hand)))` when negated (so an uncast copy is false),
/// while an explicit `AbilityController` negation stays bare `Not(SourceCast)`.
#[test]
fn source_cast_caster_of_handles_positive_and_negated_copy_edge() {
    let caster = r#"{"kind":"One","args":{"kind":"CasterOf","args":{"kind":"Candidate"}}}"#;
    let from_caster = players(caster, "Hand");
    assert_eq!(
        flow::condition(&test("Source", &cast("null", &from_caster))),
        Ok(Cond::SourceCast(Some(Zone::Hand)))
    );
    let not_caster = format!(r#"{{"kind":"Not","args":{}}}"#, cast("null", &from_caster));
    assert_eq!(
        flow::condition(&test("Source", &not_caster)),
        Ok(Cond::All(vec![
            Cond::SourceCast(None),
            Cond::Not(Box::new(Cond::SourceCast(Some(Zone::Hand)))),
        ]))
    );
    let not_you = format!(r#"{{"kind":"Not","args":{}}}"#, cast(YOU, &players(YOU, "Hand")));
    assert_eq!(
        flow::condition(&test("Source", &not_you)),
        Ok(Cond::Not(Box::new(Cond::SourceCast(Some(Zone::Hand)))))
    );
}

#[test]
fn real_caster_of_cost_and_source_faces_lower() {
    use gx_ir::costred::Who;
    let Some(dir) = ogram::default_dir() else {
        println!("cast_from: SKIP: {}", ogram::ABSENT);
        return;
    };
    let ix = Index::open(&Release::open(&dir).expect("release")).expect("index");
    // Shape D: spells cast from anywhere other than hand cost {2} less.
    let abs = lowered(&ix, "fc74f6a6-9064-4e1b-8dc1-446192bbc448").expect("shape D lowers");
    let m = abs
        .iter()
        .find_map(|a| match a {
            Ability::CostMod(m) => Some(m),
            _ => None,
        })
        .expect("cost mod");
    assert_eq!((m.who, m.pips.clone()), (Who::You, vec![(None, 2)]));
    let f = format!("{:?}", m.spells);
    assert!(f.contains("Not(AllOf([CastFrom(Hand), Owner(You)]))"), "{f}");
    // Shape E: positive and negated sorceries with `CasterOf(Candidate)`.
    for oid in [
        "d06eedb4-bd5a-4864-9505-a570a745d165",
        "43a6de3e-152e-4af1-acec-53405742425c",
        "9c45682f-48b5-4e58-9277-ff4211f389ae",
    ] {
        assert!(lowered(&ix, oid).is_some(), "{oid} refused");
    }
}

/// CR 601.2a, 112.2: a count of spells cast may ask which came from their caster's hand, whoever
/// cast them: each player's tally asks as that player would. "Your hand" in the count of another
/// player's spells is not the hand of the one who asks, and is refused.
#[test]
fn a_count_of_the_spells_cast_may_ask_for_the_casters_hand() {
    use gx_front::lower::cast_filter::exempt;
    use gx_front::lower::filter::number;
    use gx_ir::arith::{Expr, WatchEdge};
    use gx_ir::filter::{Filter, PlayerSet, Relation};
    use gx_ir::value::Value as Num;
    let caster = r#"{"kind":"One","args":{"kind":"CasterOf","args":{"kind":"Candidate"}}}"#;
    let of = cast("null", &players(caster, "Hand"));
    let history = |who: &str, event: &str, spells: &str| {
        let s = format!(
            r#"{{"kind":"EventHistory","args":{{"event":{{"Spell":{{"event":"{event}","players":{who},"spells":{spells}}}}},"measure":"Occurrences","window":"ThisTurn"}}}}"#
        );
        parse(s.as_bytes()).expect("sample JSON parses")
    };
    for k in ["PlayerRef::CasterOf", "ObjectRef::Candidate"] {
        assert!(exempt(&history(YOU, "Cast", &of), k));
        let not = format!(r#"{{"kind":"Not","args":{of}}}"#);
        assert!(exempt(&history(YOU, "Cast", &not), k));
        assert!(exempt(&history(ALL, "Cast", &of), k));
    }
    let hand = Filter::AllOf(vec![
        Filter::CastFrom(Zone::Hand),
        Filter::Owner(Relation::You),
    ]);
    let (edge, filter) = (WatchEdge::Cast, Box::new(hand));
    let everyone = Expr::WatchedBy {
        who: PlayerSet::All,
        edge,
        filter: filter.clone(),
    };
    let mine = Expr::Watched { edge, filter };
    let counted = |e: &Expr| Ok(Num::Expr(Box::new(e.clone())));
    assert_eq!(number(&history(YOU, "Cast", &of)), counted(&mine));
    assert_eq!(number(&history(ALL, "Cast", &of)), counted(&everyone));
    let yours = cast("null", &players(YOU, "Hand"));
    assert_eq!(number(&history(YOU, "Cast", &yours)), counted(&mine));
    assert_eq!(
        number(&history(ALL, "Cast", &yours)),
        Err("shape:history of others names you".to_owned())
    );
    assert!(number(&history(YOU, "Copied", &of)).is_err());
}

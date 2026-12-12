//! Incubate lowers (CR 701.53a, 111.10i): a `KeywordAction::Incubate` by one
//! player creates one two-faced Incubator token for that player, then N +1/+1
//! counters on it; a set of players, an unknown amount or an extra field
//! refuses by name.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};
use gx_ir::ability::Ability;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{CardType, ObjRef, ObjSet, PlayerRef};
use gx_ir::value::Value as Num;

fn face_rec(card: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        card: json::parse(card.as_bytes()).expect("sample JSON parses"),
    }
}

/// A sorcery whose only instruction incubates `amount` with `extra` after it.
fn spell(amount: &str, actor: &str, extra: &str) -> FaceRec {
    face_rec(&format!(
        r#"{{"characteristics":{{"card_types":["Sorcery"],"supertypes":[],"subtypes":[],
        "mana_cost":[{{"Generic":1}}],"power_toughness":null}},
        "abilities":[{{"kind":"Spell","args":{{"announcement":{{"modes":null,"targets":[]}},
        "body":{{"instructions":[{{"kind":"Effect","args":{{"result":4294967295,
        "operation":{{"kind":"Keyword","args":{{"action":{{"Incubate":{{"amount":{amount}{extra}}}}},
        "actor":{actor}}}}}}}}}]}}}}}}]}}"#
    ))
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
const N: &str = r#"{"kind":"Constant","args":3}"#;

fn effects(amount: &str) -> Vec<Effect> {
    let card = lower::lower(&spell(amount, YOU, "")).expect("lowers");
    let [Ability::Spell(body)] = card.abilities.as_slice() else {
        panic!("one spell: {:?}", card.abilities);
    };
    body.effects.clone()
}

/// CR 701.53a, 111.10i: one Incubator token with its back face, then the
/// counters on it.
#[test]
fn incubate_creates_one_two_faced_token_then_counters() {
    let e = effects(N);
    let [Effect::CreateTokens(k), counters] = e.as_slice() else {
        panic!("a token, then counters: {e:?}");
    };
    assert_eq!((&k.count, &k.who), (&Num::Fixed(1), &PlayerRef::You));
    let face = &k.face;
    assert_eq!(face.types, vec![CardType::Artifact]);
    assert_eq!(face.subtypes, vec!["Incubator".to_owned()]);
    assert!(face.colours.is_empty() && face.pt.is_none());
    // "{2}: Transform this token", on the front face only.
    let [Ability::Activated { body, .. }] = face.abilities.as_slice() else {
        panic!("one activated ability: {:?}", face.abilities);
    };
    assert_eq!(body.effects, vec![Effect::Transform(ObjSet::One(ObjRef::Source))]);
    let back = face.back.as_ref().expect("a back face");
    assert_eq!(back.types, vec![CardType::Artifact, CardType::Creature]);
    assert_eq!(back.subtypes, vec!["Phyrexian".to_owned()]);
    assert_eq!(back.pt, Some((0, 0)));
    assert!(back.abilities.is_empty() && back.colours.is_empty() && back.back.is_none());
    let put = Effect::AddCounters {
        on: ObjSet::Created(0),
        counter: Counter::PlusOne,
        count: Num::Fixed(3),
    };
    assert_eq!(*counters, put);
}

/// With no counters to put (CR 701.53a) the token is made alone; a set of
/// players, an unknown amount and an extra field ("twice") each refuse.
#[test]
fn zero_makes_only_the_token_and_other_shapes_refuse() {
    let e = effects(r#"{"kind":"Constant","args":0}"#);
    assert!(matches!(e.as_slice(), [Effect::CreateTokens(_)]), "{e:?}");
    let opponents = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    let refuse = |f: FaceRec| lower::lower(&f).unwrap_err();
    assert_eq!(refuse(spell(N, opponents, "")), "shape:incubate actor");
    assert_eq!(refuse(spell(N, YOU, r#","times":2"#)), "shape:incubate");
    assert!(lower::lower(&spell(r#"{"kind":"NoSuchValue","args":1}"#, YOU, "")).is_err());
}

/// Real Oracle ids that incubate: a constant, a count of cards, a spell's mana
/// value, a target's controller (the token is theirs), the cards exiled this
/// way; and a commander that needs the turn's history too.
const IDS: [&str; 5] = [
    "65b8bb9b-91f9-44e2-aa6e-e82e3760a4d9",
    "f2c75577-c9be-48f3-8398-3020c79bd34e",
    "837c5d0e-0a33-4f9d-ae25-68a687bdf640",
    "d3264482-2a5a-45e8-987f-593b8aceac12",
    "fb3f5097-0da0-458c-8508-60823567e2da",
];
const COMMANDER: &str = "a6e7cbfc-6d5a-4a67-9dad-d512d3c97bda";

/// The census verdicts: none refuses `KeywordAction::Incubate`.
#[test]
fn the_real_cards_no_longer_refuse_incubate() {
    let Some(dir) = ogram::default_dir() else {
        println!("incubate: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut seen = 0;
    rel.faces(|f, _| {
        let id = f.oracle_id.as_str();
        if !IDS.contains(&id) && id != COMMANDER {
            return;
        }
        seen += 1;
        let verdict = lower::judge(&schema, f);
        if id == COMMANDER {
            assert_eq!(verdict.err(), Some(vec!["shape:history zone change".to_owned()]));
            return;
        }
        let l = verdict.unwrap_or_else(|r| panic!("{id}: {r:?}"));
        if id == IDS[3] {
            // CR 111.2: the token is its controller's, not the caster's.
            let text = format!("{:?}", l.card.abilities);
            assert!(text.contains("who: ControllerOf(Target(0))"), "{text}");
        }
    })
    .expect("faces decode");
    assert_eq!(seen, IDS.len() + 1, "every id is one face");
}

//! The yard_cast family (`gx_front::lower::yard_cast`): a static ability a
//! card grants itself from the graveyard — "you may cast it from your
//! graveyard while you control a permanent with this subtype" — lowers to
//! `Casting::If` around a bare `Casting::OwnFrom` (CR 601.3, 113.6), and every other shape of that permission refuses by
//! shape; a scope that is not the graveyard keeps the cycling path. The
//! samples are hand-written JSON in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::casting::{AltCost, Casting};
use gx_front::ir::cost::{Cost, CostPart};
use gx_front::ir::effect::Counter;
use gx_front::ir::enter::Entry;
use gx_front::ir::filter::{Filter, ObjSet, Relation, Zone};
use gx_front::ir::flow::Cond;
use gx_front::ir::value::{Cmp, Value as Num};
use gx_front::json::{Value, parse};
use gx_front::lower::{self, ability};
use gx_front::ogram::{self, FaceRec};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The subtype the permission names: invented, never a card's own.
const SUB: &str = "Snark";

/// The permission the release gives the card, with `zones`, `minimum` and
/// `origins` the only parts a sample changes.
fn permission_json(zones: &str, minimum: i64, origins: &str) -> String {
    format!(
        r#"{{"kind":"Scoped","args":{{"zones":{zones},
  "condition":{{"kind":"Compare","args":{{"left":{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{
    "scope":{{"Players":{{"zone":"Battlefield","players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}},
    "kind":"Permanent","filter":{{"kind":"Subtype","args":"{SUB}"}}}}}}}},
    "test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{{"kind":"Constant","args":{minimum}}}}}}}}}}},
  "ability":{{"kind":"Static","args":{{"kind":"Ordinary",
    "affected":{{"Players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}},
    "changes":[{{"kind":"PlayerRule","args":{{"PlayPermission":{{"action":"CastSpell",
      "cards":{{"kind":"One","args":{{"kind":"Source"}}}},
      "filter":{{"kind":"Any"}},"origins":{origins}}}}}}}]}}}}}}}}"#
    )
}

/// [`permission_json`], parsed.
fn permission(zones: &str, minimum: i64, origins: &str) -> Value {
    json(&permission_json(zones, minimum, origins))
}

/// What [`permission`] at `n` lowers to: the bare graveyard cast while they control `n` of [`SUB`].
fn held(n: i32) -> Casting {
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Subtype(SUB.into()),
            Filter::Controller(Relation::You),
        ]),
    };
    let when = Cond::Compare(Num::Count(Box::new(set)), Cmp::Ge, Num::Fixed(n));
    Casting::If(Box::new(when), Box::new(added(Vec::new())))
}

/// The graveyard cast with `parts` to pay besides (CR 118.8).
fn added(parts: Vec<CostPart>) -> Casting {
    Casting::OwnFrom(Zone::Graveyard, Box::new(Cost { parts }))
}

/// One card carrying the permission.
fn face() -> FaceRec {
    FaceRec {
        oracle_id: "test-yard-cast".into(),
        face_index: 0,
        name: "Standin Revenant".into(),
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        printed_pt: "Known".into(),
        meld: None,
        pool: true,
        card: json(&format!(
            r#"{{
                "characteristics": {{
                    "card_types": ["Creature"],
                    "supertypes": [],
                    "subtypes": [],
                    "mana_cost": [{{"Generic": 1}}],
                    "power_toughness": [2, 1],
                    "color_indicator": []
                }},
                "abilities": [{}]
            }}"#,
            permission_json(r#"["Graveyard"]"#, 1, r#"["Graveyard"]"#)
        )),
    }
}

/// [`permission_json`] with one extra member inserted at the start of each of
/// the four objects this family reads (an empty string adds nothing): the
/// `Scoped` arguments, the condition's arguments, the static's arguments and
/// the `PlayPermission`'s.
fn annotated(scoped: &str, controls: &str, statics: &str, perm: &str) -> Value {
    let out = permission_json(r#"["Graveyard"]"#, 1, r#"["Graveyard"]"#)
        .replacen(
            r#""zones":["Graveyard"],"#,
            &format!(r#""zones":["Graveyard"],{scoped}"#),
            1,
        )
        .replacen(
            r#""args":{"left":"#,
            &format!(r#""args":{{{controls}"left":"#),
            1,
        )
        .replacen(
            r#""args":{"kind":"Ordinary""#,
            &format!(r#""args":{{{statics}"kind":"Ordinary""#),
            1,
        )
        .replacen(
            r#""PlayPermission":{"action":"CastSpell""#,
            &format!(r#""PlayPermission":{{{perm}"action":"CastSpell""#),
            1,
        );
    json(&out)
}

fn refusal(v: &Value) -> String {
    ability::ability(v).err().unwrap_or_default()
}

/// CR 601.3, 113.6: the card's own static grants a cast from the graveyard
/// while its controller controls a permanent with the subtype it names.
#[test]
fn the_graveyard_permission_lowers_to_a_casting() {
    let v = permission(r#"["Graveyard"]"#, 1, r#"["Graveyard"]"#);
    let Ok(Ability::Casting(c)) = ability::ability(&v) else {
        panic!("not a casting: {:?}", ability::ability(&v));
    };
    assert_eq!(*c, held(1));
}

/// TC1-I363, CR 601.3, 604.1: an unread member on any of the four objects
/// this family reads refuses by its shape instead of being silently dropped
/// (an extra condition or cost would otherwise lower as an unconditional
/// permission).
#[test]
fn an_unread_key_on_any_of_the_four_objects_refuses() {
    let cases = [
        (r#""extra":true,"#, "", "", "", "extra"),
        (
            "",
            "",
            r#""condition":{"kind":"OnceEachTurn"},"#,
            "",
            "condition",
        ),
        ("", "", "", r#""cost":{"Alternative":[]},"#, "cost"),
    ];
    for (scoped, controls, statics, perm, key) in cases {
        assert_eq!(
            refusal(&annotated(scoped, controls, statics, perm)),
            format!("shape:static with an unread key: {key}"),
            "{key}"
        );
    }
    // A member beside the condition's own two is another condition.
    assert_ne!(refusal(&annotated("", r#""maximum":3,"#, "", "")), "");
}

/// CR 601.3: a threshold of two is a condition like any other.
#[test]
fn a_threshold_of_two_is_kept() {
    let v = permission(r#"["Graveyard"]"#, 2, r#"["Graveyard"]"#);
    let Ok(Ability::Casting(c)) = ability::ability(&v) else {
        panic!("not a casting: {:?}", ability::ability(&v));
    };
    assert_eq!(*c, held(2));
}

/// The permission with no condition and `cost` as its terms' cost.
fn costed(cost: &str, more: &str) -> Value {
    json(&entered(cost, "", more))
}

/// [`costed`]'s text, whose spell enters as the terms' `effects` say.
fn entered(cost: &str, effects: &str, more: &str) -> String {
    format!(
        r#"{{"kind":"Scoped","args":{{"zones":["Graveyard"],"condition":null,
  "ability":{{"kind":"Static","args":{{"kind":"Ordinary",
    "affected":{{"Players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}},
    "changes":[{{"kind":"PlayerRule","args":{{"PlayPermission":{{"action":"CastSpell",
      "cards":{{"kind":"One","args":{{"kind":"Source"}}}},"filter":{{"kind":"Any"}},
      "origins":["Graveyard"],"terms":{{"cost":{cost},"flash":false,"effects":[{effects}]{more}}}}}}}}}]}}}}}}}}"#
    )
}

/// CR 601.3, 118.8, 118.9: a cost to pay besides the mana cost, one in its place, and neither are
/// three ways to cast; a term that says more refuses.
#[test]
fn what_the_terms_ask_is_kept_apart() {
    let life = r#"{"kind":"Cost","args":{"parts":[{"Life":{"kind":"Constant","args":3}}]}}"#;
    let lowers = |cost: &str| match ability::ability(&costed(cost, "")) {
        Ok(Ability::Casting(c)) => *c,
        other => panic!("not a casting: {other:?}"),
    };
    let part = || vec![CostPart::PayLife(Num::Fixed(3))];
    assert_eq!(lowers(r#""Normal""#), added(Vec::new()));
    assert_eq!(
        lowers(&format!(r#"{{"Additional":{life}}}"#)),
        added(part())
    );
    let instead = Casting::YardCost(Box::new(Cost { parts: part() }));
    assert_eq!(lowers(&format!(r#"{{"Alternate":{life}}}"#)), instead);
    for more in [r#","into_exile":true"#, r#","limit":{"kind":"Once"}"#] {
        assert_eq!(
            refusal(&costed(r#""Normal""#, more)),
            "shape:graveyard cast permission",
            "{more}"
        );
    }
}

/// CR 601.3, 113.6: a permission naming another zone to cast from is not
/// this one.
#[test]
fn another_origin_zone_refuses_by_shape() {
    let v = permission(r#"["Graveyard"]"#, 1, r#"["Exile"]"#);
    assert_eq!(refusal(&v), "shape:graveyard cast permission");
}

/// CR 601.3, 113.6: the same permission in exile and from it, whatever else exile's own cards do;
/// a cost in place of the mana cost is of the graveyard alone.
#[test]
fn a_permission_of_exile_is_from_exile() {
    let Ok(Ability::Casting(c)) =
        ability::ability(&permission(r#"["Exile"]"#, 1, r#"["Exile"]"#))
    else {
        panic!("not a casting");
    };
    let Casting::If(_, way) = *c else {
        panic!("no condition: {c:?}");
    };
    assert_eq!(*way, Casting::OwnFrom(Zone::Exile, Box::default()));
    let crossed = permission(r#"["Exile"]"#, 1, r#"["Graveyard"]"#);
    assert_eq!(refusal(&crossed), "shape:graveyard cast permission");
}

/// CR 113.6b: a scope over another zone is not this family's; the cycling
/// family answers as it does today.
#[test]
fn another_scope_keeps_the_cycling_path() {
    let v = permission(r#"["Hand"]"#, 1, r#"["Graveyard"]"#);
    let r = refusal(&v);
    assert!(r.starts_with("shape:scoped"), "{r}");
}

/// CR 601.3, 113.6: every kind the face uses has a lowering, so the census
/// lowers the card rather than refusing it by kind. Skips, saying so, when
/// the pinned release is absent.
#[test]
fn every_kind_of_the_face_lowers() {
    let Some(dir) = ogram::default_dir() else {
        println!("yard_cast: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("the schema table");
    let lowered = lower::judge(&schema, &face()).expect("every kind of the face lowers");
    let want = held(1);
    assert!(
        lowered
            .card
            .abilities
            .iter()
            .any(|a| matches!(a, Ability::Casting(c) if **c == want)),
        "not the graveyard permission: {:?}",
        lowered.card.abilities
    );
}

/// CR 601.3, 614.1c: "if you do, it enters with a counter on it" is an entry beside the permission, for a
/// spell cast by it alone; what enters tapped by it, or gains something, refuses.
#[test]
fn a_counter_it_enters_with_when_cast_so_is_an_entry_of_its_own() {
    let Some(dir) = ogram::default_dir() else {
        println!("yard_cast: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("the schema table");
    let paid = |cost: &str, form: &str, operands: &str| {
        let effects = format!(
            r#"{{"kind":"List","args":[{{"kind":"Term","args":{{"family":"EnterFlag","form":"{form}","operands":[{operands}]}}}}]}}"#
        );
        let mut f = face();
        let card = format!(
            r#"{{"characteristics":{{"card_types":["Creature"],"supertypes":[],"subtypes":[],
  "mana_cost":[{{"Generic":1}}],"power_toughness":[2,1],"color_indicator":[]}},"abilities":[{}]}}"#,
            entered(cost, &effects, "")
        );
        f.card = json(&card);
        lower::judge(&schema, &f).map(|x| x.card.abilities)
    };
    let lowers = |form: &str, operands: &str| paid(r#""Normal""#, form, operands);
    let finality = r#"{"kind":"Vocabulary","args":{"family":"CounterType","form":"FinalityCounter"}}"#;
    let got = lowers("EntersWithACounter", finality).expect("it lowers");
    let when = Cond::AltCostPaid(AltCost::OwnYard);
    let entry = Entry {
        counters: vec![(
            Counter::Finality,
            Num::When(Box::new(when), Box::new(Num::Fixed(1))),
        )],
        ..Entry::default()
    };
    assert_eq!(
        got,
        vec![
            Ability::Casting(Box::new(added(Vec::new()))),
            Ability::Enter(Box::new(entry)),
        ]
    );
    let life = r#"{"Alternate":{"kind":"Cost","args":{"parts":[{"Life":{"kind":"Constant","args":3}}]}}}"#;
    assert!(paid(life, "EntersWithACounter", finality).is_err());
    assert!(lowers("EntersTapped", "").is_err());
    assert!(lowers("GainsHaste", "").is_err());
}

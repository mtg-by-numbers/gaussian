//! The yard_cast family (`gx_front::lower::yard_cast`): a static ability a
//! card grants itself from the graveyard — "you may cast it from your
//! graveyard while you control a permanent with this subtype" — lowers to
//! `Ability::Casting(Casting::FromGraveyardWhileControl(<subtype>))`
//! (CR 601.3, 113.6), and every other shape of that permission refuses by
//! shape; a scope that is not the graveyard keeps the cycling path. The
//! samples are hand-written JSON in the parser's shape: no card text.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::casting::Casting;
use gx_front::json::{Value, parse};
use gx_front::lower::{self, ability, families, yard_cast};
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

#[test]
fn yard_cast_registers_its_kinds() {
    for k in [
        "PlayerRule::PlayPermission",
        "CardPlayAction::CastSpell",
        "EventZone::Graveyard",
    ] {
        assert!(yard_cast::KINDS.contains(&k), "{k}");
    }
    let f = families::ALL
        .iter()
        .find(|f| f.name == "yard_cast")
        .expect("the family is registered");
    assert_eq!(f.kinds, yard_cast::KINDS);
    assert_eq!(f.version, yard_cast::VERSION);
}

/// CR 601.3, 113.6: the card's own static grants a cast from the graveyard
/// while its controller controls a permanent with the subtype it names.
#[test]
fn the_graveyard_permission_lowers_to_a_casting() {
    let v = permission(r#"["Graveyard"]"#, 1, r#"["Graveyard"]"#);
    let Ok(Ability::Casting(c)) = ability::ability(&v) else {
        panic!("not a casting: {:?}", ability::ability(&v));
    };
    assert_eq!(*c, Casting::FromGraveyardWhileControl(SUB.into()));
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
    // The condition is read as one exact shape (`flow::controls`), so a
    // member beside its two is another condition.
    assert_eq!(
        refusal(&annotated("", r#""maximum":3,"#, "", "")),
        "shape:graveyard cast permission"
    );
}

/// CR 601.3: the permission is held at one permanent of the subtype, so a
/// threshold of two is another rule and refuses by this family's shape.
#[test]
fn a_threshold_of_two_refuses_by_shape() {
    let v = permission(r#"["Graveyard"]"#, 2, r#"["Graveyard"]"#);
    assert_eq!(refusal(&v), "shape:graveyard cast permission");
}

/// CR 601.3, 113.6: a permission naming another zone to cast from is not
/// this one.
#[test]
fn another_origin_zone_refuses_by_shape() {
    let v = permission(r#"["Graveyard"]"#, 1, r#"["Exile"]"#);
    assert_eq!(refusal(&v), "shape:graveyard cast permission");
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
    let want = Casting::FromGraveyardWhileControl(SUB.into());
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

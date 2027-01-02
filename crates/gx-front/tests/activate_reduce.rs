//! Lowering an activated ability's "this ability costs {1} less to activate
//! for each ..." (`limits.modifiers`, CR 601.2f, 118.7) onto
//! `gx_ir::cost::CostPart::ManaChange`, through `lower::judge` (the
//! census path) over the pinned release's schema. The face JSON has the
//! release's shape for such a card; no card text.

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::ir::ability::Ability;
use gx_front::ir::arith::Expr;
use gx_front::ir::cost::{CostPart, ManaCost};
use gx_front::ir::effect::{Counter, Effect, Mana};
use gx_front::ir::filter::{
    CardType, Filter, ObjRef, ObjSet, PlayerRef, Relation, Supertype, Zone,
};
use gx_front::ir::flow::Cond;
use gx_front::ir::keyword::Keyword;
use gx_front::ir::value::{Cmp, Value as Num};
use gx_front::json::{Value, parse};
use gx_front::lower;
use gx_front::ogram::{self, FaceRec};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The amount: each artifact the activator controls other than the source.
const ARTIFACT: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[
        {"kind":"CardType","args":"Artifact"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},
        {"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}
    ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;

/// "You control".
fn you() -> Filter {
    Filter::Controller(Relation::You)
}

/// {1} less for each permanent that is what `of` says.
fn less_for_each(of: Vec<Filter>) -> CostPart {
    CostPart::ManaChange {
        more: false,
        colour: None,
        by: Num::Count(Box::new(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![Filter::Permanent, Filter::AllOf(of)]),
        })),
    }
}

/// `n` less while an opponent controls `k` or more permanents that are what `of` says.
fn less_while(n: i32, k: i32, of: Vec<Filter>) -> CostPart {
    let all = Filter::AllOf(vec![
        Filter::Zone(Zone::Battlefield),
        Filter::AllOf(vec![Filter::Permanent, Filter::AllOf(of)]),
    ]);
    CostPart::ManaChange {
        more: false,
        colour: None,
        by: Num::When(
            Box::new(Cond::OpponentCount(all, Cmp::Ge, Num::Fixed(k))),
            Box::new(Num::Fixed(n)),
        ),
    }
}

/// The same amount counted for an opponent.
const OPPONENT: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[
        {"kind":"CardType","args":"Artifact"},
        {"kind":"ControlledBy","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}}
    ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;

const MULTIPLY: &str = r#"{"kind":"Multiply","args":[{"kind":"Constant","args":2},{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[
        {"kind":"CardType","args":"Artifact"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}
    ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}]}"#;

/// One modifier, with `amount` and `color`, and one or two reductions.
fn modifiers(amount: &str, color: &str, condition: &str, twice: bool) -> String {
    let one = format!(r#"{{"amount":{amount},"color":{color}}}"#);
    let reductions = if twice {
        format!("[{one},{one}]")
    } else {
        format!("[{one}]")
    };
    format!(
        r#"[{{"kind":"ActivationRule","args":{{"Cost":{{"condition":{condition},
            "modifier":{{"Reduce":{{"reductions":{reductions},"spill_into_generic":true}}}}}}}}}}]"#
    )
}

/// The `{5}{U},{T}: gain 1 life` face whose limits carry `mods`.
fn face(mods: &str) -> FaceRec {
    FaceRec {
        oracle_id: "00000000-0000-0000-0000-000000000000".into(),
        name: "Test".into(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json(&format!(
            r#"{{"characteristics":{{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,
                "mana_cost":[{{"Generic":2}},{{"Color":"Blue"}}],"power_toughness":null,"subtypes":[],"supertypes":[]}},
              "name":"Test","schema_version":235,
              "abilities":[{{"kind":"Activated","args":{{"origin":"Ordinary",
                "announcement":{{"modes":null,"targets":[]}},
                "cost":{{"parts":[{{"Mana":[{{"Generic":5}},{{"Color":"Blue"}}]}},"TapSymbol"]}},
                "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":{mods},"once":false,"once_each_turn":false,"sorcery":false}},
                "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"GainLife","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"amount":{{"kind":"Constant","args":1}}}}}},"result":4294967295}}}}]}}}}}}]}}"#
        )),
    }
}

/// What `judge` says about the face: its cost parts, or the refusal names;
/// `None` (a printed SKIP) with no release, as `default_dir` allows (it panics
/// instead when CI requires one).
fn judged(mods: &str) -> Option<Result<Vec<CostPart>, Vec<String>>> {
    let Some(dir) = ogram::default_dir() else {
        println!("activate_reduce: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    Some(
        lower::judge(&schema, &face(mods)).map(|l| match &l.card.abilities[..] {
            [Ability::Activated { cost, .. }] => cost.parts.clone(),
            other => panic!("expected one activated ability, got {other:?}"),
        }),
    )
}

/// The release's modifier lowers to one `ManaChange` part, pushed after
/// the printed parts.
#[test]
fn a_reduction_modifier_lowers_to_a_mana_change() {
    let Some(got) = judged(&modifiers(ARTIFACT, "null", "null", false)) else {
        return;
    };
    let got = got.expect("lowers");
    let want = less_for_each(vec![
        Filter::Type(CardType::Artifact),
        you(),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ]);
    assert_eq!(got.len(), 3, "mana, tap, and the reduction last");
    assert!(matches!(&got[0], CostPart::Mana(m) if *m == ManaCost {
        pips: [0, 1, 0, 0, 0, 0],
        generic: 5,
        ..ManaCost::default()
    }));
    assert_eq!(got[1], CostPart::Tap);
    assert_eq!(got[2], want);
}

/// CR 118.7c: a colour is kept beside its number, and each reduction is a part of its own; one that does not
/// spill into generic mana refuses `shape:activation cost modifier`.
#[test]
fn a_colour_and_two_reductions_lower_to_a_part_each() {
    let count = |mods: &str| {
        judged(mods).map(|got| {
            let parts = got.expect("lowers").into_iter();
            let of = parts.filter_map(|p| match p {
                CostPart::ManaChange { colour, .. } => Some(colour),
                _ => None,
            });
            of.collect::<Vec<_>>()
        })
    };
    let blue = modifiers(ARTIFACT, "\"Blue\"", "null", false);
    let Some(one) = count(&blue) else { return };
    assert_eq!(one, [Some(Mana::U)]);
    let two = count(&modifiers(ARTIFACT, "null", "null", true));
    assert_eq!(two, Some(vec![None, None]));
    let stays = blue.replace("generic\":true", "generic\":false");
    let got = judged(&stays).expect("a release").expect_err("refuses");
    let why = "shape:activation cost modifier".to_owned();
    assert!(got.contains(&why), "{got:?}");
}

/// CR 107.3a, 602.5e: "X can't be 0" is a part beside the printed ones, "only as an instant" is a limit and no
/// part, and a word the reader does not know refuses.
#[test]
fn a_modifier_of_one_word_is_read_or_refused() {
    let word = |w: &str| judged(&format!(r#"[{{"kind":"ActivationRule","args":"{w}"}}]"#));
    let Some(least) = word("XNotZero") else {
        return;
    };
    assert_eq!(least.expect("lowers").last(), Some(&CostPart::LeastX(1)));
    let instant = word("AnyTimeOfInstant").expect("a release");
    assert_eq!(instant.expect("lowers").len(), 2, "mana and tap");
    let alone = word("CantBeCopied").expect("a release");
    assert_eq!(alone.expect("lowers").len(), 2, "a sort of the ability, no part of its cost");
    assert!(word("NoSuchRule").expect("a release").is_err());
}

/// "Spend only mana of a colour on X" is one part, pushed last (CR 107.3a, 106.6); a limit on the whole cost, or on
/// no named colour, refuses.
#[test]
fn the_colour_that_pays_for_x_is_a_part() {
    let limit = |color: &str, portion: &str| {
        judged(&format!(
            r#"[{{"kind":"ActivationRule","args":{{"RestrictMana":{{"color":{color},"portion":"{portion}"}}}}}}]"#
        ))
    };
    let Some(got) = limit("\"Red\"", "X") else { return };
    assert_eq!(got.expect("lowers").last(), Some(&CostPart::XOf(Mana::R)));
    for (color, portion) in [("\"Red\"", "All"), ("null", "X")] {
        let why = limit(color, portion).expect("a release").expect_err("refuses");
        assert!(why.contains(&"shape:activation cost modifier".to_owned()), "{why:?}");
    }
}

/// Any number is read by the one reader of numbers (CR 601.2f): another player's permanents, twice a
/// count, and "{1} more for each".
#[test]
fn any_number_is_read() {
    let Some(theirs) = judged(&modifiers(OPPONENT, "null", "null", false)) else {
        return;
    };
    let relation = Filter::Controller(Relation::Opponent);
    assert_eq!(
        theirs.expect("lowers")[2],
        less_for_each(vec![Filter::Type(CardType::Artifact), relation])
    );
    let mine = |of| match less_for_each(of) {
        CostPart::ManaChange { by, .. } => by,
        _ => unreachable!(),
    };
    let twice = judged(&modifiers(MULTIPLY, "null", "null", false)).expect("a release");
    let artifacts = mine(vec![Filter::Type(CardType::Artifact), you()]);
    assert_eq!(
        twice.expect("lowers")[2],
        CostPart::ManaChange {
            more: false,
            colour: None,
            by: Num::Expr(Box::new(Expr::Mul(Num::Fixed(2), artifacts))),
        }
    );
    let up = format!(
        r#"[{{"kind":"ActivationRule","args":{{"Cost":{{"condition":null,"modifier":{{"Increase":{{"parts":[
            {{"Repeated":{{"part":{{"Mana":[{{"Generic":1}}]}},"times":{ARTIFACT}}}}}]}}}}}}}}}}]"#
    );
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    assert_eq!(
        judged(&up).expect("a release").expect("lowers")[2],
        CostPart::ManaChange {
            more: true,
            colour: None,
            by: mine(vec![Filter::Type(CardType::Artifact), you(), other]),
        }
    );
}

/// The amount of a conditional reduction: a constant.
const TWO: &str = r#"{"kind":"Constant","args":2}"#;

/// "An opponent controls `n` or more artifacts": the bound opponent's count
/// of the shared battlefield, compared with a constant.
fn opponent_controls(players: &str, comparison: &str, n: i32) -> String {
    const SHAPE: &str = r#"{"kind":"ExistsPlayer","args":{"binding":0,"players":PLAYERS,
        "condition":{"kind":"Compare","args":{
          "left":{"kind":"CountObjects","args":{"kind":"Zone","args":{
            "filter":{"kind":"AllOf","args":[
                {"kind":"CardType","args":"Artifact"},
                {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"Bound","args":0}}}
            ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}},
          "test":{"kind":"Compare","args":{"comparison":"CMP",
            "value":{"kind":"Constant","args":N}}}}}}}"#;
    SHAPE
        .replace("PLAYERS", players)
        .replace("CMP", comparison)
        .replace("\"args\":N", &format!("\"args\":{n}"))
}

const OPPONENTS: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;

/// CR 601.2f, 118.7: "costs {2} less to activate if an opponent controls
/// three or more artifacts" lowers to one `ManaChange` part, pushed
/// after the printed parts.
#[test]
fn a_conditional_reduction_lowers_to_a_mana_change_under_a_condition() {
    let cond = opponent_controls(OPPONENTS, "GreaterOrEqual", 3);
    let Some(got) = judged(&modifiers(TWO, "null", &cond, false)) else {
        return;
    };
    let got = got.expect("lowers");
    assert_eq!(got.len(), 3, "mana, tap, and the reduction last");
    assert_eq!(
        got[2],
        less_while(2, 3, vec![Filter::Type(CardType::Artifact), you()])
    );
}

/// A condition the one reader of conditions does not know refuses as it does there.
#[test]
fn a_condition_that_is_not_read_refuses() {
    let unread = r#"{"kind":"Compare","args":{}}"#;
    let Some(got) = judged(&modifiers(TWO, "null", unread, false)) else {
        return;
    };
    assert!(got.is_err(), "{got:?}");
}

/// "An opponent controls four or more nonbasic lands": the counted filter
/// holds a negated supertype, which the engine's leg tests like any other
/// leaf of its filter signature.
fn opponent_nonbasic_lands(n: i32) -> String {
    r#"{"kind":"ExistsPlayer","args":{"binding":0,"players":OPPONENTS,
        "condition":{"kind":"Compare","args":{
          "left":{"kind":"CountObjects","args":{"kind":"Zone","args":{
            "filter":{"kind":"AllOf","args":[
                {"kind":"CardType","args":"Land"},
                {"kind":"Not","args":{"kind":"Supertype","args":"Basic"}},
                {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"Bound","args":0}}}
            ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}},
          "test":{"kind":"Compare","args":{"comparison":"GreaterOrEqual",
            "value":{"kind":"Constant","args":N}}}}}}}"#
        .replace("OPPONENTS", OPPONENTS)
        .replace("\"args\":N", &format!("\"args\":{n}"))
}

/// CR 601.2f, 118.7, 205.4: "costs {4} less to activate if an opponent
/// controls four or more nonbasic lands" lowers to one `ManaChange`
/// whose counted filter is a land that is not basic.
#[test]
fn a_nonbasic_land_count_lowers_to_a_mana_change_under_a_condition() {
    let cond = opponent_nonbasic_lands(4);
    let Some(got) = judged(&modifiers(
        r#"{"kind":"Constant","args":4}"#,
        "null",
        &cond,
        false,
    )) else {
        return;
    };
    let got = got.expect("lowers");
    assert_eq!(
        got[2],
        less_while(
            4,
            4,
            vec![
                Filter::Type(CardType::Land),
                Filter::Not(Box::new(Filter::Supertype(Supertype::Basic))),
                you(),
            ]
        )
    );
}

/// A `Scoped` graveyard ability `{4}{B}{B}` whose body is a `Move` of its
/// source onto the battlefield with `counters` (the release's arrival
/// shape) and whose cost is reduced by {4} while an opponent controls four
/// or more nonbasic lands.
fn yard_face(counters: &str) -> FaceRec {
    let mut f = face("[]");
    let mods = modifiers(
        r#"{"kind":"Constant","args":4}"#,
        "null",
        &opponent_nonbasic_lands(4),
        false,
    );
    f.card = json(&format!(
        r#"{{"characteristics":{{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,
            "mana_cost":[{{"Generic":2}}],"power_toughness":null,"subtypes":[],"supertypes":[]}},
          "name":"Test","schema_version":235,
          "abilities":[{{"kind":"Scoped","args":{{"condition":null,"zones":["Graveyard"],"ability":
            {{"kind":"Activated","args":{{"origin":"Ordinary",
              "announcement":{{"modes":null,"targets":[]}},
              "cost":{{"parts":[{{"Mana":[{{"Generic":4}},{{"Color":"Black"}},{{"Color":"Black"}}]}}]}},
              "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":{mods},"once":false,"once_each_turn":false,"sorcery":false}},
              "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Move","args":{{
                "objects":{{"kind":"One","args":{{"kind":"Source"}}}},"qualifiers":[],
                "destination":{{"Battlefield":{{"arrival":{{"controller":null,"counters":{counters},"states":[],"tapped":false}},
                  "controller":{{"Player":{{"kind":"AbilityController"}}}}}}}}}}}},"result":4294967295}}}}]}}}}}}}}}}]}}"#
    ));
    f
}

/// CR 400.6, 110.2a, 122.6, 113.6b: the graveyard ability returns its source
/// with +1/+1 counters (`PutOntoBattlefieldWithCounters`), and its cost carries
/// the conditional reduction; an unsupported counter kind or multi-counter
/// arrival refuses.
#[test]
fn a_graveyard_return_with_a_counter_lowers() {
    let Some(dir) = ogram::default_dir() else {
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    for (counters, want) in [
        (
            r#"[[{"PowerToughness":[1,1]},{"kind":"Constant","args":1}]]"#,
            Effect::PutWithCounter {
                set: ObjSet::One(ObjRef::Source),
                counter: Counter::PlusOne,
            },
        ),
        (
            r#"[[{"PowerToughness":[1,1]},{"kind":"Constant","args":2}]]"#,
            Effect::PutOntoBattlefieldWithCounters {
                set: ObjSet::One(ObjRef::Source),
                controller: PlayerRef::You,
                tapped: false,
                counter: Counter::PlusOne,
                count: Num::Fixed(2),
            },
        ),
    ] {
        let l = lower::judge(&schema, &yard_face(counters)).expect("lowers");
        let [Ability::Scoped(x)] = &l.card.abilities[..] else {
            panic!("one scoped ability");
        };
        let Ability::Activated { cost, body, .. } = &x.ability else {
            panic!("activated");
        };
        assert!(matches!(
            &cost.parts[1],
            CostPart::ManaChange { more: false, colour: None, by: Num::When(_, n) } if **n == Num::Fixed(4)
        ));
        assert_eq!(body.effects, [want]);
    }
    for (bad, want) in [
        (
            r#"[[{"PowerToughness":[3,3]},{"kind":"Constant","args":1}]]"#,
            "CounterKind::PowerToughness",
        ),
        (
            r#"[[{"PowerToughness":[1,1]},{"kind":"Constant","args":1}],[{"PowerToughness":[3,3]},{"kind":"Constant","args":1}]]"#,
            "CounterKind::PowerToughness",
        ),
    ] {
        let got = lower::judge(&schema, &yard_face(bad)).expect_err("refuses");
        assert!(got.contains(&want.to_owned()), "{got:?}");
    }
}

/// The amount: each Vampire permanent the activator controls.
const VAMPIRE: &str = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
    "filter":{"kind":"AllOf","args":[
        {"kind":"Subtype","args":"Vampire"},
        {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}}
    ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;

/// CR 601.2f, 118.7, 207.2c: an activated ability wrapped in a presentation
/// node (reminder text or ability word) keeps its generic reduction per
/// subtype you control, never silently dropping the modifier.
#[test]
fn a_presented_subtype_reduction_lowers_to_a_mana_change() {
    let Some(dir) = ogram::default_dir() else {
        println!("activate_reduce: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mods = modifiers(VAMPIRE, "null", "null", false);
    let mut f = face("[]");
    f.card = json(&format!(
        r#"{{"characteristics":{{"card_types":["Land"],"color_indicator":[],"defense":null,"loyalty":null,
            "mana_cost":null,"power_toughness":null,"subtypes":[],"supertypes":[]}},
          "name":"Test","schema_version":240,
          "abilities":[{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
            {{"kind":"Activated","args":{{"origin":"Ordinary",
              "announcement":{{"modes":null,"targets":[]}},
              "cost":{{"parts":[{{"Mana":[{{"Generic":5}}]}},"TapSymbol"]}},
              "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":{mods},"once":false,"once_each_turn":false,"sorcery":false}},
              "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"GainLife","args":{{"players":{{"kind":"One","args":{{"kind":"AbilityController"}}}},"amount":{{"kind":"Constant","args":1}}}}}},"result":4294967295}}}}]}}}}}}}}}}]}}"#
    ));
    let lowered = lower::judge(&schema, &f).expect("lowers");
    let [Ability::Activated { cost, .. }] = &lowered.card.abilities[..] else {
        panic!("expected one activated ability");
    };
    assert_eq!(cost.parts.len(), 3, "mana, tap, and the reduction last");
    assert_eq!(
        cost.parts[2],
        less_for_each(vec![Filter::Subtype("Vampire".to_owned()), you()])
    );
}

/// CR 601.2f, 118.7, 702.6a, 207.2c: an Equip ability with a per-Equipment
/// reduction modifier wrapped in a presentation node lowers to `EquipWhere`
/// carrying the `ManaChange` part, never plain `Equip` with the
/// reduction dropped.
#[test]
fn a_presented_equip_reduction_lowers_to_equip_where_with_reduce_each() {
    let Some(dir) = ogram::default_dir() else {
        println!("activate_reduce: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let other_equip = r#"{"kind":"CountObjects","args":{"kind":"Zone","args":{
        "filter":{"kind":"AllOf","args":[
            {"kind":"Subtype","args":"Equipment"},
            {"kind":"ControlledBy","args":{"kind":"One","args":{"kind":"AbilityController"}}},
            {"kind":"Not","args":{"kind":"SameObject","args":{"kind":"Source"}}}
        ]},"kind":"Permanent","scope":{"Shared":"Battlefield"}}}}"#;
    let mods = modifiers(other_equip, "null", "null", false);
    let mut f = face("[]");
    f.card = json(&format!(
        r#"{{"characteristics":{{"card_types":["Artifact"],"color_indicator":[],"defense":null,"loyalty":null,
            "mana_cost":[{{"Generic":2}}],"power_toughness":null,"subtypes":["Equipment"],"supertypes":[]}},
          "name":"Test","schema_version":240,
          "abilities":[{{"kind":"WithPresentation","args":{{"label":null,"reminder":true,"ability":
            {{"kind":"Activated","args":{{"origin":"Equip",
              "announcement":{{"modes":null,"targets":[{{"chooser":null,"constraints":[],"count":{{"Exactly":{{"args":1,"kind":"Constant"}}}},
                "distribute":null,"filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{{"kind":"ControlledBy","args":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}]}},
                "kind":{{"Object":{{"kind":"Permanent","zones":["Battlefield"]}}}},"players":null,"slot":0}}]}},
              "cost":{{"parts":[{{"Mana":[{{"Generic":3}}]}}]}},
              "limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":{mods},"once":false,"once_each_turn":false,"sorcery":true}},
              "body":{{"instructions":[{{"kind":"Effect","args":{{"operation":{{"kind":"Attach","args":{{"attachments":{{"kind":"One","args":{{"kind":"Source"}}}},"host":{{"kind":"Target","args":{{"index":0,"slot":0}}}}}}}},"result":4294967295}}}}]}}}}}}}}}}]}}"#
    ));
    let lowered = lower::judge(&schema, &f).expect("lowers");
    let [Ability::Keyword(Keyword::EquipWhere { cost, .. })] = &lowered.card.abilities[..] else {
        panic!("expected EquipWhere, got {:?}", lowered.card.abilities);
    };
    assert_eq!(cost.parts.len(), 2, "mana and the reduction");
    assert_eq!(
        cost.parts[1],
        less_for_each(vec![
            Filter::Subtype("Equipment".to_owned()),
            you(),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)))
        ])
    );
}

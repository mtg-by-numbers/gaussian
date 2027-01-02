//! Tap costs that tap other permanents (`gx_front::lower::ability`): "tap
//! three untapped Zombies you control" lowers to [`CostPart::TapUntapped`]
//! (CR 602.2b) and crew N, a `Constrained` cost whose one total-power
//! constraint wraps the same tap, lowers to [`CostPart::TapPower`]
//! (CR 702.122a). A crew ability is an ordinary activated ability
//! (CR 702.122a), so an `origin` of `Crew` lowers like `Ordinary` and its
//! body is the type-adding continuous effect that makes the Vehicle an
//! artifact creature.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::filter::and;
use gx_front::lower::{ability, mech};
use gx_ir::ability::{Ability, Limits};
use gx_ir::cda::{Cda, CdaChange};
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::cost::{Cost, CostPart, PowerTap};
use gx_ir::effect::{Body, Effect, KeywordAct, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Relation, Zone};

fn json(s: &str) -> Value {
    parse(s.as_bytes()).unwrap_or_else(|e| panic!("sample JSON parses: {e:?}\n{s}"))
}

/// One selection's `objects`: a Zone of battlefield permanents passing
/// `filter`.
fn objects(filter: &str) -> String {
    format!(
        r#"{{"args":{{"filter":{filter},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}},"kind":"Zone"}}"#
    )
}

const YOU_CONTROL: &str =
    r#"{"args":{"args":{"kind":"AbilityController"},"kind":"One"},"kind":"ControlledBy"}"#;
const NOT_TAPPED: &str = r#"{"args":{"kind":"Tapped"},"kind":"Not"}"#;
const NOT_SOURCE: &str = r#"{"args":{"args":{"kind":"Source"},"kind":"SameObject"},"kind":"Not"}"#;
/// "Gain 1 life": the smallest body an activated ability can carry.
const BODY: &str = r#"{"instructions":[{"args":{"operation":{"args":{
    "amount":{"args":1,"kind":"Constant"},
    "players":{"args":{"kind":"AbilityController"},"kind":"One"}},
    "kind":"GainLife"},"result":4294967295},"kind":"Effect"}]}"#;

/// The filter `set` builds for a `Zone` of battlefield permanents passing
/// `f`: the object kind conjoined with the filter.
fn battlefield(f: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: and(Filter::Permanent, f),
    }
}

/// An activation whose `origin` is `origin`, whose only cost part is `part`,
/// whose body is `body`, and whose `sorcery` timing is `sorcery`.
fn activation(part: &str, origin: &str, body: &str, sorcery: bool) -> String {
    let limits = format!(
        r#""limits":{{"activators":null,"condition":null,"keyword":null,"modifiers":[],"once":false,"once_each_turn":false,"sorcery":{sorcery}}},"#
    );
    format!(
        r#"{{"kind":"Activated","args":{{"announcement":{{"modes":null,"targets":[]}},"body":{body},"cost":{{"parts":[{part}]}},{limits}"origin":"{origin}"}}}}"#
    )
}

/// The same with the ordinary origin, sorcery timing and no body.
fn ordinary(part: &str) -> String {
    activation(part, "Ordinary", BODY, true)
}

/// "tap `n` untapped objects passing `filter` you control" as a cost part.
fn tap_part(n: u32, filter: &str) -> String {
    let objects = objects(filter);
    format!(
        r#"{{"ChangeTapState":{{"selections":[{{
            "choose":{{"Exactly":{{"args":{n},"kind":"Constant"}}}},
            "objects":{objects}}}],"symbol":false,"tapped":true}}}}"#
    )
}

/// Crew's cost part: a `Constrained` with `constraints` around an
/// any-number tap of other untapped creatures you control.
fn crew_part(constraints: &str, choose: &str) -> String {
    let objects = objects(&creatures());
    format!(
        r#"{{"Constrained":{{"constraints":[{constraints}],"part":{{"ChangeTapState":{{"selections":[{{
            "choose":{choose},"objects":{objects}}}],"symbol":false,"tapped":true}}}}}}}}"#
    )
}

/// The crew set's filter: creatures you control, other than the source, not
/// tapped.
fn creatures() -> String {
    format!(
        r#"{{"args":[{{"args":"Creature","kind":"CardType"}},{YOU_CONTROL},{NOT_SOURCE},{NOT_TAPPED}],"kind":"AllOf"}}"#
    )
}

/// Crew N's one total-power constraint.
fn power_ge(power: u32) -> String {
    format!(
        r#"{{"TotalProperty":{{"amount":{{"args":{power},"kind":"Constant"}},
            "comparison":"GreaterOrEqual","property":"Power"}}}}"#
    )
}

/// The crew body: the source becomes an artifact creature until end of turn.
const CREW_BODY: &str = r#"{"instructions":[{"args":{"operation":{"args":{
    "affected":{"Objects":{"args":{"kind":"Source"},"kind":"One"}},
    "changes":[{"args":"Artifact","kind":"AddCardType"},{"args":"Creature","kind":"AddCardType"}],
    "duration":"EndOfTurn","evaluation":"Snapshot","source":{"kind":"Source"}},
    "kind":"CreateContinuousEffect"},"result":4294967295},"kind":"Effect"}]}"#;

/// A crew N ability.
fn crew(power: u32) -> String {
    activation(
        &crew_part(&power_ge(power), r#""AnyNumber""#),
        "Crew",
        CREW_BODY,
        false,
    )
}

/// The activated ability a sample lowers to.
fn activated(sample: String) -> Ability {
    ability::ability(&json(&sample)).expect("the sample lowers")
}

fn refused(sample: String) -> String {
    ability::ability(&json(&sample)).expect_err("refused")
}

fn cost_of(a: &Ability) -> &Cost {
    match a {
        Ability::Activated { cost, .. } => cost,
        other => panic!("not an activated ability: {other:?}"),
    }
}

/// CR 602.2b: "tap three untapped Zombies you control" is a tap cost of
/// three, not the `{T}` of the source. The "not tapped" atom goes: the leg
/// taps untapped permanents only.
#[test]
fn tapping_three_zombies_is_a_counted_tap_cost() {
    let filter = format!(
        r#"{{"args":[{{"args":"Zombie","kind":"Subtype"}},{YOU_CONTROL},{NOT_TAPPED}],"kind":"AllOf"}}"#
    );
    let a = activated(ordinary(&tap_part(3, &filter)));
    let want = CostPart::TapUntapped {
        count: 3,
        set: battlefield(Filter::AllOf(vec![
            Filter::Subtype("Zombie".to_owned()),
            Filter::Controller(Relation::You),
        ])),
    };
    assert_eq!(cost_of(&a).parts, vec![want]);
}

/// CR 702.122a: crew 3's cost is the same tap of any number of creatures,
/// with its total power at least 3.
#[test]
fn crew_is_a_power_tap_cost() {
    let a = activated(crew(3));
    let parts = match a {
        Ability::Activated {
            cost,
            limits,
            ref body,
        } => {
            assert_eq!(
                limits,
                Limits {
                    any_player: false,
                    sorcery: false,
                    once_each_turn: false,
                    cond: None,
                    ..Limits::default()
                }
            );
            // The crew effect, then the Vehicle becoming crewed (CR 702.122e).
            assert_eq!(body.effects.len(), 2, "the crew effect lowers");
            cost.parts.clone()
        }
        other => panic!("not an activated ability: {other:?}"),
    };
    let want = CostPart::TapPower {
        power: 3,
        set: battlefield(Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
            Filter::Not(Box::new(Filter::Tapped)),
        ])),
        of: PowerTap::Crew,
    };
    assert_eq!(parts, vec![want]);
}

/// CR 702.171a: saddle 3 taps other creatures its controller controls for a total power of 3, at
/// sorcery speed only, and its source becomes saddled; a saddle of no number is refused.
#[test]
fn saddle_is_a_power_tap_cost_at_sorcery_speed() {
    let read = |amount: &str| {
        let sample = format!(
            r#"{{"args":{{"amount":{amount},"cost":null,"filter":null,"mechanic":"Saddle"}},"kind":"Mechanic"}}"#
        );
        mech::ability(&json(&sample)).expect("a mechanic")
    };
    let saddle = read(r#"{"args":3,"kind":"Constant"}"#).expect("the sample lowers");
    let Ability::Activated { cost, limits, body } = &saddle else {
        panic!("saddle lowers to an activated ability: {saddle:?}");
    };
    let others = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
    ]);
    let set = ObjSet::Zone { zone: Zone::Battlefield, players: None, filter: others };
    assert_eq!(cost.parts, vec![CostPart::TapPower { power: 3, set, of: PowerTap::Saddle }]);
    assert!(limits.sorcery);
    let became = KeywordAct::Become(gx_ir::filter::Designation::Saddled, ObjSet::One(ObjRef::Source));
    assert_eq!(body.effects, vec![Effect::KeywordAct(Box::new(became))]);
    assert!(read("null").is_err());
}

/// CR 702.122a: crew's effect makes the Vehicle an artifact creature until
/// end of turn (CR 205.1b, 611.2a).
#[test]
fn a_crew_ability_is_an_ordinary_activated_ability() {
    let Ability::Activated { body, .. } = activated(crew(3)) else {
        panic!("crew lowers to an activated ability");
    };
    let add = |t: CardType| {
        Change::Cda(Box::new(Cda {
            change: CdaChange::AddTypes(vec![t]),
            cda: false,
        }))
    };
    assert_eq!(
        body,
        Body {
            targets: Vec::new(),
            effects: vec![
                Effect::Continuous(Continuous {
                    duration: gx_ir::continuous::Duration::EndOfTurn,
                    changes: vec![add(CardType::Artifact), add(CardType::Creature)],
                    on: Recipient::Objects(ObjSet::One(ObjRef::Source)),
                }),
                // CR 702.122e: resolving a crew ability is the Vehicle becoming crewed.
                Effect::KeywordAct(Box::new(gx_ir::effect::KeywordAct::BecomeCrewed)),
            ],
            ..Default::default()
        }
    );
}

/// CR 602.2b: a tap cost of another shape keeps its refusal: a tap of
/// permanents the activator does not control, and a counted tap of one designated
/// object.
#[test]
fn other_tap_shapes_keep_their_refusals() {
    // A tap of creatures, with no "you control" in the filter: the leg taps
    // the activator's permanents, so this shape is not one it can carry.
    let filter = format!(
        r#"{{"args":[{{"args":"Creature","kind":"CardType"}},{NOT_TAPPED}],"kind":"AllOf"}}"#
    );
    assert_eq!(refused(ordinary(&tap_part(1, &filter))), "shape:tap cost");
    // The source's own attached permanent ("tap the enchanted creature") is
    // `TapHost` now; with a count it is still no shape the leg carries.
    let attached = r#"{"ChangeTapState":{"selections":[{"choose":null,
        "objects":{"args":{"args":{"kind":"Source"},"kind":"AttachedTo"},"kind":"One"}}],
        "symbol":false,"tapped":true}}"#;
    assert_eq!(
        cost_of(&activated(ordinary(attached))).parts,
        vec![CostPart::TapHost]
    );
    let counted = attached.replace(r#""choose":null"#, r#""choose":{"Exactly":{"args":1,"kind":"Constant"}}"#);
    assert_eq!(refused(ordinary(&counted)), "shape:tap cost");
}

/// CR 702.122a: only one total-power constraint reads as crew; another
/// property, another comparison, a variable amount, or a second constraint
/// keeps the refusal.
#[test]
fn other_constrained_taps_keep_their_refusals() {
    for constraints in [
        power_ge(3).replace("\"Power\"", "\"Toughness\""),
        power_ge(3).replace("\"GreaterOrEqual\"", "\"LessOrEqual\""),
        power_ge(3).replace("\"kind\":\"Constant\"", "\"kind\":\"AnnouncedX\""),
        format!("{},{}", power_ge(3), power_ge(1)),
        String::new(),
    ] {
        let sample = activation(
            &crew_part(&constraints, r#""AnyNumber""#),
            "Crew",
            CREW_BODY,
            false,
        );
        assert_eq!(refused(sample), "shape:tap cost", "{constraints}");
    }
}

/// CR 702.122a: "any number" is a count this lowering has in crew's power
/// tap only, so a bare any-number tap keeps the count's own name.
#[test]
fn an_any_number_tap_without_the_power_constraint_names_its_count() {
    let any_creature = format!(
        r#"{{"args":[{{"args":"Creature","kind":"CardType"}},{YOU_CONTROL}],"kind":"AllOf"}}"#
    );
    let tap = tap_part(1, &any_creature).replace(
        r#"{"Exactly":{"args":1,"kind":"Constant"}}"#,
        r#""AnyNumber""#,
    );
    assert_eq!(refused(ordinary(&tap)), "Count::AnyNumber");
}

/// `{T}` itself is unchanged (CR 107.5).
#[test]
fn a_plain_tap_cost_is_still_the_sources_own() {
    assert!(matches!(
        cost_of(&activated(crew(3))).parts[0],
        CostPart::TapPower { .. }
    ));
    assert_eq!(
        cost_of(&activated(ordinary(r#""TapSymbol""#))).parts,
        vec![CostPart::Tap]
    );
}

/// A count of "any number" is a number announced (CR 601.2b, 602.2b), which a face known to
/// announce no other number has; any other refuses.
#[test]
fn any_number_of_a_face_not_known_to_announce_one_is_refused() {
    let sacrifice = r#"{"Sacrifice":{"choose":"AnyNumber",
        "objects":{"args":{"kind":"Source"},"kind":"One"}}}"#;
    assert_eq!(refused(ordinary(sacrifice)), "engine:announced cost count");
}

/// "Tap X untapped artifacts you control" (CR 107.3a, 602.2b) is a tap of the set, X times.
#[test]
fn tapping_x_artifacts_is_a_tap_of_the_announced_x() {
    let part = |filter: &str| {
        tap_part(1, filter).replace(
            r#"{"Exactly":{"args":1,"kind":"Constant"}}"#,
            r#"{"Exactly":{"kind":"AnnouncedX"}}"#,
        )
    };
    let artifact = r#"{"args":"Artifact","kind":"CardType"}"#;
    let mine = format!(r#"{{"args":[{artifact},{YOU_CONTROL},{NOT_TAPPED}],"kind":"AllOf"}}"#);
    let want = CostPart::times_x(CostPart::TapUntapped {
        count: 1,
        set: battlefield(Filter::AllOf(vec![
            Filter::Type(CardType::Artifact),
            Filter::Controller(Relation::You),
        ])),
    });
    assert_eq!(cost_of(&activated(ordinary(&part(&mine)))).parts, vec![want]);
}

/// "Sacrifice X permanents" (CR 107.3a, 602.2b, 701.21a) is a sacrifice of the set, X times;
/// a constant count stays a plain sacrifice.
#[test]
fn sacrificing_x_permanents_is_a_sacrifice_of_the_announced_x() {
    let part = |choose: &str| {
        format!(
            r#"{{"Sacrifice":{{"choose":{choose},"objects":{{"args":{{"filter":{{"args":"Artifact",
            "kind":"CardType"}},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}},"kind":"Zone"}}}}}}"#
        )
    };
    let x = part(r#"{"Exactly":{"kind":"AnnouncedX"}}"#);
    let parts = cost_of(&activated(ordinary(&x))).parts.clone();
    let xs = parts;
    let two = part(r#"{"Exactly":{"args":2,"kind":"Constant"}}"#);
    let parts = cost_of(&activated(ordinary(&two))).parts.clone();
    let [CostPart::Sacrifice { set, count: 2 }] = &parts[..] else {
        panic!("{parts:?}");
    };
    let one = CostPart::Sacrifice { set: set.clone(), count: 1 };
    assert_eq!(xs, vec![CostPart::times_x(one)]);
}

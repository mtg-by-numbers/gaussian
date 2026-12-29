//! Goad on real cards (CR 701.15a to 701.15d): the keyword action and the
//! written-out pair of requirements lower to one effect with `Rule::Goad`
//! that lasts until the controller's next turn (CR 611.2a, 500.1). Invented
//! shapes, and real cards when the release is linked.

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::continuous::{Continuous, Duration};
use gx_front::ir::effect::{Effect, Recipient};
use gx_front::ir::rule::Rule;
use gx_front::json::{Value, parse};
use gx_front::lower::ability::{effect as lower_op, effects, effects_of};
use gx_front::lower;
use gx_front::ogram::{self, Release};

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const TARGET: &str = r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;

fn json(s: String) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

/// The `Keyword` operation: `actor` goads `object`.
fn goad(actor: &str, object: &str) -> String {
    format!(
        r#"{{"action":{{"Goad":{{"object":{object}}}}},"actor":{actor}}}"#
    )
}

/// One operation of `kind` over the arguments `a` (JSON text).
fn op(kind: &str, a: &str) -> Value {
    json(format!(r#"{{"kind":"{kind}","args":{a}}}"#))
}

fn lowered(a: &str) -> Result<Effect, String> {
    let mut v = effects(&op("Keyword", a))?;
    assert_eq!(v.len(), 1, "one effect");
    Ok(v.remove(0))
}

fn lower_effect(kind: &str, a: &str) -> Result<Effect, String> {
    lower_op(&op(kind, a))
}

/// "Goad target creature": a goad of the target, until your next turn.
#[test]
fn goad_of_a_target_lowers_to_the_rule_until_your_next_turn() {
    let a = goad(&format!(r#"{{"kind":"One","args":{YOU}}}"#), TARGET);
    let Ok(Effect::Continuous(Continuous { duration, changes, on })) = lowered(&a) else {
        panic!("lowers: {:?}", lowered(&a));
    };
    assert_eq!(duration, Duration::UntilYourNextTurn);
    assert_eq!(changes, vec![Change::Rule(Box::new(Rule::Goad))]);
    assert_eq!(on, Recipient::Target(0));
}

/// Another actor, or a key the lowering does not read, refuses by shape.
#[test]
fn another_goader_or_an_unread_key_is_refused() {
    let other = goad(r#"{"kind":"One","args":{"kind":"TargetPlayer"}}"#, TARGET);
    assert_eq!(lowered(&other), Err("shape:goad actor".to_owned()));
    let extra = format!(
        r#"{{"action":{{"Goad":{{"object":{TARGET},"until":"Never"}}}},"actor":{{"kind":"One","args":{YOU}}}}}"#
    );
    assert!(lowered(&extra).is_err());
}

/// An `Attack` requirement of one `RequireCombat` change.
fn require(action: &str) -> String {
    format!(
        r#"{{"kind":"Rule","args":{{"RequireCombat":{{"action":{{"Attack":{action}}},"amount":{{"AtLeast":{{"kind":"Constant","args":1}}}}}}}}}}"#
    )
}

/// The effect of `changes` for `duration`, on each creature the opponents
/// control, read live.
fn pair_effect(changes: &[String], duration: &str) -> String {
    format!(
        r#"{{"source":{{"kind":"Source"}},"duration":{duration},"evaluation":"LiveObjects",
        "affected":{{"Objects":{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},
        "filter":{{"kind":"CardType","args":"Creature"}}}}}}}},
        "changes":[{}]}}"#,
        changes.join(",")
    )
}

const ANY: &str = r#""Any""#;

fn others(who: &str) -> String {
    format!(r#"{{"Players":{{"kind":"OthersThan","args":{who}}}}}"#)
}

/// "Attacks each combat if able" and "attacks a player other than you if
/// able" until your next turn are the one goad; either order.
#[test]
fn the_written_out_pair_lowers_to_the_same_rule() {
    let until = format!(r#"{{"UntilNextTurn":{YOU}}}"#);
    for pair in [
        [require(ANY), require(&others(YOU))],
        [require(&others(YOU)), require(ANY)],
    ] {
        let a = pair_effect(&pair, &until);
        let r = lower_effect("CreateContinuousEffect", &a);
        let Ok(Effect::Continuous(c)) = r else {
            panic!("lowers: {r:?}");
        };
        assert_eq!(c.duration, Duration::UntilYourNextTurn);
        assert_eq!(c.changes, vec![Change::Rule(Box::new(Rule::Goad))]);
        assert!(matches!(c.on, Recipient::Live(_)), "{:?}", c.on);
    }
}

/// Another player to avoid, another duration or a lone half is not a goad.
#[test]
fn another_player_duration_or_half_keeps_its_refusal() {
    let until = format!(r#"{{"UntilNextTurn":{YOU}}}"#);
    let target = others(r#"{"kind":"TargetPlayer"}"#);
    let a = pair_effect(&[require(ANY), require(&target)], &until);
    assert!(lower_effect("CreateContinuousEffect", &a).is_err());
    let a = pair_effect(&[require(ANY), require(&others(YOU))], r#""EndOfTurn""#);
    assert_eq!(
        lower_effect("CreateContinuousEffect", &a),
        Err("shape:goad pair duration".to_owned())
    );
    let a = pair_effect(&[require(&others(YOU))], &until);
    assert!(lower_effect("CreateContinuousEffect", &a).is_err());
}

/// The cards of the issue that lower: a goad of a target by a trigger, and the
/// pair on an arrival.
const CARDS: [&str; 2] = [
    "604c581e-c1ba-417c-b9de-182192cc85cb",
    "bc14356c-3a1a-47af-9a6e-2b449de0331f",
];

#[test]
fn real_cards_lower_with_the_goad() {
    let Some(dir) = ogram::default_dir() else {
        println!("goad: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached_shared(&rel).expect("census");
    for id in CARDS {
        let c = all
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} lowers"));
        let text = format!("{:?}", c.card.abilities);
        assert!(text.contains("Goad"), "{id} holds the goad rule");
        assert!(text.contains("UntilYourNextTurn"), "{id} lasts until your next turn");
    }
}

// Goad of a set, and "those creatures" after an effect on a set (CR 701.15a,
// 608.2c, 611.2c).

const SET: &str = r#"{"kind":"Zone","args":{"kind":"Permanent","scope":{"Shared":"Battlefield"},"filter":{"kind":"CardType","args":"Creature"}}}"#;

/// `KeywordEach` of a goad by `actor` over `objects`, with `until`.
fn each(actor: &str, until: &str, objects: &str) -> Result<Vec<Effect>, String> {
    let a = format!(
        r#"{{"action":{{"Goad":{{"until":{until}}}}},"actor":{actor},"objects":{objects}}}"#
    );
    effects_of(&op("KeywordEach", &a))
}

/// "Goad each creature": one effect over the set the ability fixes as it
/// resolves (CR 701.15a, 611.2c). Another goader, an end the action names or a
/// union of sets refuse by shape.
#[test]
fn goad_of_a_battlefield_set_lowers_over_the_set() {
    let you = format!(r#"{{"kind":"One","args":{YOU}}}"#);
    let e = each(&you, "null", SET).expect("lowers");
    let [Effect::Continuous(c)] = e.as_slice() else { panic!("one effect, got {e:?}") };
    assert_eq!(c.duration, Duration::UntilYourNextTurn);
    assert_eq!(c.changes, vec![Change::Rule(Box::new(Rule::Goad))]);
    assert!(matches!(c.on, Recipient::Objects(ObjSet::Zone { zone: Zone::Battlefield, .. })));
    assert_eq!(each(r#"{"kind":"All"}"#, "null", SET), Err("shape:goad actor".to_owned()));
    assert_eq!(each(&you, r#""EndOfTurn""#, SET), Err("shape:goad".to_owned()));
    let union = format!(r#"{{"kind":"Union","args":[{SET},{SET}]}}"#);
    assert!(each(&you, "null", &union).is_err());
}

/// The cards of the issue: a goad of a set, a goad of a target player's
/// creatures, "those creatures" after one (a snapshot of the same set though the
/// card writes it as live) and a control change whose filter names no controller
/// lower; two whose filters name a controller or a size stay refused.
#[test]
fn real_cards_with_a_set_goad_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("goad: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached_shared(&rel).expect("census");
    let card = |id: &str| all.iter().find(|l| l.oracle_id == id).map(|l| &l.card);
    for id in [
        "9b084cd4-cc21-4f3a-9ac5-1e1160a31aa6",
        "3969d1d6-0aed-4fa8-aa09-d9be50576fb4",
        "cd83f886-c651-4ad7-82ca-2446c60c8f94",
    ] {
        let c = card(id).unwrap_or_else(|| panic!("{id} lowers"));
        assert!(!format!("{:?}", c.abilities).contains("Live("), "{id}");
    }
    let c = card("9138a768-d01d-4603-9bae-d3bff6cd2f61").expect("those creatures lowers");
    let Some(gx_front::ir::ability::Ability::Spell(b)) = c.abilities.first() else {
        panic!("a spell");
    };
    let [Effect::Continuous(g), Effect::Continuous(n)] = b.effects.as_slice() else {
        panic!("a goad and a block rule, got {:?}", b.effects);
    };
    assert!(matches!(g.on, Recipient::Objects(_)), "{:?}", g.on);
    assert_eq!(n.on, g.on, "the same fixed group, never live");
    for id in ["e0d221da-16cd-4399-830f-eecc9a0912eb", "acca2128-6ebb-48a5-a6a2-1bc5e4aa86ce"] {
        // CR 611.2c: "those permanents" after a change of control are the group it took.
        let c = card(id).unwrap_or_else(|| panic!("{id} lowers"));
        assert!(format!("{:?}", c.abilities).contains("Untap(Affected(0))"), "{id}");
    }
}

use gx_front::ir::filter::{ObjSet, Zone};

// A static "is goaded" (CR 701.15b): a rule of a static, the controller of its
// source the goader; the same in an effect; for another goader it keeps its refusal.

const GOADED_BY: &str = r#"{"kind":"Rule","args":{"GoadedBy":{"kind":"AbilityController"}}}"#;

/// A static's change `GoadedBy` of the ability's controller is the goad rule.
#[test]
fn a_static_is_goaded_by_the_controller_lowers_to_the_goad_rule() {
    let c = json(GOADED_BY.to_owned());
    assert_eq!(
        gx_front::lower::rule::change(&c),
        Some(Ok(Change::Rule(Box::new(Rule::Goad))))
    );
    let other = json(GOADED_BY.replace("AbilityController", "TargetPlayer"));
    assert_eq!(
        gx_front::lower::rule::change(&other),
        Some(Err("RuleChange::GoadedBy".to_owned()))
    );
}

/// "Is goaded for the rest of the game" in an effect is the goad rule for as long as the effect lasts, its
/// controller the goader; another goader keeps the refusal by name (CR 611.2a, 701.15b).
#[test]
fn an_effect_that_makes_a_creature_goaded_is_the_goad_rule_with_its_duration() {
    use gx_front::ir::continuous::Duration;
    let a = pair_effect(&[GOADED_BY.to_owned()], r#""Indefinite""#);
    let Ok(Effect::Continuous(x)) = lower_effect("CreateContinuousEffect", &a) else {
        panic!("lowers");
    };
    assert_eq!(x.duration, Duration::Indefinite);
    assert_eq!(x.changes, [Change::Rule(Box::new(Rule::Goad))]);
    let other = GOADED_BY.replace("AbilityController", "TargetPlayer");
    let a = pair_effect(&[other], r#""Indefinite""#);
    assert_eq!(
        lower_effect("CreateContinuousEffect", &a),
        Err("RuleChange::GoadedBy".to_owned())
    );
}

/// Two cards whose static goads the enchanted creature lower to the rule; a
/// card whose static also needs something else keeps its other refusal.
#[test]
fn real_cards_with_a_static_goad_lower() {
    let Some(dir) = ogram::default_dir() else {
        println!("goad: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = Release::open(&dir).expect("the pinned release checks");
    let all = lower::cached_shared(&rel).expect("census");
    for id in [
        "aae76e5c-f5e0-4d18-b465-e6a829be908a",
        "b2747459-05ec-42a6-81be-e97e182bc778",
    ] {
        let c = all
            .iter()
            .find(|l| l.oracle_id == id)
            .unwrap_or_else(|| panic!("{id} lowers"));
        assert!(format!("{:?}", c.card.abilities).contains("Goad"), "{id}");
    }
}

#[test]
fn goad_of_multiple_targets_lowers_to_one_goad_per_target() {
    let spell = json(
        r#"{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[{"chooser":null,
        "constraints":[],"count":{"UpTo":{"kind":"Constant","args":2}},"distribute":null,
        "filter":{"kind":"CardType","args":"Creature"},"kind":{"Object":{"kind":"Permanent",
        "zones":["Battlefield"]}},"players":null,"slot":0}]},"body":{"instructions":[
        {"kind":"Effect","result":4294967295,"args":{"operation":{"kind":"KeywordEach","args":{
        "action":{"Goad":{"until":null}},"actor":{"kind":"One","args":{"kind":"AbilityController"}},
        "objects":{"kind":"Targets","args":0}}}}}]}}}"#
            .to_owned(),
    );
    let got = gx_front::lower::ability::ability(&spell);
    let Ok(gx_front::ir::ability::Ability::Spell(b)) = got else {
        panic!("multi-target goad should lower: {got:?}");
    };
    let s = format!("{:?}", b.effects);
    assert!(s.contains("on: Target(0)") && s.contains("on: Target(1)"), "{s}");
}

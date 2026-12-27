//! Untap-step lowering (`gx_front::lower::rule`, CR 502.3, 613.11):
//! `RuleChange::UntapStep` with `behavior: "Skip"` and
//! `players: One(ControllerOf(Affected))` lowers to
//! `Change::Rule(Rule::CantUntap)`; every other shape keeps its refusal.

gx_alloc::install!();

use gx_front::ir::change::Change;
use gx_front::ir::rule::Rule;
use gx_front::json;
use gx_front::lower::{families, rule};

fn change(text: &str) -> Option<Result<Change, String>> {
    let v = json::parse(text.as_bytes()).expect("valid json");
    rule::change(&v)
}

fn refused(args: &str) -> String {
    change(&format!(r#"{{"kind":"Rule","args":{args}}}"#))
        .expect("asked")
        .expect_err("refused")
}

/// CR 502.3: "does not untap during its controller's untap step" lowers.
#[test]
fn the_untap_step_rule_lowers_to_cant_untap() {
    let text = r#"{"kind":"Rule","args":{"UntapStep":{"behavior":"Skip","players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"Affected"}}}}}}"#;
    let res = change(text).expect("asked");
    assert_eq!(
        res,
        Ok(Change::Rule(Box::new(Rule::CantUntap))),
        "the release shape lowers"
    );
    assert_eq!(
        gx_front::ir::statics::key(&Change::Rule(Box::new(Rule::CantUntap))),
        (4, 6, 0, None)
    );
}

/// Any other behavior or player set refuses by shape; another key by name.
#[test]
fn other_untap_step_shapes_keep_their_refusals() {
    for (args, why) in [
        (
            r#"{"UntapStep":{"behavior":"Untap","players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"Affected"}}}}}"#,
            "shape:untap step behavior",
        ),
        (
            r#"{"UntapStep":{"behavior":"Skip","players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"Source"}}}}}"#,
            "shape:untap step who",
        ),
        (
            r#"{"UntapStep":{"behavior":"Skip","players":{"kind":"All"}}}"#,
            "shape:untap step who",
        ),
        (
            r#"{"UntapStep":{"behavior":"Skip","players":{"kind":"One","args":{"kind":"ControllerOf","args":{"kind":"Affected"}}},"extra":true}}"#,
            "RuleChange::UntapStep",
        ),
    ] {
        assert_eq!(refused(args), why, "{args}");
    }
}

/// The family registers the two new kinds at `rule/6`.
#[test]
fn the_family_registers_the_untap_step_kinds() {
    for k in ["RuleChange::UntapStep", "UntapBehavior::Skip"] {
        assert!(rule::KINDS.contains(&k), "{k}");
        assert!(families::lowered(k), "{k}");
    }
}

/// CR 502.3, 611.2a: "this doesn't untap during your next untap step"
/// (`DuringNextUntapStep(AbilityController)` on `One(Source)`) lowers to
/// `Effect::SkipYourNextUntap(One(Source))` (CR 109.5); another subject or player refuses.
#[test]
fn source_skip_during_your_next_untap_step_lowers() {
    use gx_front::ir::effect::Effect;
    use gx_front::ir::filter::{ObjRef, ObjSet};
    use gx_front::lower::ability;

    let make = |affected: &str, dur_player: &str, rule_player: &str| {
        let s = format!(
            r#"{{"kind":"CreateContinuousEffect","args":{{"affected":{affected},"changes":[{{"kind":"Rule","args":{{"UntapStep":{{"behavior":"Skip","players":{{"kind":"One","args":{rule_player}}}}}}}}}],"duration":{{"DuringNextUntapStep":{dur_player}}},"evaluation":"LiveObjects","source":{{"kind":"Source"}}}}}}"#
        );
        let v = json::parse(s.as_bytes()).expect("valid json");
        ability::effects(&v)
    };
    let you = r#"{"kind":"AbilityController"}"#;
    let src = r#"{"Objects":{"kind":"One","args":{"kind":"Source"}}}"#;
    let tgt = r#"{"Objects":{"kind":"One","args":{"kind":"Target","args":{"slot":0,"index":0}}}}"#;
    let active = r#"{"kind":"ActivePlayer"}"#;

    assert_eq!(
        make(src, you, you),
        Ok(vec![Effect::SkipYourNextUntap(ObjSet::One(ObjRef::Source))])
    );
    assert_eq!(
        make(tgt, you, you),
        Err("Duration::DuringNextUntapStep".into())
    );
    assert_eq!(
        make(src, active, you),
        Err("Duration::DuringNextUntapStep".into())
    );
    assert_eq!(
        make(src, you, active),
        Err("shape:untap next changes".into())
    );
}

/// CR 502.3, 611.2c: a set read once as the effect resolves lowers; a live one
/// also holds permanents that come later and is an effect of its own, unless
/// its filter only names objects.
#[test]
fn a_live_set_during_the_next_untap_step_is_told_apart() {
    use gx_front::ir::effect::Effect;
    use gx_front::lower::ability;

    let make = |filter: &str, evaluation: &str| {
        let s = format!(
            r#"{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{{"kind":"Zone",
            "args":{{"filter":{filter},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}}}},
            "changes":[{{"kind":"Rule","args":{{"UntapStep":{{"behavior":"Skip","players":{{
            "kind":"One","args":{{"kind":"ControllerOf","args":{{"kind":"Affected"}}}}}}}}}}}}],
            "duration":"DuringControllersNextUntapStep","evaluation":"{evaluation}",
            "source":{{"kind":"Source"}}}}}}"#
        );
        ability::effects(&json::parse(s.as_bytes()).expect("valid json"))
    };
    let attackers = r#"{"kind":"Attacking"}"#;
    let named = r#"{"kind":"AnyOf","args":[{"kind":"SameObject","args":{"kind":"Source"}}]}"#;
    for (filter, evaluation) in [(attackers, "Snapshot"), (named, "LiveObjects")] {
        let got = make(filter, evaluation).expect("lowers");
        assert!(matches!(&got[..], [Effect::SkipNextUntap(_)]), "{got:?}");
    }
    let got = make(attackers, "LiveObjects").expect("lowers");
    assert!(matches!(&got[..], [Effect::SkipNextUntapLive(_)]), "{got:?}");
}

/// CR 502.3, 611.2a, 611.2c: "lands you control don't untap during your next untap step" and "creatures
/// don't untap during target player's next untap step" are read in that step, of the player named; "their"
/// step is that player's only if the player controls every one of them.
#[test]
fn permanents_during_one_players_next_untap_step_lower_live() {
    use gx_front::ir::effect::Effect;
    use gx_front::ir::filter::PlayerRef;
    use gx_front::lower::ability;

    let you = r#"{"kind":"AbilityController"}"#;
    let target = r#"{"kind":"Target","args":{"slot":0,"index":0}}"#;
    let theirs = r#"{"kind":"ControllerOf","args":{"kind":"Affected"}}"#;
    let make = |controls: Option<&str>, step: &str, rule: &str, evaluation: &str| {
        let kind = r#"{"kind":"CardType","args":"Land"}"#;
        let filter = controls.map_or(kind.to_owned(), |p| {
            format!(
                r#"{{"kind":"AllOf","args":[{kind},{{"kind":"ControlledBy","args":{{"kind":"One","args":{p}}}}}]}}"#
            )
        });
        let s = format!(
            r#"{{"kind":"CreateContinuousEffect","args":{{"affected":{{"Objects":{{"kind":"Zone",
            "args":{{"filter":{filter},"kind":"Permanent","scope":{{"Shared":"Battlefield"}}}}}}}},
            "changes":[{{"kind":"Rule","args":{{"UntapStep":{{"behavior":"Skip","players":{{
            "kind":"One","args":{rule}}}}}}}}}],
            "duration":{{"DuringNextUntapStep":{step}}},"evaluation":"{evaluation}",
            "source":{{"kind":"Source"}}}}}}"#
        );
        ability::effects(&json::parse(s.as_bytes()).expect("valid json"))
    };
    let live = "LiveObjects";
    for (got, who) in [
        (make(Some(you), you, you, live), PlayerRef::You),
        (make(None, target, target, live), PlayerRef::Target(0)),
        (make(Some(target), target, theirs, live), PlayerRef::Target(0)),
    ] {
        let got = got.expect("lowers");
        assert!(
            matches!(&got[..], [Effect::SkipSeatsNextUntap(p, _)] if *p == who),
            "{got:?}"
        );
    }
    for refused in [
        make(None, target, theirs, live),
        make(Some(you), target, theirs, live),
        make(Some(you), you, target, live),
        make(Some(you), you, you, "Snapshot"),
    ] {
        let why = refused.expect_err("refused");
        assert!(why.starts_with("shape:untap "), "{why}");
    }
}

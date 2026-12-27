//! Lasting step-skip static abilities on permanents (CR 614.10; #7324):
//! `Ordinary` `PlayerRule::Skip` statics over `Untap`, `Upkeep`, or `Draw`
//! (and `Conditional` wrappers gated on pure game-state conditions, optionally
//! under `WithPresentation`) lower to `Repl::SkipStep` / `Repl::When`; other
//! sections, subjects, multi-change statics, and non-state conditions keep
//! their `PlayerRule::Skip` refusal.

gx_alloc::install!();

use gx_front::ir::filter::{Filter, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_front::ir::flow::Cond;
use gx_front::ir::value::{Cmp, Value as Num};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::ability::{Ability, Repl, Step};

const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
const OPPONENTS: &str = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
const ALL: &str = r#"{"kind":"All"}"#;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn skip(who: &str, section: &str) -> String {
    format!(
        r#"{{"args":{{"affected":{{"Players":{who}}},"changes":[{{"args":{{"Skip":"{section}"}},"kind":"PlayerRule"}}],"kind":"Ordinary"}},"kind":"Static"}}"#
    )
}

#[test]
fn unconditional_beginning_phase_skips_lower() {
    for (who, section, players, step) in [
        (YOU, "Draw", PlayerSet::One(PlayerRef::You), Step::Draw),
        (
            OPPONENTS,
            "Upkeep",
            PlayerSet::Opponents(PlayerRef::You),
            Step::Upkeep,
        ),
        (ALL, "Untap", PlayerSet::All, Step::Untap),
        (ALL, "Upkeep", PlayerSet::All, Step::Upkeep),
    ] {
        let a = json(&skip(who, section));
        assert_eq!(
            ability::ability(&a).expect("lowers"),
            Ability::Replacement(Repl::SkipStep { who: players, step })
        );
    }
}

#[test]
fn hellbent_conditional_skip_under_presentation_lowers_to_when() {
    let inner = skip(YOU, "Upkeep");
    let raw = format!(
        r#"{{"args":{{"ability":{{"args":{{"condition":{{"args":{{"left":{{"args":{{"args":{{"filter":{{"kind":"Any"}},"kind":"Card","scope":{{"Players":{{"players":{YOU},"zone":"Hand"}}}}}},"kind":"Zone"}},"kind":"CountObjects"}},"test":{{"args":{{"comparison":"Equal","value":{{"args":0,"kind":"Constant"}}}},"kind":"Compare"}}}},"kind":"Compare"}},"otherwise":[],"then":[{inner}]}},"kind":"Conditional"}},"label":"Hellbent","reminder":false}},"kind":"WithPresentation"}}"#
    );
    let a = json(&raw);
    let want = Ability::Replacement(Repl::When {
        cond: Box::new(Cond::Compare(
            Num::Count(Box::new(ObjSet::Zone {
                zone: Zone::Hand,
                players: Some(PlayerSet::One(PlayerRef::You)),
                filter: Filter::Card,
            })),
            Cmp::Eq,
            Num::Fixed(0),
        )),
        repl: Box::new(Repl::SkipStep {
            who: PlayerSet::One(PlayerRef::You),
            step: Step::Upkeep,
        }),
    });
    assert_eq!(ability::ability(&a).expect("lowers"), want);
}

#[test]
fn unsupported_skip_shapes_keep_their_refusal() {
    let of_host = r#"{"args":{"args":{"args":{"kind":"Source"},"kind":"AttachedTo"},"kind":"ControllerOf"},"kind":"One"}"#;
    let plain = skip(YOU, "Draw");
    for s in [
        skip(YOU, "Combat"),
        skip(YOU, "Main"),
        skip(of_host, "Draw"),
        plain.replacen(
            r#""changes":["#,
            r#""changes":[{"kind":"RemoveAllAbilities"},"#,
            1,
        ),
        plain.replacen(
            r#""kind":"Ordinary""#,
            r#""kind":"Ordinary","until":"Forever""#,
            1,
        ),
    ] {
        let a = json(&s);
        assert!(ability::ability(&a).is_err(), "{s}");
    }
}

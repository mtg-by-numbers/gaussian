//! "[A player] can't cast [some] spells" on a permanent (CR 101.2, 601.3; #6808): the static with
//! a plain filter lowers to `Repl::CantCast`; a zone, a condition, another filter and another
//! subject keep the refusal by `PlayerAction::CastSpell`.

gx_alloc::install!();

use gx_front::ir::filter::{CardType, Colour, Filter, PlayerRef, PlayerSet, Prop};
use gx_front::ir::value::{Cmp, Value as Num};
use gx_front::json::{Value, parse};
use gx_front::lower::{ability, lanes};
use gx_ir::ability::{Ability, Repl};

const KIND: &str = "PlayerAction::CastSpell";
const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
const OPPONENTS: &str = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
const CREATURE: &str = r#"{"args":"Creature","kind":"CardType"}"#;
const BLUE: &str = r#"{"args":"Blue","kind":"Color"}"#;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn ban(who: &str, filter: &str, from: &str) -> String {
    format!(
        r#"{{"args":{{"affected":{{"Players":{who}}},"changes":[{{"args":{{"Prohibit":{{"CastSpell":{{"filter":{filter},"from":{from}}}}}}},"kind":"PlayerRule"}}],"kind":"Ordinary"}},"kind":"Static"}}"#
    )
}

fn mana_value(n: &str) -> String {
    format!(
        r#"{{"args":{{"property":"ManaValue","test":{{"args":{{"comparison":"LessOrEqual","value":{n}}},"kind":"Compare"}}}},"kind":"Property"}}"#
    )
}

#[test]
fn a_ban_by_type_colour_or_fixed_mana_value_lowers() {
    let (you, them) = (
        PlayerSet::One(PlayerRef::You),
        PlayerSet::Opponents(PlayerRef::You),
    );
    let creature = || Filter::Type(CardType::Creature);
    for (who, filter, set, want) in [
        (YOU, CREATURE.to_owned(), you, creature()),
        (
            YOU,
            format!(r#"{{"args":{CREATURE},"kind":"Not"}}"#),
            you,
            Filter::Not(Box::new(creature())),
        ),
        (
            OPPONENTS,
            format!(r#"{{"args":[{BLUE},{CREATURE}],"kind":"AllOf"}}"#),
            them,
            Filter::AllOf(vec![Filter::Colour(Colour::U), creature()]),
        ),
        (
            OPPONENTS,
            mana_value(r#"{"args":3,"kind":"Constant"}"#),
            them,
            Filter::Compare(Prop::ManaValue, Cmp::Le, Num::Fixed(3)),
        ),
        (
            r#"{"kind":"All"}"#,
            BLUE.to_owned(),
            PlayerSet::All,
            Filter::Colour(Colour::U),
        ),
    ] {
        let a = json(&ban(who, &filter, "null"));
        assert!(lanes::exempt(&a, KIND), "{filter}");
        let want = Ability::Replacement(Repl::CantCast {
            who: set,
            spells: want,
        });
        assert_eq!(ability::ability(&a).expect("lowers"), want);
    }
}

#[test]
fn any_other_ban_keeps_its_refusal() {
    let yard = r#"{"Players":{"players":{"kind":"All"},"zone":"Graveyard"}}"#;
    let of_host = r#"{"args":{"args":{"args":{"kind":"Source"},"kind":"AttachedTo"},"kind":"ControllerOf"},"kind":"One"}"#;
    let count = r#"{"args":{"kind":"Source"},"kind":"CastX"}"#;
    let goblin = r#"{"args":"Goblin","kind":"Subtype"}"#;
    let plain = ban(YOU, CREATURE, "null");
    for a in [
        ban(YOU, CREATURE, yard),
        ban(of_host, CREATURE, "null"),
        ban(OPPONENTS, &mana_value(count), "null"),
        ban(YOU, goblin, "null"),
        ban(YOU, r#"{"kind":"Any"}"#, "null"),
        // A member this lane does not read, and a second change beside the ban.
        plain.replacen(
            r#""kind":"Ordinary""#,
            r#""kind":"Ordinary","until":"Forever""#,
            1,
        ),
        plain.replacen(
            r#""changes":["#,
            r#""changes":[{"kind":"RemoveAllAbilities"},"#,
            1,
        ),
    ] {
        let a = json(&a);
        assert!(!lanes::exempt(&a, KIND), "{a:?}");
        assert!(ability::ability(&a).is_err(), "{a:?}");
    }
    assert!(!lanes::exempt(
        &json(&plain),
        "PlayerAction::ActivateAbility"
    ));
}

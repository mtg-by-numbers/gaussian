//! "[A player] can't cast [some] spells" on a permanent (CR 101.2, 601.3; #6808): the static with
//! a plain filter lowers to `Repl::CantCast`; a zone, a condition, another filter and another
//! subject refuse.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, Repl};
use gx_front::ir::arith::{Expr, History};
use gx_front::ir::filter::{CardType, Colour, Filter, PlayerRef, PlayerSet, Prop, Zone};
use gx_front::ir::flow::Cond;
use gx_front::ir::value::{Cmp, Value as Num};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

const YOU: &str = r#"{"args":{"kind":"AbilityController"},"kind":"One"}"#;
const OPPONENTS: &str = r#"{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}"#;
const ALL: &str = r#"{"kind":"All"}"#;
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
        let want = Ability::Replacement(Repl::CantCast {
            who: set,
            spells: want,
        });
        assert_eq!(ability::ability(&a).expect("lowers"), want);
    }
}

#[test]
fn widened_cast_ban_forms_lower() {
    let outside = json(&format!(
        r#"{{"args":{{"affected":{{"Players":{OPPONENTS}}},"changes":[{{"args":{{"Prohibit":{{"CastOutside":"Hand"}}}},"kind":"PlayerRule"}}],"kind":"Ordinary"}},"kind":"Static"}}"#
    ));
    assert_eq!(
        ability::ability(&outside).expect("cast outside lowers"),
        Ability::Replacement(Repl::CantCast {
            who: PlayerSet::Opponents(PlayerRef::You),
            spells: Filter::Not(Box::new(Filter::CastFrom(Zone::Hand))),
        })
    );

    let your_turn = json(&format!(
        r#"{{"args":{{"condition":{{"args":{{"kind":"AbilityController"}},"kind":"PlayerIsActive"}},"otherwise":[],"then":[{}]}},"kind":"Conditional"}}"#,
        ban(OPPONENTS, r#"{"kind":"Any"}"#, "null")
    ));
    assert_eq!(
        ability::ability(&your_turn).expect("during your turn lowers"),
        Ability::Replacement(Repl::When {
            cond: Box::new(Cond::ActivePlayerIs(PlayerRef::You)),
            repl: Box::new(Repl::CantCast {
                who: PlayerSet::Opponents(PlayerRef::You),
                spells: Filter::Any,
            }),
        })
    );

    let combat = json(&format!(
        r#"{{"args":{{"condition":{{"args":"Combat","kind":"Window"}},"otherwise":[],"then":[{}]}},"kind":"Conditional"}}"#,
        ban(r#"{"kind":"All"}"#, r#"{"kind":"Any"}"#, "null")
    ));
    assert_eq!(
        ability::ability(&combat).expect("during combat lowers"),
        Ability::Replacement(Repl::When {
            cond: Box::new(Cond::DuringCombat),
            repl: Box::new(Repl::CantCast {
                who: PlayerSet::All,
                spells: Filter::Any,
            }),
        })
    );

    // CR 307.5: "can cast spells only any time they could cast a sorcery".
    let sorcery = json(
        r#"{"args":{"affected":{"Players":{"args":{"kind":"AbilityController"},"kind":"OpponentsOf"}},"changes":[{"args":{"SpellTiming":{"spells":{"kind":"Any"},"timing":"SorceryOnly"}},"kind":"PlayerRule"}],"kind":"Ordinary"},"kind":"Static"}"#,
    );
    assert_eq!(
        ability::ability(&sorcery).expect("sorcery timing lowers"),
        Ability::Replacement(Repl::When {
            cond: Box::new(Cond::Not(Box::new(Cond::SorceryTime(
                PlayerRef::EventSubject
            )))),
            repl: Box::new(Repl::CantCast {
                who: PlayerSet::Opponents(PlayerRef::You),
                spells: Filter::Any,
            }),
        })
    );

    let own_turn = json(
        r#"{"args":{"affected":{"Players":{"kind":"All"}},"changes":[{"args":{"SpellTiming":{"spells":{"kind":"Any"},"timing":"OwnTurnOnly"}},"kind":"PlayerRule"}],"kind":"Ordinary"},"kind":"Static"}"#,
    );
    assert_eq!(
        ability::ability(&own_turn).expect("own turn only lowers"),
        Ability::Replacement(Repl::When {
            cond: Box::new(Cond::Not(Box::new(Cond::ActivePlayerIs(
                PlayerRef::EventSubject
            )))),
            repl: Box::new(Repl::CantCast {
                who: PlayerSet::All,
                spells: Filter::Any,
            }),
        })
    );

    let limit = json(
        r#"{"args":{"affected":{"Players":{"kind":"All"}},"changes":[{"args":{"LimitPerTurn":{"action":{"CastSpell":{"filter":{"kind":"Any"},"from":null}},"amount":{"args":1,"kind":"Constant"}}},"kind":"PlayerRule"}],"kind":"Ordinary"},"kind":"Static"}"#,
    );
    assert_eq!(
        ability::ability(&limit).expect("limit per turn lowers"),
        Ability::Replacement(Repl::When {
            cond: Box::new(Cond::Compare(
                Num::Expr(Box::new(Expr::TurnHistory(
                    PlayerSet::One(PlayerRef::EventSubject),
                    History::SpellsCast
                ))),
                Cmp::Ge,
                Num::Fixed(1),
            )),
            repl: Box::new(Repl::CantCast {
                who: PlayerSet::All,
                spells: Filter::Any,
            }),
        })
    );
}

#[test]
fn cast_from_zone_bans_lower() {
    let yard = r#"{"Players":{"players":{"kind":"All"},"zone":"Graveyard"}}"#;
    let lib = r#"{"Players":{"players":{"kind":"All"},"zone":"Library"}}"#;
    let exile = r#"{"Shared":"Exile"}"#;
    let any = r#"{"kind":"Any"}"#;
    let noncreature = r#"{"args":{"args":"Creature","kind":"CardType"},"kind":"Not"}"#;

    let one = json(&ban(ALL, any, yard));
    assert_eq!(
        ability::ability(&one).expect("lowers"),
        Ability::Replacement(Repl::CantCast {
            who: PlayerSet::All,
            spells: Filter::CastFrom(Zone::Graveyard),
        })
    );

    let two = json(&format!(
        r#"{{"args":{{"affected":{{"Players":{ALL}}},"changes":[{{"args":{{"Prohibit":{{"CastSpell":{{"filter":{any},"from":{yard}}}}}}},"kind":"PlayerRule"}},{{"args":{{"Prohibit":{{"CastSpell":{{"filter":{any},"from":{lib}}}}}}},"kind":"PlayerRule"}}],"kind":"Ordinary"}},"kind":"Static"}}"#
    ));
    assert_eq!(
        ability::ability(&two).expect("lowers"),
        Ability::Replacement(Repl::CantCast {
            who: PlayerSet::All,
            spells: Filter::AnyOf(vec![
                Filter::CastFrom(Zone::Graveyard),
                Filter::CastFrom(Zone::Library),
            ]),
        })
    );

    let filtered = json(&format!(
        r#"{{"args":{{"affected":{{"Players":{ALL}}},"changes":[{{"args":{{"Prohibit":{{"CastSpell":{{"filter":{noncreature},"from":{yard}}}}}}},"kind":"PlayerRule"}},{{"args":{{"Prohibit":{{"CastSpell":{{"filter":{noncreature},"from":{exile}}}}}}},"kind":"PlayerRule"}}],"kind":"Ordinary"}},"kind":"Static"}}"#
    ));
    assert_eq!(
        ability::ability(&filtered).expect("lowers"),
        Ability::Replacement(Repl::CantCast {
            who: PlayerSet::All,
            spells: Filter::AnyOf(vec![
                Filter::AllOf(vec![
                    Filter::Not(Box::new(Filter::Type(CardType::Creature))),
                    Filter::CastFrom(Zone::Graveyard),
                ]),
                Filter::AllOf(vec![
                    Filter::Not(Box::new(Filter::Type(CardType::Creature))),
                    Filter::CastFrom(Zone::Exile),
                ]),
            ]),
        })
    );
}

/// CR 101.2, 601.2i: a limit on the spells of one kind bans those that aren't the first of it this turn.
#[test]
fn a_limit_on_one_kind_of_spell_bans_all_but_the_first() {
    let v = json(
        r#"{"args":{"affected":{"Players":{"kind":"All"}},"changes":[{"args":{"LimitPerTurn":{"action":{"CastSpell":{"filter":{"args":"Goblin","kind":"Subtype"},"from":null}},"amount":{"args":1,"kind":"Constant"}}},"kind":"PlayerRule"}],"kind":"Ordinary"},"kind":"Static"}"#,
    );
    let goblin = Filter::Subtype("Goblin".to_owned());
    let first = Filter::Not(Box::new(Filter::NthCast(Box::new(goblin.clone()), 1)));
    let spells = Filter::AllOf(vec![goblin, first]);
    let ban = Ability::Replacement(Repl::CantCast { who: PlayerSet::All, spells });
    assert_eq!(ability::ability(&v), Ok(ban));
}

#[test]
fn any_other_ban_keeps_its_refusal() {
    let own_hand = r#"{"Players":{"players":{"args":{"kind":"Affected"},"kind":"One"},"zone":"Hand"}}"#;
    let count = r#"{"args":{"kind":"Source"},"kind":"CastX"}"#;
    let goblin = r#"{"args":"Goblin","kind":"Subtype"}"#;
    let plain = ban(YOU, CREATURE, "null");
    for a in [
        ban(YOU, CREATURE, own_hand),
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
        assert!(ability::ability(&a).is_err(), "{a:?}");
    }
}

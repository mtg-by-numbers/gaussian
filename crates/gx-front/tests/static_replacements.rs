//! The replace family (`gx_front::lower::replace`): a permanent's own
//! replacement and prevention effects that are not how it enters (CR 614.1,
//! 614.1a, 615.1) lower to `Ability::Replacement` in the two shapes the M1
//! cards carry, and every other shape keeps the `Ability::Replacement`
//! refusal. The samples are written by hand in the parser's shape: no card
//! text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, Repl};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn replacement(active: &str, event: &str, body: &[String]) -> Value {
    json(&format!(
        r#"{{"kind":"Replacement","args":{{"active":"{active}","event":{event},"body":{{"instructions":[{}]}}}}}}"#,
        body.join(",")
    ))
}

fn effect(result: u32, operation: &str) -> String {
    format!(r#"{{"kind":"Effect","args":{{"result":{result},"operation":{operation}}}}}"#)
}

fn modify(change: &str) -> String {
    format!(r#"{{"kind":"ModifyEvent","args":{{"change":{change}}}}}"#)
}

const YOU: &str = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;

fn damage_event(kind: &str, recipients: &str, sources: &str) -> String {
    format!(
        r#"{{"Damage":{{"grouping":"SourceRecipient","kind":"{kind}",
        "recipients":{recipients},"source_kind":"Any","sources":{sources},
        "subject":"Recipient"}}}}"#
    )
}

const SELF: &str = r#"{"Objects":{"kind":"SameObject","args":{"kind":"Source"}}}"#;
const ANY: &str = r#"{"kind":"Any"}"#;

/// "Prevent all combat damage that would be dealt to this permanent"
/// (CR 615.1, 510.2).
fn prevent_combat() -> Value {
    replacement(
        "Battlefield",
        &damage_event("Combat", SELF, ANY),
        &[effect(4294967295, &modify(r#"{"PreventDamage":"All"}"#))],
    )
}

/// "If you would gain life, you gain that much plus N instead" (CR 614.1a).
fn gain_life_plus(n: i64) -> Value {
    let event = format!(r#"{{"Player":{{"event":"GainLife","players":{YOU}}}}}"#);
    let gain = format!(
        r#"{{"kind":"GainLife","args":{{"amount":{{"kind":"Add","args":[
        {{"kind":"EventAmount"}},{{"kind":"Constant","args":{n}}}]}},"players":{YOU}}}}}"#
    );
    replacement(
        "Battlefield",
        &event,
        &[
            effect(4294967295, &modify(r#""Cancel""#)),
            effect(4294967294, &gain),
        ],
    )
}

/// The refusal the `Replacement` arm leaves for every shape not lowered.
fn refusal(a: &Value) -> Option<String> {
    ability::ability(a).err()
}

#[test]
fn prevent_combat_damage_to_self_lowers() {
    assert_eq!(
        ability::ability(&prevent_combat()),
        Ok(Ability::Replacement(Repl::PreventCombatDamageToSelf))
    );
}

#[test]
fn gain_life_plus_lowers() {
    assert_eq!(
        ability::ability(&gain_life_plus(1)),
        Ok(Ability::Replacement(Repl::GainLifePlus(1)))
    );
    assert_eq!(
        ability::ability(&gain_life_plus(3)),
        Ok(Ability::Replacement(Repl::GainLifePlus(3)))
    );
}

#[test]
fn every_other_shape_keeps_the_refusal() {
    // Combat only: any damage to self is not the M1 shape; the M1P-8a lane
    // lowers it as "prevent all damage that would be dealt to this"
    // (CR 615.1, `lower::lanes::m1p_dmgrepl`).
    let a = replacement(
        "Battlefield",
        &damage_event("Any", SELF, ANY),
        &[effect(4294967295, &modify(r#"{"PreventDamage":"All"}"#))],
    );
    assert_eq!(
        ability::ability(&a),
        Ok(Ability::Replacement(Repl::PreventDamage {
            sources: gx_ir::filter::Filter::Any,
            objects: gx_ir::filter::Filter::SameObject(gx_ir::filter::ObjRef::Source),
            players: None,
            kind: gx_ir::ability::DamageClass::Any,
        }))
    );

    // Combat damage to any creature is no M1 shape: the general arm of the
    // M1P-8a lane lowers it over objects only (issue 2726).
    let other = r#"{"Objects":{"kind":"CardType","args":"Creature"}}"#;
    let a = replacement(
        "Battlefield",
        &damage_event("Combat", other, ANY),
        &[effect(4294967295, &modify(r#"{"PreventDamage":"All"}"#))],
    );
    assert!(matches!(
        ability::ability(&a),
        Ok(Ability::Replacement(Repl::PreventDamage {
            players: None,
            ..
        }))
    ));

    // The prevention body must be the whole body.
    let a = replacement(
        "Battlefield",
        &damage_event("Combat", SELF, ANY),
        &[
            effect(4294967295, &modify(r#"{"PreventDamage":"All"}"#)),
            effect(4294967294, &modify(r#""Cancel""#)),
        ],
    );
    assert_eq!(refusal(&a), Some("Ability::Replacement".to_owned()));

    // A gain-life replacement to another player is not this shape (CR
    // 614.1a): it keeps the refusal. A multiply of "that much" lowers
    // (sb-run16, `gain_life_times_lowers`).
    let other = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    let e = format!(r#"{{"Player":{{"event":"GainLife","players":{other}}}}}"#);
    let gain = format!(
        r#"{{"kind":"GainLife","args":{{"amount":{{"kind":"Add","args":[
        {{"kind":"EventAmount"}},{{"kind":"Constant","args":1}}]}},"players":{other}}}}}"#
    );
    let a = replacement(
        "Battlefield",
        &e,
        &[
            effect(4294967295, &modify(r#""Cancel""#)),
            effect(4294967294, &gain),
        ],
    );
    assert_eq!(refusal(&a), Some("Ability::Replacement".to_owned()));

    let multiply = format!(
        r#"{{"kind":"GainLife","args":{{"amount":{{"kind":"Multiply","args":[
        {{"kind":"Constant","args":2}},{{"kind":"EventAmount"}}]}},"players":{YOU}}}}}"#
    );
    let e = format!(r#"{{"Player":{{"event":"GainLife","players":{YOU}}}}}"#);
    let a = replacement(
        "Battlefield",
        &e,
        &[
            effect(4294967295, &modify(r#""Cancel""#)),
            effect(4294967294, &multiply),
        ],
    );
    assert_eq!(
        ability::ability(&a),
        Ok(Ability::Replacement(Repl::GainLifeTimes(2)))
    );

    // A zone-move replacement with a token rider ("exile it instead and
    // create a 2/2") needs more than this family carries.
    let a = replacement(
        "Battlefield",
        r#"{"ZoneChange":{"objects":{"kind":"CardType","args":"Creature"}}}"#,
        &[effect(4294967295, &modify(r#""Cancel""#))],
    );
    assert_eq!(refusal(&a), Some("Ability::Replacement".to_owned()));
}

/// "If one or more tokens would be created under your control, twice that
/// many are created instead" (CR 614.1a, 111.1): `Tokens` of you, one
/// `ModifyEvent` `ReplaceTokens` of two copies and no other token.
#[test]
fn token_doubler_lowers() {
    let tokens = |copies: u8, extra: &str, controllers: &str| {
        let event = format!(
            r#"{{"Tokens":{{"controllers":{controllers},"creators":null,"each":false,
            "effect_only":false,"tokens":{ANY}}}}}"#
        );
        replacement(
            "Battlefield",
            &event,
            &[effect(
                4294967295,
                &modify(&format!(
                    r#"{{"ReplaceTokens":{{"copies":{copies},"tokens":[{extra}]}}}}"#
                )),
            )],
        )
    };
    assert_eq!(
        ability::ability(&tokens(2, "", YOU)),
        Ok(Ability::Replacement(Repl::TokensTimes(2)))
    );
    assert_eq!(
        ability::ability(&tokens(3, "", YOU)),
        Ok(Ability::Replacement(Repl::TokensTimes(3)))
    );
    // A recipe that is not a defined token stays refused.
    assert_eq!(
        refusal(&tokens(1, r#"{"words":"CreatingEffect"}"#, YOU)),
        Some("Ability::Replacement".to_owned())
    );
    // Tokens under an opponent's control are not the doubler's.
    let opp = r#"{"kind":"One","args":{"kind":"Opponent"}}"#;
    assert_eq!(
        refusal(&tokens(2, "", opp)),
        Some("Ability::Replacement".to_owned())
    );
}

/// "Those tokens plus an additional token are created instead" and "that many
/// of another token instead" (CR 614.1a, 111.1): one copy and one constant
/// token, or no copy and the event's amount of one token.
#[test]
fn token_change_lowers() {
    let made = |amount: &str| {
        format!(
            r#"{{"amount":{amount},"recipe":{{"Defined":{{"abilities":[],"abilities_of":null,
            "card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,
            "colors":["Green"],"name":"FromSubtypes","power_toughness":[{{"kind":"Constant","args":1}},
            {{"kind":"Constant","args":1}}],"subtypes":["Frog"],"supertypes":[]}}}},"words":"Rules"}}"#
        )
    };
    let lowered = |copies: u8, amount: &str| {
        let event = format!(
            r#"{{"Tokens":{{"controllers":{YOU},"creators":null,"each":false,
            "effect_only":false,"tokens":{ANY}}}}}"#
        );
        ability::ability(&replacement(
            "Battlefield",
            &event,
            &[effect(
                4294967295,
                &modify(&format!(
                    r#"{{"ReplaceTokens":{{"copies":{copies},"tokens":[{}]}}}}"#,
                    made(amount)
                )),
            )],
        ))
    };
    let one = r#"{"kind":"Constant","args":1}"#;
    let event = r#"{"kind":"EventAmount"}"#;
    let Ok(Ability::Replacement(Repl::TokensChange { token, instead })) = lowered(1, one) else {
        panic!("one copy and one more token lowers");
    };
    assert!(!instead);
    assert_eq!(token.face.subtypes, ["Frog"]);
    assert!(matches!(
        lowered(0, event),
        Ok(Ability::Replacement(Repl::TokensChange {
            instead: true,
            ..
        }))
    ));
    // A count of the event with the copies kept is "that many more": a limit
    // of its own (see `token_change_with_a_limit_lowers`). No copy and one
    // token of a constant count is not a form.
    assert!(lowered(0, one).is_err());
}

/// "One of each of these instead" for each token of a kind (CR 614.1a, 111.1,
/// 111.2): `each` true, no copy, two or more faces of count one.
#[test]
fn one_of_each_token_replacement_lowers() {
    let made = |name: &str| {
        format!(
            r#"{{"amount":{{"kind":"Constant","args":1}},"recipe":{{"Defined":{{"abilities":[],
            "abilities_of":null,"card_types":["Artifact"],"chosen_color":false,
            "chosen_creature_type":false,"colors":[],"name":"FromSubtypes","power_toughness":null,
            "subtypes":["{name}"],"supertypes":[]}}}},"words":"Rules"}}"#
        )
    };
    let lowered = |each: bool, copies: u8, faces: &[&str]| {
        let event = format!(
            r#"{{"Tokens":{{"controllers":null,"creators":{YOU},"each":{each},
            "effect_only":false,"tokens":{{"kind":"Subtype","args":"Food"}}}}}}"#
        );
        let list: Vec<String> = faces.iter().map(|f| made(f)).collect();
        ability::ability(&replacement(
            "Battlefield",
            &event,
            &[effect(
                4294967295,
                &modify(&format!(
                    r#"{{"ReplaceTokens":{{"copies":{copies},"tokens":[{}]}}}}"#,
                    list.join(",")
                )),
            )],
        ))
    };
    let Ok(Ability::Replacement(Repl::TokensEach { tokens, .. })) =
        lowered(true, 0, &["Food", "Treasure"])
    else {
        panic!("one of each lowers");
    };
    assert_eq!(tokens.len(), 2);
    assert_eq!(tokens[1].face.subtypes, ["Treasure"]);
    // One face, a kept copy, or a batch event (`each` false) is another form.
    assert!(lowered(true, 0, &["Food"]).is_err());
    assert!(lowered(true, 1, &["Food", "Treasure"]).is_err());
    assert!(lowered(false, 0, &["Food", "Treasure"]).is_err());
}

/// A creator or a kind of token limits the change (CR 614.1a, 111.1, 111.2):
/// "tokens you create" meets the same creation row as "under your control", a
/// kind wraps the change in [`Repl::TokensOf`], and "that many" adds one token
/// for each the event makes.
#[test]
fn token_change_with_a_limit_lowers() {
    let amount = |a: &str| {
        format!(
            r#"{{"amount":{a},"recipe":{{"Defined":{{"abilities":[],"abilities_of":null,
            "card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,
            "colors":[],"name":"FromSubtypes","power_toughness":[{{"kind":"Constant","args":1}},
            {{"kind":"Constant","args":1}}],"subtypes":["Frog"],"supertypes":[]}}}},"words":"Rules"}}"#
        )
    };
    let lowered = |(who, creators): (&str, &str), limit: &str, copies: u8, a: &str| {
        let event = format!(
            r#"{{"Tokens":{{"controllers":{who},"creators":{creators},"each":false,
            "effect_only":false,"tokens":{limit}}}}}"#
        );
        ability::ability(&replacement(
            "Battlefield",
            &event,
            &[effect(
                4294967295,
                &modify(&format!(
                    r#"{{"ReplaceTokens":{{"copies":{copies},"tokens":[{}]}}}}"#,
                    amount(a)
                )),
            )],
        ))
    };
    let one = r#"{"kind":"Constant","args":1}"#;
    let many = r#"{"kind":"EventAmount"}"#;
    let kind = r#"{"kind":"Subtype","args":"Treasure"}"#;
    // The creator, with no kind, is the controller's row.
    assert!(matches!(
        lowered(("null", YOU), ANY, 1, one),
        Ok(Ability::Replacement(Repl::TokensChange {
            instead: false,
            ..
        }))
    ));
    // Neither, or both, names no one creator.
    assert!(lowered(("null", "null"), ANY, 1, one).is_err());
    assert!(lowered((YOU, YOU), ANY, 1, one).is_err());
    let Ok(Ability::Replacement(Repl::TokensOf {
        kind: k,
        that_many,
        change,
    })) = lowered((YOU, "null"), kind, 0, many)
    else {
        panic!("a kind of token wraps the change");
    };
    assert_eq!(*k, gx_ir::filter::Filter::Subtype("Treasure".into()));
    assert!(!that_many);
    assert!(matches!(*change, Repl::TokensChange { instead: true, .. }));
    assert!(matches!(
        lowered((YOU, "null"), ANY, 1, many),
        Ok(Ability::Replacement(Repl::TokensOf {
            that_many: true,
            ..
        }))
    ));
}

/// An optional replacement of the tokens you create (CR 614.1a, 616.1): one `ChooseAction` by you over the faces
/// and a last program that keeps the event lowers to [`Repl::TokensMay`]; a
/// choice by another player, no keep, or a face with a count refuses.
#[test]
fn optional_token_replacement_lowers() {
    let face = |name: &str, copies: u8, amount: &str| {
        let token = format!(
            r#"{{"amount":{amount},"recipe":{{"Defined":{{"abilities":[],"abilities_of":null,
            "card_types":["Creature"],"chosen_color":false,"chosen_creature_type":false,
            "colors":[],"name":"FromSubtypes","power_toughness":[{{"kind":"Constant","args":2}},
            {{"kind":"Constant","args":2}}],"subtypes":["{name}"],"supertypes":[]}}}},"words":"Rules"}}"#
        );
        let tokens = if name.is_empty() {
            String::new()
        } else {
            token
        };
        let change = modify(&format!(
            r#"{{"ReplaceTokens":{{"copies":{copies},"tokens":[{tokens}]}}}}"#
        ));
        format!(
            r#"{{"kind":"Program","args":{{"instructions":[{}]}}}}"#,
            effect(4294967295, &change)
        )
    };
    let many = r#"{"kind":"EventAmount"}"#;
    let lowered = |actor: &str, options: &[String]| {
        let event = format!(
            r#"{{"Tokens":{{"controllers":null,"creators":{YOU},"each":false,
            "effect_only":false,"tokens":{ANY}}}}}"#
        );
        let choose = format!(
            r#"{{"kind":"ChooseAction","args":{{"actor":{actor},"options":[{}],"villainous":false}}}}"#,
            options.join(",")
        );
        ability::ability(&replacement(
            "Battlefield",
            &event,
            &[effect(4294967295, &choose)],
        ))
    };
    let keep = face("", 1, many);
    let cat = face("Cat", 0, many);
    let dog = face("Dog", 0, many);
    let Ok(Ability::Replacement(Repl::TokensMay(faces))) =
        lowered(YOU, &[cat.clone(), dog.clone(), keep.clone()])
    else {
        panic!("a choice of faces and the event as it was lowers");
    };
    assert_eq!(faces.len(), 2);
    assert!(lowered(YOU, &[cat.clone(), keep.clone()]).is_ok());
    // Another player's choice, no keep, a keep that is not last, and a face
    // with a count of its own are other abilities.
    assert!(lowered(r#"{"kind":"All"}"#, &[cat.clone(), keep.clone()]).is_err());
    assert!(lowered(YOU, &[cat.clone(), dog.clone()]).is_err());
    assert!(lowered(YOU, &[keep.clone(), cat.clone()]).is_err());
    assert!(
        lowered(
            YOU,
            &[face("Cat", 0, r#"{"kind":"Constant","args":1}"#), keep]
        )
        .is_err()
    );
}

/// A replacement of the counters put on this permanent, with number `to`.
fn put_counters(more: &str, to: &str) -> Value {
    let event = format!(
        r#"{{"Counters":{{"kind":null,"objects":{{"kind":"SameObject","args":{{"kind":"Source"}}}},
        "by":null,{more}}}}}"#
    );
    let change = modify(&format!(r#"{{"SetAmount":{to}}}"#));
    replacement("Battlefield", &event, &[effect(0, &change)])
}

/// CR 122.6, 614.1a: another number of counters put on this permanent; counters
/// on players, those only an effect puts and any other number refuse by name.
#[test]
fn another_number_of_counters_put_on_this_permanent() {
    use gx_front::ir::put_counters::{CounterChange, PutCounters, Putter};
    let plain = r#""players":null,"effect_only":false"#;
    let pair = |k: &str, n: i64| {
        format!(
            r#"{{"kind":"{k}","args":[{{"kind":"EventAmount"}},{{"kind":"Constant","args":{n}}}]}}"#
        )
    };
    for (to, change) in [
        (pair("Add", 1), CounterChange::Plus(1)),
        (pair("Multiply", 2), CounterChange::Times(2)),
        (pair("Subtract", 1), CounterChange::Minus(1)),
    ] {
        assert_eq!(
            ability::ability(&put_counters(plain, &to)),
            Ok(Ability::Replacement(Repl::PutCounters(Box::new(
                PutCounters {
                    kind: None,
                    objects: gx_front::ir::filter::Filter::SameObject(
                        gx_front::ir::filter::ObjRef::Source
                    ),
                    by: Putter::Any,
                    change,
                }
            ))))
        );
    }
    let one = pair("Add", 1);
    for (more, to, want) in [
        (
            format!(r#""players":{YOU},"effect_only":false"#),
            &one,
            "replaced counters on players",
        ),
        (
            r#""players":null,"effect_only":true"#.into(),
            &one,
            "replaced counters of an effect",
        ),
        (plain.into(), &pair("Add", 0), "replaced counter number"),
    ] {
        let err = format!("{:?}", ability::ability(&put_counters(&more, to)));
        assert!(err.contains(want), "{err}");
    }
}

/// A replacement of one event of `players` that is cancelled for `then`.
fn player_event(event: &str, players: &str, then: &[String]) -> Value {
    let event = format!(r#"{{"Player":{{"event":"{event}","players":{players}}}}}"#);
    let mut body = vec![effect(0, &modify(r#""Cancel""#))];
    body.extend(then.iter().map(|o| effect(1, o)));
    replacement("Battlefield", &event, &body)
}

/// An operation `name` of `amount` by `players`.
fn operation(name: &str, amount: &str, players: &str) -> String {
    format!(r#"{{"kind":"{name}","args":{{"amount":{amount},"players":{players}}}}}"#)
}

const OPPONENTS: &str = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
const THAT_PLAYER: &str = r#"{"kind":"One","args":{"kind":"EventSubject"}}"#;

/// CR 119.3, 614.1a: a gain of life becomes no gain, or a loss of that much by the
/// same player; another player's loss keeps the refusal.
#[test]
fn a_gain_of_life_becomes_none_or_a_loss() {
    use gx_front::ir::filter::{PlayerRef, PlayerSet};
    let much = r#"{"kind":"EventAmount"}"#;
    let gain = |then: &[String]| ability::ability(&player_event("GainLife", OPPONENTS, then));
    let want = |lose| {
        Ok(Ability::Replacement(Repl::GainLifeInstead {
            players: PlayerSet::Opponents(PlayerRef::You),
            lose,
        }))
    };
    assert_eq!(gain(&[]), want(false));
    assert_eq!(gain(&[operation("LoseLife", much, THAT_PLAYER)]), want(true));
    assert!(gain(&[operation("LoseLife", much, YOU)]).is_err());
}

/// CR 104.2b, 121.6, 614.11: a draw becomes no draw, more draws, more draws and a
/// loss of life, or a win; another player's draw keeps the refusal.
#[test]
fn a_draw_becomes_something_else() {
    use gx_front::ir::ability::DrawnInstead;
    use gx_front::ir::filter::{PlayerRef, PlayerSet};
    let two = r#"{"kind":"Constant","args":2}"#;
    let one = r#"{"kind":"Constant","args":1}"#;
    let win = format!(r#"{{"kind":"Keyword","args":{{"action":"WinGame","actor":{YOU}}}}}"#);
    let yours = |then: &[String]| ability::ability(&player_event("Draw", YOU, then));
    for (then, instead) in [
        (vec![], DrawnInstead::Nothing),
        (vec![operation("Draw", two, YOU)], DrawnInstead::Draw(2)),
        (
            vec![operation("Draw", two, YOU), operation("LoseLife", one, YOU)],
            DrawnInstead::DrawAndLose(2, 1),
        ),
        (vec![win], DrawnInstead::Win),
    ] {
        let players = PlayerSet::One(PlayerRef::You);
        let want = Repl::DrawInstead { players, instead };
        assert_eq!(yours(&then), Ok(Ability::Replacement(want)));
    }
    // "If an opponent would draw a card, you draw two instead" is another player's draw.
    let theirs = player_event("Draw", OPPONENTS, &[operation("Draw", two, YOU)]);
    assert!(ability::ability(&theirs).is_err());
    // "Except the first one they draw in each of their draw steps" is another event.
    let later = player_event("DrawExceptFirstInDrawStep", YOU, &[operation("Draw", two, YOU)]);
    assert!(ability::ability(&later).is_err());
}

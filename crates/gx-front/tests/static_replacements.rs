//! The replace family (`gx_front::lower::replace`): a permanent's own
//! replacement and prevention effects that are not how it enters (CR 614.1,
//! 614.1a, 615.1) lower to `Ability::Replacement` in the two shapes the M1
//! cards carry, and every other shape keeps the `Ability::Replacement`
//! refusal. The samples are written by hand in the parser's shape: no card
//! text.

gx_alloc::install!();

use gx_front::ir::ability::{Ability, DamageClass, Repl};
use gx_front::ir::filter::{Filter, ObjRef};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;

/// All combat damage to this is prevented (CR 615.1, 510.2).
fn no_combat_damage() -> Repl {
    Repl::PreventDamage {
        sources: Filter::Any,
        objects: Filter::SameObject(ObjRef::Source),
        players: None,
        kind: DamageClass::Combat,
    }
}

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
        Ok(Ability::Replacement(no_combat_damage()))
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
    // Whoever creates them.
    assert_eq!(
        ability::ability(&tokens(2, "", "null")),
        Ok(Ability::Replacement(Repl::AnyTokensTimes(2)))
    );
    assert!(ability::ability(&tokens(1, "", "null")).is_err());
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
                    objects: Some(gx_front::ir::filter::Filter::SameObject(
                        gx_front::ir::filter::ObjRef::Source
                    )),
                    players: None,
                    by_effect: false,
                    by: Putter::Any,
                    change,
                }
            ))))
        );
    }
    // CR 122.1, 614.16: on a player too, and only those an effect puts.
    let more = |more: &str| match ability::ability(&put_counters(more, &pair("Add", 1))) {
        Ok(Ability::Replacement(Repl::PutCounters(p))) => (p.players, p.by_effect),
        other => panic!("{other:?}"),
    };
    let you = gx_front::ir::filter::PlayerSet::One(gx_front::ir::filter::PlayerRef::You);
    let on_you = format!(r#""players":{YOU},"effect_only":false"#);
    assert_eq!(more(&on_you), (Some(you), false));
    assert_eq!(more(r#""players":null,"effect_only":true"#), (None, true));
    let err = format!("{:?}", ability::ability(&put_counters(plain, &pair("Add", 0))));
    assert!(err.contains("replaced counter number"), "{err}");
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

/// CR 119.3, 614.1a: a loss of life becomes twice that much for the player who loses it;
/// another player's loss, or a loss of a number of its own, keeps the refusal.
#[test]
fn a_loss_of_life_becomes_twice_as_much() {
    use gx_front::ir::filter::{PlayerRef, PlayerSet};
    let two = r#"{"kind":"Constant","args":2}"#;
    let twice = format!(r#"{{"kind":"Multiply","args":[{two},{{"kind":"EventAmount"}}]}}"#);
    let lose = |amount: &str, who: &str| {
        let then = [operation("LoseLife", amount, who)];
        ability::ability(&player_event("LoseLife", OPPONENTS, &then))
    };
    let want = Repl::LoseLifeTimes {
        players: PlayerSet::Opponents(PlayerRef::You),
        factor: 2,
    };
    assert_eq!(lose(&twice, THAT_PLAYER), Ok(Ability::Replacement(want)));
    assert!(lose(&twice, YOU).is_err());
    assert!(lose(two, THAT_PLAYER).is_err());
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
        let later = false;
        let want = Repl::DrawInstead {
            players,
            later,
            instead,
            optional: false,
        };
        assert_eq!(yours(&then), Ok(Ability::Replacement(want)));
    }
    // "Except the first one you draw in each of your draw steps" is said with the draw.
    let later = player_event("DrawExceptFirstInDrawStep", YOU, &[operation("Draw", two, YOU)]);
    let want = Repl::DrawInstead {
        players: PlayerSet::One(PlayerRef::You),
        later: true,
        instead: DrawnInstead::Draw(2),
        optional: false,
    };
    assert_eq!(ability::ability(&later), Ok(Ability::Replacement(want)));
}

/// CR 614.6, 701.20b: the top card, revealed in place of your draw, is the one that is moved when it is what was asked
/// for; a move of anything else than the card revealed keeps the refusal.
#[test]
fn a_draw_becomes_a_card_revealed_and_then_moved_or_drawn() {
    use gx_front::ir::ability::DrawnInstead;
    let one = r#"{"kind":"Constant","args":1}"#;
    let top = |zone: &str| {
        format!(
            r#"{{"kind":"Take","args":{{"count":{one},"from":"Top","objects":{{"kind":"Zone","args":{{"filter":{ANY},"kind":"Card","scope":{{"Players":{{"players":{YOU},"zone":"{zone}"}}}}}}}}}}}}"#
        )
    };
    let read = |moved: &str| {
        let show = format!(r#"{{"kind":"Reveal","args":{{"objects":{}}}}}"#, top("Library"));
        let away = format!(
            r#"{{"kind":"Move","args":{{"destination":{{"OwnersGraveyard":{{"counters":[],"states":[]}}}},"objects":{moved},"qualifiers":[]}}}}"#
        );
        let ask = format!(
            r#"{{"kind":"If","args":{{"condition":{{"kind":"Compare","args":{{"left":{{"kind":"CountObjects","args":{{"kind":"Matching","args":{{"filter":{{"kind":"CardType","args":"Creature"}},"objects":{{"kind":"Observed","args":0}}}}}}}},"test":{{"kind":"Compare","args":{{"comparison":"GreaterOrEqual","value":{one}}}}}}}}},"then":{{"instructions":[{}]}},"otherwise":{{"instructions":[{}]}}}}}}"#,
            effect(4294967294, &away),
            effect(4294967293, &operation("Draw", one, YOU)),
        );
        let event = format!(r#"{{"Player":{{"event":"Draw","players":{YOU}}}}}"#);
        let cancel = effect(4294967295, &modify(r#""Cancel""#));
        ability::ability(&replacement("Battlefield", &event, &[cancel, effect(0, &show), ask]))
    };
    let Ok(Ability::Replacement(Repl::DrawInstead { instead, optional, .. })) = read(&top("Library")) else {
        panic!("the revealed card is refused")
    };
    assert!(matches!(instead, DrawnInstead::Run(_)) && !optional);
    assert!(read(&top("Exile")).is_err());
}

/// CR 121.2a, 616.1g: all the cards of one instruction are replaced at once: any number of yours by that many and
/// one, two or more of an opponent's by a card for each of you. What says neither keeps the refusal.
#[test]
fn a_whole_instruction_to_draw_is_replaced_by_a_text() {
    use gx_front::ir::ability::Replaced;
    use gx_front::ir::filter::{PlayerRef, PlayerSet};
    let one = r#"{"kind":"Constant","args":1}"#;
    let more = format!(r#"{{"kind":"Add","args":[{{"kind":"EventAmount"}},{one}]}}"#);
    let of = |a: &Value| match ability::ability(a) {
        Ok(Ability::Replacement(Repl::TextInstead(Replaced::Draws(who, least), _))) => Some((who, least)),
        _ => None,
    };
    let yours = player_event("DrawCards", YOU, &[operation("Draw", &more, YOU)]);
    assert_eq!(of(&yours), Some((PlayerSet::One(PlayerRef::You), 1)));
    let player = |cmp: &str| {
        format!(
            r#"{{"Measured":{{"amount":{{"kind":"Constant","args":2}},"comparison":"{cmp}","event":{{"Player":{{"event":"DrawCards","players":{OPPONENTS}}}}}}}}}"#
        )
    };
    let both = [
        effect(0, &modify(r#""Cancel""#)),
        effect(1, &operation("Draw", one, YOU)),
        effect(1, &operation("Draw", one, THAT_PLAYER)),
    ];
    let measured = |cmp| of(&replacement("Battlefield", &player(cmp), &both));
    assert_eq!(
        measured("GreaterOrEqual"),
        Some((PlayerSet::Opponents(PlayerRef::You), 2))
    );
    assert_eq!(measured("LessOrEqual"), None);
}

/// CR 614.6: an opponent's draw is replaced by what the replacement's controller does; that player
/// drawing instead of the controller keeps the refusal.
#[test]
fn a_draw_of_an_opponent_becomes_something_you_do() {
    use gx_front::ir::ability::DrawnInstead;
    use gx_front::ir::shield::{BodyAct, BodyStep};
    let two = r#"{"kind":"Constant","args":2}"#;
    let of = |then: &[String]| ability::ability(&player_event("Draw", OPPONENTS, then));
    for (name, act) in [("Draw", BodyAct::Draw), ("GainLife", BodyAct::GainLife)] {
        let Ok(Ability::Replacement(Repl::DrawInstead { instead, .. })) =
            of(&[operation(name, two, YOU)])
        else {
            panic!("{name} is refused")
        };
        let step = BodyStep {
            act,
            times: 0,
            fixed: 2,
            prevented: false,
        };
        assert_eq!(instead, DrawnInstead::Step(step));
        assert!(of(&[operation(name, two, OPPONENTS)]).is_err());
    }
}

/// CR 614.6, 615.5: damage that is replaced, or prevented whole, is followed by counters and
/// milled cards in printed order; a kind of counter a player picks keeps the refusal.
#[test]
fn damage_is_replaced_by_counters_and_a_mill() {
    use gx_front::ir::effect::Counter;
    use gx_front::ir::shield::{BodyAct, BodyOn};
    let much = r#"{"kind":"EventAmount"}"#;
    let this = r#"{"kind":"Objects","args":{"kind":"One","args":{"kind":"Source"}}}"#;
    let put = |n: &str, selection: &str| {
        let p = format!(
            r#"{{"amount":{n},"kind":{{"PowerToughness":[1,1]}},"recipients":{this},"selection":{selection}}}"#
        );
        format!(r#"{{"kind":"PutCounters","args":{{"placements":[{p}]}}}}"#)
    };
    let event = damage_event("Any", r#"{"Players":{"kind":"All"}}"#, ANY);
    let read = |change: &str, then: &[String]| {
        let rest = then.iter().map(|op| effect(1, op));
        let body: Vec<_> = [effect(0, &modify(change))].into_iter().chain(rest).collect();
        match ability::ability(&replacement("Battlefield", &event, &body)) {
            Ok(Ability::Replacement(Repl::DamageBody(b))) => Some(*b),
            _ => None,
        }
    };
    let mill = operation("Mill", much, THAT_PLAYER);
    let b = read(r#""Cancel""#, &[put(much, "null"), mill.clone()]).expect("two steps");
    assert!(!b.prevents && b.objects.is_none());
    let steps: Vec<_> = b.steps.iter().map(|s| (&s.act, s.times, s.fixed)).collect();
    let (counters, cards) = (
        BodyAct::Put(Counter::PlusOne, BodyOn::Source),
        BodyAct::Mill(BodyOn::Affected),
    );
    assert_eq!(steps, [(&counters, 1, 0), (&cards, 1, 0)]);
    let two = r#"{"kind":"Constant","args":2}"#;
    let b = read(r#"{"PreventDamage":"All"}"#, &[put(two, "null")]).expect("one step");
    assert!(b.prevents && (b.steps[0].times, b.steps[0].fixed) == (0, 2));
    assert!(read(r#""Cancel""#, &[put(much, "{}")]).is_none());
    assert!(read(r#""Cancel""#, &[mill.clone(), mill.clone(), mill]).is_none());
    assert!(read(r#""Cancel""#, &[operation("Mill", two, THAT_PLAYER)]).is_none());
}

/// CR 614.1a, 615.1: a change that leaves damage adds or prevents a number read as it would be
/// dealt; the power of another object keeps the refusal.
#[test]
fn damage_is_changed_by_a_number_the_board_gives() {
    use gx_front::ir::shield::{BodyAct, BodyNumber};
    let power = |of: &str| {
        format!(
            r#"{{"kind":"ObjectProperty","args":{{"information":"CurrentOrLastKnown","object":{of},"property":"Power"}}}}"#
        )
    };
    let yours = format!(
        r#"{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{"kind":"Permanent","scope":{{"Shared":"Battlefield"}},"filter":{{"kind":"AllOf","args":[{{"kind":"CardType","args":"Creature"}},{{"kind":"ControlledBy","args":{YOU}}}]}}}}}}}}"#
    );
    let read = |change: &str| {
        let event = damage_event("Any", SELF, ANY);
        match ability::ability(&replacement("Battlefield", &event, &[effect(0, &modify(change))])) {
            Ok(Ability::Replacement(Repl::DamageBody(b))) => Some((b.prevents, b.steps[0].act.clone())),
            _ => None,
        }
    };
    let more = |n: &str| {
        read(&format!(r#"{{"SetAmount":{{"kind":"Add","args":[{{"kind":"EventAmount"}},{n}]}}}}"#))
    };
    let less = |n: &str| read(&format!(r#"{{"PreventDamage":{{"UpTo":{n}}}}}"#));
    let own = power(r#"{"kind":"Source"}"#);
    assert_eq!(more(&own), Some((false, BodyAct::More(BodyNumber::Power))));
    assert_eq!(less(&own), Some((true, BodyAct::PreventSome(BodyNumber::Power))));
    assert_eq!(less(&yours), Some((true, BodyAct::PreventSome(BodyNumber::Creatures))));
    assert_eq!(more(&power(r#"{"kind":"EventSubject"}"#)), None);
}

/// "If a source would deal N or more damage", or damage to this of N or less (CR 614.1a, 615.1): the
/// amount a body applies to is in its own field. Damage that is one event for each recipient, or a
/// comparison no card has, keeps the refusal.
#[test]
fn damage_of_so_much_has_the_amount_in_its_body() {
    use gx_front::ir::shield::{BodyAct, BodyWhen};
    let read = |event: &str, cmp: &str, n: i64, change: &str| {
        let event = format!(
            r#"{{"Measured":{{"event":{event},"comparison":"{cmp}","amount":{{"kind":"Constant","args":{n}}}}}}}"#
        );
        match ability::ability(&replacement("Battlefield", &event, &[effect(0, &modify(change))])) {
            Ok(Ability::Replacement(Repl::DamageBody(b))) => Some((
                b.when,
                b.prevents,
                b.steps.iter().map(|s| (s.act.clone(), s.fixed)).collect::<Vec<_>>(),
            )),
            _ => None,
        }
    };
    let own = damage_event("Any", SELF, ANY);
    let three = r#"{"SetAmount":{"kind":"Constant","args":3}}"#;
    let all = r#"{"PreventDamage":"All"}"#;
    assert_eq!(
        read(&own, "GreaterOrEqual", 4, three),
        Some((BodyWhen::AtLeast(4), false, vec![(BodyAct::Set, 3)]))
    );
    assert_eq!(
        read(&own, "LessOrEqual", 3, all),
        Some((BodyWhen::AtMost(3), true, Vec::new()))
    );
    assert_eq!(read(&own, "Equal", 3, all), None);
    let batch = own.replace("SourceRecipient", "Recipient");
    assert_eq!(read(&batch, "GreaterOrEqual", 4, three), None);
}

/// "An amount of damage less than its power ... deals damage equal to its power instead" (CR 614.1a): one
/// number, read twice. Two different numbers, or another comparison, keep the refusal.
#[test]
fn damage_below_a_number_becomes_that_number() {
    use gx_front::ir::shield::{BodyAct, BodyNumber, BodyWhen};
    let of = |p: &str| {
        format!(
            r#"{{"kind":"ObjectProperty","args":{{"object":{{"kind":"Source"}},"property":"{p}","information":"CurrentOrLastKnown"}}}}"#
        )
    };
    let read = |cmp: &str, below: &str, to: &str| {
        let own = damage_event("Any", SELF, ANY);
        let event =
            format!(r#"{{"Measured":{{"event":{own},"comparison":"{cmp}","amount":{below}}}}}"#);
        let set = modify(&format!(r#"{{"SetAmount":{to}}}"#));
        match ability::ability(&replacement("Battlefield", &event, &[effect(0, &set)])) {
            Ok(Ability::Replacement(Repl::DamageBody(b))) => Some((b.when, b.prevents, b.steps[0].act.clone())),
            _ => None,
        }
    };
    let (power, toughness) = (of("Power"), of("Toughness"));
    assert_eq!(
        read("Less", &power, &power),
        Some((BodyWhen::BelowSet, false, BodyAct::SetTo(BodyNumber::Power)))
    );
    assert_eq!(read("Less", &toughness, &power), None);
    assert_eq!(read("LessOrEqual", &power, &power), None);
}

/// "You may skip that draw instead" and "you may put a counter on this instead" (CR 614.10, 614.11): a
/// choice whose last program draws the card is an optional replacement by its first. A choice of an
/// opponent, or a last program that does something else, keeps the refusal.
#[test]
fn a_draw_you_may_replace_is_optional() {
    use gx_front::ir::ability::DrawnInstead;
    use gx_front::ir::shield::{BodyAct, BodyOn};
    let cancel = || effect(0, &modify(r#""Cancel""#));
    let choose = |actor: &str, first: &[String], last: &[String]| {
        let program =
            |i: &[String]| format!(r#"{{"kind":"Program","args":{{"instructions":[{}]}}}}"#, i.join(","));
        effect(
            1,
            &format!(
                r#"{{"kind":"ChooseAction","args":{{"actor":{actor},"villainous":false,"options":[{},{}]}}}}"#,
                program(first),
                program(last)
            ),
        )
    };
    let event = format!(r#"{{"Player":{{"event":"Draw","players":{YOU}}}}}"#);
    let read = |body: &[String]| match ability::ability(&replacement("Battlefield", &event, body)) {
        Ok(Ability::Replacement(Repl::DrawInstead { instead, optional, .. })) => Some((instead, optional)),
        _ => None,
    };
    let one = r#"{"kind":"Constant","args":1}"#;
    let draw = || effect(2, &operation("Draw", one, YOU));
    let gain = || effect(2, &operation("GainLife", one, YOU));
    let keep = [cancel(), draw()];
    assert_eq!(
        read(&[choose(YOU, &[cancel()], &keep)]),
        Some((DrawnInstead::Nothing, true))
    );
    let put = effect(
        3,
        r#"{"kind":"PutCounters","args":{"placements":[{"amount":{"kind":"Constant","args":1},"kind":{"PowerToughness":[1,1]},"recipients":{"kind":"Objects","args":{"kind":"One","args":{"kind":"Source"}}},"selection":null}]}}"#,
    );
    let Some((DrawnInstead::Step(step), true)) = read(&[cancel(), choose(YOU, &[cancel(), put], &keep)]) else {
        panic!("a counter in place of the draw is not read");
    };
    assert!(matches!(step.act, BodyAct::Put(_, BodyOn::Source)));
    let theirs = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    assert_eq!(read(&[choose(theirs, &[cancel()], &keep)]), None);
    assert_eq!(read(&[choose(YOU, &[cancel()], &[cancel(), gain()])]), None);
}

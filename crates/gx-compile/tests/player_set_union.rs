//! Lowering and compilation for `PlayerSet::Union` and `Recipients::Union`
//! in effects (CR 102.3, 121.2c, 608.2f, 608.2h).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_front::json::{Value, parse};
use gx_front::lower::ability;
use gx_ir::effect::{Players, Target, TargetKind};
use gx_ir::filter::Filter;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

#[test]
fn draw_union_you_and_target_opponent_lowers_and_compiles() {
    let body = json(
        r#"{"instructions":[
            {"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Draw","args":{
                "amount":{"kind":"Constant","args":3},
                "players":{"kind":"Union","args":[
                    {"kind":"One","args":{"kind":"AbilityController"}},
                    {"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}
                ]}
            }}}}
        ]}"#,
    );
    let targets = vec![Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::Opponents,
    }];
    let b = ability::body(Some(&body), targets).expect("PlayerSet::Union draw lowers");
    let c = compile(&b, &Subtypes::default()).expect("PlayerSet::Union draw compiles");
    assert!(c.library, "draw union touches libraries (CR 605.1a)");
    let want = assemble_text(
        "FOR_EACH_SEAT r1, #0, #8\n\
         EQ r2, r1, ctx.controller\n\
         JUMP_IF r2, #6\n\
         EQ r2, r1, r0\n\
         JUMP_IF r2, #6\n\
         JUMP #7\n\
         DRAW r1, #3\n\
         NEXT #0\n\
         RET",
    )
    .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

#[test]
fn draw_union_you_and_any_target_player_deduplicates_self() {
    let body = json(
        r#"{"instructions":[
            {"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"Draw","args":{
                "amount":{"kind":"Constant","args":2},
                "players":{"kind":"Union","args":[
                    {"kind":"One","args":{"kind":"AbilityController"}},
                    {"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}
                ]}
            }}}}
        ]}"#,
    );
    let targets = vec![Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::All,
    }];
    let b = ability::body(Some(&body), targets).expect("PlayerSet::Union draw lowers");
    let c = compile(&b, &Subtypes::default()).expect("PlayerSet::Union draw compiles");
    assert!(c.library);
    let want = assemble_text(
        "FOR_EACH_SEAT r1, #0, #8\n\
         EQ r2, r1, ctx.controller\n\
         JUMP_IF r2, #6\n\
         EQ r2, r1, r0\n\
         JUMP_IF r2, #6\n\
         JUMP #7\n\
         DRAW r1, #2\n\
         NEXT #0\n\
         RET",
    )
    .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

#[test]
fn draw_and_mill_union_dynamic_count_evaluates_once_before_loop() {
    let targets = vec![Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::Opponents,
    }];
    for (kind, zone, op_name) in [("Draw", "Hand", "DRAW"), ("Mill", "Graveyard", "MILL")] {
        let raw = format!(
            r#"{{"instructions":[
                {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"{kind}","args":{{
                    "amount":{{"kind":"CountObjects","args":{{"kind":"Zone","args":{{
                        "scope":{{"Players":{{"zone":"{zone}","players":{{"kind":"One","args":{{"kind":"AbilityController"}}}}}}}},
                        "kind":"Card",
                        "filter":{{"kind":"Any"}}
                    }}}}}},
                    "players":{{"kind":"Union","args":[
                        {{"kind":"One","args":{{"kind":"AbilityController"}}}},
                        {{"kind":"One","args":{{"kind":"Target","args":{{"index":0,"slot":0}}}}}}
                    ]}}
                }}}}}}}}
            ]}}"#
        );
        let body = json(&raw);
        let b = ability::body(Some(&body), targets.clone()).expect("dynamic union lowers");
        let c = compile(&b, &Subtypes::default()).expect("dynamic union compiles");
        assert!(c.library, "{kind} union touches libraries");
        // The loop from op `at`, its seat in `r` and its test in the register after.
        let walk = |at: usize, r: u8| {
            let (k, act, next) = (r + 1, at + 6, at + 7);
            format!(
                "FOR_EACH_SEAT r{r}, #0, #{}\n\
                 EQ r{k}, r{r}, ctx.controller\n\
                 JUMP_IF r{k}, #{act}\n\
                 EQ r{k}, r{r}, r0\n\
                 JUMP_IF r{k}, #{act}\n\
                 JUMP #{next}\n\
                 {op_name} r{r}, r1\n\
                 NEXT #{at}\n",
                at + 8
            )
        };
        let expected = match kind {
            // CR 101.4: they mill at once, up to the 80 cards for each that a batch holds.
            "Mill" => format!(
                "COUNT r1, #0\nLE r2, r1, #80\nJUMP_IF_NOT r2, #14\nBATCH_OPEN\n{}BATCH_CLOSE\n\
                 JUMP #22\n{}RET",
                walk(4, 3),
                walk(14, 3)
            ),
            _ => format!("COUNT r1, #0\n{}RET", walk(1, 2)),
        };
        let want = assemble_text(&expected).expect("expected ops assemble");
        assert_eq!(
            format!("{:?}", c.ops),
            format!("{want:?}"),
            "{kind}: COUNT must run once before FOR_EACH_SEAT"
        );
    }
}

#[test]
fn gain_life_union_batches_simultaneously() {
    let body = json(
        r#"{"instructions":[
            {"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"GainLife","args":{
                "amount":{"kind":"Constant","args":4},
                "players":{"kind":"Union","args":[
                    {"kind":"One","args":{"kind":"AbilityController"}},
                    {"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}
                ]}
            }}}}
        ]}"#,
    );
    let targets = vec![Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::Opponents,
    }];
    let b = ability::body(Some(&body), targets).expect("PlayerSet::Union gain life lowers");
    let c = compile(&b, &Subtypes::default()).expect("PlayerSet::Union gain life compiles");
    let want = assemble_text(
        "BATCH_OPEN\nGAIN_LIFE ctx.controller, #4\nGAIN_LIFE r0, #4\nBATCH_CLOSE\nRET",
    )
    .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

#[test]
fn recipients_union_multi_and_single_player_refuses() {
    let targets = vec![Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::All,
    }];
    let opp_and_target = json(
        r#"{"instructions":[
            {"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"DealDamage","args":{
                "source":{"kind":"Source"},
                "amount":{"kind":"Constant","args":2},
                "recipients":{"kind":"Union","args":[
                    {"kind":"Players","args":{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}},
                    {"kind":"Players","args":{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}}
                ]}
            }}}}
        ]}"#,
    );
    assert_eq!(
        ability::body(Some(&opp_and_target), targets.clone()),
        Err("shape:player set union".into())
    );

    let all_and_you = json(
        r#"{"instructions":[
            {"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"DealDamage","args":{
                "source":{"kind":"Source"},
                "amount":{"kind":"Constant","args":2},
                "recipients":{"kind":"Union","args":[
                    {"kind":"Players","args":{"kind":"All"}},
                    {"kind":"Players","args":{"kind":"One","args":{"kind":"AbilityController"}}}
                ]}
            }}}}
        ]}"#,
    );
    assert_eq!(
        ability::body(Some(&all_and_you), targets.clone()),
        Err("shape:player set union".into())
    );

    // Guard: two single-player arms and single multi-player + objects still lower and compile.
    let two_ones = json(
        r#"{"instructions":[
            {"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"DealDamage","args":{
                "source":{"kind":"Source"},
                "amount":{"kind":"Constant","args":2},
                "recipients":{"kind":"Union","args":[
                    {"kind":"Players","args":{"kind":"One","args":{"kind":"AbilityController"}}},
                    {"kind":"Players","args":{"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}}
                ]}
            }}}}
        ]}"#,
    );
    let b = ability::body(Some(&two_ones), targets).expect("single-player union lowers");
    compile(&b, &Subtypes::default()).expect("single-player union compiles");

    let objs_and_all = json(
        r#"{"instructions":[
            {"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"DealDamage","args":{
                "source":{"kind":"Source"},
                "amount":{"kind":"Constant","args":2},
                "recipients":{"kind":"Union","args":[
                    {"kind":"Objects","args":{"kind":"Zone","args":{
                        "scope":{"Shared":"Battlefield"},
                        "kind":"Permanent",
                        "filter":{"kind":"CardType","args":"Creature"}
                    }}},
                    {"kind":"Players","args":{"kind":"All"}}
                ]}
            }}}}
        ]}"#,
    );
    let b = ability::body(Some(&objs_and_all), Vec::new()).expect("objects + All players lowers");
    compile(&b, &Subtypes::default()).expect("objects + All players compiles");
}

/// A damage union of a target arm and a player-set arm, in arm order.
fn target_and_players(players: &str, target_first: bool) -> Value {
    let target = r#"{"kind":"Target","args":{"index":0,"slot":0}}"#;
    let seats = format!(r#"{{"kind":"Players","args":{players}}}"#);
    let arms = if target_first {
        format!("{target},{seats}")
    } else {
        format!("{seats},{target}")
    };
    json(&format!(
        r#"{{"instructions":[
            {{"kind":"Effect","args":{{"result":4294967295,"operation":{{"kind":"DealDamage","args":{{
                "source":{{"kind":"Source"}},
                "amount":{{"kind":"Constant","args":2}},
                "recipients":{{"kind":"Union","args":[{arms}]}}
            }}}}}}}}
        ]}}"#
    ))
}

/// CR 608.2f: "deals 2 damage to any target and each opponent" could deal
/// damage to a targeted opponent twice; a multi-seat arm beside a target arm
/// that may name a player is refused. A target arm that cannot name a player
/// ("target creature and each opponent") still compiles.
#[test]
fn any_target_and_each_opponent_refuses() {
    let opponents = r#"{"kind":"OpponentsOf","args":{"kind":"AbilityController"}}"#;
    for (kind, target_first) in [
        (TargetKind::Any, true),
        (TargetKind::Any, false),
        (TargetKind::Player, true),
    ] {
        let targets = vec![Target {
            kind,
            filter: Filter::Any,
            players: Players::All,
        }];
        let body = target_and_players(opponents, target_first);
        let b = ability::body(Some(&body), targets).expect("target + opponents union lowers");
        match compile(&b, &Subtypes::default()) {
            Err(e) => assert_eq!(e, "compile:player set union", "{kind:?}"),
            Ok(_) => panic!("{kind:?} target + each opponent compiled"),
        }
    }
    let targets = vec![Target {
        kind: TargetKind::Object(gx_ir::filter::Zone::Battlefield),
        filter: Filter::Any,
        players: Players::All,
    }];
    let body = target_and_players(opponents, true);
    let b = ability::body(Some(&body), targets).expect("creature + opponents union lowers");
    compile(&b, &Subtypes::default()).expect("target creature + each opponent compiles");
}

/// CR 608.2f: "target player and you" with the target being you deals
/// damage once: whichever arm comes second skips its op when the two name
/// the same seat. One jump: a dead register (an illegal target, CR 608.2b)
/// takes no `JUMP_IF`, so the later arm still acts.
#[test]
fn player_target_and_you_skip_each_other() {
    let you = r#"{"kind":"One","args":{"kind":"AbilityController"}}"#;
    let targets = vec![Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::All,
    }];
    let cases = [
        (
            true,
            "BATCH_OPEN\n\
             DEAL_DAMAGE ctx.self, r0, #2\n\
             EQ r1, ctx.controller, r0\n\
             JUMP_IF r1, #5\n\
             DEAL_DAMAGE ctx.self, ctx.controller, #2\n\
             BATCH_CLOSE\n\
             RET",
        ),
        (
            false,
            "BATCH_OPEN\n\
             DEAL_DAMAGE ctx.self, ctx.controller, #2\n\
             EQ r1, r0, ctx.controller\n\
             JUMP_IF r1, #5\n\
             DEAL_DAMAGE ctx.self, r0, #2\n\
             BATCH_CLOSE\n\
             RET",
        ),
    ];
    for (target_first, text) in cases {
        let body = target_and_players(you, target_first);
        let b = ability::body(Some(&body), targets.clone()).expect("target + you union lowers");
        let c = compile(&b, &Subtypes::default()).expect("target + you union compiles");
        let want = assemble_text(text).expect("expected ops assemble");
        assert_eq!(
            format!("{:?}", c.ops),
            format!("{want:?}"),
            "target first: {target_first}"
        );
    }
}

/// Wraps `arms` in the IR simultaneous union-batch sentinel (CR 608.2f).
fn union_batch(arms: Vec<gx_ir::effect::Effect>) -> gx_ir::effect::Effect {
    gx_ir::effect::Effect::If {
        cond: gx_ir::flow::Cond::OnEvent(Box::new(gx_ir::flow::Cond::All(Vec::new()))),
        then: arms,
        otherwise: Vec::new(),
    }
}

/// CR 608.2f: every overlapping multi-seat player union (non-damage life,
/// discard, sacrifice, single+multi damage, multi+multi damage, nested union
/// batch, and `DamageFrom`) refuses with `compile:player set union`.
#[test]
fn generalized_player_set_unions_refuse() {
    use gx_ir::discard::Discard;
    use gx_ir::effect::{Body, Effect, Recipient};
    use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
    use gx_ir::value::Value as IrValue;

    let player_target = Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::All,
    };
    let creature_target = Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Any,
        players: Players::All,
    };
    let you = PlayerSet::One(PlayerRef::You);
    let target0 = PlayerSet::One(PlayerRef::Target(0));
    let opp = PlayerSet::Opponents(PlayerRef::You);
    let all = PlayerSet::All;
    let two = IrValue::Fixed(2);
    let bf_any = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::Any,
    };

    let cases: [(&str, Vec<Target>, Effect); 9] = [
        (
            "lose life: you + all",
            Vec::new(),
            union_batch(vec![
                Effect::LoseLife(you, two.clone()),
                Effect::LoseLife(all, two.clone()),
            ]),
        ),
        (
            "gain life: target player + opponents",
            vec![player_target.clone()],
            union_batch(vec![
                Effect::GainLife(target0, two.clone()),
                Effect::GainLife(opp, two.clone()),
            ]),
        ),
        (
            "lose life: all + opponents",
            Vec::new(),
            union_batch(vec![
                Effect::LoseLife(all, two.clone()),
                Effect::LoseLife(opp, two.clone()),
            ]),
        ),
        (
            "discard: you + all",
            Vec::new(),
            union_batch(vec![
                Effect::Discard(Box::new(Discard::Cards {
                    players: you,
                    count: two.clone(),
                    random: false,
                })),
                Effect::Discard(Box::new(Discard::Cards {
                    players: all,
                    count: two.clone(),
                    random: false,
                })),
            ]),
        ),
        (
            "sacrifice: you + all",
            Vec::new(),
            union_batch(vec![
                Effect::Sacrifice {
                    players: you,
                    set: bf_any.clone(),
                    one: false,
                },
                Effect::Sacrifice {
                    players: all,
                    set: bf_any,
                    one: false,
                },
            ]),
        ),
        (
            "damage: Players(One(You)) + Players(All)",
            Vec::new(),
            union_batch(vec![
                Effect::Damage {
                    to: Recipient::Players(you),
                    amount: two.clone(),
                },
                Effect::Damage {
                    to: Recipient::Players(all),
                    amount: two.clone(),
                },
            ]),
        ),
        (
            "damage: Players(All) + Players(Opponents(You))",
            Vec::new(),
            union_batch(vec![
                Effect::Damage {
                    to: Recipient::Players(all),
                    amount: two.clone(),
                },
                Effect::Damage {
                    to: Recipient::Players(opp),
                    amount: two.clone(),
                },
            ]),
        ),
        (
            "nested union batch: target player + Players(All)",
            vec![player_target.clone()],
            union_batch(vec![union_batch(vec![
                Effect::Damage {
                    to: Recipient::Target(0),
                    amount: two.clone(),
                },
                Effect::Damage {
                    to: Recipient::Players(all),
                    amount: two.clone(),
                },
            ])]),
        ),
        (
            "DamageFrom: target player + Players(All)",
            vec![player_target, creature_target],
            union_batch(vec![
                Effect::DamageFrom {
                    source: ObjRef::Target(1),
                    to: Recipient::Target(0),
                    amount: two.clone(),
                },
                Effect::DamageFrom {
                    source: ObjRef::Target(1),
                    to: Recipient::Players(all),
                    amount: two,
                },
            ]),
        ),
    ];

    for (label, targets, eff) in cases {
        let body = Body {
            targets,
            effects: vec![eff],
            ..Default::default()
        };
        assert_eq!(
            compile(&body, &Subtypes::default()).unwrap_err(),
            "compile:player set union",
            "{label}"
        );
    }
}

/// CR 111.2, 608.2f: "you and target opponent each create a token" is two creations in one
/// batch. "You and target player" may name one player twice, who would create two: refused.
#[test]
fn tokens_for_you_and_a_target_need_two_players() {
    let body = json(
        r#"{"instructions":[
            {"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"CreateTokens","args":{
                "entry":{},
                "players":{"kind":"Union","args":[
                    {"kind":"One","args":{"kind":"AbilityController"}},
                    {"kind":"One","args":{"kind":"Target","args":{"index":0,"slot":0}}}
                ]},
                "tokens":[{"amount":{"kind":"Constant","args":1},"recipe":{"Defined":{
                    "card_types":["Creature"],"colors":["Red"],"name":"FromSubtypes",
                    "power_toughness":[{"kind":"Constant","args":1},{"kind":"Constant","args":1}],
                    "subtypes":["Warrior"]}},"words":"CreatingEffect"}]
            }}}}
        ]}"#,
    );
    let made = |players| {
        let targets = vec![Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players,
        }];
        let b = ability::body(Some(&body), targets).expect("the union lowers");
        compile(&b, &Subtypes::default()).map(|c| format!("{:?}", c.ops))
    };
    let want = assemble_text(
        "BATCH_OPEN\n\
         CREATE_TOKEN r1, #0, ctx.controller\n\
         CREATE_TOKEN r1, #1, r0\n\
         BATCH_CLOSE\n\
         RET",
    )
    .expect("expected ops assemble");
    assert_eq!(made(Players::Opponents), Ok(format!("{want:?}")));
    assert_eq!(
        made(Players::All),
        Err("compile:player set union".to_owned())
    );
}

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
        let expected = format!(
            "COUNT r1, #0\n\
             FOR_EACH_SEAT r2, #0, #9\n\
             EQ r3, r2, ctx.controller\n\
             JUMP_IF r3, #7\n\
             EQ r3, r2, r0\n\
             JUMP_IF r3, #7\n\
             JUMP #8\n\
             {op_name} r2, r1\n\
             NEXT #1\n\
             RET"
        );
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

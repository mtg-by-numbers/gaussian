//! Lowering and compilation for `PlayerSet::Union` in effects (CR 102.3, 121.2, 608.2f).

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
    let want =
        assemble_text("DRAW ctx.controller, #3\nDRAW r0, #3\nRET").expect("expected ops assemble");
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
    let want = assemble_text(
        "DRAW ctx.controller, #2\nEQ r1, r0, ctx.controller\nJUMP_IF r1, #4\nDRAW r0, #2\nRET",
    )
    .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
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

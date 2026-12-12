//! Compiling `Effect::CreateTokensAttacking` (CR 508.4, 111.1): collected into
//! `s0`, then per token `ENTER_ATTACKING` and, for the choice, `RESELECT`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::PlayerRef;
use gx_ir::players::{ForEach, Seats};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;

fn made(count: i32) -> Box<CreateTokens> {
    Box::new(CreateTokens {
        count: Value::Fixed(count),
        who: PlayerRef::You,
        face: TokenFace::default(),
    })
}

fn body(effects: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects,
        ..Default::default()
    }
}

fn ops(effects: Vec<Effect>) -> String {
    let got = routine::compile(&body(effects), &Subtypes::default()).expect("compiles");
    format!("{:?}", got.ops)
}

fn assert_ops(effects: Vec<Effect>, text: &str) {
    let want = assemble_text(text).expect("expected text assembles");
    assert_eq!(ops(effects), format!("{want:?}"));
}

fn each_opponent(body: Vec<Effect>) -> Effect {
    Effect::ForEachPlayer(Box::new(ForEach {
        binding: 0,
        seats: Seats::Opponents,
        body,
    }))
}

/// "Create a token tapped and attacking": collect the batch, then per token the
/// source's attack target (dead when it attacks nothing), `ENTER_ATTACKING` at
/// it, again at the first live opponent (a no-op once attacking), and the
/// controller's `RESELECT`.
#[test]
fn a_token_attacking_by_the_controllers_choice() {
    let one = Effect::CreateTokensAttacking(made(1), true, None);
    assert_ops(
        vec![one],
        "COLLECT_NEXT s0\n\
         CREATE_TOKEN r0, #0, ctx.controller\n\
         LOAD r0, #255\n\
         FOR_EACH_SEAT r1, #1, #8\n\
         EQ r2, r0, #255\n\
         JUMP_IF_NOT r2, #7\n\
         LOAD r0, r1\n\
         NEXT #3\n\
         FOR_EACH_IN r1, s0, #14\n\
         GET r2, ctx.self, #14\n\
         ENTER_ATTACKING r1, r2\n\
         ENTER_ATTACKING r1, r0\n\
         RESELECT r1\n\
         NEXT #8\n\
         RET",
    );
}

/// "For each opponent, create a token attacking that player": inside the loop
/// the token's seat is the loop's register, never asked.
#[test]
fn a_token_attacking_the_loops_player() {
    let at = Effect::CreateTokensAttacking(made(1), true, Some(PlayerRef::Bound(0)));
    assert_ops(
        vec![each_opponent(vec![at])],
        "FOR_EACH_SEAT r0, #1, #7\n\
         COLLECT_NEXT s0\n\
         CREATE_TOKEN r1, #0, ctx.controller\n\
         FOR_EACH_IN r1, s0, #6\n\
         ENTER_ATTACKING r1, r0\n\
         NEXT #3\n\
         NEXT #0\n\
         RET",
    );
}

/// The token is not there until a batch closes, so it cannot enter attacking
/// inside one.
#[test]
fn inside_another_batch_it_refuses() {
    let at = Effect::CreateTokensAttacking(made(1), true, Some(PlayerRef::Bound(0)));
    let both = each_opponent(vec![Effect::CreateTokens(made(1)), at]);
    let err = routine::compile(&body(vec![both]), &Subtypes::default()).unwrap_err();
    assert_eq!(err, "engine:token attacking in a batch");
}

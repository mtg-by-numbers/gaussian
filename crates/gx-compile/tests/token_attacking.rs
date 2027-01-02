//! Compiling `EnterState::Attacking` (CR 508.4, 111.1): collected into
//! `s0`, then per token `ENTER_ATTACKING` and, for the choice, `RESELECT`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::PlayerRef;
use gx_ir::players::{ForEach, Seats};
use gx_ir::tokens::{CreateTokens, EnterState, TokenFace, TokensEnter};
use gx_ir::value::Value;

fn made(count: i32) -> Box<CreateTokens> {
    Box::new(CreateTokens {
        count: Value::Fixed(count),
        who: PlayerRef::You,
        face: TokenFace::default(),
    })
}

/// One tapped token that enters in `state`.
fn entering(state: EnterState) -> Effect {
    let mut one = made(1);
    one.face.tapped = true;
    let make = Effect::CreateTokens(one);
    Effect::TokensEnter(Box::new(TokensEnter { make, state }))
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

/// "Create a token tapped and attacking": collect the batch, which attacks as it enters
/// (`gx_prog::op::next_attack`, CR 611.3c), then per token the
/// source's attack target (dead when it attacks nothing), `ENTER_ATTACKING` at
/// it, again at the first live opponent and at the ability's controller (each
/// a no-op once attacking; the last is for a token an opponent controls), and
/// the token's controller's `RESELECT`.
#[test]
fn a_token_attacking_by_the_controllers_choice() {
    let one = entering(EnterState::Attacking(None));
    assert_ops(
        vec![one],
        "COLLECT_NEXT s0\n\
         GET r0, ctx.self, #14\n\
         ENTER_ATTACKING ctx.self, r0, #3\n\
         CREATE_TOKEN r0, #0, ctx.controller\n\
         ENTER_ATTACKING ctx.self, ctx.self, #4\n\
         LOAD r0, #255\n\
         FOR_EACH_SEAT r1, #1, #11\n\
         EQ r2, r0, #255\n\
         JUMP_IF_NOT r2, #10\n\
         LOAD r0, r1\n\
         NEXT #6\n\
         FOR_EACH_IN r1, s0, #18\n\
         GET r2, ctx.self, #14\n\
         ENTER_ATTACKING r1, r2\n\
         ENTER_ATTACKING r1, r0\n\
         ENTER_ATTACKING r1, ctx.controller\n\
         RESELECT r1, #256\n\
         NEXT #11\n\
         RET",
    );
}

/// "For each opponent, create a token attacking that player": every seat's
/// token is made in one batch (the seats pushed on a base-16 list, one digit
/// popped for each creation), then each token enters attacking the seat of the
/// same digit, never asked.
fn each_opponent_tail(enter: &str) -> String {
    format!(
        "COLLECT_NEXT s0\nLOAD r0, #0\nFOR_EACH_SEAT r1, #1, #7\nMUL r0, r0, #16\n\
         ADD r2, r1, #1\nADD r0, r0, r2\nNEXT #2\nBATCH_OPEN\nLOAD r4, r0\n\
         JUMP_IF_NOT r4, #18\nDIV r3, r4, #16\nMUL r2, r3, #16\nSUB r2, r4, r2\n\
         LOAD r4, r3\nSUB r3, r2, #1\nENTER_ATTACKING ctx.self, r3, #1\n\
         CREATE_TOKEN r5, #0, ctx.controller\nJUMP #9\nBATCH_CLOSE\n\
         ENTER_ATTACKING ctx.self, ctx.self, #4\n\
         LOAD r4, r0\nFOR_EACH_IN r6, s0, #{}\nDIV r3, r4, #16\nMUL r2, r3, #16\n\
         SUB r2, r4, r2\nLOAD r4, r3\nSUB r2, r2, #1\n{enter}NEXT #21\nRET",
        28 + enter.matches('\n').count()
    )
}

#[test]
fn a_token_attacking_the_loops_player() {
    let at = entering(EnterState::Attacking(Some(PlayerRef::Bound(0))));
    assert_ops(
        vec![each_opponent(vec![at])],
        &each_opponent_tail("ENTER_ATTACKING r6, r2\n"),
    );
}

/// "... that player or a planeswalker they control": the same, then the
/// controller's `RESELECT` of the player it attacks alone.
#[test]
fn a_token_attacking_the_loops_player_or_a_planeswalker() {
    let at = entering(EnterState::AttackingOrWalker(PlayerRef::Bound(0)));
    assert_ops(
        vec![each_opponent(vec![at])],
        &each_opponent_tail("ENTER_ATTACKING r6, r2\nRESELECT r6, #512\n"),
    );
}

/// The token is not there until a batch closes, so it cannot enter attacking
/// inside one.
#[test]
fn inside_another_batch_it_refuses() {
    let at = entering(EnterState::Attacking(Some(PlayerRef::Bound(0))));
    let both = each_opponent(vec![Effect::CreateTokens(made(1)), at]);
    let err = routine::compile(&body(vec![both]), &Subtypes::default()).unwrap_err();
    assert_eq!(err, "engine:token attacking in a batch");
}

#[test]
fn token_copy_and_card_put_attacking_collect_and_reselect() {
    use gx_ir::{effect::Counter, filter::{ObjRef, ObjSet}, library::{Chosen, Library}, tokens::{CopyExcept, CopyTokens}};
    let tail = |b: u16| format!(
        "LOAD r0, #255\nFOR_EACH_SEAT r1, #1, #{}\nEQ r2, r0, #255\nJUMP_IF_NOT r2, #{}\n\
         LOAD r0, r1\nNEXT #{}\nFOR_EACH_IN r1, s0, #{}\nGET r2, ctx.self, #14\n\
         ENTER_ATTACKING r1, r2\nENTER_ATTACKING r1, r0\nENTER_ATTACKING r1, ctx.controller\n\
         RESELECT r1, #256\nNEXT #{}\nRET",
        b + 6, b + 5, b + 1, b + 13, b + 6
    );
    let copy = Effect::TokensEnter(Box::new(TokensEnter { make: Effect::CreateTokenCopies(Box::new(CopyTokens {
        count: Value::Fixed(1), who: PlayerRef::You, of: ObjRef::Source, except: CopyExcept::default(), tapped: true,
    })), state: EnterState::Attacking(None) }));
    assert_ops(vec![copy], &format!("COLLECT_NEXT s0\nGET r0, ctx.self, #14\nENTER_ATTACKING ctx.self, r0, #3\nCREATE_TOKEN_COPY_TAPPED r0, ctx.self, ctx.controller\nENTER_ATTACKING ctx.self, ctx.self, #4\n{}", tail(5)));
    let put = Effect::Library(Box::new(Library::PutAttacking {
        from: Chosen::Set(ObjSet::One(ObjRef::Source)), controller: PlayerRef::You,
        tapped: true, counters: Some((Counter::PlusOne, Value::Fixed(1))), at: None, walker: false,
    }));
    assert_ops(vec![put], &format!(
        "COLLECT_NEXT s0\nGET r0, ctx.self, #14\nENTER_ATTACKING ctx.self, r0, #3\nLOAD r0, ctx.self\nBATCH_OPEN\nPUT_ONTO_BATTLEFIELD r0, ctx.controller, #1\nADD_COUNTERS r0, #257, #1\nBATCH_CLOSE\nENTER_ATTACKING ctx.self, ctx.self, #4\n{}", tail(9)
    ));
}

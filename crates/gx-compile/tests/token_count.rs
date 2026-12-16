//! Computed token counts (`gx_compile::routine::tokens`, CR 107.1, 107.1b,
//! 111.1, 701.7a): `CreateTokens` with a `Value::Count` or `Value::Expr`
//! computes the count before `BATCH_OPEN` and loops `CREATE_TOKEN` while the
//! remaining count is positive (`LE` guard clamps negative amounts at 0).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;

fn token_face() -> TokenFace {
    TokenFace {
        types: vec![CardType::Creature],
        subtypes: vec!["Soldier".into()],
        pt: Some((1, 1)),
        ..TokenFace::default()
    }
}

fn creatures_you_control() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
    }
}

fn make_tokens(count: Value) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::CreateTokens(Box::new(CreateTokens {
            count,
            who: PlayerRef::You,
            face: token_face(),
        }))],
        ..Default::default()
    }
}

fn compile_tokens(count: Value) -> gx_compile::routine::Compiled {
    compile(&make_tokens(count), &Subtypes::default()).expect("token count compiles")
}

#[test]
fn token_count_from_object_count_compiles_with_countdown_loop() {
    let c = compile_tokens(Value::Count(Box::new(creatures_you_control())));
    let want = assemble_text(
        "COUNT r0, #0\n\
         BATCH_OPEN\n\
         LOAD r2, r0\n\
         LE r3, r2, #0\n\
         JUMP_IF r3, #8\n\
         CREATE_TOKEN r1, #0, ctx.controller\n\
         SUB r2, r2, #1\n\
         JUMP #3\n\
         BATCH_CLOSE\n\
         RET",
    )
    .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

#[test]
fn token_count_from_arithmetic_expr_compiles() {
    let twice = Value::Expr(Box::new(Expr::Mul(
        Value::Fixed(2),
        Value::Count(Box::new(creatures_you_control())),
    )));
    let c = compile_tokens(twice);
    let want = assemble_text(
        "COUNT r0, #0\n\
         MUL r1, #2, r0\n\
         BATCH_OPEN\n\
         LOAD r3, r1\n\
         LE r4, r3, #0\n\
         JUMP_IF r4, #9\n\
         CREATE_TOKEN r2, #0, ctx.controller\n\
         SUB r3, r3, #1\n\
         JUMP #4\n\
         BATCH_CLOSE\n\
         RET",
    )
    .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));

    let life = Value::Expr(Box::new(Expr::Life(PlayerRef::You)));
    let _ = compile_tokens(life);

    let opps = Value::Expr(Box::new(Expr::Players(PlayerSet::Opponents(
        PlayerRef::You,
    ))));
    let _ = compile_tokens(opps);
}

#[test]
fn fixed_and_x_token_counts_still_compile() {
    let zero = compile_tokens(Value::Fixed(0));
    let want0 = assemble_text("RET").expect("assembles");
    assert_eq!(format!("{:?}", zero.ops), format!("{want0:?}"));

    let one = compile_tokens(Value::Fixed(1));
    let want1 = assemble_text("CREATE_TOKEN r0, #0, ctx.controller\nRET").expect("assembles");
    assert_eq!(format!("{:?}", one.ops), format!("{want1:?}"));

    let three = compile_tokens(Value::Fixed(3));
    let want3 = assemble_text(
        "BATCH_OPEN\n\
         CREATE_TOKEN r0, #0, ctx.controller\n\
         CREATE_TOKEN r0, #0, ctx.controller\n\
         CREATE_TOKEN r0, #0, ctx.controller\n\
         BATCH_CLOSE\n\
         RET",
    )
    .expect("assembles");
    assert_eq!(format!("{:?}", three.ops), format!("{want3:?}"));

    let x = compile_tokens(Value::X);
    assert!(x.x);
}

#[test]
fn full_card_with_counted_tokens_compiles_via_layout() {
    let spell = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(make_tokens(Value::Count(Box::new(
            creatures_you_control(),
        ))))],
        ..Card::default()
    };
    let row = layout::compile(&spell, &Subtypes::default()).expect("spell compiles");
    assert_eq!(row.tokens.spell.len(), 1);
}

fn make_sized(count: Value) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::CreateTokensSized(
            Box::new(CreateTokens {
                count,
                who: PlayerRef::You,
                face: token_face(),
            }),
            (Value::Fixed(3), Value::Fixed(3)),
        )],
        ..Default::default()
    }
}

#[test]
fn sized_tokens_of_a_fixed_count_repeat_the_one_size_in_a_batch() {
    let c = compile(&make_sized(Value::Fixed(2)), &Subtypes::default()).expect("compiles");
    let want = assemble_text(
        "LOAD r0, #3\n\
         BATCH_OPEN\n\
         CREATE_TOKEN_SIZED #1, #0, ctx.controller\n\
         CREATE_TOKEN_SIZED #1, #0, ctx.controller\n\
         BATCH_CLOSE\n\
         RET",
    )
    .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

#[test]
fn sized_tokens_of_a_counted_number_loop_over_the_one_size() {
    let count = Value::Count(Box::new(creatures_you_control()));
    let c = compile(&make_sized(count), &Subtypes::default()).expect("compiles");
    let want = assemble_text(
        "LOAD r0, #3\n\
         COUNT r2, #0\n\
         BATCH_OPEN\n\
         LOAD r3, r2\n\
         LE r4, r3, #0\n\
         JUMP_IF r4, #9\n\
         CREATE_TOKEN_SIZED #1, #0, ctx.controller\n\
         SUB r3, r3, #1\n\
         JUMP #4\n\
         BATCH_CLOSE\n\
         RET",
    )
    .expect("expected ops assemble");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

//! The players family's routines (`gx_compile::routine::players`): the bound
//! player of a for-each-player instruction reads the loop's register in any
//! effect that names a player, not only the ones the loop rewrites (CR 608.2c,
//! 101.4).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::compile;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::PlayerRef;
use gx_ir::players::{ForEach, Seats};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value;
use gx_prog::op::{Arg, Instr, Opcode};

fn each(body: Vec<Effect>) -> Body {
    Body {
        targets: Vec::new(),
        effects: vec![Effect::ForEachPlayer(Box::new(ForEach {
            binding: 3,
            seats: Seats::Opponents,
            body,
        }))],
        ..Default::default()
    }
}

fn token(who: PlayerRef) -> Effect {
    Effect::CreateTokens(Box::new(CreateTokens {
        count: Value::Fixed(1),
        who,
        face: TokenFace::default(),
    }))
}

/// "Each opponent creates a token": the bound player is the loop's register,
/// and the token op names it as its player.
#[test]
fn a_bound_player_in_a_token_effect_reads_the_loop_register() {
    let c = compile(
        &each(vec![token(PlayerRef::Bound(3))]),
        &Subtypes::default(),
    )
    .expect("compiles");
    let o: Vec<Instr> = c.ops.iter().map(|o| Instr::decode(*o).unwrap()).collect();
    let seat = o.iter().find(|i| i.op == Opcode::ForEachSeat).unwrap();
    let make = o.iter().find(|i| i.op == Opcode::CreateToken).unwrap();
    assert_eq!(
        make.args[2], seat.args[0],
        "the token's player is the loop seat"
    );
    assert!(matches!(make.args[2], Arg::Reg(_)));
}

/// A binding no loop names stays refused, and one loop's binding does not
/// leak past its body.
#[test]
fn an_unbound_player_refuses() {
    let b = Body {
        targets: Vec::new(),
        effects: vec![token(PlayerRef::Bound(3))],
        ..Default::default()
    };
    assert_eq!(
        compile(&b, &Subtypes::default()).err().as_deref(),
        Some("engine:players")
    );
    let mut v = each(vec![]).effects;
    v.push(token(PlayerRef::Bound(3)));
    let b = Body {
        targets: Vec::new(),
        effects: v,
        ..Default::default()
    };
    assert_eq!(
        compile(&b, &Subtypes::default()).err().as_deref(),
        Some("engine:players")
    );
}

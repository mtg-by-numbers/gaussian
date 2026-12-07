//! `Effect::Unpreventable` compiles to the unpreventable damage op (CR 615.12).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::effect::{Body, Effect, Recipient};
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::value::Value;

fn compile(effects: Vec<Effect>) -> Result<routine::Compiled, String> {
    routine::compile(
        &Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
        &Subtypes::default(),
    )
}

fn damage() -> Effect {
    Effect::Damage {
        to: Recipient::Players(PlayerSet::One(PlayerRef::You)),
        amount: Value::Fixed(3),
    }
}

fn codes(c: &routine::Compiled) -> Vec<u16> {
    c.ops.iter().map(|o| o.code()).collect()
}

/// The wrapped damage is the same op sequence with the damage op swapped for
/// `DEAL_DAMAGE_UNPREVENTABLE` (0x7D).
#[test]
fn wrapped_damage_emits_the_unpreventable_op() {
    let plain = codes(&compile(vec![damage()]).expect("plain damage compiles"));
    let wrapped =
        codes(&compile(vec![Effect::Unpreventable(Box::new(damage()))]).expect("compiles"));
    assert_eq!(plain.len(), wrapped.len());
    let differ: Vec<_> = plain.iter().zip(&wrapped).filter(|(a, b)| a != b).collect();
    assert_eq!(differ.len(), 1, "one op differs: {plain:?} vs {wrapped:?}");
    assert_eq!(*differ[0].1, 0x7D);
}

/// Only a damage effect has an unpreventable form; anything else is refused
/// by name.
#[test]
fn a_wrapped_non_damage_effect_is_refused() {
    let e = Effect::Unpreventable(Box::new(Effect::Draw(
        PlayerSet::One(PlayerRef::You),
        Value::Fixed(1),
    )));
    assert_eq!(
        compile(vec![e]).err().as_deref(),
        Some("compile:unpreventable effect")
    );
}

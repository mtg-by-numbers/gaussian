//! The identity life cost's lowering (CR 903.4, 903.4f, 118.3): the activated
//! cost of "{3}, {T}, pay life equal to the number of colours in your
//! commanders' colour identity" lowers its `PlayerNumber`
//! `CommanderColorIdentity` of the ability's controller to the number of
//! colours in that identity; any other player keeps today's refusal. The
//! arith family edits this file alone.
//!
//! The JSON literals are invented samples, never card text.

gx_alloc::install!();

use gx_front::json::{Value, parse};
use gx_front::lower::{ability, arith, families};
use gx_ir::arith::Expr;
use gx_ir::cost::CostPart;
use gx_ir::filter::PlayerRef;
use gx_ir::value::Value as Num;

fn json(s: &str) -> Value {
    parse(s.as_bytes()).expect("sample JSON parses")
}

fn refusal<T>(r: Result<T, String>) -> String {
    r.err().unwrap_or_default()
}

/// The ability's controller, as the release writes it.
const YOU: &str = r#"{"kind":"AbilityController"}"#;

/// A target player (`PlayerRef::Target`), which this family does not take.
const A_TARGET: &str = r#"{"kind":"Target","args":{"slot":1,"index":0}}"#;

fn identity_life(player: &str) -> String {
    const HEAD: &str = r#"{"parts":[{"Mana":[{"Generic":3}]},"TapSymbol",
        {"Life":{"kind":"PlayerNumber","args":{"number":"CommanderColorIdentity","player":"#;
    const TAIL: &str = r#"}}}]}"#;
    format!("{HEAD}{player}{TAIL}")
}

/// The number of colours in a commander's colour identity, as an `Expr`.
fn identity_colours() -> Num {
    Num::Expr(Box::new(Expr::IdentityColours(PlayerRef::You)))
}

#[test]
fn the_arith_family_registers_the_identity_count() {
    for k in ["PlayerNumber::CommanderColorIdentity", "PlayerNumber::Life"] {
        assert!(arith::KINDS.contains(&k), "{k}");
    }
    assert_eq!(arith::VERSION, "arith/10");
    assert!(families::lowered("PlayerNumber::CommanderColorIdentity"));
}

/// CR 903.4, 903.4f: the cost pays life equal to the colours in the
/// ability controller's commanders' colour identity.
#[test]
fn the_identity_life_cost_lowers() {
    let cost = ability::cost(&json(&identity_life(YOU))).expect("lowers");
    assert_eq!(cost.parts.len(), 3);
    assert!(matches!(cost.parts[1], CostPart::Tap), "{:?}", cost.parts);
    assert_eq!(cost.parts[2], CostPart::PayLife(identity_colours()));
}

/// CR 903.4: the identity a cost names is the activator's, so any other
/// player is today's refusal by the number's kind.
#[test]
fn another_players_identity_keeps_its_refusal() {
    for player in [A_TARGET, r#"{"kind":"WardPayer"}"#] {
        assert_eq!(
            refusal(ability::cost(&json(&identity_life(player)))),
            "Expr::PlayerNumber",
            "{player}"
        );
    }
}

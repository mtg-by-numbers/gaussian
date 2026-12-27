//! The release's optional payment of a draw or a player action plus the `If`
//! on it compiles like the plain "you may" around both steps
//! (`gx_front::lower::lanes::pay_by_doing`, CR 118.12, 608.2c, 608.2d).
//! Invented abilities only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_front::json;
use gx_front::lower::ability;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, Zone};

const YOU: &str = r#"{"kind":"AbilityController"}"#;
const NONE: u32 = u32::MAX;

fn eff(op: &str, a: &str, result: u32) -> String {
    format!(r#"{{"kind":"Effect","args":{{"operation":{{"kind":"{op}","args":{a}}},"result":{result}}}}}"#)
}

fn amount(op: &str, n: u32) -> String {
    let a = format!(
        r#"{{"amount":{{"kind":"Constant","args":{n}}},"players":{{"kind":"One","args":{YOU}}}}}"#
    );
    eff(op, &a, NONE)
}

fn discard(n: u32) -> String {
    let a = format!(
        r#"{{"amount":{{"kind":"Constant","args":{n}}},"players":{{"kind":"One","args":{YOU}}},"random":false}}"#
    );
    eff("Discard", &a, NONE)
}

/// The release's spelling: an optional payment of `part`, then `If` on it.
fn paid(part: &str, then: &[String]) -> Vec<String> {
    let pay = eff(
        "PayCost",
        &format!(r#"{{"cost":{{"parts":[{part}]}},"optional":true,"player":{YOU}}}"#),
        0,
    );
    let iff = format!(
        r#"{{"kind":"If","args":{{"condition":{{"kind":"PaymentChosen","args":0}},"otherwise":{{"instructions":[]}},"then":{{"instructions":[{}]}}}}}}"#,
        then.join(",")
    );
    vec![pay, iff]
}

/// The plain spelling: one `Optional` around the action and the rest.
fn plain(action: &str, then: &[String]) -> Vec<String> {
    let all = std::iter::once(action.to_owned()).chain(then.iter().cloned()).collect::<Vec<_>>();
    vec![format!(
        r#"{{"kind":"Optional","args":{{"body":{{"instructions":[{}]}},"decider":{YOU}}}}}"#,
        all.join(",")
    )]
}

fn action(ops: &[String]) -> String {
    format!(r#"{{"PlayerAction":{{"body":{{"instructions":[{}]}},"player":{YOU}}}}}"#, ops.join(","))
}

fn effects(ins: &[String]) -> Vec<Effect> {
    let b = json::parse(format!(r#"{{"instructions":[{}]}}"#, ins.join(",")).as_bytes()).expect("sample JSON");
    ability::body(Some(&b), Vec::new()).expect("lowers").effects
}

/// The compiled routine, as text: a creature whose enters trigger runs `effects`.
fn compiled(effects: Vec<Effect>) -> String {
    tried(effects).expect("compiles")
}

/// [`compiled`], or why it is refused.
fn tried(effects: Vec<Effect>) -> Result<String, String> {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                from: None,
                to: Zone::Battlefield,
                objects: Filter::SameObject(ObjRef::Source),
            },
            body: Body { effects, ..Default::default() },
        }],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).map(|c| format!("{c:?}"))
}

/// Backstop: the release's payment spelling and the plain "you may" spelling of
/// one invented draw-then-discard ability compile to the same routine.
#[test]
fn the_payment_spelling_compiles_like_the_plain_may() {
    let then = [discard(1)];
    let pay = effects(&paid(r#"{"Draw":{"count":{"kind":"Constant","args":1}}}"#, &then));
    let may = effects(&plain(&amount("Draw", 1), &then));
    assert_eq!(compiled(pay), compiled(may));
}

/// Each action kind of the first slice compiles, to the plain spelling's
/// routine: draw (counted), lose life. A life gain is refused in both spellings: it is a cost a
/// player who cannot gain life cannot pay (CR 119.7), which no line asks.
#[test]
fn each_action_kind_compiles_like_the_plain_may() {
    let then = [amount("Draw", 1)];
    for op in ["GainLife", "LoseLife", "Draw"] {
        let act = amount(op, 2);
        let pay = effects(&paid(&action(std::slice::from_ref(&act)), &then));
        let may = effects(&plain(&act, &then));
        let (pay, may) = (tried(pay), tried(may));
        assert_eq!(pay, may, "{op}");
        let refused = Err("engine:life gain as an optional cost".to_owned());
        assert_eq!(pay == refused, op == "GainLife", "{op}: {pay:?}");
        assert!(pay.is_ok() || pay == refused, "{op}: {pay:?}");
    }
}

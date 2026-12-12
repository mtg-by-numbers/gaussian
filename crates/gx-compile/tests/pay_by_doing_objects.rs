//! "You may [do something]; if you do, [effect]" where the thing done is on a
//! target, a card of the hand or the whole hand (`Effect::May` over the action
//! and the rest; CR 118.3, 608.2c, 608.2d). Invented effects only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::arith::Expr;
use gx_ir::discard::Discard;
use gx_ir::effect::{Body, ChooseCards, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::value::Value;

fn compile(targets: Vec<Target>, effects: Vec<Effect>) -> Result<routine::Compiled, String> {
    let b = Body {
        targets,
        effects,
        ..Body::default()
    };
    routine::compile(&b, &Subtypes::default())
}

fn asm(c: &routine::Compiled) -> String {
    let mut s = String::new();
    gx_prog::op::disassemble(&c.ops, &mut s).unwrap();
    s
}

fn creature(upto: bool) -> Target {
    let base = TargetKind::Object(Zone::Battlefield);
    Target {
        kind: if upto { TargetKind::UpTo(gx_ir::effect::TargetBase::Object(Zone::Battlefield), 1) } else { base },
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

fn hand() -> ObjSet {
    ObjSet::Zone { zone: Zone::Hand, players: Some(you()), filter: Filter::Card }
}

fn destroy() -> Effect {
    Effect::Destroy(ObjSet::One(ObjRef::Target(0)))
}

fn gain_toughness() -> Effect {
    Effect::GainLife(you(), Value::Expr(Box::new(Expr::Of(Prop::Toughness, ObjRef::Target(0)))))
}

fn draw(n: i32) -> Effect {
    Effect::Draw(you(), Value::Fixed(n))
}

fn bottom_pick() -> Effect {
    Effect::ChooseCards(Box::new(ChooseCards {
        player: PlayerRef::You,
        set: hand(),
        n: 1,
        upto: false,
        to: Some(Destination::LibraryBottom),
        tapped: false,
    }))
}

/// A destroy of the one required target and the life that follows: one yes or
/// no, the life read as the creature last was (CR 608.2h).
#[test]
fn a_destroy_of_a_target_is_asked_once() {
    let c = compile(vec![creature(false)], vec![Effect::May(vec![destroy(), gain_toughness()])]).unwrap();
    let s = asm(&c);
    assert_eq!(s.matches("CHOOSE_MAY").count(), 1, "{s}");
    assert!(s.contains("DESTROY"), "{s}");
}

/// An "up to" target not chosen: nothing is asked and a step that reads no
/// target does not run either (CR 118.3, 608.2d).
#[test]
fn nothing_runs_when_the_first_step_has_no_target() {
    let c = compile(vec![creature(true)], vec![Effect::May(vec![destroy(), draw(1)])]).unwrap();
    let s = asm(&c);
    assert!(s.contains("CHOOSE_MAY"), "{s}");
    let ask = s.lines().position(|l| l.contains("CHOOSE_MAY")).unwrap();
    let guard = s.lines().take(ask).filter(|l| l.starts_with("JUMP_IF ")).count();
    assert!(guard > 0, "the target is tested before the question: {s}");
}

/// One card of the hand and a draw: one pick list with a way to decline, no
/// yes or no before it, and the draw only after a card was put (CR 608.2d).
#[test]
fn a_card_from_hand_is_one_pick_list() {
    let c = compile(vec![], vec![Effect::May(vec![bottom_pick(), draw(1)])]).unwrap();
    let s = asm(&c);
    assert!(!s.contains("CHOOSE_MAY"), "{s}");
    assert!(s.contains("CHOOSE_HAND"), "{s}");
    assert!(s.contains("COUNT_SET"), "{s}");
    assert!(s.contains("DRAW"), "{s}");
}

/// The whole hand, then a draw of as many as were discarded: the count comes
/// from what moved, and an empty hand discards none and draws none.
#[test]
fn the_whole_hand_then_that_many() {
    let discard = Effect::Discard(Box::new(Discard::Cards {
        players: you(),
        count: Value::Count(Box::new(hand())),
        random: false,
    }));
    let again = Effect::Draw(you(), Value::Count(Box::new(ObjSet::Moved(0))));
    let c = compile(vec![], vec![Effect::May(vec![discard, again])]).unwrap();
    let s = asm(&c);
    assert_eq!(s.matches("CHOOSE_MAY").count(), 1, "{s}");
    assert!(s.contains("MOVE_SET") && s.contains("COUNT_SET"), "{s}");
}

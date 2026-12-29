//! `Effect::MayElse` (CR 608.2d, 608.2c): "you may do these; if you don't, do
//! those". One yes or no, the steps on a yes, the second list on a no and when
//! the steps cannot be chosen. Invented effects only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::effect::{Body, Effect, Players, Target, TargetBase, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;

fn compile(targets: Vec<Target>, effects: Vec<Effect>) -> Result<routine::Compiled, String> {
    let b = Body {
        targets,
        effects,
        ..Body::default()
    };
    routine::compile(&b, &Subtypes::default())
}

fn asm(c: &routine::Compiled) -> Vec<String> {
    let mut s = String::new();
    gx_prog::op::disassemble(&c.ops, &mut s).unwrap();
    s.lines().map(str::to_owned).collect()
}

fn at(lines: &[String], word: &str) -> usize {
    lines.iter().position(|l| l.contains(word)).unwrap_or_else(|| panic!("no {word}: {lines:#?}"))
}

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

fn draw(n: i32) -> Effect {
    Effect::Draw(you(), Value::Fixed(n))
}

fn gain(n: i32) -> Effect {
    Effect::GainLife(you(), Value::Fixed(n))
}

/// The jump of a line, the address after its `#`.
fn to(line: &str) -> usize {
    line.rsplit('#').next().and_then(|n| n.trim().parse().ok()).unwrap_or_else(|| panic!("{line}"))
}

/// One question; the first list follows a yes and ends in a jump past the
/// second; a no jumps to the second list's first line.
#[test]
fn one_question_then_the_steps_then_the_second_list() {
    let c = compile(vec![], vec![Effect::MayElse(Box::new([vec![draw(1)], vec![gain(2)]]))]).unwrap();
    let s = asm(&c);
    assert_eq!(s.iter().filter(|l| l.contains("CHOOSE_MAY")).count(), 1, "{s:#?}");
    let (ask, no, steps, over, other) = (
        at(&s, "CHOOSE_MAY"),
        at(&s, "JUMP_IF_NOT"),
        at(&s, "DRAW"),
        at(&s, "JUMP #"),
        at(&s, "GAIN_LIFE"),
    );
    assert!(ask < no && no < steps && steps < over && over < other, "{s:#?}");
    // a no lands on the second list, the end of the steps jumps past it
    assert_eq!(to(&s[no]), over + 1, "{s:#?}");
    assert!(to(&s[over]) > other, "{s:#?}");
}

fn upto_creature() -> Target {
    Target {
        kind: TargetKind::UpTo(TargetBase::Object(Zone::Battlefield), 1),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

/// A first step on an "up to" target that was not chosen is not asked (CR
/// 608.2d): the player could not, so what "if you don't" says is done.
#[test]
fn a_step_that_cannot_be_chosen_runs_the_second_list() {
    let destroy = Effect::Destroy(ObjSet::One(ObjRef::Target(0)));
    let c = compile(vec![upto_creature()], vec![Effect::MayElse(Box::new([vec![destroy], vec![gain(2)]]))]).unwrap();
    let s = asm(&c);
    let (skip, other) = (at(&s, "JUMP #"), at(&s, "GAIN_LIFE"));
    let no = at(&s, "JUMP_IF_NOT");
    // no target: the jump past the question and a no both land on the second list
    assert!(skip < no, "{s:#?}");
    assert_eq!(to(&s[skip]), to(&s[no]), "{s:#?}");
    assert_eq!(to(&s[no]), other, "{s:#?}");
}

fn pick() -> Effect {
    Effect::ChooseCards(Box::new(gx_ir::effect::ChooseCards {
        player: PlayerRef::You,
        set: ObjSet::Zone { zone: Zone::Hand, players: Some(you()), filter: Filter::Card },
        n: 1,
        upto: true,
        to: Some(gx_ir::effect::Destination::LibraryBottom),
        tapped: false,
    }))
}

/// A "may" that is one pick list has no yes or no to ask (CR 608.2d): the list
/// is the question, a done or nothing to pick is the no, and the second list
/// runs when no card was picked (CR 608.2c): `COUNT_SET` of the pick, a jump past
/// the list on a card.
#[test]
fn a_pick_list_runs_the_second_list_when_no_card_was_picked() {
    let c = compile(vec![], vec![Effect::MayElse(Box::new([vec![pick()], vec![gain(1)]]))]).unwrap();
    let s = asm(&c);
    assert!(!s.iter().any(|l| l.contains("CHOOSE_MAY")), "{s:#?}");
    let (moved, count, over, other) = (at(&s, "MOVE_SET"), at(&s, "COUNT_SET"), at(&s, "JUMP_IF"), at(&s, "GAIN_LIFE"));
    // The count is taken before the card moves: whoever picked one did it (CR 118.11).
    assert!(count < moved && moved < over && over < other, "{s:#?}");
    assert!(to(&s[over]) > other, "{s:#?}");
    // A card put onto the battlefield is one list too: the count of the picks, before they move (CR 118.11).
    let put = |upto| Effect::PutFromHand { filter: Filter::Card, upto, tapped: false };
    let both = |upto| compile(vec![], vec![Effect::MayElse(Box::new([vec![put(upto)], vec![gain(1)]]))]);
    let s = asm(&both(1).unwrap());
    assert!(!s.iter().any(|l| l.contains("CHOOSE_MAY")), "{s:#?}");
    let (count, moved, other) = (at(&s, "COUNT_SET"), at(&s, "PUT_ONTO_BATTLEFIELD"), at(&s, "GAIN_LIFE"));
    assert!(count < moved && moved < other, "{s:#?}");
    assert!(both(2).is_err(), "more than one card");
}

fn land_target() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Land),
        players: Players::All,
    }
}

/// `MayByElse(controller of the target, ..)` (CR 118.12, 608.2d): the question
/// goes to that player's seat, not the ability's controller; the damage is the
/// yes, the destroy the no.
#[test]
fn the_question_goes_to_the_named_player() {
    let who = PlayerRef::ControllerOf(ObjRef::Target(0));
    let hit = Effect::Damage {
        to: gx_ir::effect::Recipient::Players(PlayerSet::One(who)),
        amount: Value::Fixed(2),
    };
    let kill = Effect::Destroy(ObjSet::One(ObjRef::Target(0)));
    let arms = Box::new([vec![hit], vec![kill]]);
    let c = compile(vec![land_target()], vec![Effect::MayByElse(who, arms)]).unwrap();
    let s = asm(&c);
    let ask = at(&s, "CHOOSE_MAY");
    assert!(!s[ask].contains("ctx.controller"), "{s:#?}");
    assert_eq!(s.iter().filter(|l| l.contains("CHOOSE_MAY")).count(), 1, "{s:#?}");
    let (no, hit, over, kill) = (at(&s, "JUMP_IF_NOT"), at(&s, "DAMAGE"), at(&s, "JUMP #"), at(&s, "DESTROY"));
    assert!(ask < no && no < hit && hit < over && over < kill, "{s:#?}");
    assert_eq!(to(&s[no]), over + 1, "{s:#?}");
}

/// An act that may be impossible, with a "you may" that starts with it (CR 118.12, 608.2d): the test stands
/// before the question, and what "if you don't" says follows from a no to either.
#[test]
fn an_act_that_may_be_impossible_is_tested_before_it_is_asked() {
    use gx_ir::flow::Cond;
    let can = |act: &Effect, no: Vec<Effect>| Effect::If {
        cond: Cond::Can(Box::new(act.clone())),
        then: vec![Effect::MayElse(Box::new([vec![act.clone(), draw(1)], no.clone()]))],
        otherwise: no,
    };
    let tap = Effect::Tap(ObjSet::One(ObjRef::Source));
    let s = asm(&compile(vec![], vec![can(&tap, vec![gain(2)])]).unwrap());
    assert!(at(&s, "JUMP_IF") < at(&s, "CHOOSE_MAY"), "{s:#?}");
    assert_eq!(s.iter().filter(|l| l.contains("GAIN_LIFE")).count(), 2, "{s:#?}");
}

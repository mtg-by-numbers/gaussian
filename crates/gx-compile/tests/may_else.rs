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
/// runs when no card moved (CR 608.2c): `COUNT_SET` of the pick, a jump past
/// the list on a card.
#[test]
fn a_pick_list_runs_the_second_list_when_no_card_moved() {
    let c = compile(vec![], vec![Effect::MayElse(Box::new([vec![pick()], vec![gain(1)]]))]).unwrap();
    let s = asm(&c);
    assert!(!s.iter().any(|l| l.contains("CHOOSE_MAY")), "{s:#?}");
    let (moved, count, over, other) = (at(&s, "MOVE_SET"), at(&s, "COUNT_SET"), at(&s, "JUMP_IF"), at(&s, "GAIN_LIFE"));
    assert!(moved < count && count < over && over < other, "{s:#?}");
    assert!(to(&s[over]) > other, "{s:#?}");
    // a pick that is not one card of a set stays refused: it has no moved set to count
    let put = Effect::PutFromHand { filter: Filter::Card, upto: 1, tapped: false };
    let err = compile(vec![], vec![Effect::MayElse(Box::new([vec![put], vec![gain(1)]]))]);
    assert_eq!(err.err().as_deref(), Some("compile:may else pick"));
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

/// CR 118.12, 119.7: a gain that "if you do" depends on is a cost a player who cannot gain life cannot pay, which no
/// line asks: refused. A gain alone, or as what follows, is not.
#[test]
fn a_life_gain_as_the_optional_cost_is_refused() {
    let may = |steps| compile(vec![], vec![Effect::May(steps)]);
    let err = may(vec![gain(2), draw(1)]).err();
    assert_eq!(err.as_deref(), Some("engine:life gain as an optional cost"));
    may(vec![gain(2)]).expect("a gain alone compiles");
    may(vec![draw(1), gain(2)]).expect("a gain that follows compiles");
}

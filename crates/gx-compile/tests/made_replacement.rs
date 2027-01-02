//! The one record of a replacement an effect makes ([`Effect::MakeReplacement`]; CR 611.2,
//! 614.1, 615.1) as one body shield row: what the row keeps, its codes, its limits, and the
//! shapes refused by name.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, Row};
use gx_compile::replace::{filter, flags, qual, routine};
use gx_ir::enter::{Changed, Entering};
use gx_ir::ability::{Ability, DamageClass, DrawnInstead, Repl};
use gx_ir::card::Card;
use gx_ir::continuous::Duration;
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::shield::{
    BodyAct, BodyOn, BodyStep, BodyWhen, DamageBody, DamageHow, MadeChange, MadeEvent, MadePrinted, MadeReplacement, MadeTo, RedirectTo, RiderThen,
};
use gx_ir::value::Value;
use gx_prog::op::disassemble;
use gx_prog::repl::permanent;

fn all_damage() -> MadeReplacement {
    MadeReplacement {
        event: damage(Filter::Any, MadeTo::Described { objects: None, players: Some(PlayerSet::All) }),
        change: MadeChange::Prevent(None),
        until: Duration::EndOfTurn,
        once: false,
        amount: None,
        whole: false,
        chosen: None,
        then: None,
    }
}

fn damage(sources: Filter, to: MadeTo) -> MadeEvent {
    MadeEvent::Damage { kind: DamageClass::Any, sources, to }
}

fn target() -> MadeTo {
    MadeTo::Named(Recipient::Objects(ObjSet::One(ObjRef::Target(0))))
}

fn compile(x: MadeReplacement) -> Result<Row, String> {
    compile_effect(Effect::MakeReplacement(Box::new(x)))
}

fn compile_effect(x: Effect) -> Result<Row, String> {
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            }],
            effects: vec![x],
            ..Default::default()
        })],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default())
}

fn text(r: &Row) -> String {
    let mut s = String::new();
    disassemble(&r.ops, &mut s).expect("disassembles");
    s
}

/// CR 611.2c, 615.7: what an effect describes is one row that keeps nobody, so one amount
/// is shared by the player and the permanents.
#[test]
fn what_is_described_is_one_row_that_keeps_nobody() {
    let r = compile(MadeReplacement {
        event: damage(
            Filter::Type(CardType::Creature),
            MadeTo::Described {
                objects: Some(Filter::Type(CardType::Creature)),
                players: Some(PlayerSet::One(PlayerRef::You)),
            },
        ),
        amount: Some(Value::Fixed(3)),
        ..all_damage()
    })
    .expect("compiles");
    assert!(text(&r).contains("SHIELD #15, #3, #2048"), "{}", text(&r));
    let [d] = r.created.as_slice() else { panic!("one row: {:?}", r.created) };
    assert_eq!(d.affected & 0xFC00, filter::UNION_BASE, "{:#x}", d.affected);
    assert_eq!((d.flags, d.qualifier, d.routine), (flags::PREVENTION, qual::ANY, routine::code(routine::SHIELD, 0)));
    assert_eq!(r.created_filters.len(), 2);
}

/// CR 615.8: "the next time" is a bit of the op above the row's index.
#[test]
fn a_named_recipient_is_kept_and_its_first_use_may_end_the_row() {
    let x = MadeReplacement { event: damage(Filter::Type(CardType::Creature), target()), ..all_damage() };
    let r = compile(x.clone()).expect("compiles");
    assert!(text(&r).contains("SHIELD r0, #65535, #0"), "{}", text(&r));
    assert_eq!(r.created[0].affected, filter::SELF);
    let r = compile(MadeReplacement { once: true, ..x }).expect("compiles");
    assert!(text(&r).contains("SHIELD r0, #65535, #1024"), "{}", text(&r));
}

/// CR 615.5: life for the damage is the shield's own; counters are the rewrite that spends none.
#[test]
fn what_follows_the_prevention_picks_the_rewrite() {
    let with = |then| compile(MadeReplacement {
        event: damage(Filter::Any, target()),
        change: MadeChange::Prevent(Some(then)),
        ..all_damage()
    });
    assert_eq!(with(RiderThen::GainLife).expect("compiles").created[0].routine, routine::code(routine::SHIELD_GAIN, 0));
    assert_eq!(
        with(RiderThen::PutCounters).expect("compiles").created[0].routine,
        routine::code(routine::PREVENT, routine::ALL_PUT_COUNTERS)
    );
}

#[test]
fn what_one_row_cannot_keep_is_refused() {
    let counters = MadeReplacement {
        event: damage(Filter::Any, target()),
        change: MadeChange::Prevent(Some(RiderThen::PutCounters)),
        ..all_damage()
    };
    let two = MadeReplacement {
        event: damage(Filter::SameObject(ObjRef::Target(1)), target()),
        ..all_damage()
    };
    // CR 609.7b, 615.9: the property a source was chosen for would be checked again.
    let chosen = MadeReplacement {
        event: damage(Filter::SameObject(ObjRef::Manifested(0)), target()),
        ..all_damage()
    };
    for (x, why) in [
        (chosen, "engine:replacement chosen source"),
        (MadeReplacement { once: true, ..counters.clone() }, "engine:replacement rewrite counters for some of the damage"),
        (MadeReplacement { amount: Some(Value::Fixed(2)), ..counters }, "engine:replacement rewrite counters for some of the damage"),
        (two, "engine:replacement names two objects"),
        (MadeReplacement { until: Duration::Indefinite, ..all_damage() }, "engine:replacement duration"),
    ] {
        assert_eq!(compile(x).err().as_deref(), Some(why));
    }
}

/// CR 609.7a: the row keeps the source that was chosen, asks for that one, and says that it may stand for an
/// object that is gone. What was asked of the source is no part of it (CR 609.7b).
#[test]
fn a_row_keeps_the_chosen_source() {
    let you = MadeTo::Described { objects: None, players: Some(PlayerSet::One(PlayerRef::You)) };
    let of = |f| compile(MadeReplacement {
        event: damage(Filter::SameObject(ObjRef::Picked(u8::MAX)), you.clone()),
        change: MadeChange::Redirect(RedirectTo::Source),
        once: true,
        chosen: Some(f),
        ..all_damage()
    });
    let r = of(Filter::Any).expect("compiles");
    assert_eq!(r.created[0].source, gx_prog::repl::filter::SHIELD_SOURCE);
    assert!(text(&r).contains("CHOOSE_OBJS"), "{}", text(&r));
    let form = gx_prog::op::SHIELD_BODY_CHOSEN | gx_prog::op::SHIELD_BODY_ONCE;
    assert!(text(&r).contains(&format!("#{form}")), "{}", text(&r));
    assert_eq!(gx_prog::op::with_body_chosen(gx_prog::op::SHIELD_ONCE_SOURCE), None);
    let why = of(Filter::Type(CardType::Artifact)).err();
    assert_eq!(why.as_deref(), Some("engine:replacement chosen source"));
}

/// CR 614.9: the row of a redirect keeps where the damage goes, so whom it was for is a filter
/// row; the maker and its controller need no place in the row.
#[test]
fn a_redirect_keeps_where_the_damage_goes() {
    let you = MadeTo::Described { objects: None, players: Some(PlayerSet::One(PlayerRef::You)) };
    let to = |to, dest| MadeReplacement {
        event: damage(Filter::Type(CardType::Creature), to),
        change: MadeChange::Redirect(dest),
        ..all_damage()
    };
    let r = compile(to(you.clone(), RedirectTo::Target(0))).expect("compiles");
    assert!(text(&r).contains("SHIELD r0, #65535, #0"), "{}", text(&r));
    assert_eq!(r.created[0].routine, permanent::damage_to(permanent::DAMAGE_TO_KEPT));
    assert_ne!(r.created[0].affected, filter::SELF);
    let r = compile(to(you, RedirectTo::Source)).expect("compiles");
    assert!(text(&r).contains("SHIELD #15, #65535, #0"), "{}", text(&r));
    assert_eq!(r.created[0].routine, permanent::damage_to(permanent::DAMAGE_TO_SOURCE));
    // The one it was for and the one it goes to are two objects.
    let two = to(target(), RedirectTo::Object(ObjRef::Target(1)));
    assert_eq!(compile(two).err().as_deref(), Some("engine:replacement names two objects"));
    let host = to(target(), RedirectTo::AttachedHost);
    assert_eq!(compile(host).err().as_deref(), Some("engine:redirect to the host"));
}

/// CR 614.1a, 615.8: another amount is the static rewrite's own code; the next time only is a
/// bit of the op, which a prevention of a part of the damage does not have.
#[test]
fn an_edit_is_the_code_of_a_printed_one() {
    let edit = |how, once, amount| {
        compile(MadeReplacement {
            event: damage(Filter::SameObject(ObjRef::Target(0)), MadeTo::Described {
                objects: Some(Filter::Permanent),
                players: Some(PlayerSet::All),
            }),
            change: MadeChange::Edit(how),
            once,
            amount,
            ..all_damage()
        })
    };
    let r = edit(DamageHow::Times(2), true, None).expect("compiles");
    assert!(text(&r).contains("SHIELD r0, #65535, #1024"), "{}", text(&r));
    assert_eq!((r.created[0].source, r.created[0].flags), (filter::SELF, 0));
    assert_eq!(r.created[0].routine, routine::code(routine::MULTIPLY, 2));
    let r = edit(DamageHow::Plus(2), false, None).expect("compiles");
    assert_eq!(r.created[0].routine, routine::code(routine::ADD, 2));
    for (how, half) in [(DamageHow::PreventHalfUp, routine::HALF_UP), (DamageHow::PreventHalfDown, routine::HALF_DOWN)] {
        let r = edit(how, true, None).expect("compiles");
        assert_eq!(r.created[0].routine, routine::code(routine::PREVENT, half));
    }
    let why = Some("engine:replacement rewrite of some of the damage");
    assert_eq!(edit(DamageHow::Times(2), false, Some(Value::Fixed(2))).err().as_deref(), why);
    assert_eq!(edit(DamageHow::Plus(0), false, None).err().as_deref(), Some("engine:damage changed by 0"));
}

/// CR 611.2, 614.1a: an effect worded as a permanent's own replacement is that permanent's row, kept
/// for its maker or for the player it names; what a row cannot say refuses.
#[test]
fn a_printed_replacement_is_made_for_a_turn() {
    let made = |repl, on, once| {
        let until = Duration::EndOfTurn;
        compile_effect(Effect::MakePrinted(Box::new(MadePrinted { repl, on, it: None, until, once, whole: false })))
    };
    let draw = |players, act| Repl::DrawInstead {
        players,
        later: false,
        instead: DrawnInstead::Step(BodyStep { act, times: 0, fixed: 5, prevented: false }),
        optional: false,
    };
    let (you, other) = (PlayerSet::One(PlayerRef::You), PlayerSet::Opponents(PlayerRef::You));
    let r = made(draw(you, BodyAct::GainLife), None, true).expect("compiles");
    assert!(text(&r).contains("#65535, #1024"), "{}", text(&r));
    assert_eq!((r.created[0].affected, r.created_bodies.len()), (filter::YOU, 1));
    let r = made(draw(other, BodyAct::Draw), Some(PlayerRef::Target(0)), false).expect("compiles");
    assert_eq!(r.created[0].affected, filter::YOU);
    let r = made(Changed::plain(Filter::Any, Entering::Tapped), None, false).expect("compiles");
    assert!(text(&r).contains("SHIELD #15, #65535, #0"), "{}", text(&r));
    let mine = Filter::Controller(gx_ir::filter::Relation::You);
    let r = made(Changed::plain(mine, Entering::Tapped), None, false).expect("compiles");
    assert_eq!((r.created[0].affected, r.created_filters.len()), (filter::PROGRAM, 1));
    let why = Some("engine:made replacement recipients");
    assert_eq!(made(draw(other, BodyAct::Draw), None, false).err().as_deref(), why);
}

/// CR 614.6, 800.4b: an effect in place of damage lasts when its maker has left, so one that only its maker carries
/// out refuses; a destruction needs nobody, and a prevention holds whatever becomes of the rest.
#[test]
fn an_effect_in_place_of_damage_does_not_need_its_maker() {
    let made = |act, prevents, whole| {
        let repl = Repl::DamageBody(Box::new(DamageBody {
            sources: Filter::Any,
            objects: Some(Filter::SameObject(ObjRef::Source)),
            players: None,
            kind: DamageClass::Any,
            when: BodyWhen::Always,
            prevents,
            steps: vec![BodyStep { act, times: 0, fixed: 1, prevented: false }],
        }));
        let (it, until) = (Some(ObjRef::Target(0)), Duration::EndOfTurn);
        let x = MadePrinted { repl, on: None, it, until, once: true, whole };
        compile_effect(Effect::MakePrinted(Box::new(x)))
    };
    let mill = BodyAct::Mill(BodyOn::You);
    let why = Some("engine:made replacement only its maker does");
    assert_eq!(made(mill.clone(), false, false).err().as_deref(), why);
    let r = made(mill.clone(), true, false).expect("compiles");
    assert_eq!(r.created[0].affected, filter::SELF);
    let why = Some("engine:next damage of one time replaced");
    assert_eq!(made(mill, true, true).err().as_deref(), why);
}

/// CR 614.11: what is done in place of a draw to come may be a routine of its own. The body row names the row of the
/// face that holds it, which no event triggers; one that reads a target of the spell refuses.
#[test]
fn a_draw_to_come_is_replaced_by_a_routine() {
    let made = |effects| {
        let body = Body { effects, ..Default::default() };
        let repl = Repl::DrawInstead {
            players: PlayerSet::One(PlayerRef::You),
            later: false,
            instead: DrawnInstead::Run(Box::new(body)),
            optional: false,
        };
        let until = Duration::EndOfTurn;
        compile_effect(Effect::MakePrinted(Box::new(MadePrinted { repl, on: None, it: None, until, once: true, whole: false })))
    };
    let life = |p| Effect::GainLife(PlayerSet::One(p), Value::Fixed(3));
    let r = made(vec![life(PlayerRef::You)]).expect("compiles");
    let step = r.created_bodies[0].steps[0];
    assert_eq!(step.act, gx_prog::repl::body::act::RUN);
    assert_eq!((usize::from(step.what), r.triggers.len()), (0, 1));
    assert!(made(vec![life(PlayerRef::Target(0))]).is_err());
}

/// CR 101.2, 104.2b, 104.3a, 119.8, 611.2a: "you can't lose life" and "you can't lose the game" are a row
/// each, and "your opponents can't win" is one that names the opponent it is made for.
#[test]
fn what_cannot_happen_to_a_player_is_a_row_for_each_change() {
    use gx_ir::change::Change;
    use gx_ir::statics::{Scope, StaticAbility};
    use gx_compile::replace::{class, kind};
    let ban = |who: PlayerSet, changes: Vec<Change>| {
        let ability = Ability::Static(StaticAbility { scope: Scope::Players(who), changes, cond: None });
        let (seat, until) = (PlayerRef::You, Duration::EndOfTurn);
        let given = gx_ir::effect::SeatAbility { seat, ability, until, next_spell: false };
        let r = compile_effect(Effect::SeatAbility(Box::new(given))).expect("compiles");
        let row = |d: &gx_compile::replace::ReplDef| (d.kind, d.qualifier, d.class, d.affected);
        r.created.iter().map(row).collect::<Vec<_>>()
    };
    let own = ban(PlayerSet::One(PlayerRef::You), vec![Change::NoLifeLoss, Change::ProhibitGameEnd { win: false }]);
    let cant = class::CANT;
    assert_eq!(own, [
        (kind::LOSE_LIFE, qual::ANY, cant, filter::YOU),
        (kind::SEAT_LEAVES, qual::LOST, cant, filter::YOU)
    ]);
    let theirs = ban(PlayerSet::Opponents(PlayerRef::You), vec![Change::ProhibitGameEnd { win: true }]);
    assert_eq!(theirs, [(kind::GAME_OVER, qual::WON, cant, filter::YOU)]);
}

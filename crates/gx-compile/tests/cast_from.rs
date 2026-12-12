//! "If you cast it (from your hand)" (`Cond::SourceCast`, CR 601.2a, 603.4):
//! a trigger row tests `cond::CAST_FROM` when the event occurs, a spell
//! routine reads `prop::CAST_FROM` again on resolution, and a face that reads
//! it says so (`Row::mech.cast_from`).

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_prog::{filter::prop, op::Opcode, spell::cond};

fn card(types: Vec<CardType>, abilities: Vec<Ability>) -> Card {
    Card {
        types,
        cost: Some(ManaCost { generic: 2, ..ManaCost::default() }),
        abilities,
        ..Card::default()
    }
}

fn gain(n: i32) -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(n))
}

fn enters(effects: Vec<Effect>) -> Ability {
    Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body { effects, ..Default::default() },
    }
}

fn compile(c: &Card) -> Result<layout::Row, String> {
    layout::compile(c, &Subtypes::default())
}

/// The enters trigger "if you cast it from your hand": the row's test holds
/// the hand code + 1, and the face asks for the fact to be written.
#[test]
fn an_enters_trigger_tests_the_cast_from_fact() {
    for (zone, want) in [(None, 0), (Some(Zone::Hand), 2), (Some(Zone::Graveyard), 4), (Some(Zone::Exile), 6)] {
        let c = card(
            vec![CardType::Creature],
            vec![enters(vec![Effect::Intervening(Cond::SourceCast(zone)), gain(2)])],
        );
        let r = compile(&c).expect("compiles");
        let t = &r.triggers[0].cond;
        assert_eq!((t.kind, t.value), (cond::CAST_FROM, want), "{zone:?}");
        assert!(r.mech.cast_from && r.reads_cast_from());
    }
}

/// The resolution re-test of the same intervening "if" reads the word again.
#[test]
fn the_intervening_if_is_read_again_on_resolution() {
    let c = card(
        vec![CardType::Creature],
        vec![enters(vec![Effect::Intervening(Cond::SourceCast(Some(Zone::Hand))), gain(2)])],
    );
    let r = compile(&c).expect("compiles");
    let gets = |o: &gx_prog::op::d02_ir_program_filters::Op| o.opcode == Opcode::Get as u8 && o.c as u8 == prop::CAST_FROM;
    assert!(r.triggers[0].ops.iter().any(gets));
}

/// A spell's "if this spell was cast from a graveyard" reads the word.
#[test]
fn a_spell_body_reads_the_cast_from_fact() {
    let body = Body {
        effects: vec![Effect::If {
            cond: Cond::SourceCast(Some(Zone::Graveyard)),
            then: vec![gain(5)],
            otherwise: vec![gain(1)],
        }],
        ..Default::default()
    };
    let r = compile(&card(vec![CardType::Sorcery], vec![Ability::Spell(body)])).expect("compiles");
    assert!(r.ops.iter().any(|o| o.opcode == Opcode::Get as u8 && o.c as u8 == prop::CAST_FROM));
    assert!(r.mech.cast_from);
}

/// A face with no cast-from test writes no fact: the cast path is unchanged.
#[test]
fn a_face_that_never_asks_does_not_read_the_fact() {
    let c = card(vec![CardType::Creature], vec![enters(vec![gain(2)])]);
    let r = compile(&c).expect("compiles");
    assert!(!r.mech.cast_from && !r.reads_cast_from());
}

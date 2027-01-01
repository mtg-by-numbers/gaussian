//! `Change::CopyOf` compiles to a `COPY_VALUE` and a layer-1a part
//! (CR 707.2, 613.1a, 613.2a): the value is read into two registers once, as
//! the effect is made, and the part that applies it goes with the effect's
//! `ADD_EFFECT` (CR 611.2). One copy change per effect: a second refuses.

gx_alloc::install!();

use gx_compile::effects::EffectPart;
use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::statics::Op;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::continuous::Continuous;
use gx_ir::effect::{Body, Effect, Players, Recipient, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, Zone};
use gx_prog::op::Opcode;

/// An instant whose body is `changes` on target 0.
fn spell(changes: Vec<Change>) -> Card {
    Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: vec![Target {
                kind: TargetKind::Object(Zone::Battlefield),
                filter: Filter::Type(CardType::Creature),
                players: Players::All,
            }],
            effects: vec![Effect::Continuous(Continuous {
                duration: gx_ir::continuous::Duration::EndOfTurn,
                changes,
                on: Recipient::Target(0),
            })],
            ..Default::default()
        })],
        ..Card::default()
    }
}

/// A copy of target 0.
fn copy_of_target() -> Change {
    Change::CopyOf(ObjRef::Target(0), Box::default())
}

/// CR 707.2, 613.1a: the routine reads the value, then makes the effect, and
/// the effect's one part is the layer-1a copy the registers feed.
#[test]
fn a_copy_change_compiles_to_copy_value_and_a_part() {
    let row = compile(&spell(vec![copy_of_target()]), &Subtypes::default())
        .expect("a copy effect compiles");
    let ops: Vec<u16> = row.ops.iter().map(|o| o.code()).collect();
    assert!(ops.contains(&(Opcode::CopyValue as u16)), "{ops:?}");
    assert!(ops.contains(&(Opcode::AddEffect as u16)), "{ops:?}");
    let copy = ops.iter().position(|&o| o == Opcode::CopyValue as u16);
    let add = ops.iter().position(|&o| o == Opcode::AddEffect as u16);
    assert!(copy < add, "COPY_VALUE comes before ADD_EFFECT: {ops:?}");
    assert_eq!(
        row.effects.spell.first().and_then(|t| t.first()).cloned(),
        Some(EffectPart {
            op: Op::Copy { p: 6, t: 7 },
            from_regs: true,
            live: None,
            block: None,
            end_cost: None,
            trigger_again: false,
        })
    );
    // The part's two registers are live at the effect: eight scalar registers.
    assert_eq!(row.regs & 0xF, 8);
}

/// A second copy change in one effect has no second pair of registers:
/// `shape:two copy changes`.
#[test]
fn two_copy_changes_refuse() {
    let card = spell(vec![copy_of_target(), Change::CopyOf(ObjRef::Source, Box::default())]);
    assert_eq!(
        compile(&card, &Subtypes::default()).unwrap_err(),
        "shape:two copy changes"
    );
}

/// A copy change beside an X pump would take the same two registers as the
/// pump: refused by name.
#[test]
fn a_copy_change_beside_an_x_pump_refuses() {
    use gx_ir::change::Amount;
    let card = spell(vec![
        copy_of_target(),
        Change::Pump {
            power: Amount::X,
            toughness: Amount::X,
        },
    ]);
    assert_eq!(
        compile(&card, &Subtypes::default()).unwrap_err(),
        "engine:effect copy registers"
    );
}

/// CR 608.2h, 707.2: a copy of a permanent that the same body returned to a hand or exiled reads
/// the target as it was, kept before the move (#7797). A card the text names as the object the move
/// made (a375b935), and a creature that died (b8ee0dfc), keep no copy of a target.
#[test]
fn a_copy_of_a_permanent_that_left_reads_the_reference_kept_before_the_move() {
    use gx_front::{census::Schema, lower, ogram};
    let Some(dir) = ogram::default_dir() else {
        println!("copy_of: SKIP: {}", ogram::ABSENT);
        return;
    };
    const KEPT: [&str; 4] = ["1c6f95fd", "4489f362", "7e49f689", "a200daec"];
    const NOT: [&str; 2] = ["a375b935", "b8ee0dfc"];
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let st = Subtypes::default();
    let mut seen = Vec::new();
    rel.faces(|f, _| {
        let id = f.oracle_id.get(..8).unwrap_or("").to_owned();
        let kept = KEPT.contains(&id.as_str());
        if !kept && !NOT.contains(&id.as_str()) {
            return;
        }
        let card = lower::judge(&schema, f).expect("the front lowers it").card;
        let row = compile(&card, &st).expect("it compiles");
        let is = |o: &gx_prog::op::d02_ir_program_filters::Op, c: Opcode| o.code() == c as u16;
        let copies = |o: &&_| {
            is(o, Opcode::CopyValue)
                || is(o, Opcode::CreateTokenCopy)
                || is(o, Opcode::CreateTokenCopyExcept)
        };
        let (ops, copy) = core::iter::once(&row.ops)
            .chain(row.triggers.iter().map(|t| &t.ops))
            .find_map(|ops| Some((ops, ops.iter().find(copies)?)))
            .unwrap_or_else(|| panic!("{id} copies nothing"));
        let first = ops.first().expect("an op");
        let reads_kept = is(first, Opcode::Load) && first.b == 0 && copy.b == first.a;
        assert_eq!(reads_kept, kept, "{id}: {ops:?}");
        seen.push(id);
    })
    .expect("the release reads");
    assert_eq!(seen.len(), KEPT.len() + NOT.len(), "{seen:?}");
}

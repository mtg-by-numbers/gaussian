//! A dungeon face compiles to its room graph and one inert trigger per room
//! (CR 309.2, 309.4), and "venture into the dungeon" compiles to `VENTURE`
//! (CR 701.49a). Hand-built faces: no release is read.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef};
use gx_prog::op::{Instr, Opcode};
use gx_prog::spell::On;

fn room(name: &str, leads: &[&str]) -> Ability {
    Ability::Triggered {
        event: TriggerEvent::Room {
            name: name.into(),
            leads_to: leads.iter().map(|s| (*s).into()).collect(),
        },
        body: Body {
            effects: vec![Effect::Venture(PlayerRef::You)],
            ..Body::default()
        },
    }
}

fn dungeon(rooms: Vec<Ability>) -> Card {
    Card {
        types: vec![CardType::Dungeon],
        abilities: rooms,
        ..Card::default()
    }
}

#[test]
fn a_dungeon_face_is_its_graph_and_one_room_trigger_each() {
    let c = dungeon(vec![
        room("A", &["B", "C"]),
        room("B", &["D"]),
        room("C", &["D"]),
        room("D", &[]),
    ]);
    let row = compile(&c, &Subtypes::default()).expect("a dungeon compiles");
    assert_eq!(row.dungeon, [0b0110, 0b1000, 0b1000, 0]);
    assert_eq!(row.triggers.len(), 4);
    assert_eq!(row.own_triggers, 4);
    assert!(row.triggers.iter().all(|t| t.on == On::Room));
    assert_ne!(row.types & (1 << 4), 0, "the Dungeon type bit");
    // A room's body is that room's routine: here it ventures.
    assert!(
        row.triggers[0]
            .ops
            .iter()
            .any(|&o| Instr::decode(o).is_ok_and(|i| i.op == Opcode::Venture))
    );
}

#[test]
fn a_card_with_no_room_has_no_graph() {
    let row = compile(&Card::default(), &Subtypes::default()).expect("compiles");
    assert!(row.dungeon.is_empty());
}

/// A face of ten rooms, one past the old window of eight, compiles to ten
/// trigger rows (owner decision 12-15, #3495).
#[test]
fn ten_rooms_compile() {
    let names: Vec<String> = (0..10).map(|i| format!("R{i}")).collect();
    let ten = dungeon(
        (0..10)
            .map(|i| match names.get(i + 1) {
                Some(next) => room(&names[i], &[next.as_str()]),
                None => room(&names[i], &[]),
            })
            .collect(),
    );
    let row = compile(&ten, &Subtypes::default()).expect("compiles");
    assert_eq!(row.triggers.len(), 10);
}

#[test]
fn a_graph_that_is_not_one_refuses_by_name() {
    let st = Subtypes::default();
    // An arrow to a room the face lacks, and one up the list (CR 309.2a).
    let none = dungeon(vec![room("A", &["Z"])]);
    assert_eq!(
        compile(&none, &st).err(),
        Some("engine:room arrow to no room".into())
    );
    let up = dungeon(vec![room("A", &[]), room("B", &["A"])]);
    assert_eq!(compile(&up, &st).err(), Some("engine:room graph".into()));
    // Thirteen rooms: a face holds twelve triggered abilities.
    let names: Vec<String> = (0..13).map(|i| format!("R{i}")).collect();
    let many = dungeon(
        (0..13)
            .map(|i| match names.get(i + 1) {
                Some(next) => room(&names[i], &[next.as_str()]),
                None => room(&names[i], &[]),
            })
            .collect(),
    );
    assert_eq!(
        compile(&many, &st).err(),
        Some("engine:triggers per face".into())
    );
    // A room on a face that is no dungeon.
    let mut off = dungeon(vec![room("A", &[])]);
    off.types.clear();
    assert_eq!(
        compile(&off, &st).err(),
        Some("engine:dungeon face".into())
    );
}

#[test]
fn a_venture_outside_a_dungeon_compiles() {
    let c = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![Ability::Spell(Body {
            effects: vec![Effect::Venture(PlayerRef::You)],
            ..Body::default()
        })],
        ..Card::default()
    };
    let row = compile(&c, &Subtypes::default()).expect("venture compiles");
    assert!(row.dungeon.is_empty());
    assert!(
        row.ops
            .iter()
            .any(|&o| Instr::decode(o).is_ok_and(|i| i.op == Opcode::Venture))
    );
}

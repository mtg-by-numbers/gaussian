//! `facts`' unit tests: one hand-built program per classified shape.

use super::*;
use gx_prog::op::{Arg, Ctx, Instr, Opcode};
use gx_prog::spell::{Leg, Target, leg, mana_bit};
use gx_view::ce::part::Face;

/// An op with `a` as its first operand and no others.
fn unary(o: Opcode, a: Arg) -> gx_prog::op::d02_ir_program_filters::Op {
    Instr {
        op: o,
        args: [a, Arg::None, Arg::None],
    }
    .encode()
    .expect("the op encodes")
}

/// An op with all three operands given.
fn ternary(o: Opcode, a: Arg, b: Arg, c: Arg) -> gx_prog::op::d02_ir_program_filters::Op {
    Instr {
        op: o,
        args: [a, b, c],
    }
    .encode()
    .expect("the op encodes")
}

/// A program over five hand-built cards:
///
/// 1. a basic land whose `{T}` ability adds `{G}`;
/// 2. a 2/2 creature with a `{2}` ability that grants and attaches;
/// 3. a counter spell at instant speed;
/// 4. a removal spell that deals 3 to any target;
/// 5. a card with nine abilities.
struct Fake<'a> {
    faces: [Face; 6],
    spells: [Option<Spell<'a>>; 6],
    abilities: [&'a [Ability<'a>]; 6],
}

impl<'a> Fake<'a> {
    fn new(spells: [Option<Spell<'a>>; 6], abilities: [&'a [Ability<'a>]; 6]) -> Fake<'a> {
        let mut faces = [Face::default(); 6];
        faces[1].types = ty::LAND;
        faces[1].supertypes = BASIC;
        faces[2].types = ty::CREATURE;
        faces[2].mana_value = 2;
        faces[2].power = 2;
        faces[2].toughness = 2;
        faces[2].keywords = kw::FLASH;
        faces[3].types = ty::INSTANT;
        faces[4].types = ty::INSTANT;
        faces[5].types = ty::CREATURE;
        Fake {
            faces,
            spells,
            abilities,
        }
    }
}

impl Program for Fake<'_> {
    fn face(&self, card: u16, _face: u8) -> Face {
        self.faces[usize::from(card)]
    }
    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        self.spells[usize::from(card)]
    }
    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        self.abilities[usize::from(card)]
            .get(usize::from(i))
            .copied()
    }
}

/// A program with no spell and no ability: only the printed faces.
fn plain() -> Fake<'static> {
    Fake::new([None; 6], [&[]; 6])
}

#[test]
fn a_printed_face_reads_its_own_numbers() {
    let f = CardFacts::build(&plain(), 5);
    let land = f.get(1, 0).expect("a row");
    assert_eq!(land.kind, kind::LAND | kind::BASIC);
    assert!(!land.has(kind::CREATURE));
    assert_eq!(land.mv, 0);
    assert_eq!((land.power, land.toughness), (0, 0));
    assert_eq!(land.produces, 0, "no mana ability to read");
    let creature = f.get(2, 0).expect("a row");
    assert_eq!(creature.kind, kind::CREATURE | kind::FLASH);
    assert_eq!((creature.mv, creature.power, creature.toughness), (2, 2, 2));
    assert_eq!(creature.n_abilities, 0);
    assert!(!creature.more);
}

#[test]
fn an_unclassified_shape_sets_no_bit() {
    // A sorcery with no op this module classifies: no class, no guess.
    let s = Spell {
        timing: Timing::Sorcery,
        ..Spell::EMPTY
    };
    let mut spells: [Option<Spell<'_>>; 6] = [None; 6];
    spells[3] = Some(s);
    let f = CardFacts::build(&Fake::new(spells, [&[]; 6]), 5);
    let row = f.get(3, 0).expect("a row");
    assert_eq!(row.kind, kind::INSTANT, "no effect class, no guess");
    assert_eq!(row.face_damage, 0);
}

#[test]
fn card_zero_and_ids_past_the_table_have_no_row() {
    let f = CardFacts::build(&plain(), 5);
    assert!(f.get(0, 0).is_none(), "card 0 names no card");
    assert!(f.get(6, 0).is_none(), "past the table");
    assert!(f.get(1, 1).is_none(), "a normal layout has one face");
    assert_eq!(f.cards(), 5);
    assert_eq!(f.len(), 5);
    assert!(!f.is_empty());
}

#[test]
fn a_counter_is_a_counter() {
    let ops = [unary(Opcode::Counter, Arg::Ctx(Ctx::Source))];
    let s = Spell {
        ops: &ops,
        ..Spell::EMPTY
    };
    let mut spells: [Option<Spell<'_>>; 6] = [None; 6];
    spells[3] = Some(s);
    let f = CardFacts::build(&Fake::new(spells, [&[]; 6]), 5);
    let row = f.get(3, 0).expect("a row");
    assert_eq!(row.kind, kind::COUNTER | kind::INSTANT);
    assert!(!row.has(kind::REMOVAL));
    assert_eq!(row.face_damage, 0);
}

#[test]
fn a_damage_spell_names_removal_and_its_face_damage() {
    let ops = [ternary(
        Opcode::DealDamage,
        Arg::Ctx(Ctx::Source),
        Arg::Ctx(Ctx::EventA),
        Arg::Imm(3),
    )];
    let targets = [Target::plain(0, 0, true)];
    let s = Spell {
        targets: &targets,
        ops: &ops,
        ..Spell::EMPTY
    };
    let mut spells: [Option<Spell<'_>>; 6] = [None; 6];
    spells[4] = Some(s);
    // The same damage with no target a player can be: a removal spell
    // whose damage never reaches a face.
    let s2 = Spell {
        ops: &ops,
        ..Spell::EMPTY
    };
    spells[5] = Some(s2);
    let f = CardFacts::build(&Fake::new(spells, [&[]; 6]), 5);
    let removal = f.get(4, 0).expect("a row");
    assert!(removal.has(kind::REMOVAL));
    assert_eq!(removal.face_damage, 3, "the literal damage (CR 120.3)");
    let creature_only = f.get(5, 0).expect("a row");
    assert!(creature_only.has(kind::REMOVAL));
    assert_eq!(creature_only.face_damage, 0);
}

#[test]
fn a_trick_is_an_instant_that_pumps_a_creature() {
    let ops = [ternary(
        Opcode::AddEffect,
        Arg::Imm(0),
        Arg::Ctx(Ctx::Source),
        Arg::Imm(1),
    )];
    let targets = [Target::plain(0, ty::CREATURE, false)];
    let pump = Spell {
        targets: &targets,
        ops: &ops,
        ..Spell::EMPTY
    };
    let sorcery = Spell {
        timing: Timing::Sorcery,
        ..pump
    };
    let no_creature = Spell {
        targets: &[],
        ..pump
    };
    let mut spells: [Option<Spell<'_>>; 6] = [None; 6];
    spells[2] = Some(pump);
    spells[3] = Some(sorcery);
    spells[4] = Some(no_creature);
    let f = CardFacts::build(&Fake::new(spells, [&[]; 6]), 5);
    assert!(f.get(2, 0).expect("a row").has(kind::TRICK));
    assert!(
        !f.get(3, 0).expect("a row").has(kind::TRICK),
        "sorcery speed"
    );
    assert!(
        !f.get(4, 0).expect("a row").has(kind::TRICK),
        "no creature target"
    );
}

#[test]
fn the_pips_and_the_x_of_a_cost() {
    let flex = [FlexPip::hybrid(0, 1), FlexPip::two_generic(4)];
    let s = Spell {
        cost: [1, 0, 0, 0, 0, 0, 0, 2],
        x: true,
        ..Spell::EMPTY
    };
    let mut spells: [Option<Spell<'_>>; 6] = [None; 6];
    spells[3] = Some(s);
    let fake = Fake::new(spells, [&[]; 6]);
    let f = {
        // The flex side-list is a `Program` read of the face.
        struct WithFlex<'a>(Fake<'a>, &'a [FlexPip]);
        impl Program for WithFlex<'_> {
            fn face(&self, card: u16, face: u8) -> Face {
                self.0.face(card, face)
            }
            fn spell(&self, card: u16, face: u8) -> Option<Spell<'_>> {
                self.0.spell(card, face)
            }
            fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
                self.0.ability(card, face, i)
            }
            fn flex_pips(&self, card: u16, face: u8) -> &[FlexPip] {
                let _ = (card, face);
                self.1
            }
        }
        CardFacts::build(&WithFlex(fake, &flex), 5)
    };
    let row = f.get(3, 0).expect("a row");
    assert_eq!(
        row.pips,
        [2, 1, 0, 0, 1],
        "a hybrid in both its colours, a two-generic in its own"
    );
    assert_eq!(row.x, 1);
}

#[test]
fn a_mana_ability_reads_what_it_produces() {
    let consts = [
        mana::word(mana::key(0, produce::G.trailing_zeros() as u8, 0), 1),
        mana::word(mana::key(0, mana::CHOSEN, 0), 1),
        mana::word(mana::key(0, mana::NO_TYPE, 0), 1),
    ];
    let ops = [
        ternary(
            Opcode::AddMana,
            Arg::Ctx(Ctx::Source),
            Arg::Const(0),
            Arg::None,
        ),
        ternary(
            Opcode::AddMana,
            Arg::Ctx(Ctx::Source),
            Arg::Const(1),
            Arg::None,
        ),
        ternary(
            Opcode::AddMana,
            Arg::Ctx(Ctx::Source),
            Arg::Const(2),
            Arg::None,
        ),
    ];
    let effect = Spell {
        ops: &ops,
        consts: &consts,
        ..Spell::EMPTY
    };
    let tap = Ability {
        mana: mana_bit(false, true, false, false),
        effect,
        ..Ability::default()
    };
    let mut abilities: [&[Ability<'_>]; 6] = [&[]; 6];
    abilities[1] = std::slice::from_ref(&tap);
    let f = CardFacts::build(&Fake::new([None; 6], abilities), 5);
    let row = f.get(1, 0).expect("a row");
    assert_eq!(row.produces, produce::G, "the constant mana word");
    assert!(row.produces_any, "the chosen colour is not nameable here");
    assert_eq!(row.n_abilities, 1);
    assert!(row.abilities[0].mana);
    assert_eq!(row.abilities[0].cost, 0, "the cost's mana value");
}

#[test]
fn an_ability_reads_its_cost_loyalty_attach_and_grant() {
    let ops = [
        ternary(
            Opcode::AddEffect,
            Arg::Imm(0),
            Arg::Ctx(Ctx::Source),
            Arg::Imm(1),
        ),
        ternary(
            Opcode::AttachTo,
            Arg::Ctx(Ctx::Source),
            Arg::Ctx(Ctx::EventA),
            Arg::None,
        ),
    ];
    let effect = Spell {
        ops: &ops,
        ..Spell::EMPTY
    };
    let costs = [
        Leg {
            kind: leg::LOYALTY_ADD,
            n: 2,
            filter: Target::plain(0, 0, false).filter,
        },
        Leg {
            kind: leg::LOYALTY_REMOVE,
            n: 5,
            filter: Target::plain(0, 0, false).filter,
        },
    ];
    let ab = Ability {
        cost: [1, 1, 0, 0, 0, 0, 0, 3],
        effect,
        costs: &costs,
        ..Ability::default()
    };
    let mut abilities: [&[Ability<'_>]; 6] = [&[]; 6];
    abilities[2] = std::slice::from_ref(&ab);
    let f = CardFacts::build(&Fake::new([None; 6], abilities), 5);
    let row = f.get(2, 0).expect("a row");
    assert_eq!(row.abilities[0].cost, 5, "W U and three generic");
    assert_eq!(row.abilities[0].loyalty, -3, "+2 then -5");
    assert!(row.abilities[0].attach);
    assert!(row.abilities[0].grant);
    assert!(!row.abilities[0].mana);
}

#[test]
fn past_eight_abilities_the_face_says_so() {
    let ab = Ability::default();
    let nine = [ab; 9];
    let mut abilities: [&[Ability<'_>]; 6] = [&[]; 6];
    abilities[5] = &nine;
    let f = CardFacts::build(&Fake::new([None; 6], abilities), 5);
    let row = f.get(5, 0).expect("a row");
    assert_eq!(row.n_abilities, ABILITIES as u8);
    assert!(row.more, "a ninth ability is kept out and flagged");
}

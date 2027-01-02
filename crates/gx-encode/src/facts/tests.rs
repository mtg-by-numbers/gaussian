//! `facts`' unit tests: one hand-built program per classified shape.

use super::*;
use gx_prog::op::{Arg, Ctx, Instr, Opcode};
use gx_prog::spell::{Leg, Target, leg, mana_bit};
use gx_view::ce::part::Face;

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
    let ops = [ternary(
        Opcode::Counter,
        Arg::Ctx(Ctx::Source),
        Arg::Imm(3),
        Arg::None,
    )];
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
        x: 1,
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

fn encode_gxcl(
    ver: u32,
    dim: u32,
    basis_hash: u64,
    entries: &[(i32, [u8; CARDLIB_DIM])],
) -> Vec<u8> {
    let mut out = Vec::with_capacity(24 + entries.len() * (4 + CARDLIB_DIM));
    out.extend_from_slice(b"GXCL");
    out.extend_from_slice(&ver.to_le_bytes());
    out.extend_from_slice(&dim.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    out.extend_from_slice(&basis_hash.to_le_bytes());
    for &(ck, ref v) in entries {
        out.extend_from_slice(&ck.to_le_bytes());
        out.extend_from_slice(v);
    }
    out
}

#[test]
fn cardlib_parse_and_with_cardlib_attach_vectors_by_key() {
    let mut v1 = [0u8; CARDLIB_DIM];
    v1[0] = 42;
    v1[63] = 127;
    let mut v2 = [0u8; CARDLIB_DIM];
    v2[7] = 99;
    let bytes = encode_gxcl(
        1,
        CARDLIB_DIM as u32,
        0x1234_5678_9abc_def0,
        &[(10, v1), (30, v2)],
    );
    let lib = CardLib::parse(&bytes).expect("valid GXCL v1");
    assert_eq!(lib.basis_hash(), 0x1234_5678_9abc_def0);
    assert_eq!(lib.len(), 2);
    assert_eq!(lib.lookup(10), Some(&v1));
    assert_eq!(lib.lookup(20), None);
    assert_eq!(lib.lookup(30), Some(&v2));

    let f = CardFacts::build(&Fake::new([None; 6], [&[]; 6]), 3)
        .with_keys(&[10, 20, 30])
        .expect("keys")
        .with_cardlib(&lib);
    assert_eq!(f.cardlib_hash(), 0x1234_5678_9abc_def0);
    assert_eq!(f.card_vec(0), Some(&[0u8; CARDLIB_DIM]));
    assert_eq!(f.card_vec(1), Some(&v1));
    assert_eq!(f.card_vec(2), Some(&[0u8; CARDLIB_DIM]));
    assert_eq!(f.card_vec(3), Some(&v2));
    assert_eq!(f.card_vec(4), None);
}

#[test]
fn cardlib_parse_rejects_malformed_inputs() {
    let v = [1u8; CARDLIB_DIM];
    let mut bad_magic = encode_gxcl(1, CARDLIB_DIM as u32, 1, &[(1, v)]);
    bad_magic[0] = b'X';
    assert!(CardLib::parse(&bad_magic).is_err());

    assert!(CardLib::parse(&encode_gxcl(2, CARDLIB_DIM as u32, 1, &[(1, v)])).is_err());
    assert!(CardLib::parse(&encode_gxcl(1, 32, 1, &[(1, v)])).is_err());

    let mut trunc = encode_gxcl(1, CARDLIB_DIM as u32, 1, &[(1, v)]);
    trunc.pop();
    assert!(CardLib::parse(&trunc).is_err());

    // Unsorted / duplicate / non-positive keys
    assert!(CardLib::parse(&encode_gxcl(1, CARDLIB_DIM as u32, 1, &[(5, v), (5, v)])).is_err());
    assert!(CardLib::parse(&encode_gxcl(1, CARDLIB_DIM as u32, 1, &[(5, v), (3, v)])).is_err());
    assert!(CardLib::parse(&encode_gxcl(1, CARDLIB_DIM as u32, 1, &[(0, v)])).is_err());

    // Vector lane outside u7 (0..=127)
    let mut bad_lane = v;
    bad_lane[10] = 128;
    assert!(CardLib::parse(&encode_gxcl(1, CARDLIB_DIM as u32, 1, &[(1, bad_lane)])).is_err());
}

#[test]
fn get_by_key_and_card_vec_by_key_resolve_program_and_shared_cardlib() {
    use std::sync::Arc;

    let (mut v1, mut v2, mut v_ext) = ([0u8; CARDLIB_DIM], [0u8; CARDLIB_DIM], [0u8; CARDLIB_DIM]);
    (v1[0], v2[5], v_ext[63]) = (17, 88, 123);
    let bytes = encode_gxcl(
        1,
        CARDLIB_DIM as u32,
        0xfeed_face,
        &[(100, v1), (200, v2), (999, v_ext)],
    );
    let lib = Arc::new(CardLib::parse(&bytes).expect("valid GXCL"));

    // Keys intentionally unsorted to exercise key_index sorting.
    let f = CardFacts::build(&plain(), 3)
        .with_keys(&[200, 100, 300])
        .expect("keys")
        .with_cardlib_shared(Arc::clone(&lib));
    for (k, id) in [
        (200, Some(1)),
        (100, Some(2)),
        (300, Some(3)),
        (0, None),
        (-5, None),
        (999, None),
    ] {
        assert_eq!(f.card_id_by_key(k), id);
    }
    assert_eq!(f.get_by_key(200, 0), f.get(1, 0));
    assert_eq!(f.get_by_key(100, 0), f.get(2, 0));
    assert_eq!((f.get_by_key(100, 1), f.get_by_key(999, 0)), (None, None));
    assert_eq!(f.card_vec_by_key(200), Some(&v2));
    assert_eq!(f.card_vec_by_key(100), Some(&v1));
    assert_eq!(f.card_vec_by_key(300), Some(&[0u8; CARDLIB_DIM]));
    assert_eq!(f.card_vec_by_key(999), Some(&v_ext));
    assert_eq!(f.card_vec_by_key(555), None);

    let only_lib = CardFacts::from_cardlib(lib);
    assert_eq!(
        (only_lib.cardlib_hash(), only_lib.get_by_key(100, 0)),
        (0xfeed_face, None)
    );
    assert_eq!(only_lib.card_vec_by_key(100), Some(&v1));
    assert_eq!(only_lib.card_vec_by_key(999), Some(&v_ext));
    assert_eq!(only_lib.card_vec_by_key(555), None);
}

#[test]
fn with_keys_sparse_allows_zero_and_rejects_duplicates_and_negatives() {
    use std::sync::Arc;
    let base = CardFacts::build(&plain(), 4);
    assert!(base.clone().with_keys(&[10, 20, 10, 40]).is_err());
    assert!(base.clone().with_keys_sparse(&[10, -1, 0, 20]).is_err());
    assert!(base.clone().with_keys_sparse(&[10, 0, 10, 0]).is_err());

    let sparse = base.with_keys_sparse(&[200, 0, 100, 0]).expect("sparse");
    assert!(sparse.has_keys());
    assert_eq!([1, 2, 3, 4].map(|c| sparse.key(c)), [200, 0, 100, 0]);
    assert_eq!(
        [200, 100, 0].map(|k| sparse.card_id_by_key(k)),
        [Some(1), Some(3), None]
    );

    let mut v = [0u8; CARDLIB_DIM];
    v[0] = 77;
    let lib = Arc::new(
        CardLib::parse(&encode_gxcl(1, CARDLIB_DIM as u32, 0x1234, &[(100, v)])).expect("GXCL"),
    );
    let with_lib = sparse.with_cardlib_shared(lib);
    assert_eq!(with_lib.cardlib_hash(), 0x1234);
    assert_eq!(with_lib.card_vec(3), Some(&v));
    assert_eq!(with_lib.card_vec(2), Some(&[0u8; CARDLIB_DIM]));

    let stripped = with_lib.without_cardlib();
    assert!(stripped.has_keys() && stripped.cardlib_hash() == 0);
    assert_eq!(
        (stripped.card_vec(3), stripped.card_vec_by_key(100)),
        (None, None)
    );
    assert!(CardLib::load_file(std::path::Path::new("/nonexistent/cardlib.bin")).is_err());
}

#[test]
fn multi_face_layouts_populate_back_and_split_faces() {
    use gx_view::ce::part::layout;

    struct MultiLayoutProg;
    impl Program for MultiLayoutProg {
        fn layout(&self, card: u16) -> u8 {
            match card {
                1 => layout::TRANSFORMING,
                2 => layout::FLIP,
                3 => layout::MELD,
                4 => layout::ROOM,
                5 => layout::ADVENTURE,
                _ => layout::NORMAL,
            }
        }
        fn face(&self, card: u16, face: u8) -> Face {
            Face {
                types: if face == 0 { ty::CREATURE } else { ty::INSTANT },
                mana_value: (card as u8) * 10 + face,
                power: (card as i16) + i16::from(face),
                toughness: (card as i16) * 2 + i16::from(face),
                ..Face::default()
            }
        }
    }

    let f = CardFacts::build(&MultiLayoutProg, 6)
        .with_keys(&[11, 22, 33, 44, 55, 66])
        .expect("keys");
    for card in [1u16, 2, 3, 5] {
        let f0 = f.get(card, 0).expect("front face");
        let f1 = f.get(card, 1).expect("back face");
        assert_eq!((f0.mv, f0.power), ((card as u8) * 10, card as i16));
        assert_eq!(
            (f1.mv, f1.power, f1.has(kind::INSTANT)),
            ((card as u8) * 10 + 1, card as i16 + 1, true)
        );
        assert!(f.get(card, 2).is_none());
    }
    assert_eq!(f.get_by_key(11, 1), f.get(1, 1));
    for face in 0..=2u8 {
        let rf = f.get(4, face).expect("room face");
        assert_eq!(rf.mv, 40 + face);
    }
    assert!(f.get(4, 3).is_none());
    assert!(f.get(6, 1).is_none());
}

/// CR 118.3, 602.2b: every kind of cost part the program knows is counted, or is one of those with
/// nothing to pay beyond what other facts say.
#[test]
fn no_kind_of_cost_part_is_free_unsaid() {
    let of = |kind: u8| {
        let l = Leg {
            kind,
            n: 1,
            filter: Target::plain(0, 0, false).filter,
        };
        let mut s = Spent::default();
        spend(&l, &mut s);
        s
    };
    for p in part::PARTS.iter().filter(|p| p.kind != 0) {
        let told = match p.does {
            Does::Mana => p.kind != leg::FLEX_PIP,
            Does::Tap | Does::Untap | Does::Show | Does::Loyalty => true,
            _ => p.unpaid(),
        };
        // An X may be announced as 0.
        let free = told || p.takes == Takes::PickX || p.has(part::flag::KEEPS_X | part::flag::ONE);
        if !free && p.kind != gx_prog::spell_legs::REMOVE_COUNTERS_SELF_X {
            assert_ne!(of(p.kind), Spent::default(), "kind {}", p.kind);
        }
        if told {
            assert_eq!(of(p.kind), Spent::default(), "kind {}", p.kind);
        }
    }
    let n = |k| of(k);
    assert_eq!(n(leg::LIFE).life, 1);
    assert_eq!(n(gx_prog::spell_legs::PAY_ENERGY).energy, 1);
    assert_eq!(n(leg::SACRIFICE).objects, 1);
    assert_eq!(n(leg::DISCARD).objects, 1);
    assert_eq!(n(leg::MOVE).objects, 1);
    assert_eq!(n(gx_prog::spell_legs::EXILE_FROM_GRAVEYARD).yard, 1);
    assert!(n(leg::SACRIFICE_SELF).source && n(gx_prog::spell_legs::MOVE_SELF).source);
    assert_eq!(n(gx_prog::spell_legs::SACRIFICE_ALL).objects, u8::MAX);
    assert!(!n(leg::SACRIFICE).lands);
    let mut s = Spent::default();
    let mut land = gx_prog::filter::Filter::ANY;
    let bit = u128::from(ty::LAND) << gx_prog::filter::sig::TYPES;
    (land.n, land.clauses[0].mask, land.clauses[0].want) = (1, bit, bit);
    let l = Leg {
        kind: leg::SACRIFICE,
        n: 1,
        filter: land,
    };
    spend(&l, &mut s);
    assert!(s.lands, "only a land pays it");
}

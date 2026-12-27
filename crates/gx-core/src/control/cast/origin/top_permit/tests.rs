use super::*;
use gx_prog::filter::Filter;
use gx_view::ce::part::{Face, Part, Static};
use gx_view::chars::ch_flag;

const fn rule(kind: u8, n: u8, needs: u16) -> PlayerRule {
    let filter = Filter {
        needs,
        ..Filter::ANY
    };
    PlayerRule { kind, n, filter }
}

/// Card 3's face 1: a rule that is not a permission, then two that are,
/// with filters unlike each other's and [`Filter::ANY`].
const RULES: [PlayerRule; 3] = [
    rule(kind::NO_MAX_HAND, 0, 0),
    rule(kind::PLAY_FROM_TOP, permit::LOOK | permit::ANY_MANA, 1),
    rule(kind::CAST_FROM_HAND_FREE, 0, 2),
];

struct Stub;

impl Program for Stub {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn player_rules(&self, card: u16, face: u8) -> &[PlayerRule] {
        if (card, face) == (3, 1) { &RULES } else { &[] }
    }
}

/// A permission reads its rule from the program by place, the very rule
/// the program holds; one the program lacks grants nothing; and a source
/// carries no filter.
#[test]
fn a_permit_reads_its_rule_from_the_program() {
    let obj = ObjRef {
        slot: 9,
        incarnation: 4,
    };
    let list = Stub.player_rules(3, 1);
    let mut p = Permits::NONE;
    assert_eq!(p.add(obj, (3, 1), list, 0, &mut 0), 2);
    assert_eq!(p.n, 2, "the two play permissions, not the other rule");
    let top = p.of_kind(kind::PLAY_FROM_TOP).next().unwrap();
    assert_eq!((top.obj, top.n), (obj, RULES[1].n));
    assert!(core::ptr::eq(top.rule(&Stub), &list[1]));
    let free = p.of_kind(kind::CAST_FROM_HAND_FREE).next().unwrap();
    assert!(core::ptr::eq(free.rule(&Stub), &list[2]));
    assert_eq!((*top.rule(&Stub), *free.rule(&Stub)), (RULES[1], RULES[2]));
    assert!(!p.any(kind::PLAY_FROM_GRAVE_PER_TYPE));
    let gone = Src { card: 7, ..*top };
    assert_eq!(*gone.rule(&Stub), PlayerRule::NONE);
    assert!(core::mem::size_of::<Src>() <= 16);
}

/// CR 601.3: the same permission over and over takes one place in the list, a different one its own,
/// and no permission is passed by when the list is full: the walk goes on from the first not taken.
#[test]
fn equal_permits_share_a_place_and_the_walk_goes_on() {
    let list = Stub.player_rules(3, 1);
    let (mut p, mut done) = (Permits::NONE, 0);
    let mut nth = 0;
    for slot in 0..6 {
        let obj = ObjRef {
            slot,
            incarnation: 1,
        };
        nth = p.add(obj, (3, 1), list, nth, &mut done);
    }
    assert_eq!((nth, done, p.n), (12, MAX, MAX));
    p.keep_different(&Stub);
    assert_eq!(p.n, 2);
    let before = done;
    nth = 0;
    for slot in 0..6 {
        let obj = ObjRef {
            slot,
            incarnation: 1,
        };
        nth = p.add(obj, (3, 1), list, nth, &mut done);
    }
    assert_eq!((nth, done, p.n), (12, 12, 2 + 12 - before));
    assert!(p.whole().is_ok());
    let full = Permits {
        over: true,
        ..Permits::NONE
    };
    assert!(matches!(full.whole(), Err(StepError::Stall(_))));
}

/// CR 601.3: permissions that spend nothing are one; each use that a permission gives once a turn is its
/// own, however equal the texts are.
#[test]
fn only_permissions_that_spend_nothing_are_equal() {
    use gx_prog::player_rule::limited::ANY_NUMBER;
    static LIST: [PlayerRule; 4] = [
        rule(kind::PLAY_LANDS_FROM_GRAVE, 0, 0),
        rule(kind::PLAY_LIMITED, ANY_NUMBER, 0),
        rule(kind::PLAY_LIMITED, 0, 0),
        rule(kind::PLAY_FROM_GRAVE_PER_TYPE, 0, 0),
    ];
    struct Four;
    impl Program for Four {
        fn face(&self, _: u16, _: u8) -> Face {
            Face::default()
        }
        fn statics(&self, _: u16, _: u8) -> &[Static] {
            &[]
        }
        fn part(&self, _: u16, _: u8) -> Option<Part> {
            None
        }
        fn player_rules(&self, _: u16, _: u8) -> &[PlayerRule] {
            &LIST
        }
    }
    let src = |slot: u16, i: u8| Src {
        obj: ObjRef {
            slot,
            incarnation: 1,
        },
        kind: LIST[usize::from(i)].kind,
        n: LIST[usize::from(i)].n,
        face: 0,
        idx: i,
        card: 5,
    };
    let equal = [0, 1, 2, 3].map(|i| same(&Four, &src(1, i), &src(2, i)));
    assert_eq!(equal, [true, true, false, false]);
}

const SUB_DRAGON: u16 = 41;
const SUB_GOBLIN: u16 = 42;
const SUB_AURA: u16 = 43;

const fn sub_filter(id: u16) -> Filter {
    let mut atoms = [gx_prog::filter::Atom {
        kind: 0,
        cmp: 0,
        value: 0,
        clauses: 0,
    }; gx_prog::filter::MAX_ATOMS];
    atoms[0] = gx_prog::filter::Atom {
        kind: gx_prog::filter::atom::SUBTYPE,
        cmp: gx_prog::filter::cmp::EQ,
        value: id as i16,
        clauses: 0,
    };
    Filter {
        atoms,
        atoms_n: 1,
        needs: gx_prog::filter::needs::SUBTYPES,
        ..Filter::ANY
    }
}

const fn chosen_type_filter() -> Filter {
    let mut atoms = [gx_prog::filter::Atom {
        kind: 0,
        cmp: 0,
        value: 0,
        clauses: 0,
    }; gx_prog::filter::MAX_ATOMS];
    atoms[0] = gx_prog::filter::Atom {
        kind: gx_prog::filter::atom::CHOSEN_TYPE,
        cmp: gx_prog::filter::cmp::EQ,
        value: 1,
        clauses: 0,
    };
    Filter {
        atoms,
        atoms_n: 1,
        needs: gx_prog::filter::needs::SUBTYPES | gx_prog::filter::needs::CHOSEN,
        ..Filter::ANY
    }
}

const SUB_RULES: [PlayerRule; 3] = [
    PlayerRule {
        kind: kind::PLAY_FROM_TOP,
        n: 0,
        filter: sub_filter(SUB_DRAGON),
    },
    PlayerRule {
        kind: kind::PLAY_FROM_TOP,
        n: 0,
        filter: sub_filter(SUB_AURA),
    },
    PlayerRule {
        kind: kind::PLAY_FROM_TOP,
        n: 0,
        filter: chosen_type_filter(),
    },
];

struct SubStub;

impl Program for SubStub {
    fn face(&self, card: u16, _: u8) -> Face {
        let mut f = Face {
            types: ty::CREATURE,
            ..Face::default()
        };
        if card == 3 {
            f.keywords = chars::kw::CHANGELING;
        }
        f
    }
    fn subtypes(&self, card: u16, _: u8) -> gx_prog::filter::Subtypes {
        match card {
            1 => [SUB_DRAGON, 0, 0, 0],
            2 => [SUB_GOBLIN, 0, 0, 0],
            _ => [0; 4],
        }
    }
    fn subtype_types(&self, id: u16) -> u16 {
        match id {
            SUB_DRAGON | SUB_GOBLIN => ty::CREATURE,
            SUB_AURA => ty::ENCHANTMENT,
            _ => 0,
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn player_rules(&self, card: u16, face: u8) -> &[PlayerRule] {
        if (card, face) == (9, 0) {
            &SUB_RULES
        } else {
            &[]
        }
    }
}

/// CR 601.3, 607.2, 702.73a: `passes` fills subtypes, expands changeling for
/// creature subtypes (and not non-creature subtypes), and reads a source's
/// chosen creature type.
#[test]
fn passes_checks_printed_subtypes_changeling_and_chosen_type() {
    use gx_state::store::d06_layers::ChEntry;
    use gx_state::store::n2;
    let mut g = n2::Store::EMPTY;
    let mut d = n2::Derived::ZERO;
    let mut log = ();
    let src_obj = ObjRef {
        slot: 4,
        incarnation: 1,
    };
    let mk = |idx| Src {
        obj: src_obj,
        kind: kind::PLAY_FROM_TOP,
        n: 0,
        face: 0,
        idx,
        card: 9,
    };
    let dragon_rule = mk(0);
    let aura_rule = mk(1);
    let chosen_rule = mk(2);
    let mut ch = ChEntry::ZERO;
    ch.flags = ch_flag::ALL_CREATURE_TYPES;

    // Printed subtype matches; other subtype does not.
    assert!(passes(&SubStub, &mut g, 0, 1, None, &dragon_rule));
    assert!(!passes(&SubStub, &mut g, 0, 2, None, &dragon_rule));
    // Changeling matches creature subtype (via printed keyword and via ChEntry),
    // and never matches a non-creature subtype.
    assert!(passes(&SubStub, &mut g, 0, 3, None, &dragon_rule));
    assert!(passes(&SubStub, &mut g, 0, 3, Some(ch), &dragon_rule));
    assert!(!passes(&SubStub, &mut g, 0, 3, None, &aura_rule));
    assert!(!passes(&SubStub, &mut g, 0, 3, Some(ch), &aura_rule));

    // Chosen creature type (CR 607.2): record Goblin on `src_obj`.
    g.slots[usize::from(src_obj.slot)].incarnation = src_obj.incarnation;
    g.slots[usize::from(src_obj.slot)].zone = zone::battlefield(2);
    let ev = Event::new(K::LinkSet, 1)
        .with_a(src_obj.to_u32())
        .with_b(u32::from(crate::marks::link::CHOSEN_TYPE) | (u32::from(SUB_GOBLIN) << 16));
    gx_state::event::emit::emit::<gx_state::journal::Undo, (), _>(
        &mut g,
        &mut d,
        &mut log,
        &ev,
        &[],
    )
    .expect("link set");
    assert!(!passes(&SubStub, &mut g, 0, 1, None, &chosen_rule));
    assert!(passes(&SubStub, &mut g, 0, 2, None, &chosen_rule));
    assert!(passes(&SubStub, &mut g, 0, 3, None, &chosen_rule));
    assert!(passes(&SubStub, &mut g, 0, 3, Some(ch), &chosen_rule));
}

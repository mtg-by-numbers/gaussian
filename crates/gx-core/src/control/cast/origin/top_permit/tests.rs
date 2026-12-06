use super::*;
use gx_prog::filter::Filter;
use gx_view::ce::part::{Face, Part, Static};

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
    p.add(obj, 2, (3, 1), list);
    assert_eq!(p.n, 2, "the two play permissions, not the other rule");
    let top = p.of_kind(kind::PLAY_FROM_TOP).next().unwrap();
    assert_eq!((top.obj, top.seat, top.n), (obj, 2, RULES[1].n));
    assert!(core::ptr::eq(top.rule(&Stub), &list[1]));
    let free = p.of_kind(kind::CAST_FROM_HAND_FREE).next().unwrap();
    assert!(core::ptr::eq(free.rule(&Stub), &list[2]));
    assert_eq!((*top.rule(&Stub), *free.rule(&Stub)), (RULES[1], RULES[2]));
    assert!(!p.any(kind::PLAY_FROM_GRAVE_PER_TYPE));
    let gone = Src { card: 7, ..*top };
    assert_eq!(*gone.rule(&Stub), PlayerRule::NONE);
    assert!(core::mem::size_of::<Src>() <= 16);
}

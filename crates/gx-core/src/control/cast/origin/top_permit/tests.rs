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
    rule(kind::HAND_SIZE, 0, 0),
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
    let top = Src {
        obj,
        kind: list[1].kind,
        n: list[1].n,
        face: 1,
        idx: 1,
        card: 3,
        number: 0,
    };
    let free = Src {
        obj,
        kind: list[2].kind,
        n: list[2].n,
        face: 1,
        idx: 2,
        card: 3,
        number: 0,
    };
    assert!(core::ptr::eq(top.rule(&Stub), &list[1]));
    assert!(core::ptr::eq(free.rule(&Stub), &list[2]));
    assert_eq!((*top.rule(&Stub), *free.rule(&Stub)), (RULES[1], RULES[2]));
    let gone = Src { card: 7, ..top };
    assert_eq!(*gone.rule(&Stub), PlayerRule::NONE);
    assert!(core::mem::size_of::<Src>() <= 16);
}

/// CR 601.3: streaming permissions visits every distinct permission without a fixed
/// pool cap — past 8 and past [`PAGE`] — and stops early on `Break`.
#[test]
fn each_walk_streams_past_eight_and_past_page_with_early_break() {
    use gx_state::store::n2;
    use gx_state::zone::{Cause, Pos, pack_dest};
    use gx_view::derive::PullCx;

    const DISTINCT_PERMS: [PlayerRule; 4] = [
        rule(kind::PLAY_FROM_TOP, 0, 0),
        rule(kind::CAST_FROM_HAND_FREE, 0, 0),
        rule(kind::PLAY_FROM_GRAVE_PER_TYPE, 0, 0),
        rule(kind::PLAY_LIMITED, limited::GRAVE, 0),
    ];

    struct Many;
    impl Program for Many {
        fn has_player_rules(&self) -> bool {
            true
        }
        fn has_play_permits(&self) -> bool {
            true
        }
        fn face(&self, _: u16, _: u8) -> Face {
            Face {
                types: ty::ARTIFACT,
                ..Face::default()
            }
        }
        fn statics(&self, _: u16, _: u8) -> &[Static] {
            &[]
        }
        fn part(&self, _: u16, _: u8) -> Option<Part> {
            None
        }
        fn player_rules(&self, card: u16, _: u8) -> &[PlayerRule] {
            let i = usize::from(card) % DISTINCT_PERMS.len();
            &DISTINCT_PERMS[i..=i]
        }
    }

    let mut g = n2::Store::EMPTY;
    let mut d = n2::Derived::ZERO;
    let mut s = gx_state::scratch::n2::Scratch::ZERO;
    let mut log = ();
    let bf = zone::battlefield(2);
    // Put 25 distinct permanents (past 8 and past PAGE = 16) on seat 0's battlefield.
    for idx in 0..25u16 {
        let slot = g.alloc_slot().expect("slot");
        let obj = ObjRef {
            slot,
            incarnation: 0,
        };
        let ev = Event::zone_move(
            idx + 1,
            obj.to_u32(),
            pack_dest(bf, Pos::Bottom),
            Cause::Create,
        )
        .with_seat(0)
        .with_b(u32::from(idx + 1));
        gx_state::event::emit::emit::<gx_state::journal::Undo, (), _>(
            &mut g,
            &mut d,
            &mut log,
            &ev,
            &[],
        )
        .expect("move to bf");
    }
    PullCx::new(&Many, &mut s)
        .pull(&g, &mut d, ViewId::Chars)
        .expect("pull chars");

    let mut visited = [0u16; 32];
    let mut count = 0usize;
    let v = d.view();
    let res = each_walk(
        &Many,
        &mut g,
        &v,
        0,
        |_| true,
        |_, s| {
            visited[count] = s.obj.slot;
            count += 1;
            ControlFlow::<()>::Continue(())
        },
    );
    assert!(res.is_continue());
    assert_eq!(count, 25, "all 25 permissions visited without any pool cap");
    for (i, &slot) in visited[..count].iter().enumerate() {
        assert_eq!(usize::from(slot), i);
    }

    // Early break stops on the 19th permission (inside the second page).
    let mut seen = 0usize;
    let found = each_walk(
        &Many,
        &mut g,
        &v,
        0,
        |_| true,
        |_, s| {
            seen += 1;
            if s.obj.slot == 18 {
                ControlFlow::Break(s.obj.slot)
            } else {
                ControlFlow::Continue(())
            }
        },
    );
    assert_eq!(found, ControlFlow::Break(18));
    assert_eq!(seen, 19);

    // Seat 1 has zero permissions: visits nothing.
    let mut opp_seen = 0usize;
    let _ = each_walk(
        &Many,
        &mut g,
        &v,
        1,
        |_| true,
        |_, _| {
            opp_seen += 1;
            ControlFlow::<()>::Continue(())
        },
    );
    assert_eq!(opp_seen, 0);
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
            1 => [SUB_DRAGON, 0, 0, 0, 0, 0],
            2 => [SUB_GOBLIN, 0, 0, 0, 0, 0],
            _ => [0; gx_prog::filter::SUBTYPE_CELLS],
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
        number: 0,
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

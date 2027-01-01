use super::*;
use crate::marks::link::PERMIT_TYPES;
use gx_prog::casting::flag;
use gx_prog::filter::{Clause, Filter, patch, sig};
use gx_prog::player_rule::PlayerRule;
use gx_prog::subtype_kinds::ty;
use gx_state::event::{Event, EventKind as K};
use gx_state::store::n2;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Static};
use gx_view::derive::PullCx;

/// The card with the rules, a spell they pass and one they do not.
const GIVER: u16 = 5;
const FITS: u16 = 6;
const OTHER: u16 = 7;

const fn rule(kind: u8, n: u8) -> PlayerRule {
    let bit = (ty::ENCHANTMENT as u128) << sig::TYPES;
    let mut filter = Filter::ANY;
    filter.clauses[0] = Clause {
        mask: bit,
        want: bit,
        patch: patch::NONE,
    };
    filter.n = 1;
    PlayerRule { kind, n, filter }
}

const RULES: [PlayerRule; 3] = [
    rule(kind::COST_INSTEAD, instead::YOUR_TURN),
    rule(kind::HAND_SIZE, 0),
    rule(kind::COST_INSTEAD, instead::ONCE),
];

const fn record(flags: u32) -> Casting {
    Casting {
        flags,
        ..Casting::NONE
    }
}

/// The giver's own alternative cost stands between the two it gives.
const RECORDS: [Casting; 3] = [
    record(flag::GIVEN),
    record(flag::ALTERNATIVE),
    record(flag::GIVEN | flag::MANA_VALUE),
];

struct Book;

impl Program for Book {
    fn has_player_rules(&self) -> bool {
        true
    }
    fn has_play_permits(&self) -> bool {
        true
    }
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            OTHER => ty::CREATURE,
            _ => ty::ENCHANTMENT,
        };
        Face {
            types,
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
        if card == GIVER { &RULES } else { &[] }
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if card == GIVER { &RECORDS } else { &[] }
    }
}

const FIRST: RecAt = RecAt {
    card: GIVER,
    face: 0,
    nth: 0,
};
const SECOND: RecAt = RecAt { nth: 1, ..FIRST };

fn put(g: &mut n2::Store, d: &mut n2::Derived, ev: &Event) {
    gx_state::event::emit::emit::<gx_state::journal::Undo, (), _>(g, d, &mut (), ev, &[])
        .expect("an event");
}

/// A game with a giver of seat 0 in slots 0 and 1 and one of seat 1 in slot 2.
fn game() -> (n2::Store, n2::Derived) {
    let (mut g, mut d) = (n2::Store::EMPTY, n2::Derived::ZERO);
    for (i, seat) in [(0u16, 0u8), (1, 0), (2, 1)] {
        let slot = g.alloc_slot().expect("a slot");
        let at = pack_dest(zone::battlefield(2), Pos::Bottom);
        let ev =
            Event::zone_move(i + 1, u32::from(slot), at, Cause::Create).with_b(u32::from(GIVER));
        put(&mut g, &mut d, &ev);
        g.slots[usize::from(slot)].set_controller(seat);
    }
    let mut s = gx_state::scratch::n2::Scratch::ZERO;
    PullCx::new(&Book, &mut s)
        .pull(&g, &mut d, ViewId::Chars)
        .expect("the characteristics");
    (g, d)
}

/// Checks the ways a seat, in its turn or not, has to pay for `card`: each the slot that gives it and the cost.
fn check(g: &mut n2::Store, d: &n2::Derived, who: (u8, bool), card: u16, want: &[(u16, RecAt)]) {
    let mut n = 0;
    let _ = each_way(&Book, g, &d.view(), who, plain(card), |at, src, _| {
        assert_eq!(want.get(n), Some(&(src.slot, at)), "way {n}");
        n += 1;
        ControlFlow::<()>::Continue(())
    });
    assert_eq!(n, want.len());
}

/// The spell `card` is as its face says, from no zone.
fn plain(card: u16) -> Cast {
    Cast {
        id: (card, 0),
        entry: None,
        from: None,
    }
}

/// CR 118.9: a player has the costs of their own permanents, for the spells a rule passes, and a rule for their
/// own turns only then.
#[test]
fn a_seat_has_the_costs_its_permanents_give_for_the_spells_they_name() {
    let (mut g, d) = game();
    let all = [(0, FIRST), (0, SECOND), (1, FIRST), (1, SECOND)];
    check(&mut g, &d, (0, true), FITS, &all);
    check(&mut g, &d, (0, true), OTHER, &[]);
    check(&mut g, &d, (1, false), FITS, &[(2, SECOND)]);
}

/// CR 400.7, 514.2: a use is one rule's of one permanent; a rule without a limit has none.
#[test]
fn a_use_is_spent_for_one_rule_of_one_permanent() {
    let (mut g, mut d) = game();
    let v = d.view();
    let mut row = None;
    let _ = each_way(&Book, &mut g, &v, (0, true), plain(FITS), |at, src, r| {
        assert_eq!(r.is_some(), at == SECOND);
        if (at, src.slot) == (SECOND, 1) {
            row = r.map(|r| (src, r));
        }
        ControlFlow::<()>::Continue(())
    });
    let (src, row) = row.expect("a row to write");
    let ev = Event::new(K::LinkSet, 9)
        .with_a(src.to_u32())
        .with_b(u32::from(PERMIT_TYPES) | u32::from(row) << 16);
    put(&mut g, &mut d, &ev);
    let left = [(0, FIRST), (0, SECOND), (1, FIRST)];
    check(&mut g, &d, (0, true), FITS, &left);
}

/// CR 118.9: a rule names a cost the card gives, never the card's own, and a place outlives the frame's bytes.
#[test]
fn a_place_names_a_given_record_and_reads_back() {
    assert_eq!(FIRST.of(&Book), RECORDS.first());
    assert_eq!(SECOND.of(&Book), RECORDS.get(2));
    assert_eq!(RecAt { nth: 2, ..FIRST }.of(&Book), None);
    for at in [
        FIRST,
        SECOND,
        RecAt {
            face: OF_PERMIT,
            nth: 14,
            ..FIRST
        },
    ] {
        let place = at.place().expect("a place");
        assert_ne!(place, 0);
        assert_eq!(RecAt::read(place, GIVER), Some(at));
    }
    assert_eq!(RecAt { nth: 15, ..FIRST }.place(), None);
    assert_eq!(RecAt::read(0, GIVER), None);
}

#[test]
fn would_auto_take_rolls_back_when_propose_pushes_replace_frame() {
    use gx_prog::spell::{Spell, Timing};
    use gx_state::journal::Undo;
    use gx_state::rng::{Rng, Xoshiro256};
    use gx_view::repl_index::{ReplDef, class, filter, flags, qual, routine};

    const REPL_CARD: u16 = 8;
    const REPL: [ReplDef; 1] = [ReplDef {
        kind: K::ZoneMove,
        zq: 1 << gx_state::zone::ZoneClass::ToStack as u16,
        qualifier: qual::ANY,
        class: class::OTHER,
        flags: flags::OPTIONAL,
        routine: routine::code(routine::DROP, 0),
        affected: filter::ANY,
        source: filter::ANY,
    }];

    struct ReplBook;
    impl Program for ReplBook {
        fn has_player_rules(&self) -> bool {
            true
        }
        fn attraction_subtype(&self) -> u16 {
            1
        }
        fn lights(&self, card: u16, _: u8) -> u8 {
            u8::from(card == FITS)
        }
        fn face(&self, card: u16, _: u8) -> Face {
            let types = match card {
                FITS => ty::ENCHANTMENT,
                _ => ty::ARTIFACT,
            };
            Face {
                types,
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
            if card == GIVER { &RULES } else { &[] }
        }
        fn casting(&self, card: u16, _: u8) -> &[Casting] {
            if card == GIVER { &RECORDS } else { &[] }
        }
        fn repl_defs(&self, card: u16, _: u8) -> &[ReplDef] {
            if card == REPL_CARD { &REPL } else { &[] }
        }
        fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
            (card == FITS).then_some(Spell {
                cost: [0; 8],
                additional: [0; 8],
                targets: &[],
                timing: Timing::Instant,
                ops: &[],
                consts: &[],
                regs: 0,
                routine: 0,
                modes: 0,
                x: 0,
                divide: 0,
                gift: false,
            })
        }
    }

    let (mut g, mut d) = (n2::Store::EMPTY, n2::Derived::ZERO);
    for (i, card, z) in [
        (1u16, GIVER, zone::battlefield(2)),
        (2, REPL_CARD, zone::battlefield(2)),
        (3, FITS, zone::exile(2)),
    ] {
        let slot = g.alloc_slot().expect("slot");
        let ev = Event::zone_move(i, u32::from(slot), pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card));
        put(&mut g, &mut d, &ev);
        g.slots[usize::from(slot)].set_controller(0);
    }
    let mut walk = gx_state::scratch::n2::Scratch::ZERO;
    let mut rng = Rng::new(Xoshiro256::from_seed(1));
    let mut no_log = ();
    let mut env = crate::control::Env::new(&mut rng, &ReplBook, &mut walk);
    let mut cx = Ctx::<Undo, (), n2::Store, Rng>::new(&mut g, &mut d, &mut no_log, &mut env);

    let arg = crate::control::cast::operand(2, 0, 0);
    let got = would_auto_take(&mut cx, 0, arg).expect("probe");
    assert!(!got);
    assert_eq!(
        g.control.depth, 0,
        "Replace and Cast frames must be rolled back"
    );
    assert_eq!(g.mark_buffer.open_marks(), 0, "open marks must be restored");
    assert_eq!(g.mark_buffer.head(), 0, "journal length must be restored");
    assert_eq!(g.slots[2].zone, zone::exile(2), "card must stay in exile");
}

#[test]
fn begin_open_rolls_back_mark_and_frame_when_burn_stalls() {
    use gx_state::journal::Undo;
    use gx_state::rng::{Rng, Xoshiro256};

    const GRAVE_RULE: [PlayerRule; 1] = [rule(kind::PLAY_FROM_GRAVE_PER_TYPE, 0)];
    struct GraveBook;
    impl Program for GraveBook {
        fn has_player_rules(&self) -> bool {
            true
        }
        fn has_play_permits(&self) -> bool {
            true
        }
        fn face(&self, _: u16, _: u8) -> Face {
            Face {
                types: ty::ENCHANTMENT,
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
            if card == GIVER { &GRAVE_RULE } else { &[] }
        }
        fn spell(&self, card: u16, _: u8) -> Option<gx_prog::spell::Spell<'_>> {
            (card == FITS).then_some(gx_prog::spell::Spell {
                cost: [0; 8],
                additional: [0; 8],
                targets: &[],
                timing: gx_prog::spell::Timing::Instant,
                ops: &[],
                consts: &[],
                regs: 0,
                routine: 0,
                modes: 0,
                x: 0,
                divide: 0,
                gift: false,
            })
        }
    }

    let (mut g, mut d) = (n2::Store::EMPTY, n2::Derived::ZERO);
    let giver_slot = g.alloc_slot().expect("giver slot");
    put(
        &mut g,
        &mut d,
        &Event::zone_move(
            1,
            u32::from(giver_slot),
            pack_dest(zone::battlefield(2), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(GIVER)),
    );
    g.slots[usize::from(giver_slot)].set_controller(0);
    let card_slot = g.alloc_slot().expect("card slot");
    put(
        &mut g,
        &mut d,
        &Event::zone_move(
            2,
            u32::from(card_slot),
            pack_dest(zone::graveyard(0), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(FITS)),
    );

    // Fill the links pool to capacity with unrelated links so top_permit::burn's LinkSet stalls.
    let cap = g.links.len();
    for i in 0..cap {
        let ev = Event::new(K::LinkSet, 10 + i as u16)
            .with_a(
                ObjRef {
                    slot: card_slot,
                    incarnation: g.slots[usize::from(card_slot)].incarnation,
                }
                .to_u32(),
            )
            .with_b((100 + i as u32) | (1u32 << 16));
        put(&mut g, &mut d, &ev);
    }

    let mut walk = gx_state::scratch::n2::Scratch::ZERO;
    let mut rng = Rng::new(Xoshiro256::from_seed(1));
    let mut no_log = ();
    let mut env = crate::control::Env::new(&mut rng, &GraveBook, &mut walk);
    let mut cx = Ctx::<Undo, (), n2::Store, Rng>::new(&mut g, &mut d, &mut no_log, &mut env);

    // Face 3 = enchantment in TYPES_OF; mode GRAVE_TYPE burns a PERMIT_TYPES link.
    let arg = crate::control::cast::operand(card_slot, 3, crate::control::cast::origin::GRAVE_TYPE);
    let err = crate::control::cast::begin::begin(&mut cx, 0, arg);
    assert!(
        matches!(err, Err(StepError::Stall(_))),
        "expected links capacity stall, got {err:?}"
    );
    assert_eq!(
        g.control.depth, 0,
        "begin::open must roll back Cast frame on error"
    );
    assert_eq!(
        g.mark_buffer.open_marks(),
        0,
        "begin::open must roll back mark on error"
    );
    assert_eq!(
        g.mark_buffer.head(),
        0,
        "begin::open must roll back journal on error"
    );
}

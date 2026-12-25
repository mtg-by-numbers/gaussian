//! Tests of what a question reads from a graveyard cost (CR 108.2, 601.2a, 702.138a).

use super::*;
use gx_state::event::mana as unit_word;

const CARD: u128 = 1 << (sig::STATUS + is::CARD);

/// A filter of one clause that looks at `mask` and wants `want`.
fn of(mask: u128, want: u128) -> Filter {
    let mut f = Filter {
        n: 1,
        ..Filter::ANY
    };
    f.clauses[0] = Clause {
        mask,
        want,
        patch: patch::NONE,
    };
    f
}

/// `f`, for objects other than the source.
fn other(mut f: Filter) -> Filter {
    f.atoms[0] = Atom {
        kind: atom::SOURCE,
        cmp: cmp::NE,
        value: 1,
        clauses: 1,
    };
    f.atoms_n = 1;
    f
}

#[test]
fn a_card_is_any_card_and_not_a_card_is_none() {
    for cast in [false, true] {
        assert!(any_card(&Filter::ANY, cast));
        assert!(any_card(&of(CARD, CARD), cast));
        // "Not a card", a kind of card, and a card of no such kind.
        assert!(!any_card(&of(CARD, 0), cast));
        assert!(!any_card(&of(CARD | 1, CARD | 1), cast));
        assert!(!any_card(&of(CARD | 1, CARD), cast));
    }
}

#[test]
fn another_card_is_any_card_for_a_spell_only() {
    let f = other(of(CARD, CARD));
    assert!(any_card(&f, true) && !any_card(&f, false));
    let mut me = f;
    me.atoms[0].cmp = cmp::EQ;
    assert!(!any_card(&me, true));
}

/// Six creatures with "{T}, tap another creature: one mana", and `left` of them left for the
/// play, whose cost is `generic`: some work for the judge.
fn pairs(left: u8, generic: u8) -> Asked {
    let mut a = Asked::new();
    for obj in 0..6 {
        a.obj(u16::from(obj) + 7).unwrap();
        let another = Take {
            from: 0b111111 & !(1 << obj),
            n: 1,
            how: How::Tap,
        };
        let green = unit_word::word(unit_word::key(0, 4, unit_word::GENERIC), 1);
        let add = Yield {
            words: [green, 0],
            ..Yield::default()
        };
        a.add_use(Use {
            obj,
            tap: true,
            most: 1,
            takes: [another, Take::default()],
            add,
            ..Use::default()
        })
        .unwrap();
    }
    let own = Take {
        from: 0b111111,
        n: left,
        how: How::Tap,
    };
    a.add_own(own).unwrap();
    a.set_total([0, 0, 0, 0, 0, 0, 0, generic], 0);
    a
}

#[test]
fn equal_objects_have_the_same_answer_and_others_are_not_taken_for_equal() {
    let mut a = pairs(1, 2);
    // The last can tap for nothing: it is not like the others, but still pays for them.
    a.uses[5].most = 0;
    for x in 0..6 {
        for y in 0..6 {
            assert_eq!(a.equals(x, y), x == y || x < 5 && y < 5, "{x} {y}");
            let gone = |i: usize| Change {
                gone: 1 << i,
                ..Change::default()
            };
            if a.equals(x, y) {
                assert_eq!(a.says(&gone(x)), a.says(&gone(y)));
            }
        }
    }
    // Any one thing that tells two of them apart.
    let mut others = [(); 6].map(|()| pairs(1, 2));
    others[0].q.tapped = 1;
    others[1].q.gone = 1;
    others[2].own[0].from ^= 1;
    others[3].strays = 1;
    others[4].limits[0] = 7;
    others[5].uses[2].takes[0].from ^= 1;
    for (i, b) in others.iter().enumerate() {
        assert!(!b.equals(0, 1), "{i}");
        assert!(b.equals(3, 4), "{i}");
    }
}

#[test]
fn a_share_of_the_work_never_makes_a_wrong_answer() {
    let none = Change::default();
    let mut unknown = 0;
    for (left, generic) in (0..7).flat_map(|l| (0..5).map(move |g| (l, g))) {
        let a = pairs(left, generic);
        for n in [1, 6, 4096] {
            match a.share(n).says(&none) {
                Answer::Unknown(_) => unknown += 1,
                said => assert_eq!(said, a.says(&none), "{left} {generic} {n}"),
            }
        }
    }
    assert!(unknown > 0, "the smallest share runs out");
}

#[test]
fn the_objects_equal_to_each_are_a_group_and_name_what_it_holds() {
    let mut a = pairs(1, 2);
    a.uses[5].most = 0;
    for (i, u) in a.uses.iter_mut().take(6).enumerate() {
        u.tag = i as u8;
    }
    let like = a.like();
    assert_eq!(like[..7], [31, 31, 31, 31, 31, 32, 0]);
    assert_eq!([0, 4, 5, 6].map(|x| a.held(x)), [1, 16, 32, 0]);
    a.uses[0].tag = MANY;
    a.rows[0][1] = 2;
    a.rows[0][3] = 9;
    assert_eq!(a.held(0), 1 << 2 | 1 << 9);
}

#[test]
fn equal_objects_whose_abilities_are_numbered_otherwise_are_no_twins() {
    let a = pairs(1, 2);
    assert_eq!(a.twins(), a.like());
    // The judge does not read the number: the object is still equal.
    let mut b = a;
    b.uses[1].tag = 3;
    assert_eq!(b.like(), a.like());
    assert_eq!(b.twins()[..3], [61, 2, 61]);
    // One use for several types, whose abilities stand in another order.
    let mut c = a;
    c.uses.iter_mut().take(6).for_each(|u| u.tag = MANY);
    c.rows[..6]
        .iter_mut()
        .for_each(|by| by[..2].copy_from_slice(&[1, 2]));
    assert_eq!(c.twins(), a.like());
    c.rows[1][..2].copy_from_slice(&[2, 1]);
    assert_eq!((c.like(), c.held(0)), (a.like(), c.held(1)));
    assert_eq!(c.twins()[..3], [61, 2, 61]);
}

/// Whoever asks: what counts a graveyard hides no yes that there is without it (CR 601.2g, 605.3a),
/// though the question with it runs out.
#[test]
fn what_counts_a_graveyard_hides_no_yes_however_it_is_asked() {
    let none = Change::default();
    let (mut hidden, mut found) = (0, 0);
    for (left, generic) in (0..7).flat_map(|l| (0..5).map(move |g| (l, g))) {
        let a = pairs(left, generic);
        let mut b = a;
        b.turn = turn::YARD;
        for slot in 90..94 {
            let obj = b.obj(slot).unwrap();
            let u = Use {
                obj,
                tap: true,
                most: 1,
                ..a.uses[0]
            };
            b.add_use(Use {
                takes: Use::default().takes,
                fee: 0,
                ..u
            })
            .unwrap();
        }
        (b.turn, b.more) = (turn::BOTH, true);
        b.sort();
        for n in (0..13).map(|k| 1 << k) {
            let (a, b) = (a.share(n), b.share(n));
            // Both together cost no more than one question may.
            let mut spent = Plan::NONE;
            b.ask(&mut spent);
            let uses = b.n as u32;
            assert!(
                spent.nodes * uses <= b.work + 2 * uses,
                "{left} {generic} {n}"
            );
            let all = b.all().says(&none);
            let said = b.says(&none);
            if a.says(&none) == Answer::Yes {
                hidden += u32::from(all != Answer::Yes);
                let mut plan = Plan::NONE;
                assert_eq!(said, Answer::Yes, "{left} {generic} {n}");
                assert_eq!(b.ask(&mut plan), Answer::Yes);
                assert_eq!(b.counted(&none).0, Answer::Yes);
                assert!(b.way(&none).is_ok());
            } else {
                found += u32::from(said == Answer::Yes);
                assert!(said == all || said == Answer::Unknown(Why::Budget));
            }
        }
    }
    assert!(hidden > 0, "the larger question runs out somewhere");
    assert!(found > 0, "the smaller one leaves something to find");
}

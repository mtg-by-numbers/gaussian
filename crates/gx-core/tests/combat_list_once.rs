//! An attack or block list is made once for each decision that is posed
//! (CR 508.1, 508.1a, 509.1, 509.1a, 509.1d, 702.111b). The handler lists the
//! seat's options to learn whether it is asked at all, and `pose` takes that
//! list from `env.legal` instead of listing again. The list, its count and
//! its tag stay what a fresh enumeration gives. Every engine call runs armed
//! with zero allocations.

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_core::legal;
use gx_state::event::EmitStore;

/// The list `w` keeps for `d` in its scratch, when it keeps one.
fn posed(w: &W, d: &Decision) -> Option<Vec<u32>> {
    legal::posed(&*w.x, &*w.g, d).map(<[u32]>::to_vec)
}

/// The list as a fresh `legal::fill` makes it (the buffer is overwritten).
fn fresh(w: &mut W, d: &Decision) -> Vec<u32> {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
    let f = cx.frame(d.frame).unwrap();
    let n = legal::fill(&mut cx, f, d.kind) as usize;
    cx.env.legal[..n].to_vec()
}

/// The decision of `kind` the game reaches, and the calls the engine made
/// for combat checks in the step that posed it.
fn reach(w: &mut W, kind: DecisionKind) -> (Decision, u32) {
    let mut o = w.step();
    loop {
        let Outcome::Decision(d) = o else {
            panic!("no {kind:?}: {o:?}");
        };
        if d.kind == kind {
            return (d, w.book.check_calls.get());
        }
        w.book.check_calls.set(0);
        o = w.apply(&d, 0);
    }
}

fn to_blocks(w: &mut W, pairs: &[(ObjRef, u8)]) -> Decision {
    let o = w.declare_attackers(pairs);
    match w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) {
        Outcome::Decision(d) => d,
        o => panic!("expected declare blockers: {o:?}"),
    }
}

/// The list a decision posed is the list made again, for attack and block
/// decisions over a few boards, and its tag answers `posed`.
#[test]
fn a_posed_combat_list_is_the_list_made_again() {
    for (seed, atk, blk) in [(1, 1, 1), (2, 3, 2), (3, 5, 4), (4, 0, 0)] {
        let mut w = W::new(seed);
        let a = w.active();
        let def = next_seat(a);
        let attackers: Vec<ObjRef> = (0..atk).map(|_| w.create(BEAR, a)).collect();
        for _ in 0..blk {
            w.create(BEAR, def);
        }
        w.create(MENACE_PLAIN, a);
        let mut d = w.to(DecisionKind::DeclareAttackers);
        let got = posed(&w, &d).expect("an attack list is kept");
        assert_eq!(got, fresh(&mut w, &d), "attack, board {seed}");
        assert_eq!(got.len(), d.count as usize);
        assert_eq!(got, w.codes(&d));
        let pairs: Vec<(ObjRef, u8)> = attackers.iter().map(|&o| (o, def)).collect();
        for &(o, t) in &pairs {
            let Outcome::Decision(n) = w.pick(&d, attack_code(o, u32::from(t))) else {
                panic!("expected a decision");
            };
            d = n;
            if d.kind != DecisionKind::DeclareAttackers {
                break;
            }
            assert_eq!(posed(&w, &d).unwrap(), fresh(&mut w, &d));
        }
        if d.kind == DecisionKind::DeclareAttackers {
            let o = w.pick(&d, code(class::DONE, 0));
            let Outcome::Decision(n) = w.until(o, |_, n| n.kind == DecisionKind::DeclareBlockers)
            else {
                continue;
            };
            d = n;
        }
        if d.kind == DecisionKind::DeclareBlockers {
            assert_eq!(posed(&w, &d).unwrap(), fresh(&mut w, &d), "block, board {seed}");
        }
    }
}

/// A seat with no attacker or blocker is not asked; an owed menace block with
/// no second blocker is still an error (CR 508.1, 509.1, 702.111b).
#[test]
fn a_seat_with_no_attacker_or_blocker_is_not_asked() {
    let mut w = W::new(11);
    let a = w.active();
    // No attacker: no declaration is posed in the turn.
    let o = w.step();
    let o = w.until(o, |_, d| {
        d.kind == DecisionKind::DeclareAttackers || d.kind == DecisionKind::DeclareBlockers
    });
    assert!(
        !matches!(o, Outcome::Decision(d) if d.kind == DecisionKind::DeclareAttackers),
        "no creature, no attack decision"
    );
    // An attacker and no blocker: the defender is not asked to block.
    let mut w = W::new(12);
    let a2 = w.active();
    let def = next_seat(a2);
    let x = w.create(BEAR, a2);
    let o = w.declare_attackers(&[(x, def)]);
    let o = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers);
    assert!(!matches!(o, Outcome::Decision(d) if d.kind == DecisionKind::DeclareBlockers));
    let _ = a;

    // CR 702.111b: after one blocker took a menace attacker, a seat with no
    // second blocker left fails; the error is the same as before.
    let mut w = W::new(13);
    let a = w.active();
    let def = next_seat(a);
    let men = w.create(MENACE_PLAIN, a);
    let (b1, b2) = (w.create(BEAR, def), w.create(BEAR, def));
    let d = to_blocks(&mut w, &[(men, def)]);
    let i = w.codes(&d).iter().position(|&c| c == w.block_code(b1, men)).unwrap();
    w.g.slots[b2.slot as usize].status |= status::TAPPED;
    let r = w.try_apply(&d, i as u16);
    assert!(matches!(r, Err(StepError::OutOfRange)), "{r:?}");
    assert_ne!(w.x.legal_tag.last_chunk::<8>(), Some(&[0xFF; 8]), "no marker is left");
}

/// CR 509.1d: with a cost to block, the undo mark opens after the list, and
/// the list is what a fresh enumeration gives.
#[test]
fn a_block_cost_opens_its_mark_after_the_list() {
    let mut w = W::new(21);
    let a = w.active();
    let def = next_seat(a);
    let x = w.create(BEAR, a);
    let g = w.create(TOLL_GUARD, def);
    w.create(BEAR, def);
    let d = to_blocks(&mut w, &[(x, def)]);
    assert_eq!(w.g.regions().mb.open_marks(), 1, "the mark is open at the decision");
    let got = posed(&w, &d).expect("the list is kept");
    assert_eq!(got, fresh(&mut w, &d));
    // The toll cannot be paid here, so its blocker is not offered.
    assert!(!got.contains(&w.block_code(g, x)));
    assert!(got.len() > 1);
}

/// Over 1,024 codes the list is not kept, its count is whole, and an answer
/// is found by `nth`.
#[test]
fn a_list_over_the_buffer_keeps_its_count() {
    let mut w = W::new(31);
    let a = w.active();
    let def = next_seat(a);
    let atk: Vec<ObjRef> = (0..70).map(|_| w.create(BEAR, a)).collect();
    for _ in 0..16 {
        w.create(BEAR, def);
    }
    let pairs: Vec<(ObjRef, u8)> = atk.iter().map(|&o| (o, def)).collect();
    let d = to_blocks(&mut w, &pairs);
    assert_eq!(d.count, 70 * 16 + 1);
    assert!(posed(&w, &d).is_none(), "a list over the buffer is not kept");
    let codes = w.codes(&d);
    assert_eq!(codes.len(), 70 * 16 + 1);
    let last = codes.len() as u16 - 1;
    assert_eq!(codes[last as usize], code(class::DONE, 0));
    let o = w.apply(&d, last);
    assert!(!matches!(o, Outcome::Decision(n) if n.kind == DecisionKind::DeclareBlockers && n.frame == d.frame && n.count == d.count));
}

/// An error between the list and the decision leaves a tag the next `pose`
/// does not take: the next decision lists for itself.
#[test]
fn a_failed_declare_leaves_no_marker() {
    let mut w = W::new(41);
    let a = w.active();
    let def = next_seat(a);
    let men = w.create(MENACE_PLAIN, a);
    let (b1, b2) = (w.create(BEAR, def), w.create(BEAR, def));
    let d = to_blocks(&mut w, &[(men, def)]);
    let i = w.codes(&d).iter().position(|&c| c == w.block_code(b1, men)).unwrap();
    w.g.slots[b2.slot as usize].status |= status::TAPPED;
    assert!(w.try_apply(&d, i as u16).is_err());
    assert_ne!(w.x.legal_tag.last_chunk::<8>(), Some(&[0xFF; 8]));
    assert_eq!(w.x.legal_tag, [0; 16]);
}

/// Two stores on one `Scratch`: once one is posed, the other's list is not
/// read from the buffer.
#[test]
fn a_list_of_one_store_is_not_read_for_another() {
    let mut w1 = W::new(51);
    let mut w2 = W::new(51);
    let (a1, a2) = (w1.active(), w2.active());
    let (d1, d2) = (next_seat(a1), next_seat(a2));
    let x1 = w1.create(BEAR, a1);
    w1.create(BEAR, d1);
    let x2 = w2.create(BEAR, a2);
    w2.create(BEAR, d2);
    let da = w1.to(DecisionKind::DeclareAttackers);
    let db = w2.to(DecisionKind::DeclareAttackers);
    let _ = (x1, x2);
    assert!(posed(&w1, &da).is_some());
    // The scratch w1 posed into serves w2: its list is not w2's.
    core::mem::swap(&mut w1.x, &mut w2.x);
    assert!(legal::posed(&*w2.x, &*w1.g, &da).is_some());
    assert!(legal::posed(&*w2.x, &*w2.g, &db).is_none());
    assert_eq!(w2.codes(&db).len(), db.count as usize);
}

/// One posed attack decision asks the program once for each permanent, not
/// twice: the listing ahead of the question is the listing posed.
#[test]
fn a_posed_attack_decision_asks_each_permanent_once() {
    let mut w = W::new(61);
    let a = w.active();
    for _ in 0..6 {
        w.create(BEAR, a);
    }
    let (_, calls) = reach(&mut w, DecisionKind::DeclareAttackers);
    let mut w = W::new(61);
    let a = w.active();
    for _ in 0..16 {
        w.create(BEAR, a);
    }
    let (_, more) = reach(&mut w, DecisionKind::DeclareAttackers);
    // Ten more permanents cost ten more asks: one per permanent for the
    // listing (508.1a always opens the undo mark without a separate cost scan).
    // A listing made twice would cost twenty.
    assert_eq!(more - calls, 10, "{calls} then {more}");
}

/// `legal::keep` gives a scratch the list of a posed decision as `step` left
/// it: `posed` answers with the same codes, a list of another length or one
/// over the buffer is not kept, and the tag of a list not kept is clear.
#[test]
fn a_kept_list_answers_posed_as_the_posed_one_did() {
    for (seed, atk, blk) in [(1, 1, 1), (2, 3, 2), (3, 5, 4)] {
        let mut w = W::new(seed);
        let a = w.active();
        for _ in 0..atk {
            w.create(BEAR, a);
        }
        for _ in 0..blk {
            w.create(BEAR, next_seat(a));
        }
        let d = w.to(DecisionKind::DeclareAttackers);
        let codes = posed(&w, &d).expect("a list is posed");
        let before = w.x.legal_tag;
        legal::clear_tag(&mut w.x.legal_tag);
        assert!(posed(&w, &d).is_none());
        let list = (&mut w.x.legal[..], &mut w.x.legal_tag);
        legal::keep(list, &*w.g, &d, &codes);
        assert_eq!(w.x.legal_tag, before, "board {seed}: the tag is the posed one");
        assert_eq!(posed(&w, &d), Some(codes.clone()), "board {seed}");
        // A list of another length than the decision's is not kept.
        let list = (&mut w.x.legal[..], &mut w.x.legal_tag);
        legal::keep(list, &*w.g, &d, &codes[..codes.len() - 1]);
        assert!(posed(&w, &d).is_none(), "board {seed}: a short list is kept");
        // Nor one longer than the buffer.
        let long = vec![0u32; w.x.legal.len() + 1];
        let list = (&mut w.x.legal[..], &mut w.x.legal_tag);
        legal::keep(list, &*w.g, &d, &long);
        assert!(posed(&w, &d).is_none(), "board {seed}: a long list is kept");
    }
}

/// Three attackers against two blockers, at the attack declaration: its
/// list (at least two codes) as `step` posed it.
fn three_attackers(seed: u64) -> (W, Decision, Vec<u32>) {
    let mut w = W::new(seed);
    let a = w.active();
    for _ in 0..3 {
        w.create(BEAR, a);
    }
    for _ in 0..2 {
        w.create(BEAR, next_seat(a));
    }
    let d = w.to(DecisionKind::DeclareAttackers);
    let codes = posed(&w, &d).expect("a list is posed");
    assert!(codes.len() >= 2, "{codes:x?}");
    (w, d, codes)
}

/// A list kept under its own tag (as `step` posed it, or as a caller that
/// listed it gives it back with `legal::keep`) answers through `apply`'s
/// debug check of the cached code: every entry, armed, with zero allocations.
#[test]
fn a_kept_list_answers_through_the_cached_code_check() {
    for i in 0..2u16 {
        let (mut w, d, codes) = three_attackers(1);
        let list = (&mut w.x.legal[..], &mut w.x.legal_tag);
        legal::keep(list, &*w.g, &d, &codes);
        assert!(matches!(w.apply(&d, i), Outcome::Decision(_)), "entry {i}");
    }
}

/// A caller that copies a sibling state into a store in place without
/// `legal::clear_tag` leaves another state's list under a tag that matches
/// (04 "Flow"; #6590): here the kept list has two entries swapped, both
/// legal here. In debug builds `apply` checks a cached code it takes against
/// a fresh listing and fails, rather than answering another option.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "without legal::clear_tag")]
fn a_list_of_another_state_under_a_matching_tag_fails_apply() {
    let (mut w, d, mut codes) = three_attackers(1);
    codes.swap(0, 1);
    let list = (&mut w.x.legal[..], &mut w.x.legal_tag);
    legal::keep(list, &*w.g, &d, &codes);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    let _ = apply::<Undo, (), St, StoreRng>(&mut w.g, &mut w.d, &mut w.log, &mut env, d.tag, 0);
}

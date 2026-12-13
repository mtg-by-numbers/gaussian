//! A block list reads each attacker once, not once per blocker (CR 509.1a,
//! 509.1b, 506.4, 702.26, 702.111b, 802.4). The answer of the list does not
//! change: blocker slot first, then attacker row. Every engine call runs
//! armed with zero allocations.

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_core::act;
use gx_view::derive::PullCx;

/// The block codes a list holds, in order.
fn blocks(w: &mut W, d: &Decision) -> Vec<u32> {
    w.codes(d)
        .into_iter()
        .filter(|&c| gx_core::legal::class_of(c) == class::BLOCK)
        .collect()
}

/// The block codes of `d`'s frame as the engine lists them now, which may
/// be fewer than `d.count` after the board changed.
fn blocks_now(w: &mut W, d: &Decision) -> Vec<u32> {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
    let f = cx.frame(d.frame).unwrap();
    (0..)
        .map_while(|i| gx_core::legal::nth(&mut cx, f, d.kind, i))
        .filter(|&c| gx_core::legal::class_of(c) == class::BLOCK)
        .collect()
}

/// Opens the first `DeclareBlockers` decision after `pairs` attack.
fn to_blocks(w: &mut W, pairs: &[(ObjRef, u8)]) -> Decision {
    let o = w.declare_attackers(pairs);
    match w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) {
        Outcome::Decision(d) => d,
        o => panic!("expected declare blockers: {o:?}"),
    }
}

/// One event through `act`, armed, as a rules effect would.
fn act_one(w: &mut W, ev: Event) {
    let mut pcx = PullCx::new(&w.book, &mut *w.x);
    let armed = gx_alloc::check::arm();
    let r = act::act::<Undo, (), St>(&mut w.g, &mut w.d, &mut w.log, &mut pcx, &[ev], &[], &[]);
    assert_eq!(armed.disarm(), 0, "act allocated");
    r.unwrap();
}

/// More attackers than the array holds: the rest are read pair by pair and
/// the list is every pair, blocker slot then row.
#[test]
fn a_block_list_past_the_array_is_the_pairwise_list() {
    let mut w = W::new(70);
    let a = w.active();
    let def = next_seat(a);
    let atk: Vec<ObjRef> = (0..70).map(|_| w.create(BEAR, a)).collect();
    let blk: Vec<ObjRef> = (0..3).map(|_| w.create(BEAR, def)).collect();
    let pairs: Vec<(ObjRef, u8)> = atk.iter().map(|&o| (o, def)).collect();
    let d = to_blocks(&mut w, &pairs);
    let got = blocks(&mut w, &d);
    let mut want = Vec::new();
    let mut slots: Vec<ObjRef> = blk.clone();
    slots.sort_by_key(|o| o.slot);
    for b in slots {
        for &x in &atk {
            want.push(w.block_code(b, x));
        }
    }
    // Rows follow declaration order, so this is the pairwise order exactly.
    assert_eq!(got.len(), 210);
    assert_eq!(got, want);
}

/// CR 506.4: an attacker that left the battlefield after attacks were
/// declared is in no pair.
#[test]
fn an_attacker_that_left_combat_is_in_no_pair() {
    let mut w = W::new(71);
    let a = w.active();
    let def = next_seat(a);
    let (x, y) = (w.create(BEAR, a), w.create(BEAR, a));
    let b = w.create(BEAR, def);
    let d = to_blocks(&mut w, &[(x, def), (y, def)]);
    let (cx, cy) = (w.block_code(b, x), w.block_code(b, y));
    assert_eq!(blocks(&mut w, &d), vec![cx, cy]);
    let gone = Event::zone_move(
        0,
        x.to_u32(),
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Destroy,
    );
    act_one(&mut w, gone);
    let got = blocks_now(&mut w, &d);
    assert_eq!(got, vec![cy]);
}

/// CR 702.26: an attacker that phased out is in no pair.
#[test]
fn an_attacker_that_phased_out_is_in_no_pair() {
    let mut w = W::new(72);
    let a = w.active();
    let def = next_seat(a);
    let (x, y) = (w.create(BEAR, a), w.create(BEAR, a));
    let b = w.create(BEAR, def);
    let d = to_blocks(&mut w, &[(x, def), (y, def)]);
    let cy = w.block_code(b, y);
    act_one(&mut w, Event::new(EventKind::PhaseOut, 0).with_a(x.to_u32()));
    assert_eq!(blocks_now(&mut w, &d), vec![cy]);
}

/// CR 509.1a, 802.4: with two defending seats, one of them holding an
/// attacked planeswalker, each seat is offered its own attackers only.
#[test]
fn a_list_names_only_attackers_of_this_seat() {
    let mut w = W::new(73);
    let a = w.active();
    let (s1, s2) = (next_seat(a), next_seat(next_seat(a)));
    let (x, y) = (w.create(BEAR, a), w.create(BEAR, a));
    let (b1, b2) = (w.create(BEAR, s1), w.create(BEAR, s2));
    // x attacks seat s1, y attacks seat s2.
    let d = to_blocks(&mut w, &[(x, s1), (y, s2)]);
    // The first seat to declare is the one after the active seat.
    let first = blocks(&mut w, &d);
    assert_eq!(first, vec![w.block_code(b1, x)]);
    let Outcome::Decision(d2) = w.pick(&d, code(class::DONE, 0)) else {
        panic!("expected the next seat's decision");
    };
    assert_eq!(d2.kind, DecisionKind::DeclareBlockers);
    assert_eq!(blocks(&mut w, &d2), vec![w.block_code(b2, y)]);
}

/// CR 702.111b: a menace attacker blocked once is owed a second blocker, and
/// the list is that row only.
#[test]
fn a_menace_attacker_owed_a_second_blocker_is_the_only_row() {
    let mut w = W::new(74);
    let a = w.active();
    let def = next_seat(a);
    let men = w.create(MENACE_PLAIN, a);
    let other = w.create(BEAR, a);
    let (b1, b2) = (w.create(BEAR, def), w.create(BEAR, def));
    let d = to_blocks(&mut w, &[(men, def), (other, def)]);
    let c = w.block_code(b1, men);
    let Outcome::Decision(d1) = w.pick(&d, c) else {
        panic!("expected the second blocker's decision");
    };
    assert_eq!(blocks(&mut w, &d1), vec![w.block_code(b2, men)]);
    assert!(!w.codes(&d1).contains(&code(class::DONE, 0)));
}

/// An evasion keyword gained between two block decisions changes the next
/// list: the array lives for one call of the listing.
#[test]
fn two_lists_of_one_combat_do_not_share_attackers() {
    let mut w = W::new(75);
    let a = w.active();
    let (s1, s2) = (next_seat(a), next_seat(next_seat(a)));
    let (x, y) = (w.create(BEAR, a), w.create(BEAR, a));
    // A flying blocker keeps its block on a flyer; a ground one loses it.
    let (b1, b2) = (w.create(FLYING_BIRD, s1), w.create(BEAR, s2));
    let d = to_blocks(&mut w, &[(x, s1), (y, s2)]);
    assert_eq!(blocks(&mut w, &d), vec![w.block_code(b1, x)]);
    // The attackers' seat gains a static that gives its creatures flying.
    w.create(FLY_GRANTER, a);
    // Without the grant the second seat is asked (the test above); now it
    // has no block, so no `DeclareBlockers` decision is posed for it.
    if let Outcome::Decision(n) = w.pick(&d, code(class::DONE, 0)) {
        assert_ne!(n.kind, DecisionKind::DeclareBlockers);
    }
    let _ = b2;
}

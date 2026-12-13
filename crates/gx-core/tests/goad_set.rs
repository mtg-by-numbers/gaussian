//! A goad over a set of creatures (CR 701.15a, 701.15b): one effect record
//! whose scope is a locked set. Each member must attack and may not attack
//! the goader, as when the goad names one object; a creature outside the set
//! is free. Four seats.

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_core::act;
use gx_state::event::emit::{RECORD_WORDS, ce_flag, ce_scope, dur, record_to_words};
use gx_state::store::d06_layers::CeRecord;
use gx_view::derive::PullCx;

/// Writes one goad record of `goader` over the locked set `members`, the way
/// a resolving effect over a set writes it.
fn goad_set(w: &mut W, goader: u8, source: ObjRef, members: &[ObjRef]) {
    let words = w.g.locked[0].len();
    let free = |m: &[u32], i: usize| m[i / 32] & (1 << (i % 32)) != 0;
    let k = (0..w.g.ce.len()).find(|&k| free(&w.g.ce_free, k)).expect("a free record");
    let s = (0..ce_scope::SETS as usize).find(|&s| free(&w.g.locked_free, s)).expect("a free set");
    let mut r = CeRecord {
        src: source.to_u32(),
        scope: ce_scope::SET + s as u32,
        routine: GOAD_ROUTINE,
        dur_kind: dur::END_OF_TURN,
        ..CeRecord::ZERO
    };
    r.set_controller(goader);
    r.set_flags(ce_flag::LOCKED);
    let mut payload = vec![0u16; RECORD_WORDS + 2 * words];
    assert!(record_to_words(&r, &mut payload));
    for m in members {
        let si = usize::from(m.slot);
        payload[RECORD_WORDS + 2 * (si / 32) + (si % 32) / 16] |= 1 << (si % 16);
    }
    let ev = Event::new(EventKind::CeAdd, 0).with_a(0).with_c(k as u32);
    let mut pcx = PullCx::new(&w.book, &mut *w.x);
    act::act::<J, (), St>(&mut w.g, &mut w.d, &mut w.log, &mut pcx, &[ev], &[], &payload).unwrap();
}

/// The seats `o` may attack in a declare-attackers decision.
fn offered(w: &mut W, d: &Decision, o: ObjRef) -> [bool; 4] {
    let codes = w.codes(d);
    core::array::from_fn(|s| codes.contains(&W::attack_code(o, s as u32)))
}

/// Red before the fix: a member of a goaded set was offered an attack on its
/// goader, because a goad was found only on a record of one object. A creature
/// outside the set is free; a second goader's record adds its seat (CR 701.15c).
#[test]
fn a_member_of_a_goaded_set_may_not_attack_its_goaders() {
    let mut w = W::new(301);
    let a = w.active();
    let (g1, g2, free) = (next_seat(a), next_seat(next_seat(a)), next_seat(next_seat(next_seat(a))));
    let (mine, late, s1) = (w.create(BEAR, a), w.create(BEAR, a), w.create(BEAR, g1));
    goad_set(&mut w, g1, s1, &[mine]);
    let d = w.to(DecisionKind::DeclareAttackers);
    let at = offered(&mut w, &d, mine);
    assert!(!w.codes(&d).contains(&code(class::DONE, 0)), "a goaded creature must attack");
    assert!(!at[usize::from(g1)] && at[usize::from(g2)] && at[usize::from(free)], "{at:?}");
    // The creature outside the set is asked once the member has attacked.
    let Outcome::Decision(next) = w.pick(&d, W::attack_code(mine, u32::from(free))) else {
        panic!("a declare decision follows");
    };
    assert!(offered(&mut w, &next, late)[usize::from(g1)], "an outsider may attack the goader");

    let mut w = W::new(302);
    let a = w.active();
    let (g1, g2, free) = (next_seat(a), next_seat(next_seat(a)), next_seat(next_seat(next_seat(a))));
    let (mine, s1, s2) = (w.create(BEAR, a), w.create(BEAR, g1), w.create(BEAR, g2));
    goad_set(&mut w, g1, s1, &[mine]);
    goad_set(&mut w, g2, s2, &[mine]);
    let d = w.to(DecisionKind::DeclareAttackers);
    let at = offered(&mut w, &d, mine);
    assert!(at[usize::from(free)] && !at[usize::from(g1)] && !at[usize::from(g2)], "{at:?}");
}

//! End-to-end tests for zero-alloc sequential combat exclusion (`can_skip`,
//! `options_excluding`) over `DeclareAttackers` and `DeclareBlockers`
//! (CR 508.1d, 509.1b-d, 701.15b, 702.111b; docs/hld/28-rl-interface-spec.md).

gx_alloc::install!();

use std::collections::BTreeSet;

mod combat_support;
use combat_support::*;
use gx_core::control::combat::{self, SlotSet};
use gx_core::legal::{Sink, arg_of, class, class_of, code};

const EMPTY: SlotSet = [0; _];
type BlkSet = BTreeSet<Vec<(u16, u16)>>;

fn query(w: &mut W, d: &Decision, excl: &SlotSet, skip: Option<u16>) -> (Vec<u32>, bool) {
    let (book, mut rng, mut buf, mut n) = (Book::new(), StoreRng, [0u32; 128], 0usize);
    let mut env = Env::new(&mut rng, &book, &mut *w.x);
    let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
    let fr = cx.frame(d.frame).unwrap();
    let armed = gx_alloc::check::arm();
    let flag = if let Some(s) = skip {
        combat::can_skip(&mut cx, fr, d.kind, s, excl).unwrap()
    } else {
        let mut sink = Sink::all(&mut buf[..]);
        let done = combat::options_excluding(&mut cx, fr, d.kind, excl, &mut sink).unwrap();
        n = sink.count() as usize;
        done
    };
    assert_eq!(armed.disarm(), 0, "combat exclude query allocated");
    (buf[..n].to_vec(), flag)
}

fn assert_parity(w: &mut W, d: &Decision) {
    let (native, (mut got, done)) = (w.codes(d), query(w, d, &EMPTY, None));
    if done && (!got.is_empty() || native == [code(class::DONE, 0)]) { got.push(code(class::DONE, 0)); }
    assert_eq!(got, native, "empty-excluded parity mismatch");
}

fn pairs(g: &St) -> Vec<(u16, u16)> {
    let np = u16::from_le_bytes([g.combat[6], g.combat[7]]) as usize;
    let mut v: Vec<_> = (0..np).map(|i| (ObjRef::from_u32(g.combatants[g.block_pairs[i].blocker as usize].obj).slot, g.block_pairs[i].attacker)).collect();
    v.sort_unstable();
    v
}

fn dfs<F: Fn() -> (W, Decision, Vec<ObjRef>)>(setup: &F, seq: bool, steps: &mut Vec<(bool, u32)>, out: &mut BlkSet) {
    let (mut w, mut d, blockers) = setup();
    let mut excl = EMPTY;
    for &(skip, v) in steps.iter() {
        if skip { combat::set_slot(&mut excl, v as u16); } else if let Outcome::Decision(n) = w.pick(&d, v) {
            if n.kind == DecisionKind::DeclareBlockers { d = n; } else { out.insert(pairs(&w.g)); return; }
        } else { panic!("step ended"); }
    }
    let mut go = |item| { steps.push(item); dfs(setup, seq, steps, out); steps.pop(); };
    if !seq { return w.codes(&d).into_iter().for_each(|c| go((false, c))); }
    let (opts, done) = query(&mut w, &d, &excl, None);
    let np = u16::from_le_bytes([w.g.combat[6], w.g.combat[7]]) as usize;
    let owed = !done && !opts.is_empty() && {
        let r0 = combat::split(arg_of(opts[0])).1;
        opts.iter().all(|&c| combat::split(arg_of(c)).1 == r0)
            && (0..np).filter(|&i| u32::from(w.g.block_pairs[i].attacker) == r0).count() == 1
    };
    if owed { return opts.iter().for_each(|&c| go((false, c))); }
    let mut rem: Vec<u16> = blockers.iter().map(|o| o.slot).filter(|&s| !combat::has_slot(&excl, s) && w.g.slots[s as usize].status & status::BLOCKING == 0).collect();
    rem.sort_unstable();
    let Some(slot) = rem.into_iter().find(|&s| opts.iter().any(|&c| combat::split(arg_of(c)).0 == s)) else {
        assert!(done, "dead end: no options yet DONE disallowed");
        let i = w.codes(&d).iter().position(|&c| c == code(class::DONE, 0)).expect("DONE");
        let Outcome::Decision(n) = w.try_apply(&d, i as u16).expect("DONE ok") else { panic!("DONE") };
        assert_ne!(n.kind, DecisionKind::DeclareBlockers);
        out.insert(pairs(&w.g));
        return;
    };
    opts.iter().filter(|&&c| class_of(c) == class::BLOCK && combat::split(arg_of(c)).0 == slot).for_each(|&c| go((false, c)));
    if query(&mut w, &d, &excl, Some(slot)).1 { go((true, u32::from(slot))); }
}

fn to_blockers(w: &mut W, pairs: &[(ObjRef, u8)]) -> Decision {
    let o = w.declare_attackers(pairs);
    let Outcome::Decision(d) = w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers) else { panic!("blk") };
    assert_parity(w, &d);
    d
}

#[test]
fn menace_and_max_blockers_exclude() {
    // 1. Menace with 2 blockers: skip prunes partner; declaring makes 2nd unskippable.
    let mut w = W::new(3101);
    let (a, def) = (w.active(), next_seat(w.active()));
    let (men, bear, b1, b2) = (w.create(MENACE_PLAIN, a), w.create(BEAR, a), w.create(BEAR, def), w.create(BEAR, def));
    let d = to_blockers(&mut w, &[(men, def), (bear, def)]);
    let (b1_men, b2_men, b2_bear) = (w.block_code(b1, men), w.block_code(b2, men), w.block_code(b2, bear));
    assert!(query(&mut w, &d, &EMPTY, Some(b1.slot)).1);
    let mut excl = EMPTY;
    combat::set_slot(&mut excl, b1.slot);
    let (opts, done) = query(&mut w, &d, &excl, None);
    assert!(done && !opts.contains(&b2_men) && opts.contains(&b2_bear) && query(&mut w, &d, &excl, Some(b2.slot)).1);
    let Outcome::Decision(d2) = w.pick(&d, b1_men) else { panic!("owed") };
    assert_parity(&mut w, &d2);
    assert!(!query(&mut w, &d2, &EMPTY, Some(b2.slot)).1 && query(&mut w, &d2, &EMPTY, None) == (vec![b2_men], false));

    // 2. MaxBlockers(1)+Menace+BeBlockedRequire unblockable; MaxBlockers(1)+Lure caps at 1.
    let mut w = W::new(3105);
    let (a, def) = (w.active(), next_seat(w.active()));
    let (sm, cl, b1, b2) = (w.create(SOLO_MENACE, a), w.create(CAP1_LURE, a), w.create(BEAR, def), w.create(BEAR, def));
    let d = to_blockers(&mut w, &[(sm, def), (cl, def)]);
    let (b1_sm, b1_cl, b2_cl) = (w.block_code(b1, sm), w.block_code(b1, cl), w.block_code(b2, cl));
    let (opts, done) = query(&mut w, &d, &EMPTY, None);
    assert!(!done && !opts.contains(&b1_sm) && opts.contains(&b1_cl) && opts.contains(&b2_cl) && query(&mut w, &d, &EMPTY, Some(b1.slot)).1);
    let mut excl = EMPTY;
    combat::set_slot(&mut excl, b1.slot);
    assert!(!query(&mut w, &d, &excl, Some(b2.slot)).1 && query(&mut w, &d, &excl, None) == (vec![b2_cl], false));
    let Outcome::Decision(after) = w.pick(&d, b1_cl) else { panic!("after") };
    assert_ne!(after.kind, DecisionKind::DeclareBlockers);
}

#[test]
fn lure_menace_sequential_dfs_matches_maximal_declarations() {
    for &(seed, atts, blks, veil) in &[
        (3102u64, &[MENACE_MUST, MUST_PLAIN][..], &[BEAR, BEAR, BEAR][..], false),
        (3103, &[FLYING_LURE, MENACE_MUST], &[FLYING_BIRD, BEAR, BEAR], false),
        (3104, &[LURE_BEAST, MENACE_PLAIN], &[TOWERING_OX, TOWERING_OX, BEAR], true),
    ] {
        let setup = || {
            let mut w = W::new(seed);
            let (a, def) = (w.active(), next_seat(w.active()));
            if veil { w.create(VEIL, a); }
            let ao: Vec<_> = atts.iter().map(|&c| (w.create(c, a), def)).collect();
            let bo: Vec<_> = blks.iter().map(|&c| w.create(c, def)).collect();
            let d = to_blockers(&mut w, &ao);
            (w, d, bo)
        };
        let (mut seq, mut nat) = (BlkSet::new(), BlkSet::new());
        dfs(&setup, true, &mut Vec::new(), &mut seq);
        dfs(&setup, false, &mut Vec::new(), &mut nat);
        assert!(seq == nat && !seq.is_empty(), "seed={seed}");
    }
}

#[test]
fn declare_attackers_must_and_goad_exclude() {
    let mut w = W::new(3106);
    let a = w.active();
    let (goader, other) = (next_seat(a), next_seat(next_seat(a)));
    let (opt1, must, goaded, aura) = (w.create(BEAR, a), w.create(MUST_FREE, a), w.create(BEAR, a), w.create(GOAD_AURA, goader));
    let att = Event::new(EventKind::Attach, 0).with_a(aura.to_u32()).with_b(goaded.to_u32());
    gx_state::event::emit::<J, (), St>(&mut w.g, &mut w.d, &mut w.log, &att, &[]).unwrap();
    let (taxed, opt2) = (w.create(TOLL_MUST_ATK, a), w.create(BEAR, a));
    let d = w.to(DecisionKind::DeclareAttackers);
    assert_parity(&mut w, &d);
    for (o, want) in [(opt1, true), (must, false), (goaded, false), (taxed, true), (opt2, true)] {
        assert_eq!(query(&mut w, &d, &EMPTY, Some(o.slot)).1, want);
    }
    let mut excl = EMPTY;
    combat::set_slot(&mut excl, opt1.slot);
    let (opts, done) = query(&mut w, &d, &excl, None);
    assert!(!done && opts.iter().all(|&c| combat::split(arg_of(c)).0 == must.slot));
    let Outcome::Decision(d2) = w.pick(&d, W::attack_code(must, u32::from(goader))) else { panic!("d2") };
    assert_parity(&mut w, &d2);
    let (opts2, done2) = query(&mut w, &d2, &excl, None);
    assert!(!done2 && !opts2.contains(&W::attack_code(goaded, u32::from(goader))) && opts2.contains(&W::attack_code(goaded, u32::from(other))));
    let Outcome::Decision(d3) = w.pick(&d2, W::attack_code(goaded, u32::from(other))) else { panic!("d3") };
    assert_parity(&mut w, &d3);
    let (opts3, done3) = query(&mut w, &d3, &excl, None);
    assert!(done3 && opts3.contains(&W::attack_code(opt2, u32::from(goader))));
}

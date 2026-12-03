//! CR 508.1d: the engine's own DeclareAttackers list stops at the first
//! candidate that must attack, while `every_candidate` lists every candidate
//! from the cursor and reports which of them must attack (the parity driver
//! poses every attacker at once; docs/hld/10-combat.md).
//!
//! Four seats; every engine call runs armed with zero allocations.

gx_alloc::install!();

mod combat_support;
use combat_support::*;
use gx_core::control::combat;
use gx_core::legal::{Sink, arg_of, class, class_of, code};

/// The battlefield slots `codes` offers as `ATTACK`, ascending, deduplicated.
fn attack_slots(codes: &[u32]) -> Vec<u16> {
    let mut out: Vec<u16> = codes
        .iter()
        .filter(|&&c| class_of(c) == class::ATTACK)
        .map(|&c| combat::split(arg_of(c)).0)
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The engine's list plus `every_candidate`'s list and owed bits, for the
/// DeclareAttackers decision `d`.
fn lists(w: &mut W, d: &Decision) -> (Vec<u32>, Vec<u32>, Vec<u16>) {
    let engine = w.codes(d);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    let mut log = ();
    let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
    let f = cx.frame(d.frame).expect("attack frame");
    combat::pull(&mut cx).expect("chars");
    let mut out = [0u32; 64];
    let mut owed: combat::SlotSet = [0; _];
    let mut sink = Sink::all(&mut out[..]);
    assert!(
        combat::attack::every_candidate(&mut cx, f, &mut sink, &mut owed),
        "every_candidate stopped early"
    );
    let n = sink.count() as usize;
    let mut owed_slots = Vec::new();
    for (word, bits) in owed.iter().enumerate() {
        for bit in 0..32 {
            if bits & (1 << bit) != 0 {
                owed_slots.push((word * 32 + bit) as u16);
            }
        }
    }
    (engine, out[..n].to_vec(), owed_slots)
}

/// CR 508.1d: with a required attacker in a lower slot than an optional one,
/// `enumerate` lists only the required slot and withholds `DONE` (the engine's
/// ordering cut), while `every_candidate` lists both and marks only the
/// required slot as owed.
#[test]
fn every_candidate_lists_both_attackers_and_marks_only_the_required_one() {
    let mut w = W::new(21);
    let a = w.active();
    let def = next_seat(a);
    let must = w.create(MUST_FREE, a);
    let opt = w.create(BEAR, a);
    assert!(must.slot < opt.slot, "required creature must sit lower");

    let d = w.to(DecisionKind::DeclareAttackers);
    let (engine, every, owed) = lists(&mut w, &d);

    assert_eq!(
        attack_slots(&engine),
        vec![must.slot],
        "engine list must cut at the required attacker (CR 508.1d)"
    );
    assert!(
        !engine.contains(&code(class::DONE, 0)),
        "engine must withhold DONE while the required attacker has not attacked"
    );
    assert!(
        engine.contains(&W::attack_code(must, u32::from(def))),
        "engine must offer the required attacker's attack"
    );

    assert_eq!(
        attack_slots(&every),
        vec![must.slot, opt.slot],
        "every_candidate must list every candidate from the cursor"
    );
    assert!(
        every.contains(&W::attack_code(opt, u32::from(def))),
        "every_candidate must offer the optional attacker's attack"
    );
    assert_eq!(owed, vec![must.slot], "only the required attacker is owed");
}

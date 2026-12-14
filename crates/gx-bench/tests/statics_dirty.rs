//! Tests for the `statics_dirty1@4` bench row (#361, #362): registration,
//! zero-allocation measured body, and live layer-7c statics (anthem, lord,
//! attached pump).

gx_alloc::install!();

use gx_bench::statics_prog::LORD_ROUTINE;
use gx_bench::suite;
use gx_bench::transition::n4;
use gx_view::ce::part::Program;
use gx_view::chars;
use gx_view::derive::Buffer;

#[test]
fn statics_dirty1_is_registered_at_four_seats_only() {
    gx_alloc::alone!();
    let b = suite::find("statics_dirty1", 4).expect("statics_dirty1@4 must be registered");
    assert_eq!(b.seats, 4);
    assert_eq!(
        suite::all()
            .filter(|row| row.name == "statics_dirty1" && row.seats == 4)
            .count(),
        1,
        "statics_dirty1@4 must appear in suite::all() once"
    );
    assert!(
        suite::find("statics_dirty1", 8).is_none(),
        "statics_dirty1@8 must not be registered"
    );
}

#[test]
fn statics_dirty1_runs_with_zero_allocations() {
    gx_alloc::alone!();
    let b = suite::find("statics_dirty1", 4).expect("statics_dirty1@4 must be registered");
    let r = (b.run)(3).unwrap_or_else(|e| panic!("statics_dirty1@4 failed: {e:?}"));
    assert_eq!(
        r.allocs, 0,
        "statics_dirty1@4 allocated during measured body"
    );
}

#[test]
fn statics_dirty1_world_applies_anthem_lord_and_attached_pump() {
    gx_alloc::alone!();
    let mut b = n4::world().expect("build statics_dirty1 world");
    chars::pull(&*b.w.g, &mut *b.w.d, &b.w.book, &mut *b.w.x).expect("pull chars");
    let v = Buffer::view(&*b.w.d);

    let host = chars::get(&v, usize::from(b.host.slot)).expect("host chars");
    assert_eq!(
        (host.power, host.toughness),
        (6, 5),
        "host gets base 2/2 + anthem 1/1 + lord 1/0 + pump 2/2"
    );

    let unattached = chars::get(&v, usize::from(b.unattached.slot)).expect("unattached chars");
    assert_eq!(
        (unattached.power, unattached.toughness),
        (4, 3),
        "unattached creature of seat 0 gets base 2/2 + anthem 1/1 + lord 1/0"
    );

    let opp = chars::get(&v, usize::from(b.opp.slot)).expect("seat 1 creature chars");
    assert_eq!(
        (opp.power, opp.toughness),
        (2, 2),
        "creature of seat 1 stays 2/2 (anthem and lord are seat 0's)"
    );

    let lord = chars::get(&v, usize::from(b.lord.slot)).expect("lord chars");
    assert_eq!(
        lord.power, 0,
        "lord's own power is untouched by itself (other)"
    );
    assert!(
        b.w.book
            .part(LORD_ROUTINE, 0)
            .expect("lord part")
            .filter
            .other,
        "lord part excludes itself with filter.other"
    );
}

/// One measured step adds (even `i`) or removes (odd `i`) one +1/+1 counter
/// on the host: the pull walks the layers again, so the host's power and
/// toughness follow the counter after the anthem, lord and attached pump
/// (#1401 item 33; CR 613.4c, 122.1a).
#[test]
fn statics_dirty1_step_recomputes_the_layer_walk() {
    gx_alloc::alone!();
    let mut b = n4::world().expect("build statics_dirty1 world");
    let slot = usize::from(b.host.slot);

    #[cfg(debug_assertions)]
    let before = chars::words_visited();
    n4::statics_dirty1_step(&mut b, 0).expect("step 0");
    #[cfg(debug_assertions)]
    let visited = chars::words_visited() - before;
    #[cfg(debug_assertions)]
    assert!(
        visited > 0,
        "step 0 must walk layer 7c again, visited {visited} slot-set words"
    );

    let host = chars::get(&Buffer::view(&*b.w.d), slot).expect("host chars");
    assert_eq!(
        (host.power, host.toughness),
        (7, 6),
        "step 0's +1/+1 counter: base 2/2 + anthem 1/1 + lord 1/0 + pump 2/2 + counter 1/1"
    );

    n4::statics_dirty1_step(&mut b, 1).expect("step 1");
    let host = chars::get(&Buffer::view(&*b.w.d), slot).expect("host chars");
    assert_eq!(
        (host.power, host.toughness),
        (6, 5),
        "step 1 removes the counter: base 2/2 + anthem 1/1 + lord 1/0 + pump 2/2"
    );
}

/// `statics_dirty2@4`: registered once at four seats, allocation-free, and its
/// step puts the counter on the anthem's permanent (a static's source), not on
/// a creature the anthem pumps.
#[test]
fn statics_dirty2_counters_the_anthem_source() {
    gx_alloc::alone!();
    let b = suite::find("statics_dirty2", 4).expect("statics_dirty2@4 must be registered");
    assert!(suite::find("statics_dirty2", 8).is_none());
    let r = (b.run)(3).unwrap_or_else(|e| panic!("statics_dirty2@4 failed: {e:?}"));
    assert_eq!(
        r.allocs, 0,
        "statics_dirty2@4 allocated during measured body"
    );
    let mut w = n4::world().expect("build statics_dirty world");
    let slot = usize::from(w.anthem.slot);
    n4::statics_dirty2_step(&mut w, 0).expect("step 0");
    assert_ne!(
        w.w.g.slots[slot].counters_0, 0,
        "the anthem's permanent holds the counter"
    );
    assert_eq!(w.w.g.slots[usize::from(w.host.slot)].counters_0, 0);
    n4::statics_dirty2_step(&mut w, 1).expect("step 1");
    assert_eq!(w.w.g.slots[slot].counters_0, 0, "step 1 removes it");
}

/// `repl_counter_source@4`: registered once at four seats, allocation-free,
/// and its step puts the counter on the permanent holding the replacement.
#[test]
fn repl_counter_source_counters_the_replacement_holder() {
    gx_alloc::alone!();
    let b = suite::find("repl_counter_source", 4).expect("repl_counter_source@4 registered");
    assert!(suite::find("repl_counter_source", 8).is_none());
    let r = (b.run)(3).unwrap_or_else(|e| panic!("repl_counter_source@4 failed: {e:?}"));
    assert_eq!(r.allocs, 0, "repl_counter_source@4 allocated in its body");
    let (mut w, shield) = n4::repl_world().expect("build repl world");
    let slot = usize::from(shield.slot);
    let ri = gx_view::repl_index::read(&*w.w.d).expect("read repl_index");
    assert_ne!(
        ri.by_object(slot),
        0xFFFF,
        "the holder has a replacement entry"
    );
    n4::repl_counter_step(&mut w, shield, 0).expect("step 0");
    assert_ne!(
        w.w.g.slots[slot].counters_0, 0,
        "the holder carries the counter"
    );
    n4::repl_counter_step(&mut w, shield, 1).expect("step 1");
    assert_eq!(w.w.g.slots[slot].counters_0, 0, "step 1 removes it");
}

#[test]
fn granted_marks_is_registered_at_four_seats_only() {
    gx_alloc::alone!();
    assert!(suite::find("granted_marks", 4).is_some());
    assert_eq!(
        suite::all()
            .filter(|row| row.name == "granted_marks" && row.seats == 4)
            .count(),
        1,
        "granted_marks@4 must appear in suite::all() once"
    );
    assert!(suite::find("granted_marks", 8).is_none());
}

#[test]
fn granted_marks_runs_with_zero_allocations() {
    gx_alloc::alone!();
    let b = suite::find("granted_marks", 4).expect("granted_marks@4 must be registered");
    let r = (b.run)(3).unwrap_or_else(|e| panic!("granted_marks@4 failed: {e:?}"));
    assert_eq!(r.allocs, 0, "granted_marks@4 allocated during measured body");
}

/// CR 113.10, 613.1f: every one of the twenty creatures holds the banner's two
/// routines before and after a step, and the pool's bytes do not move: the
/// step must leave the grant check with nothing to rewrite.
#[test]
fn granted_marks_board_holds_two_grants_on_each_of_twenty_creatures() {
    gx_alloc::alone!();
    let mut b = n4::granted_world().expect("build granted_marks world");
    let granted = |b: &n4::GrantedBoard| {
        let v = Buffer::view(&*b.w.d);
        (0..gx_state::store::n4::S)
            .filter_map(|s| chars::get(&v, s))
            .filter(|e| e.granted > 0)
            .map(|e| e.granted)
            .collect::<Vec<_>>()
    };
    assert_eq!(granted(&b), vec![2u8; 20]);
    let pool = b.w.d.chars_spill;
    n4::granted_marks_step(&mut b, 0).expect("step 0");
    assert_eq!(granted(&b), vec![2u8; 20]);
    assert!(b.w.d.chars_spill == pool, "an unchanged grant leaves the pool's bytes");
    n4::granted_marks_step(&mut b, 1).expect("step 1");
    assert!(b.w.d.chars_spill == pool);
}

/// The step walks all twenty creatures under the hush: the walk's records are
/// the banner's forty, and the compare reads them (CR 113.10b, 113.10c).
#[cfg(debug_assertions)]
#[test]
fn granted_marks_step_reads_the_records_of_all_twenty() {
    gx_alloc::alone!();
    let mut b = n4::granted_world().expect("build granted_marks world");
    let before = chars::records_read();
    n4::granted_marks_step(&mut b, 0).expect("step 0");
    let read = chars::records_read() - before;
    assert!(read >= 40, "the compare read {read} records, want at least 40");
}

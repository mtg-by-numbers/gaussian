//! `chars`' own dirty summary: the sixth slot bitmap names only the slots
//! whose mask holds a facet `chars` reads, so its seed loop and its full-R
//! take walk that set and not the shared dirty summary every stale view keeps
//! a slot in (03 "Incremental behaviour", "The owed sets"; 06 "The walk over
//! R").
//!
//! Design: docs/hld/01-store-identity-zones.md, "Byte ledger", slot summaries;
//! docs/hld/06-layers.md, "Incremental behaviour".

gx_alloc::install!();

use gx_state::event::emit::CHARS_READS;
use gx_state::event::{EmitDerived, Event, emit, facet, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

const S: usize = 640;

fn em(g: &mut St, d: &mut Dv, e: Event) -> ObjRef {
    emit::<NoJournal, (), St>(g, d, &mut (), &e, &[]).expect("an event")
}

/// Bit `slot` of a mark bitmap at bit offset `at`.
fn bit(d: &mut Dv, at: usize, slot: usize) -> bool {
    let r = EmitDerived::regions(&mut *d);
    let i = at + slot;
    r.marks[i / 8] & (1 << (i % 8)) != 0
}

/// Bit `slot` of the shared dirty summary (set 0).
fn summary(d: &mut Dv, slot: usize) -> bool {
    bit(d, 0, slot)
}

/// Bit `slot` of the `chars` dirty summary (the sixth set).
fn chars(d: &mut Dv, slot: usize) -> bool {
    bit(d, 5 * S, slot)
}

/// A four-seat game with one battlefield permanent in slot 1.
fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(11));
    let mut d = Box::new(Dv::ZERO);
    let z = zone::battlefield(4);
    em(
        &mut g,
        &mut d,
        Event::zone_move(0, 1, pack_dest(z, Pos::Bottom), Cause::Create).with_b(9),
    );
    (g, d)
}

/// A facet only `sba_cand` reads on a slot: the shared summary names the
/// slot, the `chars` summary must not.
#[test]
fn a_facet_chars_does_not_read_leaves_the_chars_summary_clear() {
    let mut d = Box::new(Dv::ZERO);
    {
        let mut r = EmitDerived::regions(&mut *d);
        r.set_dirty_slot(3, facet::DAMAGE);
        assert_eq!(r.chars_summary_word(0), 0);
    }
    assert!(summary(&mut d, 3), "the shared summary names the slot");
    assert!(!chars(&mut d, 3), "the chars summary does not");
}

/// A facet `chars` reads sets it, and a take clears it only when no facet
/// `chars` reads is left in the slot's mask.
#[test]
fn a_take_clears_the_chars_bit_only_when_no_chars_input_is_left() {
    let mut d = Box::new(Dv::ZERO);
    {
        let mut r = EmitDerived::regions(&mut *d);
        // Slot 4: tapped only. Slot 5: tapped and damaged. Slot 6: damaged only.
        r.set_dirty_slot(4, facet::TAPPED);
        r.set_dirty_slot(5, facet::TAPPED | facet::DAMAGE);
        r.set_dirty_slot(6, facet::DAMAGE);
        assert_eq!(r.chars_summary_word(0), 0b11_0000);
        assert_eq!(r.take_slot(4, facet::TAPPED), facet::TAPPED);
        // `chars` does not read `DAMAGE`, so taking the tap leaves slot 5 out
        // of the `chars` summary while the shared one keeps it.
        assert_eq!(r.take_slot(5, facet::TAPPED), facet::TAPPED);
    }
    assert!(!chars(&mut d, 4) && !summary(&mut d, 4), "nothing left");
    assert!(!chars(&mut d, 5), "no chars input left");
    assert!(summary(&mut d, 5), "sba_cand still reads the slot");
    assert!(!chars(&mut d, 6));
}

/// Another view's take of a facet `chars` does not read leaves the slot in
/// the `chars` summary while a `chars` input is still in its mask.
#[test]
fn another_views_take_keeps_a_chars_input_named() {
    let mut d = Box::new(Dv::ZERO);
    {
        let mut r = EmitDerived::regions(&mut *d);
        r.set_dirty_slot(6, facet::TAPPED | facet::DAMAGE);
        // `sba_cand` takes the damage; the tap is `chars`'.
        assert_eq!(r.take_slot(6, facet::DAMAGE), facet::DAMAGE);
        assert_eq!(r.chars_summary_word(0) & 0b100_0000, 0b100_0000);
    }
    assert!(chars(&mut d, 6), "the tap is still to read");
    assert_eq!(
        {
            let r = EmitDerived::regions(&mut *d);
            r.dirty_slot(6)
        },
        facet::TAPPED
    );
}

/// A slot keeping a `chars` input the take did not take stays named.
#[test]
fn a_slot_keeping_a_chars_input_keeps_its_bit() {
    let mut d = Box::new(Dv::ZERO);
    {
        let mut r = EmitDerived::regions(&mut *d);
        r.set_dirty_slot(2, facet::TAPPED | facet::CONTROLLER);
        // `CONTROLLER` is held back for `repl_index`: `chars` takes the tap.
        assert_eq!(r.take_slot(2, facet::TAPPED), facet::TAPPED);
        assert_eq!(r.chars_summary_word(0) & 0b100, 0b100);
    }
    assert!(chars(&mut d, 2));
    assert_eq!(
        {
            let r = EmitDerived::regions(&mut *d);
            r.dirty_slot(2)
        },
        facet::CONTROLLER
    );
}

/// The full-R take walks the `chars` set: a slot dirty only in a facet
/// `chars` does not read keeps its shared bit and never gains a `chars` bit.
#[test]
fn the_chars_take_walks_the_chars_summary() {
    let mut d = Box::new(Dv::ZERO);
    {
        let mut r = EmitDerived::regions(&mut *d);
        r.set_dirty_slot(7, facet::TAPPED);
        r.set_dirty_slot(8, facet::DAMAGE);
        r.take_chars_slots(CHARS_READS);
    }
    assert!(
        !chars(&mut d, 7) && !summary(&mut d, 7),
        "the tap was taken"
    );
    assert!(!chars(&mut d, 8), "never in the chars summary");
    assert!(summary(&mut d, 8), "sba_cand still reads the slot");
}

/// Rollback re-marks the slot it restores through `set_dirty_slot`, so the
/// `chars` summary names it again.
#[test]
fn rollback_restores_the_chars_bit() {
    let (mut g, mut d) = game();
    let a = g.obj(1).expect("the permanent").to_u32();
    let h = open_mark::<Undo, (), St>(&mut g, &()).expect("a mark");
    em(&mut g, &mut d, Event::tap(1, a));
    {
        let mut r = EmitDerived::regions(&mut *d);
        r.take_slot(1, CHARS_READS);
    }
    assert!(!chars(&mut d, 1), "taken before the rollback");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[]).expect("a rollback");
    assert!(chars(&mut d, 1), "the restored slot is named again");
}

/// A fork copies the sixth set with the others, up to the slot mark.
#[test]
fn a_fork_copies_the_chars_summary() {
    let (g, mut d) = game();
    {
        let mut r = EmitDerived::regions(&mut *d);
        r.set_dirty_slot(2, facet::TAPPED);
        r.set_dirty_slot(9, facet::DAMAGE);
    }
    let (mut fg, mut fd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    gx_state::fork::n4::fork(&g, &d, &mut fg, &mut fd);
    let hi = EmitDerived::regions(&mut *d).high();
    for k in 0..hi.div_ceil(64) {
        assert_eq!(
            EmitDerived::regions(&mut *fd).chars_summary_word(k),
            EmitDerived::regions(&mut *d).chars_summary_word(k),
            "chars summary word {k}"
        );
    }
    assert!(chars(&mut fd, 2) && !chars(&mut fd, 9));
}

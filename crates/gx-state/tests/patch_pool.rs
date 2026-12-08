//! Live patch pool tests (CR 707.9b; spec 54): `PatchAdd` takes a record and
//! links its parent, a batch whose patch has no holder is refused
//! (`PatchWithoutHolder`), and undo restores the pool.

gx_alloc::install!();

use gx_state::event::emit::{PATCH_WORDS, patch_to_words};
use gx_state::event::verify::StoreFacets;
use gx_state::event::{
    EmitError, Event, EventKind as K, WRITES, emit, emit_batch, facet, open_mark, rollback,
};
use gx_state::journal::{NoJournal, Undo};
use gx_state::store::ObjRef;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, bit, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p)
}

fn patch_add(id: u8, parent: u8, template: u16, out: &mut [u16]) -> (Event, usize) {
    assert!(patch_to_words(parent, template, out));
    let ev = Event::new(K::PatchAdd, 1).with_c(u32::from(id)).with_a(0);
    (ev, PATCH_WORDS)
}

fn taken_patches(g: &St) -> usize {
    (0..g.patches.len())
        .filter(|&i| !bit(&g.patches_free, i))
        .count()
}

fn board() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = zone::battlefield(N);
    em(
        &mut g,
        &mut d,
        Event::zone_move(0, 0, pack_dest(bf, Pos::Bottom), Cause::Create).with_b(10),
        &[],
    )
    .unwrap();
    (g, d)
}

#[test]
fn patch_add_takes_a_record_and_links_its_parent() {
    let (mut g, mut d) = board();
    let armed = gx_alloc::check::arm();
    let mut w = [0u16; 8];

    let before = *g;
    let (e1, n1) = patch_add(1, 0, 0x101, &mut w);
    em(&mut g, &mut d, e1, &w[..n1]).unwrap();
    assert_eq!(before.touched(&g), WRITES[K::PatchAdd as usize]);
    assert_eq!(WRITES[K::PatchAdd as usize], facet::CHARS_BASE);

    let (e2, n2) = patch_add(2, 1, 0x202, &mut w);
    em(&mut g, &mut d, e2, &w[..n2]).unwrap();

    assert_eq!(g.patches[0].parent, 0);
    assert_eq!(g.patches[0].refs, 1);
    assert_eq!(g.patches[0].template, 0x101);
    assert_eq!(g.patches[1].parent, 1);
    assert_eq!(g.patches[1].refs, 0);
    assert_eq!(g.patches[1].template, 0x202);
    assert_eq!(taken_patches(&g), 2);
    assert!(!bit(&g.patches_free, 0));
    assert!(!bit(&g.patches_free, 1));
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn patch_add_refuses_a_taken_record_or_a_free_parent() {
    let (mut g, mut d) = board();
    let mut w = [0u16; 8];
    let (e1, n1) = patch_add(1, 0, 5, &mut w);
    em(&mut g, &mut d, e1, &w[..n1]).unwrap();
    let before = g.clone();
    let armed = gx_alloc::check::arm();
    let bad = Err(EmitError::BadOperand(K::PatchAdd));
    // Record 1 is taken; record 0 is "none"; past the pool is out of range.
    for id in [0u8, 1, u8::try_from(g.patches.len() + 1).unwrap()] {
        let (e, n) = patch_add(id, 0, 6, &mut w);
        assert_eq!(em(&mut g, &mut d, e, &w[..n]), bad, "id {id}");
    }
    // Parent 3 is free.
    let (e, n) = patch_add(2, 3, 6, &mut w);
    assert_eq!(em(&mut g, &mut d, e, &w[..n]), bad);
    assert!(*g == *before, "a refused PatchAdd changes nothing");
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn undo_restores_the_pool() {
    let (mut g, mut d) = board();
    let mut w = [0u16; 8];
    let (e1, n1) = patch_add(1, 0, 10, &mut w);
    em(&mut g, &mut d, e1, &w[..n1]).unwrap();
    let at_mark = g.clone();
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let (e2, n2) = patch_add(2, 1, 20, &mut w);
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &e2, &w[..n2]).unwrap();
    assert_eq!(taken_patches(&g), 2);
    assert_eq!(g.patches[0].refs, 1);

    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.patches, at_mark.patches);
    assert_eq!(g.patches_free, at_mark.patches_free);
    assert!(*g == *at_mark);
}

#[test]
fn a_patch_without_holder_is_an_error() {
    let (mut g, mut d) = board();
    let before = g.clone();
    let armed = gx_alloc::check::arm();
    let mut w = [0u16; 8];
    let (e1, _) = patch_add(1, 0, 99, &mut w);
    let mut rows = [e1];
    let res = emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &w, &mut []);
    assert_eq!(res, Err((0, EmitError::PatchWithoutHolder)));
    assert!(*g == *before, "failed batch leaves store unchanged");
    assert_eq!(taken_patches(&g), 0);

    // A chain: the child holds its parent, but nothing holds the child.
    let (e1, _) = patch_add(1, 0, 1, &mut w[0..]);
    let (e2, _) = patch_add(2, 1, 2, &mut w[2..]);
    let mut rows = [e1, e2.with_a(2)];
    let res = emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &w, &mut []);
    assert_eq!(res, Err((1, EmitError::PatchWithoutHolder)));
    assert!(*g == *before, "failed batch leaves store unchanged");
    assert_eq!(armed.disarm(), 0);
}

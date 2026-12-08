//! Live patch pool tests (CR 707.9b, 707.3, 608.2h, 111.7; spec 54):
//! `PatchAdd` takes a record and links its parent, a batch whose patch has
//! no holder is refused (`PatchWithoutHolder`), the holders (`CeRecord`,
//! token and copy `base`, `CopyStack`, LKI images, child patches) count in
//! `refs`, the last one's end frees the chain, and undo restores the pool.

gx_alloc::install!();

use gx_state::event::emit::{
    CREATE_COPY, CREATE_PATCH, CREATE_TOKEN, LAYER_L1A, NO_LKI, PATCH_WORDS, RECORD_WORDS,
    TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, copy_val, lki_to_bytes, patch_to_words,
    pend, pending_to_bytes, record_to_words, trig_put,
};
use gx_state::event::verify::StoreFacets;
use gx_state::event::{
    EmitError, Event, EventKind as K, WRITES, emit, emit_batch, facet, open_mark, rollback,
};
use gx_state::journal::{Capacity, NoJournal, Undo};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::d08_triggers::Pending;
use gx_state::store::d11_copy_faces::Patch;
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

fn l1a_ce(ce_row: u32, src: u32, patch_id: u8, out: &mut [u16]) -> (Event, usize) {
    let v = copy_val::pack(42, 0, patch_id);
    let rec = CeRecord {
        src,
        scope: src,
        routine: 1,
        layer: LAYER_L1A,
        regs: copy_val::to_regs(v),
        ..CeRecord::ZERO
    };
    assert!(record_to_words(&rec, out));
    let ev = Event::new(K::CeAdd, 1).with_c(ce_row).with_a(0);
    (ev, RECORD_WORDS)
}

fn lki_payload(source: u32, subject: u32, patch_id: u8, out: &mut [u16]) -> usize {
    let p = Pending {
        source,
        subject,
        ability: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    assert!(bytes_to_words(&pending_to_bytes(&p), out));
    let mut lki = Lki {
        old: subject,
        from: zone::battlefield(N),
        to: zone::graveyard(0),
        ..Lki::ZERO
    };
    let copy_at = core::mem::offset_of!(ChEntry, copy);
    let v = copy_val::pack(77, 0, patch_id);
    lki.chars_copy[copy_at..copy_at + 4].copy_from_slice(&v.to_le_bytes());
    assert!(bytes_to_words(
        &lki_to_bytes(&lki),
        &mut out[TRIG_RECORD_WORDS..]
    ));
    TRIG_RECORD_WORDS + TRIG_LKI_WORDS
}

fn taken_patches(g: &St) -> usize {
    (0..g.patches.len())
        .filter(|&i| !bit(&g.patches_free, i))
        .count()
}

fn board() -> (Box<St>, Box<Dv>, ObjRef) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = zone::battlefield(N);
    let o = em(
        &mut g,
        &mut d,
        Event::zone_move(0, 0, pack_dest(bf, Pos::Bottom), Cause::Create).with_b(10),
        &[],
    )
    .unwrap();
    (g, d, o)
}

#[test]
fn patch_add_takes_a_record_and_links_its_parent() {
    let (mut g, mut d, _) = board();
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
    let (mut g, mut d, _) = board();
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
    let (mut g, mut d, _) = board();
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
    let (mut g, mut d, _) = board();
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

#[test]
fn a_copy_record_holds_its_patch_and_its_end_frees_it() {
    let (mut g, mut d, perm) = board();
    let armed = gx_alloc::check::arm();
    let mut w = [0u16; 32];

    let (e1, _) = patch_add(1, 0, 11, &mut w[0..]);
    let (e2, _) = patch_add(2, 1, 22, &mut w[2..]);
    let e2 = e2.with_a(2);
    let (e3, _) = l1a_ce(0, perm.to_u32(), 2, &mut w[4..]);
    let e3 = e3.with_a(4);
    let mut rows = [e1, e2, e3];
    emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &w, &mut []).unwrap();

    assert_eq!(g.patches[0].refs, 1);
    assert_eq!(g.patches[1].refs, 1);
    assert_eq!(taken_patches(&g), 2);

    em(&mut g, &mut d, Event::new(K::CeEnd, 2).with_c(0), &[]).unwrap();

    assert_eq!(taken_patches(&g), 0);
    assert_eq!(g.patches[0], Patch::ZERO);
    assert_eq!(g.patches[1], Patch::ZERO);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn a_token_base_holds_its_patch_until_the_token_ceases() {
    let (mut g, mut d, _) = board();
    let armed = gx_alloc::check::arm();
    let bf = zone::battlefield(N);
    let gy = zone::graveyard(0);

    let mut w = [0u16; 8];
    let (e1, _) = patch_add(1, 0, 33, &mut w);
    let create = Event::zone_move(1, 1 | (55u32 << 16), pack_dest(bf, Pos::Top), Cause::Create)
        .with_b(copy_val::pack(55, 0, 1))
        .with_seat(0)
        .with_flags(CREATE_TOKEN | CREATE_PATCH);
    let mut rows = [e1, create];
    let mut out = [ObjRef::NONE; 2];
    emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &w, &mut out).unwrap();
    let tok = out[1];

    assert_eq!(copy_val::patch(g.slots[tok.slot as usize].base), 1);
    assert_eq!(g.patches[0].refs, 1);

    // Move out of battlefield to graveyard: token still carries its base until cease (CR 111.7).
    let moved = em(
        &mut g,
        &mut d,
        Event::zone_move(2, tok.to_u32(), pack_dest(gy, Pos::Top), Cause::Destroy),
        &[],
    )
    .unwrap();
    assert_eq!(g.patches[0].refs, 1, "still held before cease");
    assert_eq!(taken_patches(&g), 1);

    // Cease to exist frees the slot and drops the patch.
    em(
        &mut g,
        &mut d,
        Event::zone_move(
            3,
            moved.to_u32(),
            pack_dest(zone::NONE, Pos::Top),
            Cause::Cease,
        ),
        &[],
    )
    .unwrap();
    assert_eq!(taken_patches(&g), 0, "freed at cease");
    assert_eq!(g.patches[0], Patch::ZERO);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn copy_stack_holds_its_copied_patch_until_cease() {
    let (mut g, mut d, _) = board();
    let armed = gx_alloc::check::arm();
    let stack = zone::stack(N);

    let mut w = [0u16; 8];
    let (e1, _) = patch_add(1, 0, 88, &mut w);
    let create = Event::zone_move(
        1,
        1 | (60u32 << 16),
        pack_dest(stack, Pos::Top),
        Cause::Create,
    )
    .with_b(copy_val::pack(60, 0, 1))
    .with_seat(0)
    .with_flags(CREATE_COPY | CREATE_PATCH);
    let mut rows = [e1, create];
    let mut out = [ObjRef::NONE; 2];
    emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &w, &mut out).unwrap();
    let orig = out[1];
    assert_eq!(g.patches[0].refs, 1);

    // CopyStack copies `orig`'s base (carrying patch 1) into slot 2 -> refs becomes 2.
    let copied = em(
        &mut g,
        &mut d,
        Event::new(K::CopyStack, 2)
            .with_seat(0)
            .with_a(2)
            .with_b(orig.to_u32()),
        &[],
    )
    .unwrap();
    assert_eq!(copy_val::patch(g.slots[copied.slot as usize].base), 1);
    assert_eq!(g.patches[0].refs, 2);

    // Cease original -> refs drops to 1; cease copy -> patch frees.
    em(
        &mut g,
        &mut d,
        Event::zone_move(
            3,
            orig.to_u32(),
            pack_dest(zone::NONE, Pos::Top),
            Cause::Cease,
        ),
        &[],
    )
    .unwrap();
    assert_eq!(g.patches[0].refs, 1);

    em(
        &mut g,
        &mut d,
        Event::zone_move(
            4,
            copied.to_u32(),
            pack_dest(zone::NONE, Pos::Top),
            Cause::Cease,
        ),
        &[],
    )
    .unwrap();
    assert_eq!(taken_patches(&g), 0);
    assert_eq!(g.patches[0], Patch::ZERO);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn an_lki_image_keeps_the_patch_after_the_copy_ends() {
    let (mut g, mut d, perm) = board();
    let mut w = [0u16; 128];

    let (e1, _) = patch_add(1, 0, 44, &mut w[0..]);
    let (e2, _) = l1a_ce(0, perm.to_u32(), 1, &mut w[2..]);
    let e2 = e2.with_a(2);
    let mut rows = [e1, e2];
    emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &w, &mut []).unwrap();
    assert_eq!(g.patches[0].refs, 1);

    // Two pending triggers share one LKI image naming patch 1 (D17 many-to-one).
    let n = lki_payload(perm.to_u32(), perm.to_u32(), 1, &mut w);
    let pend_ev = Event::new(K::TriggerPend, 2)
        .with_a(0)
        .with_cause(pend::SUBJECT_LKI);
    em(&mut g, &mut d, pend_ev, &w[..n]).unwrap();
    em(&mut g, &mut d, pend_ev, &w[..n]).unwrap();
    let lki_row = g.pending[0].subject_lki as usize;
    assert_eq!(g.pending[1].subject_lki as usize, lki_row);
    assert_eq!(g.lki[lki_row].refs, 2);

    // End the copy effect: LKI image must keep the patch alive (CR 608.2h).
    em(&mut g, &mut d, Event::new(K::CeEnd, 3).with_c(0), &[]).unwrap();
    assert_eq!(taken_patches(&g), 1, "LKI image must keep the patch live");
    assert_eq!(g.patches[0].refs, 1, "one live LKI row holds one ref");

    // Drop first pending trigger: LKI row still live (refs = 1), patch still live.
    em(
        &mut g,
        &mut d,
        Event::new(K::TriggerPut, 4)
            .with_c(0)
            .with_cause(trig_put::DROP),
        &[],
    )
    .unwrap();
    assert_eq!(g.lki[lki_row].refs, 1);
    assert_eq!(g.patches[0].refs, 1);

    // Drop second pending trigger: LKI row frees and frees the patch.
    em(
        &mut g,
        &mut d,
        Event::new(K::TriggerPut, 5)
            .with_c(1)
            .with_cause(trig_put::DROP),
        &[],
    )
    .unwrap();
    assert_eq!(taken_patches(&g), 0);
    assert_eq!(g.patches[0], Patch::ZERO);
}

#[test]
fn undo_restores_a_freed_chain() {
    let (mut g, mut d, perm) = board();
    let mut w = [0u16; 32];

    let (e1, _) = patch_add(1, 0, 10, &mut w[0..]);
    let (e2, _) = patch_add(2, 1, 20, &mut w[2..]);
    let e2 = e2.with_a(2);
    let (e3, _) = patch_add(3, 2, 30, &mut w[4..]);
    let e3 = e3.with_a(4);
    let (e4, _) = l1a_ce(0, perm.to_u32(), 3, &mut w[6..]);
    let e4 = e4.with_a(6);
    let mut rows = [e1, e2, e3, e4];
    emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &w, &mut []).unwrap();
    assert_eq!(taken_patches(&g), 3);

    let at_mark = g.clone();
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    emit::<Undo, (), St>(
        &mut g,
        &mut d,
        &mut (),
        &Event::new(K::CeEnd, 2).with_c(0),
        &[],
    )
    .unwrap();
    assert_eq!(taken_patches(&g), 0);
    assert_eq!(g.patches[0], Patch::ZERO);
    assert_eq!(g.patches[1], Patch::ZERO);
    assert_eq!(g.patches[2], Patch::ZERO);

    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.patches, at_mark.patches);
    assert_eq!(g.patches_free, at_mark.patches_free);
    assert!(*g == *at_mark);
}

#[test]
fn patch_ref_overflow_is_a_named_capacity_stall() {
    let (mut g, mut d, perm) = board();
    let mut w = [0u16; 32];
    let (e1, _) = patch_add(1, 0, 7, &mut w[0..]);
    let (e2, _) = l1a_ce(0, perm.to_u32(), 1, &mut w[2..]);
    let e2 = e2.with_a(2);
    let mut rows = [e1, e2];
    emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &w, &mut []).unwrap();
    g.patches[0].refs = u8::MAX;

    let (e3, n3) = l1a_ce(1, perm.to_u32(), 1, &mut w);
    let err = em(&mut g, &mut d, e3, &w[..n3]).unwrap_err();
    assert!(
        matches!(err, EmitError::Capacity(c) if c.what == Capacity::Patch),
        "got {err:?}"
    );
}

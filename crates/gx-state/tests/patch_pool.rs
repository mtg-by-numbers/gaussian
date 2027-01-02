//! Live patch pool tests (CR 707.9b, 707.3, 608.2h, 111.7; spec 54):
//! `PatchAdd` takes a record and links its parent, a batch whose patch has
//! no holder is refused (`PatchWithoutHolder`), the holders (`CeRecord`,
//! token and copy `base`, `CopyStack`, LKI images, child patches) count in
//! `refs`, the last one's end frees the chain, undo restores the pool, and
//! `verify::PatchRefs` finds every live patch's `refs` equal to its holders.

gx_alloc::install!();

use gx_state::event::emit::patch::{
    PATCH_SIZE, PatchBody, patch_body_to_words, patch_from_bytes, patch_from_row, patch_row,
    patch_to_bytes,
};
use gx_state::event::emit::{
    CREATE_COPY, CREATE_PATCH, CREATE_TOKEN, LAYER_L1A, NO_LKI, PATCH_WORDS, RECORD_WORDS,
    TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, copy_val, lki_to_bytes, patch_to_words,
    pend, pending_to_bytes, record_to_words, trig_put,
};
use gx_state::event::verify::{PatchError, PatchRefs, StoreFacets};
use gx_state::event::{
    EmitError, Event, EventKind as K, WRITES, emit, emit_batch, facet, open_mark, rollback,
};
use gx_state::journal::{Capacity, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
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
    assert_eq!(g.check_patches(), Ok(()));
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
    assert_eq!(g.check_patches(), Ok(()));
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
    assert_eq!(g.check_patches(), Ok(()));
}

#[test]
fn a_patch_without_holder_is_an_error() {
    let (mut g, mut d, _) = board();
    let before = g.clone();
    let armed = gx_alloc::check::arm();
    let mut w = [0u16; 16];
    let (e1, _) = patch_add(1, 0, 99, &mut w);
    let mut rows = [e1];
    let res = emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &w, &mut []);
    assert_eq!(res, Err((0, EmitError::PatchWithoutHolder)));
    assert!(*g == *before, "failed batch leaves store unchanged");
    assert_eq!(taken_patches(&g), 0);

    // A chain: the child holds its parent, but nothing holds the child.
    let (e1, _) = patch_add(1, 0, 1, &mut w[0..]);
    let (e2, _) = patch_add(2, 1, 2, &mut w[PATCH_WORDS..]);
    let mut rows = [e1, e2.with_a(PATCH_WORDS as u32)];
    let res = emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &w, &mut []);
    assert_eq!(res, Err((1, EmitError::PatchWithoutHolder)));
    assert!(*g == *before, "failed batch leaves store unchanged");
    assert_eq!(g.check_patches(), Ok(()));
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn a_copy_record_holds_its_patch_and_its_end_frees_it() {
    let (mut g, mut d, perm) = board();
    let armed = gx_alloc::check::arm();
    let mut w = [0u16; 32];

    let (e1, _) = patch_add(1, 0, 11, &mut w[0..]);
    let (e2, _) = patch_add(2, 1, 22, &mut w[PATCH_WORDS..]);
    let e2 = e2.with_a(PATCH_WORDS as u32);
    let (e3, _) = l1a_ce(0, perm.to_u32(), 2, &mut w[2 * PATCH_WORDS..]);
    let e3 = e3.with_a(2 * PATCH_WORDS as u32);
    let mut rows = [e1, e2, e3];
    emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &w, &mut []).unwrap();

    assert_eq!(g.patches[0].refs, 1);
    assert_eq!(g.patches[1].refs, 1);
    assert_eq!(taken_patches(&g), 2);
    assert_eq!(g.check_patches(), Ok(()));

    em(&mut g, &mut d, Event::new(K::CeEnd, 2).with_c(0), &[]).unwrap();

    assert_eq!(taken_patches(&g), 0);
    assert_eq!(g.patches[0], Patch::ZERO);
    assert_eq!(g.patches[1], Patch::ZERO);
    assert_eq!(g.check_patches(), Ok(()));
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
    assert_eq!(g.check_patches(), Ok(()));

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
    assert_eq!(g.check_patches(), Ok(()));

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
    assert_eq!(g.check_patches(), Ok(()));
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
    assert_eq!(g.check_patches(), Ok(()));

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
    assert_eq!(g.check_patches(), Ok(()));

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
    assert_eq!(g.check_patches(), Ok(()));
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn an_lki_image_keeps_the_patch_after_the_copy_ends() {
    let (mut g, mut d, perm) = board();
    let mut w = [0u16; 128];

    let (e1, _) = patch_add(1, 0, 44, &mut w[0..]);
    let (e2, _) = l1a_ce(0, perm.to_u32(), 1, &mut w[PATCH_WORDS..]);
    let e2 = e2.with_a(PATCH_WORDS as u32);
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
    assert_eq!(g.check_patches(), Ok(()));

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
    assert_eq!(g.check_patches(), Ok(()));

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
    assert_eq!(g.check_patches(), Ok(()));
}

#[test]
fn undo_restores_a_freed_chain() {
    let (mut g, mut d, perm) = board();
    let mut w = [0u16; 32];

    let (e1, _) = patch_add(1, 0, 10, &mut w[0..]);
    let (e2, _) = patch_add(2, 1, 20, &mut w[PATCH_WORDS..]);
    let e2 = e2.with_a(PATCH_WORDS as u32);
    let (e3, _) = patch_add(3, 2, 30, &mut w[2 * PATCH_WORDS..]);
    let e3 = e3.with_a(2 * PATCH_WORDS as u32);
    let (e4, _) = l1a_ce(0, perm.to_u32(), 3, &mut w[3 * PATCH_WORDS..]);
    let e4 = e4.with_a(3 * PATCH_WORDS as u32);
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
    assert_eq!(g.check_patches(), Ok(()));
}

#[test]
fn patch_ref_overflow_is_a_named_capacity_stall() {
    let (mut g, mut d, perm) = board();
    let mut w = [0u16; 32];
    let (e1, _) = patch_add(1, 0, 7, &mut w[0..]);
    let (e2, _) = l1a_ce(0, perm.to_u32(), 1, &mut w[PATCH_WORDS..]);
    let e2 = e2.with_a(PATCH_WORDS as u32);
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

#[test]
fn refs_scan_matches_holders() {
    let (mut g, mut d, perm) = board();
    let bf = zone::battlefield(N);
    let mut rng = Xoshiro256::from_seed(0x54_7079);
    let mut w = [0u16; 128];

    let mut live_ce: Vec<u32> = Vec::new();
    let mut live_tok: Vec<ObjRef> = Vec::new();
    let mut live_pend: Vec<u32> = Vec::new();
    let mut next_slot = 2u32;

    for step in 0..80u16 {
        let roll = (rng.next_u64() % 6) as u8;
        match roll {
            // Allocate a new patch (optionally chained to a live patch) held by a new CeRecord.
            0 if live_ce.len() < 16 => {
                let Some(id) =
                    (1..=g.patches.len() as u8).find(|&id| bit(&g.patches_free, (id - 1) as usize))
                else {
                    continue;
                };
                let parent = (1..=g.patches.len() as u8)
                    .find(|&p| !bit(&g.patches_free, (p - 1) as usize))
                    .unwrap_or(0);
                let Some(ce_row) = (0..g.ce.len()).find(|&k| bit(&g.ce_free, k)) else {
                    continue;
                };
                let (e1, _) = patch_add(id, parent, step + 1, &mut w[0..]);
                let (e2, _) = l1a_ce(ce_row as u32, perm.to_u32(), id, &mut w[PATCH_WORDS..]);
                let e2 = e2.with_a(PATCH_WORDS as u32);
                let mut rows = [e1, e2];
                emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &w, &mut [])
                    .unwrap();
                live_ce.push(ce_row as u32);
            }
            // End a CeRecord.
            1 if !live_ce.is_empty() => {
                let idx = (rng.next_u64() as usize) % live_ce.len();
                let ce_row = live_ce.swap_remove(idx);
                em(
                    &mut g,
                    &mut d,
                    Event::new(K::CeEnd, step).with_c(ce_row),
                    &[],
                )
                .unwrap();
            }
            // Create a token holding an existing live patch.
            2 if next_slot < 120 => {
                let Some(id) =
                    (1..=g.patches.len() as u8).find(|&p| !bit(&g.patches_free, (p - 1) as usize))
                else {
                    continue;
                };
                let slot = next_slot;
                next_slot += 1;
                let create = Event::zone_move(
                    step,
                    slot | (90u32 << 16),
                    pack_dest(bf, Pos::Top),
                    Cause::Create,
                )
                .with_b(copy_val::pack(90, 0, id))
                .with_seat(0)
                .with_flags(CREATE_TOKEN | CREATE_PATCH);
                let tok = em(&mut g, &mut d, create, &[]).unwrap();
                live_tok.push(tok);
            }
            // Cease a token.
            3 if !live_tok.is_empty() => {
                let idx = (rng.next_u64() as usize) % live_tok.len();
                let tok = live_tok.swap_remove(idx);
                em(
                    &mut g,
                    &mut d,
                    Event::zone_move(
                        step,
                        tok.to_u32(),
                        pack_dest(zone::NONE, Pos::Top),
                        Cause::Cease,
                    ),
                    &[],
                )
                .unwrap();
            }
            // Pend a trigger whose LKI image holds a live patch.
            4 if live_pend.len() < 16 => {
                let Some(id) =
                    (1..=g.patches.len() as u8).find(|&p| !bit(&g.patches_free, (p - 1) as usize))
                else {
                    continue;
                };
                let Some(row) = (0..g.pending.len()).find(|&k| bit(&g.pending_free, k)) else {
                    continue;
                };
                let n = lki_payload(perm.to_u32(), perm.to_u32() + u32::from(step), id, &mut w);
                let ev = Event::new(K::TriggerPend, step)
                    .with_a(0)
                    .with_cause(pend::SUBJECT_LKI);
                em(&mut g, &mut d, ev, &w[..n]).unwrap();
                live_pend.push(row as u32);
            }
            // Drop a pending trigger.
            _ if !live_pend.is_empty() => {
                let idx = (rng.next_u64() as usize) % live_pend.len();
                let row = live_pend.swap_remove(idx);
                em(
                    &mut g,
                    &mut d,
                    Event::new(K::TriggerPut, step)
                        .with_c(row)
                        .with_cause(trig_put::DROP),
                    &[],
                )
                .unwrap();
            }
            _ => {}
        }
        assert_eq!(g.check_patches(), Ok(()), "step {step}");
    }

    // Negative checks on the verify scan.
    let mut bad = g.clone();
    if let Some(free_idx) = (0..bad.patches.len()).find(|&i| bit(&bad.patches_free, i)) {
        bad.patches[free_idx].template = 1;
        assert_eq!(
            bad.check_patches(),
            Err(PatchError::FreeNotZero((free_idx + 1) as u8))
        );
    }
    let mut bad2 = g.clone();
    if let Some(live_idx) = (0..bad2.patches.len()).find(|&i| !bit(&bad2.patches_free, i)) {
        let was = bad2.patches[live_idx].refs;
        bad2.patches[live_idx].refs = was.wrapping_add(1);
        assert_eq!(
            bad2.check_patches(),
            Err(PatchError::RefMismatch {
                id: (live_idx + 1) as u8,
                stored: was.wrapping_add(1),
                counted: u16::from(was),
            })
        );
    }
}

/// The scan covers the two-seat layout (`n2`, the `Either::N2` game): a patch
/// held by a ce record scans clean, a wrong `refs` is the first fault.
#[test]
fn refs_scan_covers_the_two_seat_layout() {
    type S2 = gx_state::store::n2::Store;
    type D2 = gx_state::store::n2::Derived;
    let mut g = Box::new(S2::EMPTY);
    let mut d = Box::new(D2::ZERO);
    let bf = zone::battlefield(gx_state::store::n2::N);
    let perm = emit::<NoJournal, (), S2>(
        &mut g,
        &mut d,
        &mut (),
        &Event::zone_move(0, 0, pack_dest(bf, Pos::Bottom), Cause::Create).with_b(10),
        &[],
    )
    .unwrap();
    assert_eq!(g.check_patches(), Ok(()));

    let mut w = [0u16; 128];
    let (e1, _) = patch_add(1, 0, 7, &mut w[0..]);
    let (e2, _) = l1a_ce(0, perm.to_u32(), 1, &mut w[PATCH_WORDS..]);
    let mut rows = [e1, e2.with_a(PATCH_WORDS as u32)];
    emit_batch::<NoJournal, (), S2>(&mut g, &mut d, &mut (), &mut rows, &w, &mut []).unwrap();
    assert_eq!(g.patches[0].refs, 1);
    assert_eq!(g.check_patches(), Ok(()));

    g.patches[0].refs = 2;
    assert_eq!(
        g.check_patches(),
        Err(PatchError::RefMismatch {
            id: 1,
            stored: 2,
            counted: 1
        })
    );
}

fn sized_add(id: u8, parent: u8, template: u16, size: (i16, i16), out: &mut [u16]) -> (Event, usize) {
    let body = PatchBody { parent, template, size: Some(size) };
    assert!(patch_body_to_words(&body, out));
    (Event::new(K::PatchAdd, 1).with_c(u32::from(id)).with_a(0), PATCH_WORDS)
}

/// CR 111.3, 707.2: a size is in the patch (a size with no template is
/// allowed), the 24 bytes carry it both ways, and a negative power keeps its sign.
#[test]
fn a_patch_with_a_size_round_trips_its_words_and_bytes() {
    let (mut g, mut d, _) = board();
    let mut w = [0u16; 8];
    let (e, n) = sized_add(1, 0, 0, (-3, 7), &mut w);
    em(&mut g, &mut d, e, &w[..n]).unwrap();
    let p = g.patches[0];
    assert_eq!((p.template, p.power, p.toughness, p.flags), (0, -3, 7, PATCH_SIZE));
    assert_eq!(patch_from_bytes(&patch_to_bytes(&p)), Some(p));
    // A patch without a size has the flag clear and a size of 0 in the words.
    let (e, n) = patch_add(2, 0, 9, &mut w);
    em(&mut g, &mut d, e, &w[..n]).unwrap();
    assert_eq!((g.patches[1].flags, g.patches[1].power), (0, 0));
    // A free row with a size left in it is a fault `check_patches` names.
    g.patches[2].power = 5;
    assert_eq!(g.check_patches(), Err(PatchError::FreeNotZero(3)));
    g.patches[2].power = 0;
    // A flag word other than 0 or 1 is refused.
    let (e, _) = sized_add(3, 0, 0, (1, 1), &mut w);
    w[4] = 2;
    assert_eq!(em(&mut g, &mut d, e, &w[..PATCH_WORDS]), Err(EmitError::BadOperand(K::PatchAdd)));
}

/// The row of a patch says what the patch will hold once it is written; an older row says nothing.
#[test]
fn a_patch_row_says_what_the_store_will_hold() {
    let row = |b: &PatchBody| patch_from_row(&Event::new(K::PatchAdd, 1).with_b(patch_row(b)));
    for (parent, template, size) in [
        (0, 7, None),
        (3, u16::MAX, None),
        (0, 0, Some((0, 0))),
        (40, 0, Some((-1, 12))),
    ] {
        let body = PatchBody {
            parent,
            template,
            size,
        };
        let p = row(&body).expect("a patch");
        let sized = (p.flags & PATCH_SIZE != 0).then_some((p.power, p.toughness));
        assert_eq!((p.parent, p.template, sized), (parent, template, size));
    }
    let big = PatchBody {
        parent: 0,
        template: 0,
        size: Some((300, -300)),
    };
    let p = row(&big).expect("a patch");
    assert_eq!((p.power, p.toughness), (127, -128), "the nearest that fits");
    assert!(patch_from_row(&Event::new(K::PatchAdd, 1)).is_none());
}

/// A size is lost nowhere: the rollback of a freed sized row puts the size back.
#[test]
fn a_sized_patch_survives_undo_and_free() {
    let (mut g, mut d, _) = board();
    let mut w = [0u16; 8];
    // Add, hold by a token, mark, free by ceasing, undo: the size is back.
    let (e, n) = sized_add(1, 0, 0, (4, 4), &mut w);
    let mut rows = [
        e,
        Event::zone_move(1, 1 | (13u32 << 16), pack_dest(zone::battlefield(N), Pos::Top), Cause::Create)
            .with_b(13 | (1 << 24))
            .with_seat(0)
            .with_flags(CREATE_TOKEN | CREATE_PATCH),
    ];
    let mut out = [ObjRef::NONE; 2];
    emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &w[..n], &mut out).unwrap();
    let held = g.clone();
    let m = open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    let cease = Event::zone_move(0, out[1].to_u32(), pack_dest(zone::NONE, Pos::Top), Cause::Cease);
    emit::<Undo, (), St>(&mut g, &mut d, &mut (), &cease, &[]).unwrap();
    assert_eq!(g.patches[0], Patch::ZERO);
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!((g.patches[0].power, g.patches[0].toughness), (4, 4));
    assert!(*g == *held);
    assert_eq!(g.check_patches(), Ok(()));
}

/// `PatchRef` (CR 608.2h, 800.4a): hold `+1`, release `-1` (freeing the chain
/// at zero); a patch not live or another cause is refused and changes nothing.
#[test]
fn patch_ref_holds_and_releases_a_live_patch() {
    let (mut g, mut d, _) = board();
    let armed = gx_alloc::check::arm();
    let mut w = [0u16; 8];
    let (e1, n1) = patch_add(1, 0, 0x101, &mut w);
    em(&mut g, &mut d, e1, &w[..n1]).unwrap();
    let (e2, n2) = patch_add(2, 1, 0x202, &mut w);
    em(&mut g, &mut d, e2, &w[..n2]).unwrap();
    let r = |id: u32, cause: u8| Event::new(K::PatchRef, 1).with_c(id).with_cause(cause);

    let before = *g;
    em(&mut g, &mut d, r(2, 0), &[]).unwrap();
    assert_eq!(before.touched(&g), WRITES[K::PatchRef as usize]);
    assert_eq!((g.patches[0].refs, g.patches[1].refs), (1, 1));
    em(&mut g, &mut d, r(2, 0), &[]).unwrap();
    assert_eq!(g.patches[1].refs, 2);
    em(&mut g, &mut d, r(2, 1), &[]).unwrap();
    assert_eq!(g.patches[1].refs, 1);

    em(&mut g, &mut d, r(2, 1), &[]).unwrap();
    assert_eq!(taken_patches(&g), 0);
    assert!(bit(&g.patches_free, 0) && bit(&g.patches_free, 1));
    assert_eq!(g.check_patches(), Ok(()));

    let bad = Err(EmitError::BadOperand(K::PatchRef));
    let after = *g;
    assert_eq!(em(&mut g, &mut d, r(2, 0), &[]), bad, "a free patch");
    assert_eq!(em(&mut g, &mut d, r(2, 1), &[]), bad, "a free patch");
    assert_eq!(em(&mut g, &mut d, r(0, 0), &[]), bad, "no patch");
    assert_eq!(em(&mut g, &mut d, r(1, 2), &[]), bad, "a cause that is neither");
    assert!(*g == after, "a refused PatchRef changes nothing");
    assert_eq!(armed.disarm(), 0);
}

/// CR 707.2, 800.4a (#8057): a packed `Replace` frame (`flags = 1`) holding a staged copy row
/// referencing an external store patch holds a reference on that patch from `FramePush` until
/// `FramePop`, keeping it alive even after the original holder releases its reference.
#[test]
fn packed_replace_frame_holds_and_releases_external_patch() {
    use core::mem::offset_of;
    use gx_state::event::emit::{REPLACE_KIND, frame};
    use gx_state::store::d07_replacement::ReplaceFrame;

    let (mut g, mut d, _) = board();
    let mut w = [0u16; 8];
    let (e1, n1) = patch_add(1, 0, 0x101, &mut w);
    em(&mut g, &mut d, e1, &w[..n1]).unwrap();
    let hold = Event::new(K::PatchRef, 1).with_c(1).with_cause(0);
    let rel = Event::new(K::PatchRef, 1).with_c(1).with_cause(1);
    em(&mut g, &mut d, hold, &[]).unwrap();
    assert_eq!(g.patches[0].refs, 1);

    // Build a packed Replace frame (flags = 1) with k = 2 rows:
    // row 0 (in window, first = 0, w = 1): a CeAdd copy row referencing patch 1 (b = 1 << 24).
    // row 1 (delta record, back = 0, all 16 bytes zero): a plain filler row.
    let s = g.slots.len();
    let set_bytes = (s / 4 / 8).next_multiple_of(4);
    let tail = offset_of!(ReplaceFrame, applied) + 2 * set_bytes;
    let base = offset_of!(ReplaceFrame, decider);
    let count_off = tail + (offset_of!(ReplaceFrame, count) - base);
    let rows_off = tail + (offset_of!(ReplaceFrame, rows) - base);
    // Packed payload: 8-byte head + 16-byte window + 8-byte padded record (3 bytes: back=0, mask=0).
    let total_size = (rows_off + 8 + 16 + 8).next_multiple_of(8);
    let body_bytes = total_size - frame::HEADER;
    let mut buf = vec![0u8; total_size];
    buf[count_off..count_off + 2].copy_from_slice(&2u16.to_le_bytes());
    // Packed head: first = 0, w = 1, asked = 0, len = 3.
    buf[rows_off..rows_off + 2].copy_from_slice(&0u16.to_le_bytes());
    buf[rows_off + 2..rows_off + 4].copy_from_slice(&1u16.to_le_bytes());
    buf[rows_off + 4..rows_off + 6].copy_from_slice(&0u16.to_le_bytes());
    buf[rows_off + 6..rows_off + 8].copy_from_slice(&3u16.to_le_bytes());
    let ce_row = Event::new(K::CeAdd, 1).with_b(1u32 << 24);
    buf[rows_off + 8..rows_off + 24].copy_from_slice(&ce_row.to_bytes());
    // Record for row 1: back = 0, bits = 0 (3 zero bytes, already zeroed).

    let body_words: Vec<u16> = buf[frame::HEADER..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| u16::from_le_bytes(b))
        .collect();
    assert_eq!(body_words.len() * 2, body_bytes);
    let push_c = u32::from(REPLACE_KIND) | ((total_size as u32 / 8) << 8) | (1u32 << 20);
    let push = Event::new(K::FramePush, 1).with_a(0).with_c(push_c);
    em(&mut g, &mut d, push, &body_words).unwrap();
    assert_eq!(g.patches[0].refs, 2, "packed Replace frame holds patch 1");

    // Original holder leaves: patch 1 stays live because the packed Replace frame holds it.
    em(&mut g, &mut d, rel, &[]).unwrap();
    assert_eq!(g.patches[0].refs, 1);
    assert!(!bit(&g.patches_free, 0));
    assert_eq!(g.check_patches(), Ok(()));

    // Pop the packed Replace frame: patch 1 drops to 0 and is freed.
    let pop = Event::new(K::FramePop, 1);
    em(&mut g, &mut d, pop, &[]).unwrap();
    assert!(bit(&g.patches_free, 0));
    assert_eq!(g.check_patches(), Ok(()));
}

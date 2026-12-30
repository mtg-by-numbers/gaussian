//! The `Resolve` frame's target LKI tail (04 "Data"; CR 608.2h, 400.7):
//! a `TargetLki` fold writes the 36-word staged `lki.toml` image of a
//! target that leaves its zone during resolution into entry i of the
//! innermost `Resolve` frame's LKI tail, `refs` forced to 0 (the frame owns
//! the copy, no D17 holder); rollback restores the entry to zero, a bad
//! operand changes nothing, and the entries sit after the set registers.

gx_alloc::install!();

use gx_state::event::emit::{
    CREATE_PATCH, CREATE_TOKEN, NO_BODY, PATCH_WORDS, RESOLVE_KIND, RESOLVE_OBJ, TRIG_LKI_WORDS,
    bytes_to_words, copy_val, frame_bytes, frame_set, lki_to_bytes, patch_to_words, set_tail,
};
use gx_state::event::verify::PatchRefs;
use gx_state::event::{EmitError, Event, EventKind as K, emit, emit_batch, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal};
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event) -> Result<ObjRef, EmitError> {
    emit::<J, (), St>(g, d, &mut (), &ev, &[])
}

fn set(g: &mut St, d: &mut Dv, at: usize, width: usize, v: u64) {
    let ev = Event::new(K::FrameSet, 0)
        .with_b(v as u32)
        .with_a((v >> 32) as u32)
        .with_c(frame_set(at as u16, width));
    em::<NoJournal>(g, d, ev).unwrap();
}

/// A hand card pushed as a spell, and a `Resolve` frame naming it with `k`
/// set registers and `lki_n` = `n` target LKI entries; returns the store,
/// the byte offset of entry 0 in `frames`, and the spell.
fn game(k: usize, n: usize) -> (Box<St>, Box<Dv>, usize, u32) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let hand = em::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(0, 16, pack_dest(zone::hand(0), Pos::Bottom), Cause::Create).with_b(200),
    )
    .unwrap();
    let spell = em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::PushSpell, 1)
            .with_a(hand.to_u32())
            .with_seat(0),
    )
    .unwrap()
    .to_u32();
    let s = g.slots.len();
    let push = |size: usize, kind: u8| {
        Event::new(K::FramePush, 1)
            .with_a(NO_BODY)
            .with_c(frame_bytes(kind, size, 0))
    };
    em::<NoJournal>(&mut g, &mut d, push(16, 0)).unwrap();
    let size = FrameResolve::SIZE + set_tail::SETS + k * (s / 8) + Lki::SIZE * n;
    em::<NoJournal>(&mut g, &mut d, push(size, RESOLVE_KIND)).unwrap();
    let t = 16 + FrameResolve::SIZE;
    set(&mut g, &mut d, 16 + RESOLVE_OBJ, 4, u64::from(spell));
    set(&mut g, &mut d, t + set_tail::K, 1, k as u64);
    set(&mut g, &mut d, t + set_tail::LKI_N, 1, n as u64);
    let entry = t + set_tail::SETS + k * (s / 8);
    (g, d, entry, spell)
}

/// A 36-word staged `lki.toml` image with a non-zero `refs` (the fold
/// forces it to 0); returns the image bytes.
fn image(words: &mut [u16; TRIG_LKI_WORDS]) -> [u8; Lki::SIZE] {
    let mut l = Lki {
        old: 0x0102_0304,
        ..Lki::ZERO
    };
    l.refs = 3;
    l.chars_copy.fill(0xAB);
    // No patch: the fold would hold it for the frame.
    l.chars_copy[core::mem::offset_of!(ChEntry, copy) + 3] = 0;
    let b = lki_to_bytes(&l);
    assert!(bytes_to_words(&b, words));
    b
}

/// (a) `TargetLki` writes entry 0 byte-equal to the staged image, with
/// `refs` forced to 0.
#[test]
fn target_lki_writes_the_staged_image_with_refs_zero() {
    let (mut g, mut d, at, spell) = game(0, 1);
    let mut words = [0u16; TRIG_LKI_WORDS];
    let img = image(&mut words);
    let armed = gx_alloc::check::arm();
    let _m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    let ev = Event::new(K::TargetLki, 1)
        .with_a(0)
        .with_b(spell)
        .with_c(0);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &words).unwrap();
    let mut want = img;
    want[core::mem::offset_of!(Lki, refs)] = 0;
    assert_eq!(&g.frames[at..at + Lki::SIZE], &want[..], "entry 0");
    assert_eq!(armed.disarm(), 0);
}

/// (b) Rollback restores the 72 entry bytes to zero, byte-equal store.
#[test]
fn rollback_restores_the_entry_to_zero() {
    let (mut g, mut d, at, spell) = game(0, 1);
    let mut words = [0u16; TRIG_LKI_WORDS];
    image(&mut words);
    let snap = *g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    let ev = Event::new(K::TargetLki, 1)
        .with_a(0)
        .with_b(spell)
        .with_c(0);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &words).unwrap();
    assert!(g.frames[at..at + Lki::SIZE].iter().any(|&b| b != 0));
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap, "byte-equal after rollback");
    assert!(g.frames[at..at + Lki::SIZE].iter().all(|&b| b == 0));
}

/// (c) A `c` at or past `lki_n`, a `b` that is not the resolving object, a
/// second emit on a written entry, and a frame with `lki_n` = 0 are all
/// refused and change nothing.
#[test]
fn a_bad_operand_changes_nothing() {
    let (mut g, mut d, _at, spell) = game(0, 1);
    let (mut g0, mut d0, _, spell0) = game(0, 0);
    let mut words = [0u16; TRIG_LKI_WORDS];
    image(&mut words);
    let armed = gx_alloc::check::arm();
    let before = *g;
    // c = 1 >= lki_n = 1.
    let ev = Event::new(K::TargetLki, 1)
        .with_a(0)
        .with_b(spell)
        .with_c(1);
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &words).is_err());
    assert!(*g == before, "c >= lki_n changed nothing");
    // b is another object.
    let ev = Event::new(K::TargetLki, 1)
        .with_a(0)
        .with_b(spell ^ 1)
        .with_c(0);
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &words).is_err());
    assert!(*g == before, "wrong b changed nothing");
    // A first capture wins: a second emit on a written entry is refused.
    let ev = Event::new(K::TargetLki, 1)
        .with_a(0)
        .with_b(spell)
        .with_c(0);
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &words).unwrap();
    let written = *g;
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &words).is_err());
    assert!(*g == written, "a second capture changed nothing");
    // A frame with lki_n = 0 has no tail to write.
    let ev = Event::new(K::TargetLki, 1)
        .with_a(0)
        .with_b(spell0)
        .with_c(0);
    let before0 = *g0;
    assert!(emit::<NoJournal, (), St>(&mut g0, &mut d0, &mut (), &ev, &words).is_err());
    assert!(*g0 == before0, "lki_n = 0 changed nothing");
    assert_eq!(armed.disarm(), 0);
}

/// (d) With k = 1 the entry sits after the set register (offset `SETS + S/8`),
/// and a `ZoneMove` sweep of the set still works (CR 400.7).
#[test]
fn the_entry_sits_after_the_set_register_and_the_sweep_still_works() {
    let (mut g, mut d, at, _spell) = game(1, 1);
    let s = g.slots.len();
    let t = 16 + FrameResolve::SIZE;
    assert_eq!(at, t + set_tail::SETS + s / 8, "entry 0 sits after the set register");
    let bf = em::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(
            1,
            9,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(100),
    )
    .unwrap();
    let si = bf.slot as usize;
    let reg = t + set_tail::SETS + si / 8;
    set(&mut g, &mut d, reg, 1, 1u64 << (si % 8));
    let snap = *g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    let to = pack_dest(zone::graveyard(0), Pos::Top);
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::zone_move(1, bf.to_u32(), to, Cause::Destroy),
    )
    .unwrap();
    assert_eq!(
        g.frames[reg] & (1 << (si % 8)),
        0,
        "the sweep cleared the bit"
    );
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*g == snap, "byte-equal after rollback");
}

/// The frame holds the patch its image names (CR 608.2h, 707.2): one reference more until the frame is popped, and a
/// rollback of either step gives the count back. A row the pool does not have is refused.
#[test]
fn the_frame_holds_the_patch_of_its_image_until_it_is_popped() {
    let (mut g, mut d, _at, spell) = game(0, 1);
    let mut w = [0u16; PATCH_WORDS];
    assert!(patch_to_words(0, 33, &mut w));
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Top);
    let mut rows = [
        Event::new(K::PatchAdd, 1).with_c(1).with_a(0),
        Event::zone_move(1, 1 | (55 << 16), bf, Cause::Create)
            .with_b(copy_val::pack(55, 0, 1))
            .with_seat(0)
            .with_flags(CREATE_TOKEN | CREATE_PATCH),
    ];
    let mut out = [ObjRef::NONE; 2];
    emit_batch::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut rows, &w, &mut out).unwrap();
    let mut l = Lki {
        old: out[1].to_u32(),
        ..Lki::ZERO
    };
    let at = core::mem::offset_of!(ChEntry, copy) + 3;
    let mut words = [0u16; TRIG_LKI_WORDS];
    let capture = Event::new(K::TargetLki, 1)
        .with_a(0)
        .with_b(spell)
        .with_c(0);
    l.chars_copy[at] = 2;
    assert!(bytes_to_words(&lki_to_bytes(&l), &mut words));
    let before = *g;
    assert!(emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &capture, &words).is_err());
    assert!(*g == before, "a free row is no patch");

    l.chars_copy[at] = 1;
    assert!(bytes_to_words(&lki_to_bytes(&l), &mut words));
    let m = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &capture, &words).unwrap();
    assert_eq!(g.patches[0].refs, 2, "the token and the image");
    assert_eq!(g.check_patches(), Ok(()));
    let held = *g;
    let pop = open_mark::<NoJournal, (), St>(&mut g, &()).unwrap();
    em::<NoJournal>(&mut g, &mut d, Event::new(K::FramePop, 1)).unwrap();
    assert_eq!(g.patches[0].refs, 1, "the token alone");
    assert_eq!(g.check_patches(), Ok(()));
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), pop, &mut [], &[]).unwrap();
    assert!(*g == held, "the pop is undone");
    rollback::<NoJournal, (), St>(&mut g, &mut d, &mut (), m, &mut [], &[]).unwrap();
    assert!(*g == before, "the capture is undone");
}

/// (e) A staged image whose `old` is zero names no object: a capture is the
/// move of an object, so the row is refused and nothing changes.
#[test]
fn an_image_with_a_zero_old_ref_is_a_bad_operand() {
    let (mut g, mut d, at, spell) = game(0, 1);
    let mut l = Lki {
        old: 0,
        ..Lki::ZERO
    };
    l.new_ref = 0x0506_0708;
    let mut words = [0u16; TRIG_LKI_WORDS];
    assert!(bytes_to_words(&lki_to_bytes(&l), &mut words));
    let before = *g;
    let armed = gx_alloc::check::arm();
    let ev = Event::new(K::TargetLki, 1)
        .with_a(0)
        .with_b(spell)
        .with_c(0);
    assert_eq!(
        emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &words),
        Err(EmitError::BadOperand(K::TargetLki)),
        "a zero old is not a capture"
    );
    assert!(*g == before, "a zero old changed nothing");
    assert!(g.frames[at..at + Lki::SIZE].iter().all(|&b| b == 0));
    assert_eq!(armed.disarm(), 0);
}

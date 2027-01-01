//! Differential and corrupt-frame tests for `control::replace::load` (#464).
//!
//! Compares `control::replace::load` against the original `cx.read`-based
//! reference decoder copied from origin/main before the slice refactor:
//! (a) 30 invented batches at 8 seats (all five `u64` words of `Bits`) and 30
//! at 4 seats (1 to 40 rows, 0 to 6 runs, payload words, applied sets) produce
//! identical rows, applied sets, payload staging, result, cursor, and batch;
//! (b) corrupt frames (run past rows, bad run order/zero length, `m > MAX_RUNS`,
//! `p > MAX_PAY`, payload larger than staging, size mismatch, `cursor >= k`,
//! `k > MAX_ROWS`, out-of-bounds span) return the exact same error.

gx_alloc::install!();

use core::mem::offset_of;

use gx_core::control::replace::{self as rframe, MAX_PAY, MAX_RUNS, Open};
use gx_core::control::{
    CoreScratch, Ctx, Env, FrameKind, FrameRef, GameStore, StepError, StoreRng, replace_run,
    replace_size,
};
use gx_core::replace::{MAX_ROWS, Rows};
use gx_state::event::emit::SHIELD_WORDS;
use gx_state::event::emit::patch::{PATCH_WORDS, PatchBody, patch_body_to_words, patch_row};
use gx_state::event::{Event, EventKind as K, SourceFlag, emit};
use gx_state::journal::{Capacity, CapacityExceeded, FullLog, Journal, NoJournal};
use gx_state::rng::ChanceSource;
use gx_state::scratch;
use gx_state::store::d07_replacement::ReplaceFrame;
use gx_state::store::{n2, n4, n8};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{NoProgram, PullCx, ReplBuf};
use gx_view::repl_index::{self, Bits};

/// Byte offsets inside a `Replace` frame at slot count `s` (copied from
/// origin/main for the reference decoder).
#[derive(Clone, Copy)]
struct RefOff {
    s: usize,
    sets: usize,
    tail: usize,
}

const fn rel(field: usize) -> usize {
    field - offset_of!(ReplaceFrame, decider)
}

const RUN_LEN: usize = offset_of!(ReplaceFrame, run_len) - offset_of!(ReplaceFrame, run_first);
const RUN_SET: usize = offset_of!(ReplaceFrame, run_applied) - offset_of!(ReplaceFrame, run_first);

impl RefOff {
    const fn at(s: usize) -> Self {
        let sets = s / 4 / 8;
        Self {
            s,
            sets,
            tail: offset_of!(ReplaceFrame, applied) + 2 * sets,
        }
    }
    const fn applied(&self) -> usize {
        offset_of!(ReplaceFrame, applied)
    }
    const fn runs(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, runs))
    }
    const fn result(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, result))
    }
    const fn batch(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, batch))
    }
    const fn count(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, count))
    }
    const fn cursor(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, cursor))
    }
    const fn rows(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, rows))
    }
    const fn run(&self, k: usize, j: usize) -> usize {
        self.rows() + 16 * k + j * replace_run(self.s)
    }
    const fn pay(&self) -> usize {
        self.tail + rel(offset_of!(ReplaceFrame, pay))
    }
}

fn ref_stall(need: usize, free: usize) -> StepError {
    StepError::Stall(CapacityExceeded {
        what: Capacity::Frames,
        need: need as u32,
        free: free as u32,
    })
}

/// Reference `set_at` copied from origin/main (`cx.read` byte by byte).
fn ref_set_at<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    sets: usize,
) -> Bits {
    let mut set = [0u8; repl_index::SET_BYTES];
    for (j, x) in set.iter_mut().enumerate().take(sets) {
        *x = cx.read(at + j, 1) as u8;
    }
    repl_index::from_bytes(&set)
}

/// Reference `load_payload` copied from origin/main (`cx.read` word by word).
fn ref_load_payload<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
    p: usize,
) -> Result<(), StepError> {
    if cx.env.staging.len() < p {
        return Err(ref_stall(p, cx.env.staging.len()));
    }
    for j in 0..p {
        let w = cx.read(at + 2 * j, 2) as u16;
        if let Some(x) = cx.env.staging.get_mut(j) {
            *x = w;
        }
    }
    Ok(())
}

/// Reference `load_runs` copied from origin/main.
fn ref_load_runs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows<'_>,
    cursor: usize,
) -> Result<(), StepError> {
    let o = RefOff::at(cx.g.regions().slots.len());
    let base = f.at as usize;
    let m = cx.read(base + o.runs(), 1) as usize;
    let p = cx.read(base + o.pay(), 2) as usize;
    let k = rows.n;
    if f.size as usize != replace_size(o.s, k, m, p) || m > MAX_RUNS || p > MAX_PAY {
        return Err(StepError::BadFrame(f.at));
    }
    ref_load_payload(cx, base + o.run(k, m), p)?;
    let mut next = cursor + 1;
    for j in 0..m {
        let at = base + o.run(k, j);
        let first = cx.read(at, 2) as usize;
        let len = cx.read(at + RUN_LEN, 2) as usize;
        if first < next || len == 0 || first + len > k {
            return Err(StepError::BadFrame(f.at));
        }
        let set = ref_set_at(cx, at + RUN_SET, o.sets);
        for i in first..first + len {
            rows.set_applied(i, set)
                .map_err(|_| StepError::BadFrame(f.at))?;
        }
        next = first + len;
    }
    Ok(())
}

/// Reference `load` copied from origin/main (`cx.read` per field/row/byte).
fn ref_load<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    rows: &mut Rows<'_>,
) -> Result<(u16, usize), StepError> {
    let o = RefOff::at(cx.g.regions().slots.len());
    let base = f.at as usize;
    let k = cx.read(base + o.count(), 2) as usize;
    let cursor = cx.read(base + o.cursor(), 2) as usize;
    let batch = cx.read(base + o.batch(), 2) as u16;
    if cursor >= k {
        return Err(StepError::BadFrame(f.at));
    }
    for i in 0..k {
        let at = base + o.rows() + 16 * i;
        let (lo, hi) = (cx.read(at, 8) as u128, cx.read(at + 8, 8) as u128);
        rows.push(Event::from_bytes(&(hi << 64 | lo).to_le_bytes()))
            .map_err(|_| StepError::BadFrame(f.at))?;
    }
    let applied = ref_set_at(cx, base + o.applied(), o.sets);
    rows.set_applied(cursor, applied)
        .map_err(|_| StepError::BadFrame(f.at))?;
    ref_load_runs(cx, f, rows, cursor)?;
    rows.result = cx.read(base + o.result(), 1) as u8;
    Ok((batch, cursor))
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn range(&mut self, lo: usize, hi_incl: usize) -> usize {
        lo + (self.next() as usize % (hi_incl - lo + 1))
    }

    /// Generates an E-bit set with bits spread across all five words (clamped
    /// to `e_bits` so bits above `8 * o.sets` are zero, matching stored sets).
    fn bits(&mut self, e_bits: usize) -> Bits {
        let mut b = repl_index::EMPTY;
        for w in 0..5 {
            let lo_bit = w * 64;
            if lo_bit >= e_bits {
                break;
            }
            let avail = (e_bits - lo_bit).min(64);
            let n = 2 + (self.next() as usize % 3);
            for _ in 0..n {
                repl_index::insert(&mut b, lo_bit + (self.next() as usize % avail));
            }
        }
        b
    }
}

fn frame_ref<G: GameStore, X: CoreScratch>(
    g: &mut G,
    d: &mut G::Derived,
    x: &mut X,
    at: u16,
) -> FrameRef {
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &NoProgram, x);
    let mut cx = Ctx::<NoJournal, (), G, StoreRng>::new(g, d, &mut log, &mut env);
    cx.frame(at).unwrap()
}

fn seed_store<G: GameStore, X: CoreScratch>(
    g: &mut G,
    d: &mut G::Derived,
    x: &mut X,
    base_frames: u16,
    lib_len: usize,
) {
    {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &NoProgram, x);
        let mut cx = Ctx::<NoJournal, (), G, StoreRng>::new(g, d, &mut log, &mut env);
        for pc in 0..base_frames {
            cx.push(FrameKind::Melee, pc, &[]).unwrap();
        }
    }
    for slot in 0..lib_len {
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::library(0), Pos::Bottom),
            Cause::Create,
        )
        .with_b(7);
        emit::<NoJournal, (), G>(g, d, &mut (), &ev, &[]).unwrap();
    }
}

fn setup_n2(lib_len: usize) -> (Box<n2::Store>, Box<n2::Derived>, Box<scratch::n2::Scratch>) {
    let mut g = Box::new(n2::Store::EMPTY);
    g.header.seat_fields[0] = 2;
    for s in 0..2 {
        g.seats[s].life = 20;
    }
    let (mut d, mut x) = (
        Box::new(n2::Derived::ZERO),
        Box::new(scratch::n2::Scratch::ZERO),
    );
    seed_store(&mut *g, &mut *d, &mut *x, 1, lib_len);
    (g, d, x)
}

fn setup_n4(lib_len: usize) -> (Box<n4::Store>, Box<n4::Derived>, Box<scratch::n4::Scratch>) {
    let mut g = Box::new(n4::Store::EMPTY);
    g.header.seat_fields[0] = 4;
    for s in 0..4 {
        g.seats[s].life = 20;
    }
    let (mut d, mut x) = (
        Box::new(n4::Derived::ZERO),
        Box::new(scratch::n4::Scratch::ZERO),
    );
    seed_store(&mut *g, &mut *d, &mut *x, 1, lib_len);
    (g, d, x)
}

fn setup_n8(lib_len: usize) -> (Box<n8::Store>, Box<n8::Derived>, Box<scratch::n8::Scratch>) {
    let mut g = Box::new(n8::Store::EMPTY);
    g.header.seat_fields[0] = 8;
    for s in 0..8 {
        g.seats[s].life = 20;
    }
    let (mut d, mut x) = (
        Box::new(n8::Derived::ZERO),
        Box::new(scratch::n8::Scratch::ZERO),
    );
    seed_store(&mut *g, &mut *d, &mut *x, 2, lib_len);
    (g, d, x)
}

/// Builds one invented batch with `k` rows (1..=40), `runs_want` runs (0..=6),
/// payload words (`Shuffle` orders and `ShieldAdd` records), and applied sets
/// spread across all words up to `e_bits`.
fn invent_batch(
    rng: &mut Rng,
    e_bits: usize,
    lib_len: usize,
    case: usize,
    ev_buf: &mut [Event; MAX_ROWS],
    app_buf: &mut [Bits; MAX_ROWS],
    payload: &mut Vec<u16>,
) -> (usize, Open, usize) {
    payload.clear();
    let k = match case {
        0 => 1,
        1 => 40,
        _ => rng.range(1, 40),
    };
    let runs_want = match case {
        0 => 0,
        1 => 6,
        _ => rng.range(0, 6),
    };
    let max_cursor = if runs_want > 0 && k > runs_want {
        k - 1 - runs_want
    } else {
        k - 1
    };
    let cursor = if max_cursor == 0 {
        0
    } else {
        rng.range(0, max_cursor)
    };
    let batch = (rng.next() as u16) | 1;

    let mut rows = Rows::over(ReplBuf {
        ev: ev_buf,
        applied: app_buf,
    });
    let mut pay_words = 0usize;
    for i in 0..k {
        let ev = match (rng.next() as usize + i) % 5 {
            0 if lib_len > 0 && pay_words + lib_len <= MAX_PAY => {
                let off = payload.len() as u32;
                for w in 0..lib_len {
                    payload.push(((case * 31 + i * 7 + w) & 0xffff) as u16);
                }
                pay_words += lib_len;
                Event::shuffle(batch, 0, off, SourceFlag::Tape)
            }
            1 if pay_words + SHIELD_WORDS <= MAX_PAY => {
                let off = payload.len() as u32;
                for w in 0..SHIELD_WORDS {
                    payload.push(((0xA000 + case * 17 + i * 11 + w) & 0xffff) as u16);
                }
                pay_words += SHIELD_WORDS;
                Event::new(K::ShieldAdd, batch)
                    .with_a(off)
                    .with_b(rng.next() as u32)
                    .with_c((i as u32) & 0x3f)
            }
            2 => Event::gain_life(batch, (i % 4) as u8, 1 + (rng.next() as u32 % 9), 0),
            3 => Event::lose_life(batch, (i % 4) as u8, 1 + (rng.next() as u32 % 7), 0),
            _ => Event::draw(batch, (i % 4) as u8, (rng.next() & 0xff) as u32),
        };
        rows.push(ev).unwrap();
    }

    if !case.is_multiple_of(5) {
        rows.set_applied(cursor, rng.bits(e_bits)).unwrap();
    }
    let tail = k - 1 - cursor;
    let actual_runs = runs_want.min(tail);
    if let Some(q) = tail.checked_div(actual_runs) {
        let stride = q.max(1);
        for r in 0..actual_runs {
            let start = cursor + 1 + r * stride;
            let max_len = (k - start).min(stride);
            let len = if max_len <= 1 {
                1
            } else {
                rng.range(1, max_len)
            };
            let set = rng.bits(e_bits);
            for idx in start..start + len {
                rows.set_applied(idx, set).unwrap();
            }
        }
    }

    let open = Open {
        batch,
        cursor,
        cand: rng.bits(e_bits),
        own_cand: false,
        decider: (case % 4) as u8,
    };
    (rows.n, open, pay_words)
}

struct Decoded {
    res: Result<(u16, usize), StepError>,
    ev: Box<[Event; MAX_ROWS]>,
    app: Box<[Bits; MAX_ROWS]>,
    n: usize,
    result: u8,
    staging: Vec<u16>,
}

type LoadFn<G> = fn(
    &mut Ctx<'_, '_, NoJournal, (), G, StoreRng>,
    FrameRef,
    &mut Rows<'_>,
) -> Result<(u16, usize), StepError>;

fn run_one<G: GameStore, X: CoreScratch>(
    g: &mut G,
    d: &mut G::Derived,
    x: &mut X,
    f: FrameRef,
    staging_len: usize,
    arm: bool,
    load_fn: LoadFn<G>,
) -> Decoded {
    let mut ev = Box::new([Event::ZERO; MAX_ROWS]);
    let mut app = Box::new([repl_index::EMPTY; MAX_ROWS]);
    let mut staging = vec![0xBEEFu16; staging_len];
    let (res, n, result) = {
        let mut rows = Rows::over(ReplBuf {
            ev: &mut *ev,
            applied: &mut *app,
        });
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &NoProgram, x);
        env.staging = &mut staging;
        let mut cx = Ctx::<NoJournal, (), G, StoreRng>::new(g, d, &mut log, &mut env);
        let armed = arm.then(gx_alloc::check::arm);
        let res = load_fn(&mut cx, f, &mut rows);
        if let Some(a) = armed {
            assert_eq!(a.disarm(), 0, "load allocated");
        }
        (res, rows.n, rows.result)
    };
    Decoded {
        res,
        ev,
        app,
        n,
        result,
        staging,
    }
}

fn compare_loads<G: GameStore, X: CoreScratch>(
    g: &mut G,
    d: &mut G::Derived,
    x: &mut X,
    f: FrameRef,
    pay_words: usize,
) {
    let new = run_one(g, d, x, f, MAX_PAY + 4, true, rframe::load);
    let old = run_one(g, d, x, f, MAX_PAY + 4, false, ref_load);
    assert_eq!(new.res, old.res, "load result mismatch");
    assert!(new.res.is_ok(), "valid frame failed to load: {:?}", new.res);
    assert_eq!(new.n, old.n, "row count mismatch");
    assert_eq!(new.result, old.result, "result byte mismatch");
    assert_eq!(&new.ev[..new.n], &old.ev[..old.n], "rows mismatch");
    assert_eq!(
        &new.app[..new.n],
        &old.app[..old.n],
        "applied sets mismatch"
    );
    assert_eq!(
        &new.staging[..pay_words],
        &old.staging[..pay_words],
        "payload mismatch"
    );
}

type SetupFn<G, X> = fn(
    usize,
) -> (
    Box<G>,
    Box<<G as gx_state::event::EmitStore>::Derived>,
    Box<X>,
);

fn check_batches<G: GameStore, X: CoreScratch>(
    rng: &mut Rng,
    e_bits: usize,
    lib_mod: usize,
    setup: SetupFn<G, X>,
) {
    let mut payload = Vec::new();
    for case in 0..30 {
        let lib_len = (case % lib_mod) + 1;
        let (mut g, mut d, mut x) = setup(lib_len);
        let (mut ev_buf, mut app_buf) = ([Event::ZERO; MAX_ROWS], [repl_index::EMPTY; MAX_ROWS]);
        let (k, open, pay_words) = invent_batch(
            rng,
            e_bits,
            lib_len,
            case,
            &mut ev_buf,
            &mut app_buf,
            &mut payload,
        );
        let mut rows = Rows::over(ReplBuf {
            ev: &mut ev_buf,
            applied: &mut app_buf,
        });
        rows.n = k;
        rows.result = ((case + lib_mod) as u8) & 0x0f;
        let at =
            rframe::suspend::<NoJournal, (), G>(&mut g, &mut d, &mut (), &rows, &open, &payload)
                .unwrap();
        let f = frame_ref(&mut *g, &mut *d, &mut *x, at);
        assert_eq!(f.kind, FrameKind::Replace);
        compare_loads(&mut *g, &mut *d, &mut *x, f, pay_words);
    }
}

/// (a) Differential test: 30 invented batches at 8 seats (all five `u64` words
/// of `Bits` exercised) and 30 at 4 seats (20-byte `o.sets` layout).
#[test]
fn differential_30_invented_batches_n8_and_n4() {
    let mut rng = Rng(0x464B_2026_1202_CAFE);
    check_batches(&mut rng, 320, 7, setup_n8);
    check_batches(&mut rng, 160, 5, setup_n4);
}

fn assert_same_error<G: GameStore, X: CoreScratch>(
    g: &mut G,
    d: &mut G::Derived,
    x: &mut X,
    f: FrameRef,
    staging_len: usize,
    expected: StepError,
    label: &str,
) {
    let new = run_one(g, d, x, f, staging_len, false, rframe::load);
    let old = run_one(g, d, x, f, staging_len, false, ref_load);
    assert_eq!(
        old.res,
        Err(expected),
        "{label}: reference error unexpected"
    );
    assert_eq!(
        new.res, old.res,
        "{label}: new load diverged from reference"
    );
}

fn write_u16(frames: &mut [u8], off: usize, v: u16) {
    frames[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

fn make_corrupt_base() -> (
    Box<n4::Store>,
    Box<n4::Derived>,
    Box<scratch::n4::Scratch>,
    FrameRef,
) {
    let (mut g, mut d, mut x) = setup_n4(0);
    let (mut ev_buf, mut app_buf) = ([Event::ZERO; MAX_ROWS], [repl_index::EMPTY; MAX_ROWS]);
    let mut rows = Rows::over(ReplBuf {
        ev: &mut ev_buf,
        applied: &mut app_buf,
    });
    let pay = [11u16, 22, 33, 44, 55, 66, 77, 88];
    rows.push(Event::draw(1, 0, 0)).unwrap();
    rows.push(Event::new(K::ShieldAdd, 1).with_a(0)).unwrap();
    rows.push(Event::gain_life(1, 0, 2, 0)).unwrap();
    rows.push(Event::lose_life(1, 1, 3, 0)).unwrap();
    let mut set = repl_index::EMPTY;
    repl_index::insert(&mut set, 5);
    repl_index::insert(&mut set, 130);
    rows.set_applied(2, set).unwrap();
    rows.set_applied(3, set).unwrap();
    let open = Open {
        batch: 1,
        cursor: 0,
        cand: set,
        own_cand: false,
        decider: 0,
    };
    let at =
        rframe::suspend::<NoJournal, (), n4::Store>(&mut g, &mut d, &mut (), &rows, &open, &pay)
            .unwrap();
    let f = frame_ref(&mut *g, &mut *d, &mut *x, at);
    (g, d, x, f)
}

/// CR 614.12, 707.9b: a frame of an older save, whose `PatchAdd` rows hold no short form of
/// their patch (`b` 0), loads with the same rows as one written now: a patch with a template,
/// one on top of it, and one with a size.
#[test]
fn a_patch_row_without_its_short_form_gets_it_from_the_payload() {
    let body = |parent, template, size| PatchBody {
        parent,
        template,
        size,
    };
    let made = [
        body(0, 7, None),
        body(1, 9, None),
        body(0, 0, Some((-1, 4))),
    ];
    // Three words of something else come first.
    let mut pay = [0xBEEFu16; 3 + 3 * PATCH_WORDS];
    for (i, b) in made.iter().enumerate() {
        assert!(patch_body_to_words(b, &mut pay[3 + i * PATCH_WORDS..]));
    }
    let loaded = |old: bool| {
        let (mut g, mut d, mut x) = setup_n4(0);
        let (mut ev_buf, mut app_buf) = ([Event::ZERO; MAX_ROWS], [repl_index::EMPTY; MAX_ROWS]);
        let mut rows = Rows::over(ReplBuf {
            ev: &mut ev_buf,
            applied: &mut app_buf,
        });
        rows.push(Event::draw(1, 0, 0)).unwrap();
        for (i, b) in made.iter().enumerate() {
            let ev = Event::new(K::PatchAdd, 1)
                .with_a((3 + i * PATCH_WORDS) as u32)
                .with_b(if old { 0 } else { patch_row(b) })
                .with_c(i as u32 + 1);
            rows.push(ev).unwrap();
        }
        let open = Open {
            batch: 1,
            cursor: 0,
            cand: repl_index::EMPTY,
            own_cand: false,
            decider: 0,
        };
        let at =
            rframe::suspend::<NoJournal, (), n4::Store>(&mut g, &mut d, &mut (), &rows, &open, &pay)
                .unwrap();
        let f = frame_ref(&mut *g, &mut *d, &mut *x, at);
        let got = run_one(&mut *g, &mut *d, &mut *x, f, MAX_PAY, true, rframe::load);
        assert_eq!((got.res, got.n), (Ok((1, 0)), 4));
        got.ev[..4].to_vec()
    };
    let new = loaded(false);
    assert!(new[1..].iter().all(|e| e.b != 0));
    assert_eq!(loaded(true), new);
}

/// (b) Corrupt frames produce the exact same error (`BadFrame` or `Stall`) as
/// the `cx.read` reference decoder.
#[test]
fn corrupt_frames_match_reference_errors() {
    let s = n4::S;
    let o = RefOff::at(s);

    type Mutate = fn(&mut n4::Store, &mut FrameRef, RefOff, usize);
    type Expected = fn(FrameRef) -> StepError;
    type Case = (&'static str, usize, Expected, Mutate);
    let cases: &[Case] = &[
        (
            "run past rows",
            MAX_PAY,
            |f| StepError::BadFrame(f.at),
            |g, f, o, _| {
                let run0 = f.at as usize + o.run(4, 0);
                write_u16(&mut g.frames, run0, 3);
                write_u16(&mut g.frames, run0 + RUN_LEN, 2);
            },
        ),
        (
            "run at cursor",
            MAX_PAY,
            |f| StepError::BadFrame(f.at),
            |g, f, o, _| {
                write_u16(&mut g.frames, f.at as usize + o.run(4, 0), 0);
            },
        ),
        (
            "zero-length run",
            MAX_PAY,
            |f| StepError::BadFrame(f.at),
            |g, f, o, _| {
                write_u16(&mut g.frames, f.at as usize + o.run(4, 0) + RUN_LEN, 0);
            },
        ),
        (
            "m > MAX_RUNS",
            MAX_PAY,
            |f| StepError::BadFrame(f.at),
            |g, f, o, s| {
                let m = MAX_RUNS + 1;
                g.frames[f.at as usize + o.runs()] = m as u8;
                f.size = replace_size(s, 4, m, SHIELD_WORDS) as u16;
            },
        ),
        (
            "p > MAX_PAY",
            MAX_PAY + 16,
            |f| StepError::BadFrame(f.at),
            |g, f, o, s| {
                let p = MAX_PAY + 1;
                write_u16(&mut g.frames, f.at as usize + o.pay(), p as u16);
                f.size = replace_size(s, 4, 1, p) as u16;
            },
        ),
        (
            "payload larger than staging",
            SHIELD_WORDS - 1,
            |_| ref_stall(SHIELD_WORDS, SHIELD_WORDS - 1),
            |_, _, _, _| {},
        ),
        (
            "size mismatch (large)",
            MAX_PAY,
            |f| StepError::BadFrame(f.at),
            |_, f, _, _| {
                f.size += 8;
            },
        ),
        (
            "size mismatch (small over stall)",
            0,
            |f| StepError::BadFrame(f.at),
            |_, f, _, _| {
                f.size -= 8;
            },
        ),
        (
            "truncated frame size",
            MAX_PAY,
            |f| StepError::BadFrame(f.at),
            |_, f, _, _| {
                f.size = 16;
            },
        ),
        (
            "cursor >= k",
            MAX_PAY,
            |f| StepError::BadFrame(f.at),
            |g, f, o, _| {
                write_u16(&mut g.frames, f.at as usize + o.cursor(), 4);
            },
        ),
        (
            "k > MAX_ROWS",
            MAX_PAY,
            |f| StepError::BadFrame(f.at),
            |g, f, o, s| {
                let k = MAX_ROWS + 1;
                write_u16(&mut g.frames, f.at as usize + o.count(), k as u16);
                f.size = replace_size(s, k, 0, 0) as u16;
            },
        ),
        (
            "span past frames buffer",
            MAX_PAY,
            |f| StepError::BadFrame(f.at),
            |g, f, _, _| {
                f.at = (g.frames.len() - 8) as u16;
            },
        ),
    ];

    for &(label, staging_len, expected, mutate) in cases {
        let (mut g, mut d, mut x, mut f) = make_corrupt_base();
        mutate(&mut g, &mut f, o, s);
        assert_same_error(
            &mut *g,
            &mut *d,
            &mut *x,
            f,
            staging_len,
            expected(f),
            label,
        );
    }
}

/// Entering `CeAdd` flag (`act::entering::changed::ENTERS`).
const ENTERS_FLAG: u8 = 4;
const CE_ROUTINE: u16 = 11505;

fn make_ce_rec(scope: u32, routine: u16, ctl: u8) -> gx_state::store::d06_layers::CeRecord {
    use gx_state::event::emit::ce_flag;
    use gx_state::store::ObjRef;
    use gx_state::store::d06_layers::CeRecord;
    let mut rec = CeRecord {
        src: ObjRef {
            slot: 100,
            incarnation: 5,
        }
        .to_u32(),
        scope,
        routine,
        part: 0,
        layer: 4,
        dur_kind: 0,
        ..CeRecord::ZERO
    };
    rec.set_controller(ctl);
    rec.set_flags(ce_flag::LOCKED);
    rec
}

fn push_entering_ce(
    rows: &mut Rows<'_>,
    pay: &mut Vec<u16>,
    scope: u32,
    routine: u16,
    ctl: u8,
    idx: u32,
) {
    use gx_state::event::emit::{RECORD_WORDS, record_to_words};
    let at = pay.len();
    pay.resize(at + RECORD_WORDS, 0);
    assert!(record_to_words(
        &make_ce_rec(scope, routine, ctl),
        &mut pay[at..at + RECORD_WORDS],
    ));
    let ce = Event::new(K::CeAdd, 0)
        .with_a(at as u32)
        .with_b(u32::from(routine))
        .with_c(idx)
        .with_flags(ENTERS_FLAG);
    rows.push(ce).expect("push ce");
}

fn spawn_gy<G: GameStore>(
    g: &mut G,
    d: &mut G::Derived,
    owner: u8,
    slot: u32,
) -> gx_state::store::ObjRef {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::graveyard(usize::from(owner)), Pos::Bottom),
        Cause::Create,
    )
    .with_b(1 | (u32::from(owner) << 24));
    emit::<NoJournal, (), G>(g, d, &mut (), &ev, &[]).expect("spawn")
}

fn made_of(r: gx_state::store::ObjRef) -> u32 {
    gx_state::store::ObjRef {
        slot: r.slot,
        incarnation: zone::next_incarnation(r.incarnation),
    }
    .to_u32()
}

fn suspend_and_load<G: GameStore, X: CoreScratch>(
    g: &mut G,
    d: &mut G::Derived,
    x: &mut X,
    rows: &Rows<'_>,
    pay: &[u16],
) -> (FrameRef, Decoded) {
    let at = rframe::suspend_entry::<NoJournal, (), G>(g, d, &mut (), rows, 7, pay)
        .expect("suspend_entry");
    let f = frame_ref(g, d, x, at);
    let dec = run_one(g, d, x, f, G::SLOTS, true, rframe::load);
    (f, dec)
}

fn ce_scopes(dec: &Decoded) -> Vec<(usize, u32, u16)> {
    use gx_state::event::emit::{RECORD_WORDS, record_from_words};
    dec.ev[..dec.n]
        .iter()
        .enumerate()
        .filter(|(_, e)| e.event_kind() == Some(K::CeAdd))
        .map(|(i, e)| {
            let a = e.a as usize;
            let rec = record_from_words(&dec.staging[a..a + RECORD_WORDS]).expect("CeRecord");
            (i, rec.scope, rec.routine)
        })
        .collect()
}

fn check_apnap_keeps_own_creature<G: GameStore, X: CoreScratch + gx_view::derive::Work>(
    setup: SetupFn<G, X>,
)
where
    G::Derived: gx_view::derive::Buffer,
{
    let (mut g, mut d, mut x) = setup(0);
    let bf = zone::battlefield(g.regions().n);
    let a = spawn_gy(&mut *g, &mut *d, 0, 0);
    let b = spawn_gy(&mut *g, &mut *d, 1, 1);
    let (made_a, made_b) = (made_of(a), made_of(b));

    let (mut ev_buf, mut app_buf) = ([Event::ZERO; MAX_ROWS], [repl_index::EMPTY; MAX_ROWS]);
    let mut rows = Rows::over(ReplBuf {
        ev: &mut ev_buf,
        applied: &mut app_buf,
    });
    let mut pay = Vec::new();
    rows.push(Event::zone_move(0, a.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect).with_seat(0))
        .unwrap();
    rows.push(Event::zone_move(0, b.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect).with_seat(1))
        .unwrap();
    push_entering_ce(&mut rows, &mut pay, made_b, CE_ROUTINE, 1, 0);

    // Seat 1's effect stays right behind seat 1's move, where the replacement effects read what the
    // permanent is as it enters (CR 101.4, 614.12).
    let mut pcx = PullCx::new(&NoProgram, &mut *x);
    gx_core::replace::apnap_order(&mut *g, &mut *d, &mut pcx, &mut rows).expect("apnap_order");
    assert_eq!(rows.ev[0].event_kind(), Some(K::ZoneMove));
    assert_eq!(rows.ev[1].event_kind(), Some(K::ZoneMove));
    assert_eq!(rows.ev[2].event_kind(), Some(K::CeAdd));

    let (_, dec) = suspend_and_load(&mut *g, &mut *d, &mut *x, &rows, &pay);
    assert_eq!(dec.res, Ok((7, 0)));
    let scopes = ce_scopes(&dec);
    assert_eq!(scopes, vec![(2, made_b, CE_ROUTINE)]);
    assert_ne!(scopes[0].1, made_a);
}

fn check_two_moves_then_effect_of_first<G: GameStore, X: CoreScratch>(setup: SetupFn<G, X>) {
    let (mut g, mut d, mut x) = setup(0);
    let bf = zone::battlefield(g.regions().n);
    let x0 = spawn_gy(&mut *g, &mut *d, 0, 0);
    let a = spawn_gy(&mut *g, &mut *d, 0, 1);
    let b = spawn_gy(&mut *g, &mut *d, 0, 2);
    let (made_x0, made_a) = (made_of(x0), made_of(a));

    let (mut ev_buf, mut app_buf) = ([Event::ZERO; MAX_ROWS], [repl_index::EMPTY; MAX_ROWS]);
    let mut rows = Rows::over(ReplBuf {
        ev: &mut ev_buf,
        applied: &mut app_buf,
    });
    let mut pay = Vec::new();
    // Qualifying pair first, then two moves and an entering CeAdd targeting the first move.
    rows.push(Event::zone_move(0, x0.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect))
        .unwrap();
    push_entering_ce(&mut rows, &mut pay, made_x0, CE_ROUTINE, 0, 0);
    rows.push(Event::zone_move(0, a.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect))
        .unwrap();
    rows.push(Event::zone_move(0, b.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect))
        .unwrap();
    push_entering_ce(&mut rows, &mut pay, made_a, CE_ROUTINE, 0, 1);

    let (_, dec) = suspend_and_load(&mut *g, &mut *d, &mut *x, &rows, &pay);
    assert_eq!(dec.res, Ok((7, 0)));
    assert_eq!(
        ce_scopes(&dec),
        vec![(1, made_x0, CE_ROUTINE), (4, made_a, CE_ROUTINE)]
    );
}

fn check_read_store_read_again<G: GameStore, X: CoreScratch>(
    setup: SetupFn<G, X>,
    count: usize,
) {
    let (mut g, mut d, mut x) = setup(0);
    let bf = zone::battlefield(g.regions().n);
    let (mut ev_buf, mut app_buf) = ([Event::ZERO; MAX_ROWS], [repl_index::EMPTY; MAX_ROWS]);
    let mut rows = Rows::over(ReplBuf {
        ev: &mut ev_buf,
        applied: &mut app_buf,
    });
    let mut pay = Vec::new();
    let mut want = Vec::new();
    for i in 0..count {
        let r = spawn_gy(&mut *g, &mut *d, 0, i as u32);
        let made = made_of(r);
        rows.push(Event::zone_move(0, r.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect))
            .unwrap();
        push_entering_ce(&mut rows, &mut pay, made, CE_ROUTINE, 0, i as u32);
        want.push((2 * i + 1, made, CE_ROUTINE));
    }
    // Also a Cause::Create move sharing the same template.
    let cslot = count as u32;
    let inc = g.regions().slots[cslot as usize].incarnation;
    let made_c = gx_state::store::ObjRef {
        slot: cslot as u16,
        incarnation: zone::next_incarnation(inc),
    }
    .to_u32();
    rows.push(Event::zone_move(0, cslot, pack_dest(bf, Pos::Bottom), Cause::Create).with_b(1))
        .unwrap();
    push_entering_ce(&mut rows, &mut pay, made_c, CE_ROUTINE, 0, count as u32);
    want.push((2 * count + 1, made_c, CE_ROUTINE));

    let (f1, dec1) = suspend_and_load(&mut *g, &mut *d, &mut *x, &rows, &pay);
    assert_eq!(dec1.res, Ok((7, 0)));
    assert_eq!(ce_scopes(&dec1), want);

    // Store the loaded batch+staging into a second frame and read it again.
    let (mut ev2, mut app2) = (*dec1.ev, *dec1.app);
    let mut rows2 = Rows::over(ReplBuf {
        ev: &mut ev2,
        applied: &mut app2,
    });
    rows2.n = dec1.n;
    rows2.result = dec1.result;
    let (f2, dec2) = suspend_and_load(&mut *g, &mut *d, &mut *x, &rows2, &dec1.staging);
    assert_eq!(dec2.res, Ok((7, 0)));
    assert_eq!(f1.size, f2.size, "re-suspended frame keeps deduped size");
    assert_eq!(ce_scopes(&dec2), want);
}

#[test]
fn entering_ce_apnap_and_standalone_preserve_scope_n2_and_n4() {
    check_apnap_keeps_own_creature(setup_n2);
    check_apnap_keeps_own_creature(setup_n4);
    check_two_moves_then_effect_of_first(setup_n2);
    check_two_moves_then_effect_of_first(setup_n4);
}

#[test]
fn entering_ce_read_store_read_and_28_creatures_n2_and_n4() {
    use gx_state::event::emit::RECORD_WORDS;

    // 28 creatures at 4 seats (392 > MAX_PAY = 256) and 21+1 = 22 at 2 seats (308 > MAX_PAY).
    check_read_store_read_again(setup_n4, 27);
    check_read_store_read_again(setup_n2, 21);

    // Valid main batch at 2 seats: 18 standalone entering CeAdd rows (252 <= 256)
    // must fit n2's 320-word staging without leaking extra copies.
    let (mut g, mut d, mut x) = setup_n2(0);
    let bf = zone::battlefield(n2::N);
    let (mut ev_buf, mut app_buf) = ([Event::ZERO; MAX_ROWS], [repl_index::EMPTY; MAX_ROWS]);
    let mut rows = Rows::over(ReplBuf {
        ev: &mut ev_buf,
        applied: &mut app_buf,
    });
    let mut pay = Vec::new();
    let other = spawn_gy(&mut *g, &mut *d, 0, 0);
    rows.push(Event::zone_move(0, other.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect))
        .unwrap();
    let mut want = Vec::new();
    for i in 0..18usize {
        let r = spawn_gy(&mut *g, &mut *d, 1, (i + 1) as u32);
        let made = made_of(r);
        push_entering_ce(&mut rows, &mut pay, made, CE_ROUTINE, 1, i as u32);
        want.push((i + 1, made, CE_ROUTINE));
    }
    assert_eq!(pay.len(), 18 * RECORD_WORDS);
    let (_, dec) = suspend_and_load(&mut *g, &mut *d, &mut *x, &rows, &pay);
    assert_eq!(dec.res, Ok((7, 0)));
    assert_eq!(ce_scopes(&dec), want);
}

#[test]
fn corrupt_entering_ce_offsets_return_bad_frame() {
    use gx_state::event::emit::RECORD_WORDS;

    let (mut g, mut d, mut x) = setup_n4(0);
    let bf = zone::battlefield(n4::N);
    let a = spawn_gy(&mut *g, &mut *d, 0, 0);
    let b = spawn_gy(&mut *g, &mut *d, 0, 1);
    let (mut ev_buf, mut app_buf) = ([Event::ZERO; MAX_ROWS], [repl_index::EMPTY; MAX_ROWS]);
    let mut rows = Rows::over(ReplBuf {
        ev: &mut ev_buf,
        applied: &mut app_buf,
    });
    let mut pay = Vec::new();
    rows.push(Event::zone_move(0, a.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect))
        .unwrap();
    push_entering_ce(&mut rows, &mut pay, made_of(a), CE_ROUTINE, 0, 0);
    rows.push(Event::zone_move(0, b.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect))
        .unwrap();
    push_entering_ce(&mut rows, &mut pay, made_of(b), CE_ROUTINE, 0, 1);

    let at = rframe::suspend_entry::<NoJournal, (), _>(&mut *g, &mut *d, &mut (), &rows, 7, &pay)
        .unwrap();
    let f = frame_ref(&mut *g, &mut *d, &mut *x, at);
    let o = RefOff::at(n4::S);
    let row3_off = f.at as usize + o.rows() + 3 * 16;

    // 1. Out-of-bounds offset (ev.a == RECORD_WORDS == p) -> BadFrame.
    let mut g1 = g.clone();
    let bad_ev = Event::from_bytes(g1.frames[row3_off..row3_off + 16].try_into().unwrap())
        .with_a(RECORD_WORDS as u32);
    g1.frames[row3_off..row3_off + 16].copy_from_slice(&bad_ev.to_bytes());
    let dec = run_one(&mut *g1, &mut *d, &mut *x, f, n4::S, false, rframe::load);
    assert_eq!(dec.res, Err(StepError::BadFrame(f.at)));

    // 2. Overflowing offset (ev.a == u32::MAX) -> BadFrame.
    let mut g2 = g.clone();
    let bad_ev = Event::from_bytes(g2.frames[row3_off..row3_off + 16].try_into().unwrap())
        .with_a(u32::MAX);
    g2.frames[row3_off..row3_off + 16].copy_from_slice(&bad_ev.to_bytes());
    let dec = run_one(&mut *g2, &mut *d, &mut *x, f, n4::S, false, rframe::load);
    assert_eq!(dec.res, Err(StepError::BadFrame(f.at)));

    // 3. Sharing row with no preceding ZoneMove -> BadFrame.
    let mut g3 = g.clone();
    let row0_off = f.at as usize + o.rows();
    let row2_off = f.at as usize + o.rows() + 2 * 16;
    let noop = Event::draw(7, 0, 0).to_bytes();
    g3.frames[row0_off..row0_off + 16].copy_from_slice(&noop);
    g3.frames[row2_off..row2_off + 16].copy_from_slice(&noop);
    let dec = run_one(&mut *g3, &mut *d, &mut *x, f, n4::S, false, rframe::load);
    assert_eq!(dec.res, Err(StepError::BadFrame(f.at)));
}

struct CopyBook;

impl gx_view::ce::part::Program for CopyBook {
    fn face(&self, card: u16, _: u8) -> gx_view::ce::part::Face {
        gx_view::ce::part::Face {
            types: gx_compile::layout::types::CREATURE,
            power: if card == 2 { 0 } else { 2 },
            toughness: if card == 2 { 0 } else { 2 },
            name: u32::from(card),
            ..gx_view::ce::part::Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[gx_view::ce::part::Static] {
        &[]
    }
    fn entry(&self, card: u16, _: u8) -> gx_prog::enter::Entry {
        use gx_prog::enter::Entry;
        use gx_prog::filter::Filter;
        use gx_prog::spell::{Cond, cond};
        if card == 2 {
            Entry {
                copy: Cond {
                    kind: cond::COUNT,
                    filter: Filter::ANY,
                    ..Cond::NONE
                },
                ..Entry::NONE
            }
        } else {
            Entry::NONE
        }
    }
    fn has_entries(&self) -> bool {
        true
    }
}

/// CR 611.2e, 614.12, 707.2: two creatures enter at once with the same entering
/// `CeAdd` and one enters as a copy; `copy_staged` must place the copy record
/// after the expanded staging, never overwriting the other creature's effect.
#[test]
fn two_entering_creatures_one_copies_other_keeps_its_effect() {
    use gx_core::act::{self, Acted};
    use gx_core::control::{DecisionKind, Outcome, apply, step};

    let (mut g, mut d, mut x) = setup_n4(0);
    let bf = zone::battlefield(n4::N);
    let gy = zone::graveyard(0);
    let spawn = |g: &mut n4::Store, d: &mut n4::Derived, card: u16, z: u8, slot: u32| {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card));
        emit::<NoJournal, (), _>(g, d, &mut (), &ev, &[]).expect("spawn")
    };
    let _bear = spawn(&mut g, &mut d, 1, bf, 0);
    let clone = spawn(&mut g, &mut d, 2, gy, 1);
    let other = spawn(&mut g, &mut d, 3, gy, 2);
    let (made_clone, made_other) = (made_of(clone), made_of(other));

    let (mut ev_buf, mut app_buf) = ([Event::ZERO; MAX_ROWS], [repl_index::EMPTY; MAX_ROWS]);
    let mut rows = Rows::over(ReplBuf {
        ev: &mut ev_buf,
        applied: &mut app_buf,
    });
    let mut pay = Vec::new();
    rows.push(Event::zone_move(0, clone.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect))
        .unwrap();
    push_entering_ce(&mut rows, &mut pay, made_clone, CE_ROUTINE, 0, 0);
    rows.push(Event::zone_move(0, other.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect))
        .unwrap();
    push_entering_ce(&mut rows, &mut pay, made_other, CE_ROUTINE, 0, 1);

    let mut pcx = PullCx::new(&CopyBook, &mut *x);
    let acted = act::act::<NoJournal, (), _>(
        &mut *g,
        &mut *d,
        &mut (),
        &mut pcx,
        rows.rows(),
        &[],
        &pay,
    )
    .expect("act");
    assert!(matches!(acted, Acted::Suspended { .. }), "clone asks copy choice");

    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &CopyBook, &mut *x);
    let Outcome::Decision(dec) =
        step::<NoJournal, (), _, _>(&mut *g, &mut *d, &mut (), &mut env).expect("step")
    else {
        panic!("expected copy choice");
    };
    assert_eq!(dec.kind, DecisionKind::Choose);
    let _ = apply::<NoJournal, (), _, _>(&mut *g, &mut *d, &mut (), &mut env, dec.tag, 1)
        .expect("apply copy choice");

    let live: Vec<_> = (0..g.ce.len())
        .filter(|&k| !zone::bit(&g.ce_free, k))
        .map(|k| (g.ce[k].scope, g.ce[k].routine))
        .collect();
    assert!(
        live.contains(&(made_other, CE_ROUTINE)),
        "second creature lost its entering effect (live CEs: {live:?})"
    );
    assert!(
        live.contains(&(made_clone, CE_ROUTINE)),
        "copying creature lost its entering effect (live CEs: {live:?})"
    );
    assert!(
        live.iter().any(|&(s, r)| s == made_clone && r != CE_ROUTINE),
        "copying creature missing its copy effect (live CEs: {live:?})"
    );
}

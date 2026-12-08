//! #391, the scan part: a `TriggerPend` finds the LKI row for an image by
//! walking only the allocated rows (the set bits of `!lki_free`), never
//! the free ones. Holds and releases shaped like a board wipe at four and
//! eight seats (CR 603.10a, 608.2h; D17) take exactly the row a full scan
//! of every row picks: a live row holding the same image (all fields but
//! `refs` and the two pool links), else the lowest free row other than the one the subject just
//! took. With most rows freed early, the rows walked fall to the live
//! ones. The checking allocator sees no allocation.

gx_alloc::install!();

use gx_state::event::emit::{
    NO_LKI, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, lki_from_bytes, pend,
    pending_to_bytes, trig_put,
};
use gx_state::event::{Event, EventKind as K};
use gx_state::rng::Xoshiro256;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d08_triggers::Pending;
use gx_state::zone::{self, Cause, Pos, pack_dest};

fn is_free(w: &[u32], i: usize) -> bool {
    w.get(i / 32).is_none_or(|x| x >> (i % 32) & 1 == 1)
}

/// The copied entry's two pool links — `spill` (the store's LKI spill pool)
/// and `granted` (the derived `chars` pool) — are allocator state, not part of
/// the image (D-ARCH1), so every comparison reads 0 there.
const POOL_LINKS: [usize; 3] = [
    core::mem::offset_of!(gx_state::store::d06_layers::ChEntry, spill),
    core::mem::offset_of!(gx_state::store::d06_layers::ChEntry, spill) + 1,
    core::mem::offset_of!(gx_state::store::d06_layers::ChEntry, granted),
];

fn mask_pool_links(e: &mut Lki) {
    for at in POOL_LINKS {
        e.chars_copy[at] = 0;
    }
}

/// The reference: every row, free ones included, in order.
fn full_scan(lki: &[Lki], free: &[u32], img: &Lki, skip: Option<usize>) -> Option<(usize, bool)> {
    let mut want = *img;
    mask_pool_links(&mut want);
    for (i, l) in lki.iter().enumerate() {
        let mut w = want;
        w.refs = l.refs;
        let mut held = *l;
        mask_pool_links(&mut held);
        if !is_free(free, i) && l.refs < u8::MAX - 1 && held == w {
            return Some((i, false));
        }
    }
    (0..lki.len())
        .find(|&i| is_free(free, i) && Some(i) != skip)
        .map(|i| (i, true))
}

/// Image words for departed object `obj`: its `old` reference words carry
/// `obj % 7` so that objects with one `old` but a different record exist,
/// and the rest carry `obj` (with patch id 0 in `ChEntry::copy`, since no
/// patches are allocated here).
fn image(obj: u16, out: &mut [u16]) {
    const PATCH_WORD: usize = (core::mem::offset_of!(Lki, chars_copy)
        + core::mem::offset_of!(gx_state::store::d06_layers::ChEntry, copy)
        + 2)
        / 2;
    for (k, w) in out.iter_mut().enumerate() {
        *w = if k < 2 {
            obj % 7
        } else {
            obj.wrapping_mul(31) | 1
        };
        if k == PATCH_WORD {
            *w &= 0x00FF;
        }
    }
}

fn image_lki(obj: u16) -> Lki {
    let mut w = [0u16; TRIG_LKI_WORDS];
    image(obj, &mut w);
    let mut b = [0u8; Lki::SIZE];
    for (pair, x) in b.as_chunks_mut::<2>().0.iter_mut().zip(w) {
        *pair = x.to_le_bytes();
    }
    lki_from_bytes(&b)
}

macro_rules! wipe_test {
    ($name:ident, $n:ident, $seats:expr) => {
        #[test]
        fn $name() {
            use gx_state::store::$n as m;
            type St = m::Store;
            type Dv = m::Derived;
            let em = |g: &mut St, d: &mut Dv, ev: Event, p: &[u16]| {
                gx_state::event::emit::<gx_state::journal::NoJournal, (), St>(g, d, &mut (), &ev, p)
            };
            let mut g = Box::new(St::EMPTY);
            let mut d = Box::new(Dv::ZERO);
            for i in 0..8u32 {
                let to = pack_dest(zone::battlefield($seats), Pos::Bottom);
                let ev = Event::zone_move(0, i, to, Cause::Create).with_b(100 + i);
                em(&mut g, &mut d, ev, &[]).unwrap();
            }
            // A wipe: 10 departed objects a seat, each named by up to four
            // pending records, interleaved with puts that release rows.
            let objs = 10 * $seats as u16;
            let mut rng = Xoshiro256::from_seed(391 + $seats as u64);
            let mut w = [0u16; 160];
            let (mut pends, mut shared, mut max_walk) = (0u32, 0u32, 0usize);
            let armed = gx_alloc::check::arm();
            for step in 0..6000u32 {
                let late = step >= 4000;
                let put = |row: usize| {
                    Event::new(K::TriggerPut, 1)
                        .with_c(row as u32)
                        .with_cause(trig_put::PUT)
                };
                if step == 4000 {
                    // Free the early rows: every held row is released.
                    while let Some(row) =
                        (0..g.pending.len()).find(|&i| !is_free(&g.pending_free, i))
                    {
                        em(&mut g, &mut d, put(row), &[]).unwrap();
                    }
                    assert!((0..g.lki.len()).all(|i| is_free(&g.lki_free, i)));
                }
                let live = (0..g.pending.len()).filter(|&i| !is_free(&g.pending_free, i));
                let used = live.clone().count();
                if used > 0 && (rng.below(4) == 0 || used + 2 >= g.pending.len()) {
                    let k = rng.below(used as u32) as usize;
                    let row = live.clone().nth(k).unwrap();
                    em(&mut g, &mut d, put(row), &[]).unwrap();
                    continue;
                }
                // Late, only a few departed objects are named, so few rows
                // stay live.
                let span = if late { 4 } else { objs };
                let sub = rng.below(u32::from(span)) as u16;
                let src = rng.below(u32::from(span)) as u16;
                let two = rng.below(3) == 0 && src != sub;
                let p = Pending {
                    source: u32::from(src % 8),
                    subject: u32::from(sub % 8),
                    ability: 1,
                    source_lki: NO_LKI,
                    subject_lki: NO_LKI,
                    ..Pending::ZERO
                };
                assert!(bytes_to_words(&pending_to_bytes(&p), &mut w));
                let at = TRIG_RECORD_WORDS;
                image(sub, &mut w[at..at + TRIG_LKI_WORDS]);
                let mut n = at + TRIG_LKI_WORDS;
                let mut cause = pend::SUBJECT_LKI;
                if two {
                    image(src, &mut w[n..n + TRIG_LKI_WORDS]);
                    n += TRIG_LKI_WORDS;
                    cause |= pend::SOURCE_LKI;
                }
                let want_sub = full_scan(&g.lki, &g.lki_free, &image_lki(sub), None);
                let want_src = two.then(|| {
                    let skip = want_sub.and_then(|(r, f)| f.then_some(r));
                    full_scan(&g.lki, &g.lki_free, &image_lki(src), skip)
                });
                if want_sub.is_none() || want_src.is_some_and(|x| x.is_none()) {
                    continue;
                }
                let walked = (0..g.lki.len())
                    .filter(|&i| !is_free(&g.lki_free, i))
                    .count();
                if late {
                    max_walk = max_walk.max(walked);
                }
                let before = g.pending_free;
                let ev = Event::new(K::TriggerPend, 1).with_a(0).with_cause(cause);
                em(&mut g, &mut d, ev, &w[..n]).unwrap();
                let row = (0..g.pending.len())
                    .find(|&i| is_free(&before, i) && !is_free(&g.pending_free, i))
                    .unwrap();
                let got = g.pending[row];
                let (r, fresh) = want_sub.unwrap();
                assert_eq!(got.subject_lki as usize, r, "step {step}: subject row");
                shared += u32::from(!fresh);
                if let Some(Some((r, _))) = want_src {
                    assert_eq!(got.source_lki as usize, r, "step {step}: source row");
                }
                pends += 1;
            }
            assert_eq!(armed.disarm(), 0);
            assert!(
                pends > 1000 && shared > 300,
                "{pends} pends, {shared} shared"
            );
            // Late, the walk covers only the live rows: a handful, not the
            // whole table.
            assert!(
                max_walk * 4 < g.lki.len(),
                "walked up to {max_walk} of {} rows",
                g.lki.len()
            );
        }
    };
}

wipe_test!(four_seat_wipe_finds_the_full_scan_rows, n4, 4);
wipe_test!(eight_seat_wipe_finds_the_full_scan_rows, n8, 8);

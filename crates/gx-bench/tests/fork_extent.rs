//! `fork_extent`: how much of the store's row pools and `derived`'s regions a
//! search root actually uses, the invariant a bounded fork copy rests on, and
//! the fork of every real-card root into a buffer that held another game.
//!
//! Design: [14-speed-alloc.md](../../../docs/hld/14-speed-alloc.md) ("Live-byte
//! fork", "Capacity fixed, cost follows use"). The fork copies the slot-sized
//! regions up to a high-water mark; this test holds the same claim for the
//! store's row pools (their free mask), the two combat tables (the combat
//! header's counts), the zone order (the zone headers' total) and the slot
//! free bitmap (the slot mark): at every root, every row at or above the mark
//! a fork reads holds its canonical free bytes, so a copy of the rows below
//! the mark equals a whole copy. [`live_eq`](Sim::live_eq) then checks that
//! equality against a whole copy, into a buffer that held another game.
//!
//! The table it prints is the one the search-performance scope's SP2 lane
//! pastes into its pull request: rows in use, the highest row in use and the
//! capacity. The store's comes from the search-sim roots themselves; a
//! root's `derived` is reachable only through `gx-bench`'s private buffers, so
//! its regions are reported from a real-card game of the same decks, seeded
//! and taken at the same cadence.

gx_alloc::install!();

use gx_bench::real::{self, Missing};
use gx_bench::transition::n4::{Dv, Sim, St};
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal;
use gx_policy::{Ctx as PolCtx, Random, answer_with_names};
use gx_state::event::EmitStore;
use gx_state::fork::{extent, n4 as fk};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4 as lay;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

/// Roots the search sim takes (one every 50 common decisions of its game).
const ROOTS: usize = 23;
/// The seed the bench's real-card games play.
const SEED: u64 = 3;
/// Every this many decisions, a decision with two or more options is a root.
const EVERY: u64 = 50;
/// A hard cap so an unexpected loop cannot hang the test.
const MAX_DECISIONS: u64 = 200_000;

/// One region's extent in rows: rows in use, the highest row in use, the
/// capacity, the bytes a row is (a row's bytes × its capacity is the region's
/// size, unless the region carries a set or a header past its rows: then
/// [`Self::at`] takes the region's own length).
#[derive(Clone, Copy)]
struct Extent {
    used: usize,
    hi: usize,
    cap: usize,
    row: usize,
    bytes: usize,
}

impl Extent {
    const fn new(used: usize, hi: usize, cap: usize, row: usize) -> Self {
        Self {
            used,
            hi,
            cap,
            row,
            bytes: cap * row,
        }
    }

    /// The same extent over a region of `bytes` bytes.
    const fn at(self, bytes: usize) -> Self {
        Self { bytes, ..self }
    }

    /// A pool's extent from its free mask.
    fn of(mask: &[u32], rows: usize, row: usize) -> Self {
        let used = (0..rows)
            .filter(|&i| mask[i / 32] & (1 << (i % 32)) == 0)
            .count();
        Self::new(used, extent(mask, rows), rows, row)
    }

    /// Bytes a whole copy pays and bytes a copy below the mark pays.
    const fn bytes(&self) -> (usize, usize) {
        (self.bytes, self.hi * self.row)
    }
}

impl core::fmt::Display for Extent {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}/{}/{}", self.used, self.hi, self.cap)
    }
}

/// Whether every row at or above `hi` holds `free`, the bytes a free row
/// holds.
fn tail_is_free<T: PartialEq + Copy>(rows: &[T], hi: usize, free: T) -> bool {
    rows.get(hi.min(rows.len())..)
        .is_some_and(|t| t.iter().all(|r| *r == free))
}

macro_rules! pool {
    ($g:expr, $v:expr, $name:literal, $rows:ident, $mask:ident, $zero:expr) => {{
        let rows = $g.$rows.len();
        let mark = extent(&$g.$mask, rows);
        assert!(
            tail_is_free(&$g.$rows, mark, $zero),
            "{}: a row at or above the mark is not ZERO",
            $name
        );
        $v.push((
            $name,
            Extent::of(&$g.$mask, rows, core::mem::size_of_val(&$g.$rows[0])),
        ));
    }};
}

/// One store's pools and tables, and the check that every row at or above
/// its mark holds the bytes a free row holds (the record's `ZERO`, a free
/// zone-order entry's `END`, a free slot's set bit).
fn store_pools(g: &St) -> Vec<(&'static str, Extent)> {
    use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
    use gx_state::store::d06_layers::CeRecord;
    use gx_state::store::d07_replacement::Shield;
    use gx_state::store::d08_triggers::{Delayed, Pending, TrigMark};
    use gx_state::store::d10_combat::{BlockPair, Combatant};
    use gx_state::store::d11_copy_faces::{Patch, Pile};
    use gx_state::store::d15_everything_in::Sticker;
    let mut v = Vec::new();
    pool!(
        g,
        v,
        "lki",
        lki,
        lki_free,
        gx_state::store::d01_store_identity_zones::Lki::ZERO
    );
    pool!(g, v, "pending", pending, pending_free, Pending::ZERO);
    pool!(g, v, "delayed", delayed, delayed_free, Delayed::ZERO);
    pool!(
        g,
        v,
        "trig_records",
        trig_records,
        trig_free,
        TrigMark::ZERO
    );
    pool!(g, v, "shields", shields, shields_free, Shield::ZERO);
    pool!(g, v, "ce", ce, ce_free, CeRecord::ZERO);
    pool!(g, v, "locked", locked, locked_free, [0u32; lay::SET_WORDS]);
    pool!(
        g,
        v,
        "targets",
        targets,
        targets_free,
        gx_state::store::ObjRef::NONE
    );
    pool!(g, v, "choices", choices, choices_free, 0u32);
    pool!(g, v, "links", links, links_free, LinkedAbilityRecord::ZERO);
    pool!(g, v, "patches", patches, patches_free, Patch::ZERO);
    pool!(g, v, "piles", piles, piles_free, Pile::ZERO);
    pool!(g, v, "stickers", stickers, stickers_free, Sticker::ZERO);
    // The two combat tables are dense below a count in the combat header and
    // `ZERO` above it, but for the left rows at the end of the combatants (CR 508.5).
    let n = u16::from_le_bytes([g.combat[4], g.combat[5]]) as usize;
    let left = gx_state::event::emit::left_rows(&g.combatants);
    let np = u16::from_le_bytes([g.combat[6], g.combat[7]]) as usize;
    assert!(
        tail_is_free(
            &g.combatants[..g.combatants.len() - left],
            n,
            Combatant::ZERO
        ),
        "combatants: a row above the count is neither ZERO nor a left row"
    );
    assert!(
        tail_is_free(&g.block_pairs, np, BlockPair::ZERO),
        "block_pairs: a row above the count is not ZERO"
    );
    v.push(("combatants", Extent::new(n, n, g.combatants.len(), 16)));
    v.push(("block_pairs", Extent::new(np, np, g.block_pairs.len(), 4)));
    // The zone order is dense below the zone headers' total and `END` above.
    let on = gx_state::zone::used(&g.zones);
    assert!(
        tail_is_free(&g.order, on, gx_state::zone::END),
        "order: an entry above the total is not END"
    );
    v.push(("order", Extent::new(on, on, g.order.len(), 2)));
    // The free bitmap's bits at or above the slot mark are set: a slot past
    // the mark was never used, so it is free.
    let sh = usize::from(g.header.slot_high);
    let fw = sh.div_ceil(32);
    assert!(
        tail_is_free(&g.free, fw, u32::MAX),
        "free: a bit above the slot mark is not set"
    );
    v.push(("free", Extent::new(fw, fw, g.free.len(), 4)));
    v
}

/// Bytes a whole copy of `pools` pays, and bytes a copy below every mark pays.
fn pool_bytes(pools: &[(&'static str, Extent)]) -> (usize, usize) {
    pools.iter().fold((0, 0), |(a, b), (_, e)| {
        let (whole, live) = e.bytes();
        (a + whole, b + live)
    })
}

/// `bits`' rows in use and the highest row in use plus one.
fn bits_extent(bits: &[u64], cap: usize, row: usize) -> Extent {
    let used = bits.iter().map(|w| w.count_ones() as usize).sum::<usize>();
    let hi = bits
        .iter()
        .rposition(|&w| w != 0)
        .map_or(0, |i| i * 64 + 64 - bits[i].leading_zeros() as usize);
    Extent::new(used, hi.min(cap), cap, row)
}

/// The bytes up to the last non-zero byte of `b` (0 when every byte is zero):
/// what a copy that stopped at the last live byte would pay.
fn nonzero(b: &[u8]) -> usize {
    b.iter().rposition(|&x| x != 0).map_or(0, |i| i + 1)
}

/// One real-card root: the position and its posed decision.
struct CardRoot {
    g: Box<St>,
    d: Box<Dv>,
    decision: Decision,
}

/// The legal list of `dec` into `out`, returning its length.
fn list_codes(
    x: &mut Scratch,
    g: &mut St,
    d: &mut Dv,
    program: &dyn Program,
    dec: &Decision,
    out: &mut [u32; 1024],
) -> usize {
    if let Some(codes) = legal::posed(&*x, &*g, dec)
        && let Some(dst) = out.get_mut(..codes.len())
    {
        dst.copy_from_slice(codes);
        return codes.len();
    }
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, program, &mut *x);
    let mut log = ();
    let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    let Some(f) = cx.frame(dec.frame) else {
        return 0;
    };
    let n = usize::from(dec.count).min(out.len());
    let mut sink = legal::Sink::all(&mut out[..n]);
    legal::enumerate(&mut cx, f, dec.kind, &mut sink);
    n
}

/// The real-card game of the search sim's decks, its first `ROOTS` roots of
/// one every [`EVERY`] decisions with two or more options. `None` when the
/// release is absent.
fn card_roots() -> Option<(Vec<CardRoot>, real::Real)> {
    let real = match real::load() {
        Ok(r) => r,
        Err(Missing::Absent) => {
            eprintln!("fork_extent: SKIP: {}", gx_front::ogram::ABSENT);
            return None;
        }
        Err(Missing::Broken(why)) => panic!("fork_extent: card release: {why}"),
    };
    let book = &real.book;
    let decks: [&[u16]; lay::N] = core::array::from_fn(|i| real.decks[i].as_slice());
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    g.set_rng(&Xoshiro256::from_seed(SEED));
    let first = {
        // Format row 0, 20 life: the benches' plain real-card game.
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut log = ();
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        game::start_with(&mut cx, &setup, Options::DEFAULT).expect("fork_extent: start");
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        match step::<NoJournal, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env) {
            Ok(Outcome::Decision(o)) => o,
            other => panic!("fork_extent: first step: {other:?}"),
        }
    };
    let mut roots = Vec::new();
    let mut pols = [Random; lay::N];
    let mut ords = [0u32; lay::N];
    let mut codes = [0u32; 1024];
    let mut o = Outcome::Decision(first);
    let mut decisions = 0u64;
    let mut common = 0u64;
    while let Outcome::Decision(dec) = o {
        let turn = EmitStore::regions(&mut *g).turn_plan.turn_no;
        if decisions >= MAX_DECISIONS || roots.len() >= ROOTS {
            break;
        }
        let n = list_codes(&mut x, &mut g, &mut d, book, &dec, &mut codes);
        // The sim's roots: one every `EVERY` common decisions (not the
        // mulligan round, not the mana window), where two or more actions are
        // posed.
        let is_common = dec.kind != DecisionKind::Mulligan
            && !(dec.kind == DecisionKind::Choose && dec.topic == Topic::Mana);
        if is_common && common.is_multiple_of(EVERY) && dec.count >= 2 {
            roots.push(CardRoot {
                g: Box::new(*g),
                d: Box::new(*d),
                decision: dec,
            });
        }
        if is_common {
            common += 1;
        }
        let s = usize::from(dec.answerer);
        let cx = PolCtx {
            seed: SEED,
            seat: dec.answerer,
            ordinal: ords[s],
            turn,
        };
        ords[s] = ords[s].saturating_add(1);
        let ans = answer_with_names(
            &mut pols[s],
            &mut *g,
            None,
            &dec,
            &codes[..n],
            &cx,
            book.choosable_names(),
        );
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        o = match apply::<NoJournal, (), St, StoreRng>(
            &mut g,
            &mut d,
            &mut (),
            &mut env,
            dec.tag,
            ans,
        ) {
            Ok(o) => o,
            Err(e) => panic!("fork_extent: apply: {e:?}"),
        };
        decisions += 1;
    }
    assert_eq!(roots.len(), ROOTS, "the game posed {} roots", roots.len());
    Some((roots, real))
}

/// `derived`'s regions of one root, pulled current: rows in use, the highest
/// row in use, the capacity, the bytes a row is, and the bytes up to the last
/// non-zero byte (what a copy that stopped at the last live byte would pay).
fn derived_regions<P: Program>(
    r: &mut CardRoot,
    book: &P,
    x: &mut Scratch,
) -> Vec<(&'static str, Extent, usize)> {
    let s = lay::S;
    let n = lay::N;
    gx_view::ce::pull(&*r.g, &mut *r.d, book, x).expect("ce pull");
    let (cap, live) = {
        let repl = gx_view::repl_index::pull(&*r.g, &mut *r.d, book, x).expect("repl pull");
        (repl.capacity(), repl.live())
    };
    let (tcap, tlive) = {
        let trig = gx_view::trig_index::pull(&*r.g, &mut *r.d, book, x).expect("trig pull");
        (trig.capacity(), trig.live())
    };
    let sba = gx_view::sba_cand::pull(&*r.g, &mut *r.d, book, x).expect("sba pull");
    let mut sba_hi = 0;
    for check in 0..gx_view::sba_cand::OBJ_CHECKS {
        let set = sba.slots(check);
        for (i, byte) in set.iter().enumerate() {
            if *byte != 0 {
                sba_hi = sba_hi.max(i * 8 + 8 - byte.leading_zeros() as usize);
            }
        }
    }
    let v = r.d.view();
    let ce_n = gx_view::ce::count(&v);
    let sh = usize::from(r.g.header.slot_high);
    let d = &*r.d;
    vec![
        (
            "chars",
            Extent::new(sh, sh, s, ChEntry::SIZE),
            nonzero(&d.chars),
        ),
        (
            "ce_entries",
            Extent::new(ce_n, ce_n, s / 2, 32),
            nonzero(&d.ce_entries),
        ),
        (
            "ce_orders",
            Extent::new(ce_n, ce_n, s / 2, 14),
            nonzero(&d.ce_orders),
        ),
        (
            "ce_members",
            Extent::new(0, 0, 32, s / 8),
            nonzero(&d.ce_members),
        ),
        (
            "chars_spill",
            Extent::new(0, 0, s / 2, 16),
            nonzero(&d.chars_spill),
        ),
        (
            "repl_index",
            bits_extent(&live, cap, 16).at(d.repl_index.len()),
            nonzero(&d.repl_index),
        ),
        (
            "trig_index",
            bits_extent(&tlive, tcap, 16).at(d.trig_index.len()),
            nonzero(&d.trig_index),
        ),
        (
            "sba_cand",
            Extent::new(sba_hi.min(s), sba_hi.min(s), s, 1).at(d.sba_cand.len()),
            nonzero(&d.sba_cand),
        ),
        ("dirty", Extent::new(sh, sh, s + n, 8), nonzero(&d.dirty)),
        (
            "slot_marks",
            Extent::new(sh, sh, s, 1),
            nonzero(&d.slot_marks),
        ),
        (
            "generations",
            Extent::new(0, 0, 80, 4),
            nonzero(&d.generations),
        ),
        (
            "mana_potential",
            Extent::new(0, 0, 1, d.mana_potential.len()),
            nonzero(&d.mana_potential),
        ),
        (
            "cast_cand",
            Extent::new(0, 0, s / 2, 32),
            nonzero(&d.cast_cand),
        ),
        (
            "seat_view",
            Extent::new(0, 0, n, 128),
            nonzero(&d.seat_view),
        ),
    ]
}

/// Prints the pools' table: each region's rows in use, highest row in use and
/// capacity, and the bytes a whole copy and a bounded copy pay.
fn print_pools(pools: &[(&'static str, Extent)], out: &mut String) {
    use core::fmt::Write;
    let _ = writeln!(
        out,
        "| region | rows in use | highest in use | capacity | B whole | B below the mark |"
    );
    let _ = writeln!(out, "|---|---:|---:|---:|---:|---:|");
    for (name, e) in pools {
        let (whole, live) = e.bytes();
        let _ = writeln!(
            out,
            "| {name} | {} | {} | {} | {whole} | {live} |",
            e.used, e.hi, e.cap
        );
    }
    let (whole, live) = pool_bytes(pools);
    let _ = writeln!(out, "| **total** | | | | **{whole}** | **{live}** |");
}

/// Answers option 0 of the decision `tag` poses (its result is not wanted: the
/// two buffers must agree whether it poses or ends).
fn play_one<P: Program>(g: &mut St, d: &mut Dv, book: &P, x: &mut Scratch, tag: u32) {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, book, &mut *x);
    let _ = apply::<NoJournal, (), St, StoreRng>(g, d, &mut (), &mut env, tag, 0);
}

/// A whole copy of `src` and a fork of it, both over a buffer that held
/// `other`, must hold the same live bytes and the same `derived`.
fn same_as_a_whole_copy<P: Program>(src: &CardRoot, other: &CardRoot, book: &P, x: &mut Scratch) {
    let mut a = Box::new(*other.g);
    let mut da = Box::new(*other.d);
    let mut b = Box::new(*other.g);
    let mut db = Box::new(*other.d);
    *a = *src.g;
    *da = *src.d;
    fk::fork(&src.g, &src.d, &mut b, &mut db);
    assert!(
        fk::live_eq(&a, &b),
        "after the fork: the live store bytes differ"
    );
    assert!(
        fk::derived_live_eq(&da, &db),
        "after the fork: `derived` differs"
    );
    // The same one decision on both keeps them equal: a bounded copy that
    // left a live byte behind reads it here.
    play_one(&mut a, &mut da, book, x, src.decision.tag);
    play_one(&mut b, &mut db, book, x, src.decision.tag);
    assert!(
        fk::live_eq(&a, &b),
        "after a decision: the live store bytes differ"
    );
    assert!(
        fk::derived_live_eq(&da, &db),
        "after a decision: `derived` differs"
    );
}

#[test]
fn a_fork_of_every_search_root_equals_a_whole_copy() {
    let Some(sim) = Sim::new().expect("the search sim") else {
        eprintln!("fork_extent: SKIP: {}", gx_front::ogram::ABSENT);
        return;
    };
    let roots = sim.roots.len();
    assert_eq!(roots, ROOTS, "the search sim's roots");
    // Every search root's store: the pools' extents (checked above) and its
    // fork over a buffer that held the next root, against a whole copy.
    let mut table = String::new();
    let mut first: Option<Vec<(&'static str, Extent)>> = None;
    let mut bytes = (0usize, 0usize);
    for r in 0..roots {
        let src = sim.root_store(r).expect("a root store");
        let pools = store_pools(src);
        bytes.0 += pool_bytes(&pools).0;
        bytes.1 += pool_bytes(&pools).1;
        first.get_or_insert(pools);
        let other = sim.root_store((r + 1) % roots).expect("another root store");
        let mut b = *other;
        let mut zeros = Dv::ZERO;
        fk::fork(src, &Dv::ZERO, &mut b, &mut zeros);
        let a = *src;
        assert!(
            Sim::live_eq(&a, &b),
            "root {r}: the live store bytes differ"
        );
    }
    print_pools(&first.expect("one root's pools"), &mut table);
    eprintln!("{table}");
    eprintln!(
        "the {ROOTS} roots: {} B whole, {} B below the marks",
        bytes.0, bytes.1
    );
}

#[test]
fn a_fork_of_every_real_card_root_equals_a_whole_copy() {
    let Some((roots, book)) = card_roots() else {
        return;
    };
    let mut x = Box::new(Scratch::ZERO);
    for (i, src) in roots.iter().enumerate() {
        let other = &roots[(i + 1) % roots.len()];
        same_as_a_whole_copy(src, other, &book.book, &mut x);
    }
}

#[test]
fn the_derived_regions_of_a_real_card_root() {
    let Some((mut roots, book)) = card_roots() else {
        return;
    };
    let mut x = Box::new(Scratch::ZERO);
    // The largest extent each region reaches over the roots, and the most
    // bytes a copy that stopped at the last non-zero byte would pay.
    let mut widest: Vec<(&'static str, Extent, usize)> = Vec::new();
    for r in roots.iter_mut() {
        let regions = derived_regions(r, &book.book, &mut x);
        // A region a fork could bound needs its rows above the count to hold
        // `ZERO`: `ce_entries` packs from the count in `ce_orders`, and the
        // two indexes pack from zero, so their entries above the live set's
        // last row are `ZERO` too. What stops the fork taking them is that
        // the count and the live set are `gx-view`'s layout, not the store's.
        let ce = gx_view::ce::count(&r.d.view());
        assert!(
            r.d.ce_entries
                .get(32 * ce..)
                .is_some_and(|t| t.iter().all(|&b| b == 0)),
            "ce_entries: a row above the count is not ZERO"
        );
        // The fork's mirrored offsets and bounds (gx-state `fork.rs`) hold
        // what gx-view writes: the count at its byte, the row size, nothing
        // in `ce_orders` past the bitmaps, the spill pool's mark at its byte
        // with every byte at or past it zero, and `ce_members` never written.
        assert_eq!(
            gx_state::fork::CE_ENTRY_BYTES,
            gx_state::store::d06_layers::CeEntry::SIZE
        );
        assert_eq!(
            usize::from(u16::from_le_bytes([
                r.d.ce_orders[gx_state::fork::CE_COUNT_AT],
                r.d.ce_orders[gx_state::fork::CE_COUNT_AT + 1]
            ])),
            ce
        );
        assert_eq!(gx_state::fork::CE_BITMAPS_AT, 16, "gx-view ce::head::DELTA");
        assert!(
            r.d.ce_orders[fk::CE_ORDERS_LIVE..].iter().all(|&b| b == 0),
            "ce_orders: a byte past the bitmaps is not ZERO"
        );
        let hw = usize::from(u16::from_le_bytes([
            r.d.chars_spill[gx_state::fork::SPILL_HIGH_AT],
            r.d.chars_spill[gx_state::fork::SPILL_HIGH_AT + 1],
        ]));
        assert!(
            r.d.chars_spill[gx_state::fork::SPILL_ENTRY_BYTES * hw..]
                .iter()
                .all(|&b| b == 0),
            "chars_spill: a byte at or past the mark is not ZERO"
        );
        assert!(
            r.d.ce_members.iter().all(|&b| b == 0),
            "ce_members is written"
        );
        assert_eq!(
            gx_state::fork::CE_VIEW,
            gx_view::derive::ViewId::Ce as usize
        );
        let tcap = lay::S / 2;
        let live = gx_view::trig_index::pull(&*r.g, &mut *r.d, &book.book, &mut *x)
            .expect("trig pull")
            .live();
        let hi = bits_extent(&live, tcap, 16).hi;
        assert!(
            r.d.trig_index
                .get(16 * hi..16 * tcap)
                .is_some_and(|t| t.iter().all(|&b| b == 0)),
            "trig_index: an entry above the live set is not ZERO"
        );
        for (name, e, nz) in regions {
            assert!(e.hi <= e.cap, "{name}: the mark is past the capacity");
            assert!(nz <= e.bytes, "{name}: more bytes than the region holds");
            match widest.iter_mut().find(|w| w.0 == name) {
                Some(w) => {
                    w.1.used = w.1.used.max(e.used);
                    w.1.hi = w.1.hi.max(e.hi);
                    w.2 = w.2.max(nz);
                }
                None => widest.push((name, e, nz)),
            }
        }
    }
    use core::fmt::Write;
    let mut table = String::from(
        "| region | rows in use/hi/cap (widest) | B whole | B to the last live byte |\n",
    );
    let _ = writeln!(table, "|---|---|---:|---:|");
    for (name, e, nz) in &widest {
        let _ = writeln!(table, "| {name} | {e} | {} | {nz} |", e.bytes);
    }
    eprintln!("{table}");
}

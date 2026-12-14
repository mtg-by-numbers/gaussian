//! `fair`: a search may seat a player only if what it cannot see cannot
//! change what it does. Over real four-seat Commander roots (played by
//! `Heuristic`, then edited through `emit`) and every seat `d`, a world made by
//! `determinise::Redeal` must
//! - keep the hidden multiset, the known slots, the zones and the order (a);
//! - leave every view equal to a rebuild from a zeroed `derived` (b);
//! - be the same world for a root `R` and for `P(R)`, the root with its hidden
//!   identities permuted, its generator overwritten and its hidden links
//!   rewritten (c);
//! - fail (c) or (b) when a step is left out, once per leak class (d);
//! - be a pure function of `(R, d, ws)` (e) and allocate nothing (f).
//!
//! The seat root, the one read of the true store a search is to make, is held
//! to the same rule under the wider `P+` (`fair/seat_root.rs`).
//!
//! The roots are edited copies of real ones; an edit no root can take is named
//! on stderr and skipped.

gx_alloc::install!();

#[path = "fair/clair.rs"]
mod clair;
#[path = "fair/roots.rs"]
mod roots;
#[path = "fair/seat_root.rs"]
mod seat_root;
#[path = "fair/world.rs"]
mod world;

use gx_search::determinise::{Dealt, Redeal, Refused, world_seed};
use gx_state::event::rollback;
use gx_state::fork::n4 as fk;
use gx_state::journal::Undo;
use gx_state::zone;
use roots::{Dv, Fixture, N, Root, St};
use world::{Steps, snapshot, snapshot_full, stale_views, world};

const SEARCH_SEED: u64 = 0xfa17_5eed;
const PERMS: u64 = 3;

fn ws(w: u32) -> u64 {
    world_seed(SEARCH_SEED, w)
}

/// One world buffer pair.
struct Buf {
    g: Box<St>,
    d: Box<Dv>,
}

impl Buf {
    fn new() -> Self {
        Buf {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
        }
    }
}

fn make(
    re: &mut Redeal,
    r: (&St, &Dv),
    b: &mut Buf,
    d: u8,
    w: u64,
    s: Steps,
) -> Result<Dealt, Refused> {
    world(re, r, (&mut b.g, &mut b.d), d, w, s)
}

/// (c): worlds of `R` and `P(R)` agree. Returns (cases, differences); with
/// `first`, stops at the first difference.
fn fairness(fx: &mut Fixture, re: &mut Redeal, s: Steps, first: bool) -> (u32, u32) {
    let (mut a, mut b) = (Buf::new(), Buf::new());
    let (mut cases, mut diffs) = (0, 0);
    for r in &fx.roots {
        for d in 0..N as u8 {
            for k in 0..PERMS {
                let w = ws(k as u32);
                let p = world::perturb(&r.g, d, k);
                // P(R) needs a `derived` current for P(R): with R's, a moved
                // row would be R's row of a card P(R) does not hold there, a
                // difference of the test's making. A zeroed `derived` pulled
                // for P(R) is current (snapshots zero `gen` and `changed`).
                let mut pd = Box::new(Dv::ZERO);
                world::pull_all(&p, &mut pd, &fx.cmdr.book, &mut fx.x);
                let ra = make(re, (&r.g, &r.d), &mut a, d, w, s);
                let rb = make(re, (&p, &pd), &mut b, d, w, s);
                cases += 1;
                let mut differ = !world::same_store(&ra, &a.g, &rb, &b.g);
                if !differ && ra.is_ok() {
                    let book = &fx.cmdr.book;
                    let sa = snapshot(&a.g, &mut a.d, book, &mut fx.x);
                    let sb = snapshot(&b.g, &mut b.d, book, &mut fx.x);
                    differ = !sa.differs(&sb).is_empty();
                }
                if differ {
                    diffs += 1;
                    if first {
                        return (cases, diffs);
                    }
                }
            }
        }
    }
    (cases, diffs)
}

/// (a) and (b) over every root and seat.
fn invariants_and_views(fx: &mut Fixture, re: &mut Redeal) -> (u32, u32) {
    let mut b = Buf::new();
    let (mut worlds, mut moved) = (0, 0);
    for r in &fx.roots {
        for d in 0..N as u8 {
            let dealt = make(re, (&r.g, &r.d), &mut b, d, ws(0), Steps::ALL);
            match dealt {
                Ok(dealt) => {
                    worlds += 1;
                    moved += u32::from(dealt.moved > 0);
                    world::invariants(&r.g, &b.g, d, &dealt)
                        .unwrap_or_else(|e| panic!("{} d={d}: {e}", r.label));
                    let bad = stale_views(&b.g, &mut b.d, &fx.cmdr.book, &mut fx.x);
                    assert!(bad.is_empty(), "{} d={d}: stale views {bad:?}", r.label);
                }
                Err(e) => assert!(
                    r.label.starts_with("open mark, hidden"),
                    "{} d={d}: {e:?}",
                    r.label
                ),
            }
        }
    }
    (worlds, moved)
}

/// The edits' own claims: what stays in place, what blanks, what refuses.
fn edits(fx: &Fixture, re: &mut Redeal) {
    let mut b = Buf::new();
    let find = |l: &str| fx.roots.iter().find(|r| r.label == l);
    if let Some(r) = find("look-at top")
        && let Some(&top) = r.g.zone_slots(zone::library(1)).first()
    {
        make(re, (&r.g, &r.d), &mut b, 0, ws(1), Steps::ALL).expect("look-at root");
        assert_eq!(
            b.g.slots[usize::from(top)],
            r.g.slots[usize::from(top)],
            "the seen top moved"
        );
    }
    if let Some(r) = find("revealed hand card")
        && let Some(&c) = r.g.zone_slots(zone::hand(2)).first()
    {
        for d in 0..N as u8 {
            make(re, (&r.g, &r.d), &mut b, d, ws(1), Steps::ALL).expect("reveal root");
            assert_eq!(
                b.g.slots[usize::from(c)],
                r.g.slots[usize::from(c)],
                "d={d}: the revealed card moved"
            );
        }
    }
    if let Some(r) = find("link on a hidden object") {
        let dealt = make(re, (&r.g, &r.d), &mut b, 0, ws(1), Steps::ALL).expect("link root");
        assert!(dealt.links_blanked > 0, "the hidden link was not blanked");
        assert!(b.g.links.iter().all(|l| l.owner == 0
            || l.value == 0
            || r.g.slots[usize::from(l.owner as u16)].known & 1 != 0));
    }
    for d in 0..N as u8 {
        if let Some(r) = find("open mark, hidden bytes") {
            let got = make(re, (&r.g, &r.d), &mut b, d, ws(1), Steps::ALL);
            assert_eq!(
                got,
                Err(Refused::MarkHoldsHidden),
                "d={d}: a mark holding a hidden identity"
            );
        }
        if let Some(r) = find("open mark, public bytes") {
            let got = make(re, (&r.g, &r.d), &mut b, d, ws(1), Steps::ALL);
            assert!(
                got.is_ok(),
                "d={d}: a mark holding only public bytes: {got:?}"
            );
        }
    }
}

/// (d) for the mark section: without `check_marks`, a rollback in the world
/// puts a hidden card's true identity back.
fn mark_control(fx: &Fixture, re: &mut Redeal) -> u32 {
    let Some(r) = fx
        .roots
        .iter()
        .find(|r| r.label == "open mark, hidden bytes")
    else {
        return 0;
    };
    let Some(&s) = r.g.zone_slots(zone::library(1)).first() else {
        return 0;
    };
    let s = usize::from(s);
    let mut b = Buf::new();
    let no_marks = Steps {
        marks: false,
        ..Steps::ALL
    };
    let mut leaks = 0;
    for d in 0..N as u8 {
        for w in 0..8 {
            make(re, (&r.g, &r.d), &mut b, d, ws(w), no_marks).expect("no check, no refusal");
            let dealt = b.g.slots[s].card;
            let Some(h) = b.g.mark_buffer.newest() else {
                continue;
            };
            rollback::<Undo, (), St>(&mut b.g, &mut b.d, &mut (), h, &mut [], &[])
                .expect("rollback");
            leaks +=
                u32::from(dealt != r.g.slots[s].card && b.g.slots[s].card == r.g.slots[s].card);
        }
    }
    leaks
}

/// (e) and (f).
fn determinism_and_allocation(fx: &Fixture, re: &mut Redeal) {
    let (mut a, mut b) = (Buf::new(), Buf::new());
    let mut differ = 0;
    for r in &fx.roots {
        for d in 0..N as u8 {
            let one = make(re, (&r.g, &r.d), &mut a, d, ws(7), Steps::ALL);
            let two = make(re, (&r.g, &r.d), &mut b, d, ws(7), Steps::ALL);
            assert_eq!(one, two, "{} d={d}", r.label);
            assert!(
                fk::live_eq(&a.g, &b.g) && *a.d == *b.d,
                "{} d={d}: the same call, two worlds",
                r.label
            );
            if let (Ok(x), Ok(_)) = (one, two) {
                let c = make(re, (&r.g, &r.d), &mut b, d, ws(8), Steps::ALL);
                differ += u32::from(x.hidden > 0 && c.is_ok() && !fk::live_eq(&a.g, &b.g));
            }
        }
    }
    assert!(differ > 0, "two world seeds never differed");
    let armed = gx_alloc::check::arm();
    for r in &fx.roots {
        for d in 0..N as u8 {
            let _ = make(re, (&r.g, &r.d), &mut a, d, ws(9), Steps::ALL);
        }
    }
    assert_eq!(armed.disarm(), 0, "world allocated");
}

#[test]
fn a_world_is_a_function_of_what_the_seat_may_know() {
    let Some(mut fx) = roots::build() else {
        return;
    };
    let in_resolution = fx.roots.iter().filter(|r| r.in_resolution).count();
    assert!(
        in_resolution >= roots::STACK_ROOTS,
        "{in_resolution} roots posed inside a resolution"
    );
    let played = fx.roots.len();
    let edited = roots::edited(&fx.roots);
    fx.roots.extend(edited);
    // Every root's views current, so a world that skips its marking shows it.
    for r in &mut fx.roots {
        world::pull_all(&r.g, &mut r.d, &fx.cmdr.book, &mut fx.x);
    }
    let mut re = Redeal::new();
    let labels: Vec<&str> = fx.roots.iter().map(|r: &Root| r.label.as_str()).collect();
    eprintln!(
        "fair: {played} played roots ({in_resolution} in a resolution), edited: {:?}",
        &labels[played..]
    );

    let (worlds, moved) = invariants_and_views(&mut fx, &mut re);
    assert!(moved > 0, "no world moved a card");
    edits(&fx, &mut re);

    let (cases, diffs) = fairness(&mut fx, &mut re, Steps::ALL, false);
    eprintln!(
        "fair: (a)(b) {worlds} worlds; (c) {} roots x {N} seats x {PERMS} permutations = {cases} cases, {diffs} differences",
        fx.roots.len()
    );
    assert_eq!(diffs, 0, "worlds differ between R and P(R)");

    let no_reseed = Steps {
        reseed: false,
        ..Steps::ALL
    };
    let no_links = Steps {
        links: false,
        ..Steps::ALL
    };
    let no_derived = Steps {
        derived: false,
        ..Steps::ALL
    };
    let g = fairness(&mut fx, &mut re, no_reseed, true).1;
    let l = fairness(&mut fx, &mut re, no_links, true).1;
    // Without the marking, a view is stale: some root, some seat.
    let mut b = Buf::new();
    let mut stale = 0;
    for r in &fx.roots {
        for d in 0..N as u8 {
            if make(&mut re, (&r.g, &r.d), &mut b, d, ws(0), no_derived).is_ok() {
                stale +=
                    u32::from(!stale_views(&b.g, &mut b.d, &fx.cmdr.book, &mut fx.x).is_empty());
            }
        }
    }
    let m = mark_control(&fx, &mut re);
    eprintln!(
        "fair: (d) without reseed {g}, without links {l}, without marking {stale} stale, without the mark check {m} leaks"
    );
    assert!(g > 0, "a world without the generator re-seed passed (c)");
    assert!(l > 0, "a world without the link blanking passed (c)");
    assert!(
        stale > 0,
        "a world without the derived marking left no view stale"
    );
    assert!(
        m > 0,
        "a world without the mark check leaked nothing on rollback"
    );

    determinism_and_allocation(&fx, &mut re);
}

/// FNV-1a 64 over every slot's identity unit, in slot order.
fn deal_hash(g: &St) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |bytes: &[u8]| {
        for &b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    for s in g.slots.iter() {
        eat(&s.card.to_le_bytes());
        eat(&s.face.to_le_bytes());
        eat(&s.base.to_le_bytes());
        eat(&s.cmdr.to_le_bytes());
        eat(&s.origin.to_le_bytes());
    }
    h
}

/// The hashes of the first four roots x four seats x world seeds 0..4,
/// root-major, then seat, then seed; 0 where the root refuses.
const DEAL_HASHES: [u64; 64] = [
    0x29c2fd6d9b11c1ac,
    0x92ec063c6e8ad334,
    0xc0a31345a3c2d408,
    0xd47d50ddc9e0c620,
    0xba8e927f57d2a9d8,
    0x58ed6c304b754c48,
    0xcf076ee89dfd8d14,
    0x88c79d4163d54458,
    0xec0f9ccbc0a26424,
    0x1c941b7beb3df244,
    0x569d1820a13f6f20,
    0x12749d63c2c10330,
    0xd9129640a9efff1c,
    0xa6bede2d4c68861c,
    0xcd3d0731bd3720a0,
    0xa510045f2b75b5b8,
    0x1b9ecd17beb75a00,
    0x7dcd1e1ef71487e4,
    0x7dbede573d209c20,
    0x44601453f92c5c60,
    0x4925282037b5adac,
    0xc930879d9f69a658,
    0xf83ecda76db8100c,
    0x2b6de20331a291b8,
    0x12cd572277774be8,
    0x09943c2a5ea3e04c,
    0x495b4b2a94421850,
    0xde7f54f3db2db1f8,
    0xbcf0b17bc88f193c,
    0xe71ab340e7e4bddc,
    0xfe1d7df9dff3f77c,
    0xaad2b9adcbcde2a8,
    0xbbca7bd3bf3d0418,
    0xe7dbfea8147cf2ec,
    0x49f1d13bcf585914,
    0x803f61d939c098cc,
    0x1c1ba3a250f0bd78,
    0x90c8d777ee903c18,
    0xd91f5d88f5d15474,
    0x44833cd5c86df690,
    0xc60fb6a003de5cb0,
    0x137488d53d2e58b4,
    0x24105cb7c40d31d8,
    0x5b4e2894cff5522c,
    0xb1701a4cc76590dc,
    0xcfad16b0a3cf088c,
    0x422b5aeb5388003c,
    0x996954a0d79eb6bc,
    0x5a09c6d38ab6ef2c,
    0xd869f2d5c2266e4c,
    0xb084f31cea13049c,
    0xa28a831fd540e944,
    0x4d4479885f9ee130,
    0xf5692129b82a75b4,
    0x57e88de0c069abac,
    0x46c24cdc22fb5d08,
    0x766413095a374f3c,
    0x54b97885b7f77cf0,
    0x5305c1fda2b44c18,
    0x6dfe251a0b0a4274,
    0xd4718e1995251cdc,
    0xa7faac3a7b63dcf8,
    0xe78713c83c2df6cc,
    0x9e626a23f680ed74,
];

/// The deal's output is pinned: a change to `deal_identities` that moves a
/// unit shows here first.
#[test]
fn the_deal_is_unchanged() {
    let Some(fx) = roots::build() else {
        return;
    };
    let mut re = Redeal::new();
    let mut b = Buf::new();
    let mut got = Vec::new();
    for r in fx.roots.iter().take(4) {
        for d in 0..N as u8 {
            for w in 0..4 {
                let ok = make(&mut re, (&r.g, &r.d), &mut b, d, ws(w), Steps::ALL).is_ok();
                got.push(if ok { deal_hash(&b.g) } else { 0 });
            }
        }
    }
    assert_eq!(got.len(), 64, "fewer than four roots");
    assert_eq!(got, DEAL_HASHES, "the deal moved: {got:#018x?}");
}

/// The deal records where each unit came from: the sources are a permutation
/// of each owner's run, and every dealt slot holds its source's root unit.
#[test]
fn the_deal_remembers_its_sources() {
    let Some(fx) = roots::build() else {
        return;
    };
    let mut re = Redeal::new();
    let mut b = Buf::new();
    let mut pairs = 0;
    for r in fx.roots.iter().take(8) {
        for d in 0..N as u8 {
            for w in 0..3 {
                if make(&mut re, (&r.g, &r.d), &mut b, d, ws(w), Steps::ALL).is_err() {
                    continue;
                }
                let mut dsts: Vec<usize> = re.dealt_pairs().map(|p| p.0).collect();
                let mut srcs: Vec<usize> = re.dealt_pairs().map(|p| p.1).collect();
                // Each run is a set of slots, dealt among themselves.
                dsts.sort_unstable();
                srcs.sort_unstable();
                assert_eq!(
                    dsts, srcs,
                    "{} d={d}: sources are not a permutation",
                    r.label
                );
                dsts.dedup();
                assert_eq!(
                    dsts.len(),
                    srcs.len(),
                    "{} d={d}: a slot dealt twice",
                    r.label
                );
                for (dst, src) in re.dealt_pairs() {
                    pairs += 1;
                    assert_eq!(
                        world::unit(&b.g.slots[dst]),
                        world::unit(&r.g.slots[src]),
                        "{} d={d}: slot {dst} is not the unit of slot {src}",
                        r.label
                    );
                }
            }
        }
    }
    assert!(pairs > 0, "nothing dealt");
}

/// Whether the roots' views are all pulled first.
#[derive(Clone, Copy)]
enum Roots {
    AsPosed,
    Pulled,
}

fn fixture_roots(fx: &mut Fixture, how: Roots) {
    let edited = roots::edited(&fx.roots);
    fx.roots.extend(edited);
    if let Roots::Pulled = how {
        for r in &mut fx.roots {
            world::pull_all(&r.g, &mut r.d, &fx.cmdr.book, &mut fx.x);
        }
    }
}

/// A world of every root and seat with rows moving and with rows marked, over
/// `ws(0..8)`: every view's bytes equal; returns (worlds, moved, marked).
fn moved_equals_marked(fx: &mut Fixture, how: Roots) -> (u32, u32, u32) {
    fixture_roots(fx, how);
    let (mut re_on, mut re_off) = (Redeal::new(), Redeal::new());
    re_off.set_move_rows(false);
    let (mut a, mut b) = (Buf::new(), Buf::new());
    let (mut worlds, mut moved, mut marked) = (0, 0, 0);
    for r in &fx.roots {
        let (mut rm, mut rk) = (0, 0);
        for d in 0..N as u8 {
            for w in 0..8 {
                let on = make(&mut re_on, (&r.g, &r.d), &mut a, d, ws(w), Steps::ALL);
                let off = make(&mut re_off, (&r.g, &r.d), &mut b, d, ws(w), Steps::ALL);
                assert!(
                    world::same_store(&on, &a.g, &off, &b.g),
                    "{} d={d} w={w}: the stores differ",
                    r.label
                );
                let (Ok(x), Ok(_)) = (on, off) else { continue };
                worlds += 1;
                rm += x.rows_moved;
                rk += x.rows_marked;
                let book = &fx.cmdr.book;
                let sa = snapshot_full(&a.g, &mut a.d, book, &mut fx.x);
                let sb = snapshot_full(&b.g, &mut b.d, book, &mut fx.x);
                assert_eq!(
                    sa.differs(&sb),
                    Vec::<&str>::new(),
                    "{} d={d} w={w}: moved rows differ from marked rows",
                    r.label
                );
            }
        }
        moved += rm;
        marked += rk;
        eprintln!("fair: root {}: rows_moved {rm}, rows_marked {rk}", r.label);
    }
    let n = fx.roots.len().max(1) as u32;
    eprintln!(
        "fair: moved==marked: {worlds} worlds, rows_moved {moved} (mean {} per root), rows_marked {marked} (mean {} per root)",
        moved / n,
        marked / n
    );
    (worlds, moved, marked)
}

#[test]
fn moved_rows_equal_marked_rows() {
    for how in [Roots::AsPosed, Roots::Pulled] {
        let Some(mut fx) = roots::build() else {
            return;
        };
        let (worlds, moved, marked) = moved_equals_marked(&mut fx, how);
        assert!(worlds > 0, "no world made");
        assert!(marked > 0, "no row was marked");
        if matches!(how, Roots::Pulled) {
            assert!(moved > 0, "no row moved");
        }
    }
}

/// [`moved_rows_equal_marked_rows`] in decks that hold cards whose own ability
/// sets their size (CR 604.3): the `ce` entry of one goes to its new slot, and
/// only a slot such a card could not leave or reach is marked.
#[test]
fn a_card_that_sets_its_size_takes_its_entry_along() {
    for how in [Roots::AsPosed, Roots::Pulled] {
        let Some(mut fx) = roots::build_sized() else {
            return;
        };
        let (worlds, moved, _) = moved_equals_marked(&mut fx, how);
        assert!(worlds > 0 && moved > 0, "{worlds} worlds, {moved} rows moved");
    }
}

/// From a world with moved rows and one with marked rows, the same 200
/// decisions are answered the same and end in the same store.
#[test]
fn a_moved_world_plays_the_same() {
    let Some(mut fx) = roots::build() else {
        return;
    };
    let mut re_on = Redeal::new();
    let mut re_off = Redeal::new();
    re_off.set_move_rows(false);
    let (mut a, mut b) = (Buf::new(), Buf::new());
    let mut played = 0;
    for r in fx.roots.iter_mut().take(4) {
        world::pull_all(&r.g, &mut r.d, &fx.cmdr.book, &mut fx.x);
        // The seat of the posed decision: the first step on a copy.
        let (mut pg, mut pd) = (Box::new(*r.g), Box::new(*r.d));
        let seat = roots::play(&fx.cmdr.book, &mut fx.x, &mut pg, &mut pd, 1)
            .1
            .unwrap_or(0);
        let on = make(&mut re_on, (&r.g, &r.d), &mut a, seat, ws(0), Steps::ALL);
        let off = make(&mut re_off, (&r.g, &r.d), &mut b, seat, ws(0), Steps::ALL);
        if on.is_err() || off.is_err() {
            continue;
        }
        let (x, _) = roots::play(&fx.cmdr.book, &mut fx.x, &mut a.g, &mut a.d, 200);
        let (y, _) = roots::play(&fx.cmdr.book, &mut fx.x, &mut b.g, &mut b.d, 200);
        assert_eq!(x, y, "{}: the answers differ", r.label);
        assert!(
            fk::live_eq(&a.g, &b.g),
            "{}: the final stores differ",
            r.label
        );
        played += x.len();
    }
    eprintln!("fair: {played} decisions played in moved and marked worlds");
    assert!(played > 0, "nothing played");
}

#[test]
fn the_clairvoyant_sights_deal_what_they_say() {
    let Some(fx) = roots::build() else {
        return;
    };
    let (worlds, moved) = clair::sights(&fx);
    eprintln!("clair: {worlds} hands-known worlds, {moved} hidden slots moved");
    assert!(
        worlds > 0 && moved > 0,
        "the hands sight still deals the libraries"
    );
}

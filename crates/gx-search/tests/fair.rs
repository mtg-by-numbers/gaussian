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
//! The roots are edited copies of real ones; an edit no root can take is named
//! on stderr and skipped.

gx_alloc::install!();

#[path = "fair/roots.rs"]
mod roots;
#[path = "fair/world.rs"]
mod world;

use gx_search::determinise::{Dealt, Redeal, Refused, world_seed};
use gx_state::event::rollback;
use gx_state::fork::n4 as fk;
use gx_state::journal::Undo;
use gx_state::zone;
use roots::{Dv, Fixture, N, Root, St};
use world::{Steps, snapshot, stale_views, world};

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
                let ra = make(re, (&r.g, &r.d), &mut a, d, w, s);
                let rb = make(re, (&p, &r.d), &mut b, d, w, s);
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

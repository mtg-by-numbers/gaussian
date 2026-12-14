//! What the fairness test checks a world with: the views against a rebuild,
//! the invariants against the root, and the perturbed root `P(R)`.

use super::roots::{Dv, N, St};
use gx_search::determinise::{Dealt, Redeal, Refused, reseed_chance};
use gx_state::fork::n4 as fk;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d06_layers::{CeEntry, ChEntry};
use gx_view::ce::part::Program;
use gx_view::derive::{self, Buffer, View, ViewId};
use gx_view::{chars, seat_view};

/// The steps a world takes; a negative control leaves one out.
#[derive(Clone, Copy)]
pub struct Steps {
    pub marks: bool,
    pub reseed: bool,
    pub links: bool,
    pub derived: bool,
}

impl Steps {
    pub const ALL: Steps = Steps {
        marks: true,
        reseed: true,
        links: true,
        derived: true,
    };
}

/// [`Redeal::world`] with the steps of `s`.
pub fn world(
    re: &mut Redeal,
    root: (&St, &Dv),
    out: (&mut St, &mut Dv),
    seat: u8,
    ws: u64,
    s: Steps,
) -> Result<Dealt, Refused> {
    let (g, d) = out;
    gx_state::fork::n4::fork(root.0, root.1, g, d);
    if s.marks {
        re.check_marks(g, seat)?;
    }
    let (hidden, moved) = re.deal_identities(g, seat, ws);
    if s.reseed {
        reseed_chance(g, ws);
    }
    let links_blanked = if s.links {
        re.blank_hidden_links(g, seat)
    } else {
        0
    };
    let (rows_moved, rows_marked) = if s.derived {
        re.mark_derived(root, d)
    } else {
        (0, 0)
    };
    Ok(Dealt {
        hidden,
        moved,
        links_blanked,
        rows_moved,
        rows_marked,
    })
}

const VIEWS: [ViewId; 5] = [
    ViewId::Ce,
    ViewId::Chars,
    ViewId::TrigIndex,
    ViewId::ReplIndex,
    ViewId::SbaCand,
];

/// Pulls the five views of (`g`, `d`) current.
pub fn pull_all<P: Program>(g: &St, d: &mut Dv, book: &P, x: &mut Scratch) {
    for v in VIEWS {
        derive::pull(g, d, book, x, v).unwrap_or_else(|e| panic!("pulling {v:?}: {e:?}"));
    }
}

/// A `chars` entry with its history counters cleared (they count one buffer's own past).
fn steady(e: ChEntry) -> ChEntry {
    ChEntry {
        r#gen: 0,
        changed: 0,
        ..e
    }
}

/// The `ce` entries with no effect ids, which a rebuild renumbers
/// (`gx-view`'s `ce::delta`, "every byte but").
fn unnumbered(entries: &[u8]) -> Vec<u8> {
    let mut b = entries.to_vec();
    for e in b.as_chunks_mut::<{ CeEntry::SIZE }>().0 {
        e[core::mem::offset_of!(CeEntry, effect)..][..2].fill(0);
    }
    b
}

/// What a read of `derived` holds, copied out.
#[derive(PartialEq)]
pub struct Snapshot {
    chars: Vec<ChEntry>,
    parts: [Vec<u8>; 5],
    /// `mana_potential` and `chars_spill`; empty unless [`Snapshot::full`].
    extra: [Vec<u8>; 2],
}

const NAMES: [&str; 5] = [
    "ce entries",
    "ce orders",
    "trig_index",
    "repl_index",
    "sba_cand",
];

impl Snapshot {
    pub fn of(v: &View<'_>) -> Snapshot {
        Snapshot {
            chars: (0..v.s)
                .map(|s| steady(chars::get(v, s).unwrap_or(ChEntry::ZERO)))
                .collect(),
            parts: [
                unnumbered(v.ce_entries),
                v.ce_orders.to_vec(),
                v.trig_index.to_vec(),
                v.repl_index.to_vec(),
                v.sba_cand.to_vec(),
            ],
            extra: [Vec::new(), Vec::new()],
        }
    }

    /// [`Snapshot::of`] with `mana_potential` and `chars_spill` too.
    pub fn full(v: &View<'_>) -> Snapshot {
        let mut s = Snapshot::of(v);
        s.extra = [v.mana_potential.to_vec(), v.chars_spill.to_vec()];
        s
    }

    /// The views where `self` and `other` differ.
    pub fn differs(&self, other: &Snapshot) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.chars != other.chars {
            out.push("chars");
        }
        for (i, name) in NAMES.iter().enumerate() {
            if self.parts[i] != other.parts[i] {
                out.push(*name);
            }
        }
        for (i, name) in ["mana_potential", "chars_spill"].iter().enumerate() {
            if self.extra[i] != other.extra[i] {
                out.push(*name);
            }
        }
        out
    }
}

/// Pulls (`g`, `d`)'s views and snapshots them.
pub fn snapshot<P: Program>(g: &St, d: &mut Dv, book: &P, x: &mut Scratch) -> Snapshot {
    pull_all(g, d, book, x);
    Snapshot::of(&d.view())
}

/// [`snapshot`] with `mana_potential` and `chars_spill` too.
pub fn snapshot_full<P: Program>(g: &St, d: &mut Dv, book: &P, x: &mut Scratch) -> Snapshot {
    pull_all(g, d, book, x);
    Snapshot::full(&d.view())
}

/// The views a pull left that a rebuild from a zeroed `derived` disagrees with.
pub fn stale_views<P: Program>(g: &St, d: &mut Dv, book: &P, x: &mut Scratch) -> Vec<&'static str> {
    let kept = snapshot(g, d, book, x);
    let mut zero = Box::new(Dv::ZERO);
    let rebuilt = snapshot(g, &mut zero, book, x);
    kept.differs(&rebuilt)
}

/// The identity unit of a slot, as a comparable tuple.
pub fn unit(s: &Slot) -> (u16, u8, u32, u8, u16) {
    (s.card, s.face, s.base, s.cmdr, s.origin)
}

fn hidden(s: &Slot, d: u8) -> bool {
    seat_view::hidden(s, d, N)
}

/// The invariants of a world of `root` for seat `d`; the first broken one.
pub fn invariants(root: &St, w: &St, d: u8, dealt: &Dealt) -> Result<(), String> {
    let scan = root.slots.iter().filter(|s| hidden(s, d)).count() as u32;
    if dealt.hidden != scan {
        return Err(format!(
            "dealt {} hidden slots, a scan finds {scan}",
            dealt.hidden
        ));
    }
    if root.zones != w.zones || root.order != w.order {
        return Err("zone sizes or the order array changed".into());
    }
    for t in 0..N {
        let mut a: Vec<_> = (0..root.slots.len())
            .filter(|&i| usize::from(root.slots[i].owner()) == t && root.slots[i].zone != 0xFF)
            .map(|i| unit(&root.slots[i]))
            .collect();
        let mut b: Vec<_> = (0..w.slots.len())
            .filter(|&i| usize::from(w.slots[i].owner()) == t && w.slots[i].zone != 0xFF)
            .map(|i| unit(&w.slots[i]))
            .collect();
        a.sort_unstable();
        b.sort_unstable();
        if a != b {
            return Err(format!("owner {t}: the identity multiset changed"));
        }
        let cm = |s: &St| {
            s.slots
                .iter()
                .filter(|x| usize::from(x.owner()) == t && x.cmdr != 0)
                .count()
        };
        if cm(root) != cm(w) {
            return Err(format!("owner {t}: the commander-marker count changed"));
        }
    }
    for (i, (r, x)) in root.slots.iter().zip(w.slots.iter()).enumerate() {
        if hidden(r, d) {
            // Everything but the identity unit stays.
            let mut y = *x;
            (y.card, y.face, y.base, y.cmdr, y.origin) = (r.card, r.face, r.base, r.cmdr, r.origin);
            if y != *r {
                return Err(format!(
                    "slot {i}: a hidden slot changed past its identity unit"
                ));
            }
        } else if r != x {
            return Err(format!("slot {i}: a slot the seat knows changed"));
        }
    }
    Ok(())
}

/// `P(R)` for seat `d` and permutation seed `k`: the identity units of each
/// owner's hidden slots swapped among them (never the order array), the header
/// generator overwritten, every hidden-owner link's value rewritten.
pub fn perturb(root: &St, d: u8, k: u64) -> Box<St> {
    let mut p = Box::new(*root);
    let mut rng = Xoshiro256::from_seed(0x9e37_79b9 ^ k);
    for t in 0..N {
        let at: Vec<usize> = (0..p.slots.len())
            .filter(|&i| usize::from(p.slots[i].owner()) == t && hidden(&p.slots[i], d))
            .collect();
        let units: Vec<_> = at.iter().map(|&i| p.slots[i]).collect();
        let mut pick: Vec<usize> = (0..at.len()).collect();
        for i in (1..pick.len()).rev() {
            let j = rng.below(i as u32 + 1) as usize;
            pick.swap(i, j);
        }
        for (&i, &from) in at.iter().zip(&pick) {
            let u = units[from];
            let s = &mut p.slots[i];
            (s.card, s.face, s.base, s.cmdr, s.origin) = (u.card, u.face, u.base, u.cmdr, u.origin);
        }
    }
    p.set_rng(&Xoshiro256::from_seed(0x51ed_270b ^ k));
    for l in p.links.iter_mut() {
        let owner = usize::from(l.owner as u16);
        if l.owner != 0 && hidden(&p.slots[owner], d) {
            l.value = l.value.wrapping_add(7 + k as u16);
        }
    }
    p
}

/// Whether two worlds are the same store, or both refused the same way.
pub fn same_store(
    a: &Result<Dealt, Refused>,
    ga: &St,
    b: &Result<Dealt, Refused>,
    gb: &St,
) -> bool {
    match (a, b) {
        (Ok(_), Ok(_)) => fk::live_eq(ga, gb),
        (Err(x), Err(y)) => x == y,
        _ => false,
    }
}

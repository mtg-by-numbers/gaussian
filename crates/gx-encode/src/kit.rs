//! `gx-encode::kit`: the conformance kit every encoder passes.
//!
//! Design: [22-encoders.md](../../../docs/hld/22-encoders.md) ("Conformance
//! kit"); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! Test support, public so a downstream crate runs it over its own
//! encoders: hand [`check_seat`] (or [`check_hidden`]) an encoder and a
//! store stopped at a decision, and it checks, for every seat of the game:
//!
//! 1. **Deterministic, whatever the buffer held**: an encode into a fresh
//!    (all zero) buffer, two into buffers prefilled with garbage (row counts
//!    unknown), and one into a buffer carried from seat to seat (so a
//!    smaller view follows a larger one) write the same whole buffer.
//! 2. **Inside its schema**: every block's count is within its bound (equal
//!    for a fixed block), every cell past a count is 0, and nothing past the
//!    schema's size is written.
//! 3. **Typed refusal**: a cell, row-count or option buffer one short is
//!    [`EncodeError::CellsTooSmall`] or [`EncodeError::RowsTooSmall`]; a
//!    seat that does not answer the decision gets
//!    [`EncodeError::NotAnswerer`] and no option row.
//! 4. **Options**: the answering seat's option encode returns the
//!    decision's legal count, and the view it reads decodes each action to
//!    the object or seat the code names (an object's list position resolves
//!    back to its slot through the kit's own walk of the listed zones; an
//!    object choice names a listed object).
//! 5. **No allocation**: the kit first checks that the checking allocator
//!    is installed (`gx_alloc::install!()`: one allocation counted on an
//!    armed thread), then runs every encode armed and wants none.
//! 6. **Hidden information** (seat encoders): for each viewing seat, every
//!    card hidden from it ([`permute`]: other seats' hands and libraries,
//!    its own library, face-down objects in the zones it lists) has its
//!    identity shuffled among the hidden cards of the same owner, and the
//!    hidden order of each hand and library is shuffled; with [`Chars`],
//!    `chars` is rebuilt for the permuted store. The encode, state and
//!    options, must not change. The store is restored afterwards.
//!
//! A [`HiddenEncoder`] gets 1, 2, 3 (but the refusal), 4's count and 5, and
//! [`Report::hidden_changed`] counts the views whose output the permutation
//! did change: a negative control showing the permutation reaches what a
//! hidden encoder reads.

use std::format;
use std::string::String;
use std::vec;
use std::vec::Vec;

use gx_core::legal::operand::{self, Action, Ref};
use gx_state::event::EmitStore;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, ZoneKind};
use gx_view::derive::Buffer;
use gx_view::seat_view;

use crate::encoder::{EncodeError, HiddenEncoder, Out, SeatEncoder};
use crate::schema::{Rows, Schema};
use crate::view::{Board, Named, Operand, Pending, SeatView};

/// Distinct permutations tried per viewing seat.
pub const PERMUTATIONS: u64 = 3;

/// Cells past the schema's size the kit watches for stray writes.
const TAIL: usize = 16;

/// Two prefill patterns: no encoder writes either by accident.
const FILL: [i32; 2] = [0x5a5a_5a5a, -0x2121_2122];

/// What one kit run saw.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Seat views encoded and checked.
    pub views: u32,
    /// Option lists encoded and checked.
    pub option_lists: u32,
    /// Actions whose decode was resolved back to the code.
    pub actions: u32,
    /// Option lists refused to a seat that does not answer them.
    pub refusals: u32,
    /// Option lists checked, by `Topic` value.
    pub topics: [u32; 9],
    /// Permutations applied.
    pub permutations: u32,
    /// Hidden cards whose identity a permutation moved, summed.
    pub cards_moved: u32,
    /// Of those, cards in a zone the viewer lists (a face-down object).
    pub listed_moved: u32,
    /// Views whose output a permutation changed (a hidden encoder only).
    pub hidden_changed: u32,
}

impl Report {
    /// Adds `o` into this report.
    pub fn add(&mut self, o: &Report) {
        self.views += o.views;
        self.option_lists += o.option_lists;
        self.actions += o.actions;
        self.refusals += o.refusals;
        for (a, b) in self.topics.iter_mut().zip(o.topics) {
            *a += b;
        }
        self.permutations += o.permutations;
        self.cards_moved += o.cards_moved;
        self.listed_moved += o.listed_moved;
        self.hidden_changed += o.hidden_changed;
    }
}

/// Why an encoder failed the kit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The encoder.
    pub encoder: &'static str,
    /// The viewing seat.
    pub seat: u8,
    /// What failed.
    pub what: String,
}

/// How the kit gets `chars` for the store as it stands: a `derived` buffer
/// of the kit's own and a function that rebuilds `chars` into it from
/// nothing. A full rebuild, because a permutation writes the store without
/// events, so an incremental pull would find nothing stale.
pub struct Chars<'c, G: ?Sized, D: ?Sized> {
    /// The kit's `derived` buffer (not the game's).
    pub d: &'c mut D,
    /// Rebuilds `chars` for the store into the buffer; false when it cannot
    /// (the encodes then read no derived numbers).
    pub pull: &'c mut dyn FnMut(&G, &mut D) -> bool,
}

fn pull<G: ?Sized, D: ?Sized>(g: &G, c: &mut Option<&mut Chars<'_, G, D>>) -> bool {
    c.as_mut().is_some_and(|c| (c.pull)(g, &mut *c.d))
}

fn derived<'x, G: ?Sized, D: ?Sized>(
    c: &'x Option<&mut Chars<'_, G, D>>,
    ok: bool,
) -> Option<&'x D> {
    c.as_ref().filter(|_| ok).map(|c| &*c.d)
}

/// One encode's output: counts, every state cell of the schema, options.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Snap {
    rows: Vec<u16>,
    cells: Vec<i32>,
    options: Vec<i32>,
}

/// Either kind of encoder, for the shared checks.
#[derive(Clone, Copy)]
enum Enc<'e> {
    Seat(&'e dyn SeatEncoder),
    Hidden(&'e dyn HiddenEncoder),
}

type Ran = (
    Result<(), EncodeError>,
    Option<Result<usize, EncodeError>>,
    u32,
);

impl Enc<'_> {
    fn schema(&self) -> &Schema {
        match self {
            Enc::Seat(e) => e.schema(),
            Enc::Hidden(e) => e.schema(),
        }
    }

    /// One state encode and, with `p`, one option encode of seat `seat`'s
    /// input, armed: an allocation is reported, not panicked.
    fn run<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
        &self,
        g: &mut G,
        d: Option<&D>,
        seat: u8,
        p: Option<&Pending<'_>>,
        out: &mut Out<'_>,
        opts: &mut [i32],
    ) -> Ran {
        let b = Board::new(g, d.map(Buffer::view));
        let armed = gx_alloc::check::arm();
        let (st, op) = match self {
            Enc::Seat(e) => {
                let v = SeatView::new(b, seat);
                (e.encode(&v, out), p.map(|p| e.encode_options(&v, p, opts)))
            }
            Enc::Hidden(e) => (
                e.encode(&b, seat, out),
                p.map(|p| e.encode_options(&b, p, opts)),
            ),
        };
        (st, op, armed.disarm())
    }
}

struct Ctx<'k> {
    name: &'static str,
    seat: u8,
    s: &'k Schema,
}

impl Ctx<'_> {
    fn fail(&self, what: String) -> Failure {
        Failure {
            encoder: self.name,
            seat: self.seat,
            what,
        }
    }
}

/// Caller-side buffers of one encode: cells and options with [`TAIL`]
/// cells past the schema, row counts.
struct Bufs {
    cells: Vec<i32>,
    rows: Vec<u16>,
    opts: Vec<i32>,
    fill: i32,
}

impl Bufs {
    fn new(s: &Schema, n_opts: usize, fill: i32, rows: u16) -> Self {
        Bufs {
            cells: vec![fill; s.cells() + TAIL],
            rows: vec![rows; s.blocks.len()],
            opts: vec![fill; s.option_cells(n_opts) + TAIL],
            fill,
        }
    }
}

/// Checks the counts of an encode and that every cell past them is 0.
fn check_blocks(cx: &Ctx<'_>, b: &Bufs) -> Result<(), Failure> {
    let s = cx.s;
    for (i, (blk, &used)) in s.blocks.iter().zip(&b.rows).enumerate() {
        let used = usize::from(used);
        let ok = match blk.rows {
            Rows::Fixed(k) => used == usize::from(k),
            Rows::Max(k) => used <= usize::from(k),
        };
        if !ok {
            return Err(cx.fail(format!(
                "block {} wrote {used} rows, bound {:?}",
                blk.name, blk.rows
            )));
        }
        let at = s.offset(i) + used * usize::from(blk.width);
        let end = s.offset(i) + blk.cells();
        if b.cells
            .get(at..end)
            .is_none_or(|t| t.iter().any(|&c| c != 0))
        {
            return Err(cx.fail(format!(
                "block {}: a cell past its {used} rows is not 0",
                blk.name
            )));
        }
    }
    if b.cells
        .get(s.cells()..)
        .is_none_or(|t| t.iter().any(|&c| c != b.fill))
    {
        return Err(cx.fail("a write past the schema's cells".into()));
    }
    Ok(())
}

/// Encodes seat `cx.seat`'s input into `b`, checks it, and returns the
/// output.
fn encode_into<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    e: Enc<'_>,
    cx: &Ctx<'_>,
    g: &mut G,
    d: Option<&D>,
    p: Option<&Pending<'_>>,
    b: &mut Bufs,
) -> Result<Snap, Failure> {
    let n_opts = p.map_or(0, |p| p.codes.len());
    let (st, op, allocs) = e.run(
        g,
        d,
        cx.seat,
        p,
        &mut Out {
            cells: &mut b.cells,
            rows: &mut b.rows,
        },
        &mut b.opts,
    );
    if allocs != 0 {
        return Err(cx.fail(format!("{allocs} allocation(s) inside an encode")));
    }
    st.map_err(|err| cx.fail(format!("state encode refused: {err:?}")))?;
    check_blocks(cx, b)?;
    let mut snap = Snap {
        rows: b.rows.clone(),
        cells: b.cells.get(..cx.s.cells()).unwrap_or_default().to_vec(),
        options: Vec::new(),
    };
    if let Some(r) = op {
        let n = r.map_err(|err| cx.fail(format!("option encode refused: {err:?}")))?;
        if n != n_opts {
            return Err(cx.fail(format!("{n} option rows for {n_opts} legal actions")));
        }
        let used = cx.s.option_cells(n);
        if b.opts
            .get(used..)
            .is_none_or(|t| t.iter().any(|&c| c != b.fill))
        {
            return Err(cx.fail("an option write past its rows".into()));
        }
        snap.options = b.opts.get(..used).unwrap_or_default().to_vec();
    }
    Ok(snap)
}

/// Fresh, two garbage-filled and the carried buffer: one output.
fn encode_all_ways<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    e: Enc<'_>,
    cx: &Ctx<'_>,
    g: &mut G,
    d: Option<&D>,
    p: Option<&Pending<'_>>,
    carried: &mut Bufs,
) -> Result<Snap, Failure> {
    let n = p.map_or(0, |p| p.codes.len());
    let a = encode_into(e, cx, g, d, p, &mut Bufs::new(cx.s, n, 0, 0))?;
    for fill in FILL {
        let b = encode_into(e, cx, g, d, p, &mut Bufs::new(cx.s, n, fill, u16::MAX))?;
        if b != a {
            return Err(cx.fail(format!(
                "an encode into a buffer filled with {fill:#x} differs from a fresh one"
            )));
        }
    }
    carried.opts = vec![carried.fill; cx.s.option_cells(n) + TAIL];
    if encode_into(e, cx, g, d, p, carried)? != a {
        return Err(cx.fail(
            "an encode into a buffer reused from another view differs from a fresh one".into(),
        ));
    }
    Ok(a)
}

/// The too-small refusals: cells, row counts and options one short.
fn too_small<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    e: Enc<'_>,
    cx: &Ctx<'_>,
    g: &mut G,
    d: Option<&D>,
    p: Option<&Pending<'_>>,
) -> Result<(), Failure> {
    let s = cx.s;
    let nb = s.blocks.len();
    let mut big_rows = vec![0u16; nb];
    let mut big_cells = vec![0i32; s.cells()];
    let mut short_cells = vec![0i32; s.cells().saturating_sub(1)];
    let mut short_rows = vec![0u16; nb.saturating_sub(1)];
    let mut none: [i32; 0] = [];
    let mut out = Out {
        cells: &mut short_cells,
        rows: &mut big_rows,
    };
    let (st, _, _) = e.run(g, d, cx.seat, None, &mut out, &mut none);
    if !matches!(st, Err(EncodeError::CellsTooSmall { .. })) {
        return Err(cx.fail(format!("cells one short gave {st:?}")));
    }
    if nb > 0 {
        let mut out = Out {
            cells: &mut big_cells,
            rows: &mut short_rows,
        };
        let (st, _, _) = e.run(g, d, cx.seat, None, &mut out, &mut none);
        if !matches!(st, Err(EncodeError::RowsTooSmall { .. })) {
            return Err(cx.fail(format!("row counts one short gave {st:?}")));
        }
    }
    if let Some(p) = p.filter(|p| !p.codes.is_empty()) {
        let mut short = vec![0i32; s.option_cells(p.codes.len()).saturating_sub(1)];
        let mut out = Out {
            cells: &mut big_cells,
            rows: &mut big_rows,
        };
        let (_, op, _) = e.run(g, d, cx.seat, Some(p), &mut out, &mut short);
        if !matches!(op, Some(Err(EncodeError::CellsTooSmall { .. }))) {
            return Err(cx.fail(format!("option cells one short gave {op:?}")));
        }
    }
    Ok(())
}

/// A seat that does not answer `p` is refused its options, and nothing is
/// written.
fn refused<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    e: Enc<'_>,
    cx: &Ctx<'_>,
    g: &mut G,
    d: Option<&D>,
    p: &Pending<'_>,
) -> Result<(), Failure> {
    let mut b = Bufs::new(cx.s, p.codes.len(), FILL[0], 0);
    let mut out = Out {
        cells: &mut b.cells,
        rows: &mut b.rows,
    };
    let (_, op, _) = e.run(g, d, cx.seat, Some(p), &mut out, &mut b.opts);
    let want = EncodeError::NotAnswerer {
        answerer: p.answerer,
        seat: cx.seat,
    };
    if op != Some(Err(want)) {
        return Err(cx.fail(format!(
            "seat {}'s decision encoded for seat {}: {op:?}",
            p.answerer, cx.seat
        )));
    }
    if b.opts.iter().any(|&c| c != FILL[0]) {
        return Err(cx.fail("a refused option encode wrote a row".into()));
    }
    Ok(())
}

/// The slots seat `viewer` lists, in its list order, by the kit's own walk
/// (22: battlefield, stack, exile, command, each graveyard from the viewer
/// on, its own hand).
fn listed_slots<G: EmitStore + ?Sized>(g: &mut G, viewer: u8) -> Vec<u16> {
    let r = g.regions();
    let n = r.n;
    let k = seats_in(r.seat_fields[0], n);
    let mut zs = vec![
        zone::battlefield(n),
        zone::stack(n),
        zone::exile(n),
        zone::command(n),
    ];
    zs.extend((0..k).map(|i| zone::graveyard((usize::from(viewer) + i) % k)));
    zs.push(zone::hand(usize::from(viewer)));
    zs.iter()
        .flat_map(|&z| zone::segment(r.order, r.zones, r.index, z).iter().copied())
        .collect()
}

/// What `want` (an engine reference) is as the viewer names it.
fn expect(r: Option<Ref>, list: &[u16], viewer: u8, k: usize) -> Named {
    match r {
        None => Named::None,
        Some(Ref::Seat(s)) => {
            Named::Seat(((usize::from(s) + k - usize::from(viewer) % k) % k) as u8)
        }
        Some(Ref::Object(slot)) => list
            .iter()
            .position(|&x| x == slot)
            .map_or(Named::Unlisted, |i| Named::Object(i as u16)),
    }
}

/// The subject and target code `c` names, read by the engine's decoder;
/// `CHOOSE` by operand `op`.
fn refs_of(c: u32, op: Operand, k: usize) -> (Option<Ref>, Option<Ref>) {
    match operand::decode(c) {
        Action::PlayLand { slot, .. }
        | Action::Cast { slot, .. }
        | Action::Mana { slot, .. }
        | Action::Activate { slot, .. }
        | Action::Block { slot, .. } => (Some(Ref::Object(slot)), None),
        Action::Attack { slot, target } => (Some(Ref::Object(slot)), Some(target)),
        Action::Choose { n } => match op {
            Operand::Target => (None, Some(operand::target(n))),
            Operand::Object { base } => (n.checked_sub(base).map(|s| Ref::Object(s as u16)), None),
            Operand::Seat if (n as usize) < k => (Some(Ref::Seat(n as u8)), None),
            _ => (None, None),
        },
        _ => (None, None),
    }
}

/// The answering seat's view decodes every action of `p` to what its code
/// names: an object's list position is its slot's place in the kit's own
/// list (or `Unlisted`), a seat is relative, and an object choice names an
/// object the chooser lists.
fn decodes<G: EmitStore + ?Sized>(
    cx: &Ctx<'_>,
    g: &mut G,
    p: &Pending<'_>,
    rep: &mut Report,
) -> Result<(), Failure> {
    let list = listed_slots(g, cx.seat);
    let k = seats_of(g);
    let v = SeatView::new(Board::new(g, None), cx.seat);
    let o = v
        .options(p)
        .map_err(|err| cx.fail(format!("the answering seat was refused: {err:?}")))?;
    let op = o.operand();
    for (&c, a) in p.codes.iter().zip(o.iter()) {
        let (subject, target) = refs_of(c, op, k);
        let want = (
            expect(subject, &list, cx.seat, k),
            expect(target, &list, cx.seat, k),
        );
        if (a.subject, a.target) != want {
            return Err(cx.fail(format!(
                "action {c:#x} ({op:?}) decoded to {a:?}, the code names {want:?}"
            )));
        }
        if matches!(op, Operand::Object { .. }) && !matches!(a.subject, Named::Object(_)) {
            return Err(cx.fail(format!(
                "object choice {c:#x} ({op:?}) names no listed object"
            )));
        }
        let choice = matches!(operand::decode(c), Action::Choose { .. });
        if choice && op != Operand::Number && a.value >= 0 {
            return Err(cx.fail(format!(
                "choice {c:#x} ({op:?}) left the view as the number {}",
                a.value
            )));
        }
    }
    rep.actions += p.codes.len() as u32;
    if let Some(t) = rep.topics.get_mut(p.topic as usize) {
        *t += 1;
    }
    Ok(())
}

/// A small deterministic generator (xorshift64*): the kit's permutations
/// are the same on every run.
struct Gen(u64);

impl Gen {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// What [`permute`] changed, to put back with [`restore`].
pub struct Undo {
    slots: Vec<(usize, Slot)>,
    order: Vec<(usize, u16)>,
    /// Hidden cards whose identity moved.
    pub moved: u32,
    /// Of those, cards in a zone the viewer lists.
    pub listed_moved: u32,
}

/// The identity fields a shuffle permutes as one unit (D20): card, face,
/// copiable values, commander marker, subgame origin.
fn swap_identity(slots: &mut [Slot], a: usize, b: usize) {
    let (Some(&x), Some(&y)) = (slots.get(a), slots.get(b)) else {
        return;
    };
    for (to, from) in [(a, y), (b, x)] {
        if let Some(s) = slots.get_mut(to) {
            s.card = from.card;
            s.face = from.face;
            s.base = from.base;
            s.cmdr = from.cmdr;
            s.origin = from.origin;
        }
    }
}

fn seats_in(k: u8, n: usize) -> usize {
    match usize::from(k) {
        0 => n,
        k => k.min(n),
    }
}

fn seats_of<G: EmitStore + ?Sized>(g: &mut G) -> usize {
    let r = g.regions();
    seats_in(r.seat_fields[0], r.n)
}

/// Shuffles, in place, the order of the cards hidden from `viewer` within
/// every hand and library.
fn shuffle_order<G: EmitStore + ?Sized>(g: &mut G, viewer: u8, rng: &mut Gen, undo: &mut Undo) {
    let r = g.regions();
    let n = r.n;
    for t in 0..seats_in(r.seat_fields[0], n) {
        for z in [zone::library(t), zone::hand(t)] {
            let Some(h) = zone::header_of(r.index, z).and_then(|h| r.zones.get(h)) else {
                continue;
            };
            let (start, len) = (usize::from(h.start), usize::from(h.len));
            let pos: Vec<usize> = (start..start + len)
                .filter(|&i| {
                    r.order
                        .get(i)
                        .and_then(|&s| r.slots.get(usize::from(s)))
                        .is_some_and(|s| seat_view::hidden(s, viewer, n))
                })
                .collect();
            undo.order
                .extend(pos.iter().filter_map(|&i| Some((i, *r.order.get(i)?))));
            for k in (1..pos.len()).rev() {
                let j = rng.below(k + 1);
                if let (Some(&a), Some(&b)) = (pos.get(k), pos.get(j)) {
                    r.order.swap(a, b);
                }
            }
        }
    }
}

/// Permutes, in place, every card hidden from seat `viewer`: per owner, the
/// identities of all its cards the viewer does not know, in any zone
/// (another seat's hand and library, the viewer's own library, a face-down
/// object on the battlefield or in exile), are shuffled among their slots,
/// and the hidden order within each hand and library is shuffled. Known
/// cards keep their place; zone sizes, owners, controllers, status, counters
/// and every known object are unchanged.
pub fn permute<G: EmitStore + ?Sized>(g: &mut G, viewer: u8, seed: u64) -> Undo {
    let mut rng = Gen(seed | 1);
    let mut undo = Undo {
        slots: Vec::new(),
        order: Vec::new(),
        moved: 0,
        listed_moved: 0,
    };
    shuffle_order(g, viewer, &mut rng, &mut undo);
    let r = g.regions();
    let n = r.n;
    for t in 0..seats_in(r.seat_fields[0], n) {
        let hidden: Vec<usize> = (0..r.slots.len())
            .filter(|&i| {
                r.slots
                    .get(i)
                    .is_some_and(|s| usize::from(s.owner()) == t && seat_view::hidden(s, viewer, n))
            })
            .collect();
        let before: Vec<Slot> = hidden
            .iter()
            .filter_map(|&s| r.slots.get(s).copied())
            .collect();
        undo.slots
            .extend(hidden.iter().copied().zip(before.iter().copied()));
        for k in (1..hidden.len()).rev() {
            let j = rng.below(k + 1);
            if let (Some(&a), Some(&b)) = (hidden.get(k), hidden.get(j)) {
                swap_identity(r.slots, a, b);
            }
        }
        for (&s, b) in hidden.iter().zip(&before) {
            let Some(now) = r.slots.get(s) else { continue };
            if now.card != b.card {
                undo.moved += 1;
                let listed = !matches!(zone::kind(now.zone, n), ZoneKind::Library | ZoneKind::Hand);
                undo.listed_moved += u32::from(listed);
            }
        }
    }
    undo
}

/// Puts back what [`permute`] changed.
pub fn restore<G: EmitStore + ?Sized>(g: &mut G, u: &Undo) {
    let r = g.regions();
    for &(i, s) in &u.slots {
        if let Some(x) = r.slots.get_mut(i) {
            *x = s;
        }
    }
    for &(i, o) in &u.order {
        if let Some(x) = r.order.get_mut(i) {
            *x = o;
        }
    }
}

/// Fails unless this test binary installed the checking allocator: one
/// allocation on an armed thread must be counted.
fn allocator_installed(name: &'static str) -> Result<(), Failure> {
    let armed = gx_alloc::check::arm();
    let probe = core::hint::black_box(std::boxed::Box::new(0u64));
    drop(probe);
    match armed.disarm() {
        1 => Ok(()),
        k => Err(Failure {
            encoder: name,
            seat: 0,
            what: format!(
                "the checking allocator counted {k} for one allocation: install it (gx_alloc::install!())"
            ),
        }),
    }
}

fn check_all<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    e: Enc<'_>,
    g: &mut G,
    mut chars: Option<&mut Chars<'_, G, D>>,
    p: Option<&Pending<'_>>,
    seed: u64,
) -> Result<Report, Failure> {
    let s = *e.schema();
    allocator_installed(s.name)?;
    let mut rep = Report::default();
    // Starts fresh (all zero): from then on it holds the last seat's output.
    let mut carried = Bufs::new(&s, 0, 0, 0);
    for seat in 0..seats_of(g) as u8 {
        let cx = Ctx {
            name: s.name,
            seat,
            s: &s,
        };
        let ok = pull(&*g, &mut chars);
        let mine = p.filter(|p| p.answerer == seat);
        let a = encode_all_ways(e, &cx, g, derived(&chars, ok), mine, &mut carried)?;
        too_small(e, &cx, g, derived(&chars, ok), mine)?;
        match (e, p) {
            (Enc::Seat(_), Some(p)) if p.answerer == seat => decodes(&cx, g, p, &mut rep)?,
            (Enc::Seat(_), Some(p)) => {
                refused(e, &cx, g, derived(&chars, ok), p)?;
                rep.refusals += 1;
            }
            _ => {}
        }
        rep.views += 1;
        rep.option_lists += u32::from(mine.is_some());
        let mut changed = false;
        for k in 0..PERMUTATIONS {
            let seed = seed ^ (u64::from(seat) << 40) ^ (k + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let u = permute(g, seat, seed);
            let ok = pull(&*g, &mut chars);
            let mut b = Bufs::new(&s, mine.map_or(0, |p| p.codes.len()), 0, 0);
            let c = encode_into(e, &cx, g, derived(&chars, ok), mine, &mut b);
            restore(g, &u);
            let c = c?;
            rep.permutations += 1;
            rep.cards_moved += u.moved;
            rep.listed_moved += u.listed_moved;
            if c != a {
                if let Enc::Seat(_) = e {
                    return Err(cx.fail(format!(
                        "output changed when {} hidden cards ({} in listed zones) were permuted",
                        u.moved, u.listed_moved
                    )));
                }
                changed = true;
            }
        }
        rep.hidden_changed += u32::from(changed);
    }
    Ok(rep)
}

/// Runs the kit over seat encoder `e` on store `g` stopped at a decision:
/// every seat's view, options for the answering seat of `p` (the others
/// must be refused). `chars` rebuilds `chars` for the store as the kit
/// leaves it, or `None` (no derived numbers). `seed` picks the
/// permutations. The store is unchanged afterwards.
pub fn check_seat<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    e: &dyn SeatEncoder,
    g: &mut G,
    chars: Option<&mut Chars<'_, G, D>>,
    p: Option<&Pending<'_>>,
    seed: u64,
) -> Result<Report, Failure> {
    check_all(Enc::Seat(e), g, chars, p, seed)
}

/// [`check_seat`] for a hidden encoder: no refusal or decode check, and
/// [`Report::hidden_changed`] counts the views the permutation changed.
pub fn check_hidden<G: EmitStore + ?Sized, D: Buffer + ?Sized>(
    e: &dyn HiddenEncoder,
    g: &mut G,
    chars: Option<&mut Chars<'_, G, D>>,
    p: Option<&Pending<'_>>,
    seed: u64,
) -> Result<Report, Failure> {
    check_all(Enc::Hidden(e), g, chars, p, seed)
}

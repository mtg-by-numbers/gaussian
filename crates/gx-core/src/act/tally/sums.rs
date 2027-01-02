//! `gx-core::act::tally::sums`: the watches of the damage one object was dealt or dealt (CR 120.4,
//! 120.10).
//!
//! - `edge::DEALT_TO`: the points are kept on the permanent, one `marks::link::DAMAGE_SUM` row for
//!   each player who controlled a source ([`write`]), so that they are found when it is gone (CR
//!   608.2h) and a new object starts with none (CR 400.7). `exec::tally` reads them.
//! - `edge::DEALT_BY`, `edge::COMBAT_DEALT_BY`: the same rows, kept on the source that dealt the damage.
//! - `edge::NONCOMBAT_DEALT_BY`: a count of the player who controlled the source, in points.
//! - `edge::EXCESS_DEALT`: a count of the player who controlled the permanent ([`excess`]).
//!
//! The rows are of damage dealt, so what was prevented or dealt elsewhere is not in them (CR 120.6,
//! 615.1, 614.9), and damage dealt as counters is (CR 120.3d). A program without such a watch keeps
//! no row; one with other watches tests its list for each damage row.

use gx_prog::filter::{self as pf, FilterCx};
use gx_prog::spell::tally::{MAX_SUMS, WATCH_FROM, Watch, damage_sum, damage_sum_parts, sum_of};
use gx_state::event::emit::LINK_BY_VALUE;
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

use super::{ActError, MAX_ROWS, Pre, edge, watch_hits};
use crate::control::cast::paid_object;
use crate::control::combat::ty;
use crate::marks::{link, used_rows};
use crate::replace::ReplError;

const _: () = {
    let (first, last) = gx_state::event::emit::DAMAGE_SUM_LINKS;
    assert!(first == link::DAMAGE_SUM && last as usize + 1 == first as usize + MAX_SUMS);
};

/// The damage rows of a batch that a sum counts.
pub(in crate::act) struct Rows {
    /// The sums kept on the source of the damage, a bit each; the others are kept on what was dealt it.
    by_source: u8,
    /// For each batch row, zero for one that no sum counts: the controller of the source in bits 0 to
    /// 2, the sums it counts in above them.
    of: [u8; MAX_ROWS],
}

const SEAT_BITS: u32 = 3;
const _: () = assert!(MAX_SUMS + SEAT_BITS as usize <= u8::BITS as usize);

impl Rows {
    /// For the sums among `watches`, no row counted yet.
    fn new(watches: &[Watch]) -> Self {
        let by_source = (0..watches.len() as u16)
            .zip(watches)
            .filter(|(_, w)| w.edge != edge::DEALT_TO)
            .filter_map(|(k, _)| sum_of(watches, WATCH_FROM + k))
            .fold(0, |m, sum| m | 1 << sum);
        Self {
            by_source,
            of: [0; MAX_ROWS],
        }
    }

    /// Each row of the damage `ev` with a sum `k` that counts it: the row's index, the object the
    /// points are kept on, the mark and the seat.
    fn kept<'a>(&'a self, rows: &'a [Event]) -> impl Iterator<Item = (usize, u32, u16, u8)> + 'a {
        rows.iter()
            .zip(&self.of)
            .enumerate()
            .flat_map(move |(i, (ev, &v))| {
                sums(v).map(move |k| {
                    let own = self.by_source & (1 << k) != 0;
                    (
                        i,
                        if own { ev.a } else { ev.b },
                        link::DAMAGE_SUM + k,
                        seat(v),
                    )
                })
            })
    }
}

/// The seat a value of [`Rows`] names.
const fn seat(v: u8) -> u8 {
    v & ((1 << SEAT_BITS) - 1)
}

/// The sums a value of [`Rows`] names.
fn sums(v: u8) -> impl Iterator<Item = u16> {
    (0..MAX_SUMS as u16).filter(move |k| (v >> SEAT_BITS) & (1 << k) != 0)
}

/// [`note`] of the `DamageDealt` row `ev`, for a program that watches something.
#[inline]
pub(super) fn damage<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (i, ev): (usize, &Event),
    pulled: &mut bool,
    pre: &mut Pre<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    if pcx.prog.history_watches().is_empty() {
        return Ok(());
    }
    note(g, d, pcx, (i, ev), pulled, pre)
}

/// What the watches count of row `i`, a `LinkSet`: excess damage ([`excess`]) or an attack.
pub(super) fn link_set<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (rows, i): (&[Event], usize),
    pulled: &mut bool,
    pre: &mut Pre<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    match rows.get(i) {
        Some(ev) if ev.b as u16 == link::EXCESS_DAMAGE => excess(g, d, pcx, (rows, i), pulled, pre),
        Some(ev) => super::attacked::mark(g, d, pcx, (i, ev), pulled, pre),
        None => Ok(()),
    }
}

/// Whether a sum of `e` counts the damage `ev`, dealt to `to_player` or to a permanent.
fn counts(e: u8, ev: &Event, to_player: bool) -> bool {
    match e {
        edge::DEALT_TO => !to_player,
        edge::DEALT_BY => true,
        edge::NONCOMBAT_DEALT_BY => ev.flags() & super::COMBAT_FLAG == 0,
        edge::COMBAT_DEALT_BY_PLAYER => ev.flags() & super::COMBAT_FLAG != 0 && to_player,
        // Engine point (CR 510.2): combat damage to a permanent, which is none to a player.
        edge::COMBAT_DEALT_BY => {
            let any = gx_state::mutant::on("source-sum-of-combat-damage-to-a-permanent");
            ev.flags() & super::COMBAT_FLAG != 0 && (to_player || any)
        }
        _ => false,
    }
}

/// Notes the sums that count the `DamageDealt` row `ev`, batch row `i`: those
/// whose filter its source passes, as it is now or last existed (CR 608.2h).
#[cold]
#[inline(never)]
fn note<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (i, ev): (usize, &Event),
    pulled: &mut bool,
    pre: &mut Pre<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let watches = pcx.prog.history_watches();
    let to_player = ev.b < crate::exec::SEAT_LIMIT;
    if !watches.iter().any(|w| counts(w.edge, ev, to_player)) {
        return Ok(());
    }
    pull(g, d, pcx, pulled)?;
    if !to_player && !takes_damage(g, d, ev.b) {
        return Ok(());
    }
    let si = super::super::lki::here(g, None, ev.a);
    let live = si.and_then(|si| chars::get(&d.view(), si));
    let Some(e) = live.or_else(|| super::super::held_lki(g, None, ev.a)) else {
        return Ok(());
    };
    let slot = si.and_then(|si| g.regions().slots.get(si));
    let cx = FilterCx {
        controller: e.controller(),
        ..FilterCx::EMPTY
    };
    // Engine point: the source is not asked about.
    let any = gx_state::mutant::on("damage-sum-counts-any-source");
    let mut hits = 0u8;
    for (k, w) in watches.iter().enumerate() {
        let sum = sum_of(watches, WATCH_FROM + k as u16);
        if !counts(w.edge, ev, to_player) {
            continue;
        }
        let source = if w.edge == edge::DEALT_TO { ev.b } else { ev.a };
        let cx = FilterCx { source, ..cx };
        let mut cand = chars::candidate(pcx.prog, &e, ev.a, &w.filter, slot);
        chars::fill_face(&mut cand, &w.filter, (&[][..], pcx.prog), slot, &e);
        if !any && !pf::test(&w.filter, &cand, &cx) {
            continue;
        }
        match sum {
            Some(sum) => hits |= 1 << sum,
            None => pre.watched_points(dealer(&e, ev), k, ev.c().min(u32::from(u16::MAX)) as u16),
        }
    }
    if hits != 0
        && let Some(v) = pre
            .sums
            .get_or_insert_with(|| Rows::new(watches))
            .of
            .get_mut(i)
    {
        *v = hits << SEAT_BITS | seat(e.controller());
        pre.any = true;
    }
    Ok(())
}

/// The player for whom the damage `ev` of the source `e` counts: its controller (CR 109.5).
fn dealer(e: &gx_state::store::d06_layers::ChEntry, ev: &Event) -> u8 {
    // Engine point (CR 120.4, wrong): a player who is dealt the damage.
    if gx_state::mutant::on("damage-dealt-counts-for-the-damaged") && ev.b < crate::exec::SEAT_LIMIT
    {
        return ev.b as u8;
    }
    e.controller()
}

fn pull<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    pulled: &mut bool,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    if !*pulled {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        *pulled = true;
    }
    Ok(())
}

/// Whether `to` is a permanent that damage can be dealt to (CR 120.1a, 702.26b).
fn takes_damage<G: EmitStore + Source>(g: &mut G, d: &G::Derived, to: u32) -> bool
where
    G::Derived: Buffer,
{
    let r = g.regions();
    let bf = zone::battlefield(r.n);
    let Some(si) = gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(to)) else {
        return false;
    };
    let there = |s: &gx_state::store::d01_store_identity_zones::Slot| {
        s.zone == bf && s.status & zone::status::PHASED_OUT == 0
    };
    r.slots.get(usize::from(si)).is_some_and(there)
        && chars::get(&d.view(), usize::from(si))
            .is_some_and(|e| chars::types(&e) & (ty::CREATURE | ty::PLANESWALKER | ty::BATTLE) != 0)
}

/// The row that keeps on `to` what `by`'s sources dealt under `mark`, with its points.
fn kept<G: EmitStore + ?Sized>(g: &mut G, to: u32, mark: u16, by: u8) -> Option<(usize, u16)> {
    let r = g.regions();
    used_rows(r.links_free, r.links.len()).find_map(|i| {
        let l = r.links.get(i).filter(|l| l.owner == to && l.link == mark)?;
        let (s, points) = damage_sum_parts(l.value);
        (s == by).then_some((i, points))
    })
}

/// Whether the link pool holds the rows the batch adds to the sums, asked before anything is written. The
/// other link rows of the batch are not counted here: with room for the sums alone, `emit` stops the game as
/// `Links` in the middle of the batch. Either way it is a counted capacity stall, never damage that a sum leaves out.
pub(super) fn fits<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
    t: &Rows,
) -> Result<(), ActError> {
    let mut n = 0;
    for (i, to, mark, by) in t.kept(rows) {
        let first = !t
            .kept(rows)
            .take_while(|x| x.0 < i)
            .any(|x| (x.1, x.2, x.3) == (to, mark, by));
        n += usize::from(first && kept(g, to, mark, by).is_none());
    }
    if n == 0 || paid_object::room(&g.regions(), n) {
        return Ok(());
    }
    Err(ReplError::Staging.into())
}

/// Adds the noted rows to the sums, for which [`fits`] has made sure of the room.
pub(super) fn write<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    rows: &[Event],
    batch: u16,
    t: &Rows,
    k: &mut usize,
) -> Result<(), ActError> {
    for (i, to, mark, by) in t.kept(rows) {
        let Some(points) = rows.get(i).map(Event::c) else {
            continue;
        };
        let had = kept(g, to, mark, by);
        // Engine point: the last damage takes the place of what was dealt before.
        let before = had
            .filter(|_| !gx_state::mutant::on("damage-sum-keeps-the-last"))
            .map_or(0, |(_, n)| u32::from(n));
        let clear = had.map(|(row, _)| Event::new(K::LinkClear, batch).with_c(row as u32));
        let value = damage_sum(by, before.saturating_add(points));
        let set = Event::new(K::LinkSet, batch)
            .with_a(to)
            .with_b(u32::from(mark) | u32::from(value) << 16)
            .with_cause(LINK_BY_VALUE);
        for ev in clear.into_iter().chain([set]) {
            emit::<J, L, G>(g, d, log, &ev, &[]).map_err(|err| ActError::Emit {
                row: *k as u16,
                err,
            })?;
            *k += 1;
        }
    }
    Ok(())
}

/// Counts the excess damage the batch deals the permanent of row `i`, a `LinkSet` of
/// `EXCESS_DAMAGE` (`crate::replace::excess`), once for the player who controls it (CR 120.10).
#[cold]
#[inline(never)]
fn excess<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (rows, i): (&[Event], usize),
    pulled: &mut bool,
    pre: &mut Pre<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let watches = pcx.prog.history_watches();
    let Some(ev) = rows.get(i) else {
        return Ok(());
    };
    // Each source of the batch that adds to the excess stages a row; the first one counts.
    let same = |r: &Event| r.kind == ev.kind && r.a == ev.a && r.b as u16 == ev.b as u16;
    if watches.iter().all(|w| w.edge != edge::EXCESS_DEALT) || rows.iter().take(i).any(same) {
        return Ok(());
    }
    pull(g, d, pcx, pulled)?;
    let Some(si) = super::super::lki::here(g, None, ev.a) else {
        return Ok(());
    };
    let Some(e) = chars::get(&d.view(), si) else {
        return Ok(());
    };
    let slot = g.regions().slots.get(si);
    // Engine point (CR 109.4): counted for the next player, not for its controller.
    let wrong = gx_state::mutant::on("excess-watch-of-the-next-player");
    let by = match wrong {
        true => (e.controller() + 1) % super::SEATS as u8,
        false => e.controller(),
    };
    let what = edge::EXCESS_DEALT;
    watch_hits(pcx.prog, watches, what, (&e, ev.a, slot), by, |k| {
        pre.watched(by, k);
    });
    Ok(())
}

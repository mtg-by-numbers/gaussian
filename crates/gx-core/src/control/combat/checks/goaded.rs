//! `gx-core::control::combat::checks::goaded`: who goads a creature (CR 701.15b), the
//! one reader of it. A declaration asks for its requirements ([`goads`]); a trigger's
//! filter asks whether there is any ([`fill_goaded`]).
//!
//! Nothing stores that a creature is goaded. It is the effect records a goad made, each
//! ending at its goader's turn (CR 701.15a), and the [`Kind::GoadedBySource`] checks of
//! the permanents that say "is goaded". The goader of a check is the controller of its
//! source now, so control of an Aura or Equipment moves it and the goad ends with it.
//!
//! Design: [10-combat.md](../../../../../../docs/hld/10-combat.md) ("Checks").

use gx_prog::combat::Kind;
use gx_prog::filter::{self as pf, Filter, FilterCx};
use gx_state::event::emit::{Regions, ce_scope, dur};
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d11_copy_faces::Patch;
use gx_state::store::{self, ObjRef};
use gx_state::zone;
use gx_view::ce::part::{Op, Part, Rel};
use gx_view::chars;
use gx_view::derive::{Program, View};

use super::{Active, in_scope, passes_in, source_rows};
use crate::control::combat::require::{GOAD, in_set};

/// Seats a goad can name.
const SEATS: usize = 8;

/// The goads one creature has.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::control::combat) struct Goads {
    /// Goads held, per goading seat.
    pub(in crate::control::combat) seats: [u8; SEATS],
    /// Goads held in all.
    pub(in crate::control::combat) total: u8,
}

impl Goads {
    /// Counts `n` goads by `seat`.
    fn add(&mut self, seat: u8, n: u8) {
        if let Some(c) = self.seats.get_mut(usize::from(seat)) {
            *c = c.saturating_add(n);
            self.total = self.total.saturating_add(n);
        }
    }

    fn by(&self, seat: u8) -> u8 {
        self.seats.get(usize::from(seat)).copied().unwrap_or(0)
    }
}

impl Active {
    /// Whether some active check is a [`Kind::GoadedBySource`].
    #[inline]
    pub(in crate::control::combat) const fn goaded(&self) -> bool {
        self.goaded
    }
}

/// Who goads `obj`, a creature `who` controls: one goad for each goading player, however
/// many effects or statics of theirs do (CR 701.15c, 701.15d). `statics` is false when
/// the caller knows that no permanent says "is goaded".
pub(in crate::control::combat) fn goads<B: ?Sized>(
    r: &Regions<'_, B>,
    (v, prog, patches): (&View<'_>, &dyn Program, &[Patch]),
    (obj, who): (ObjRef, u8),
    statics: bool,
) -> Goads {
    let mut p = Goads::default();
    let (me, slot) = (obj.to_u32(), usize::from(obj.slot));
    for (k, rec) in r.ce.iter().enumerate() {
        let free = r
            .ce_free
            .get(k / 32)
            .is_some_and(|w| w & (1 << (k % 32)) != 0);
        let live = rec.scope == ce_scope::NONE;
        if free
            || dur::asleep(rec.dur_kind)
            || (rec.scope != me && !live && !in_set(r.locked, rec.scope, slot))
        {
            continue;
        }
        // Engine point (CR 701.15b, 508.1d): the wrong engine reads a goad only off a record of
        // one object, so a creature goaded as one of several may attack its goader.
        if rec.scope != me && gx_state::mutant::on("set-goad-forgets-the-goader") {
            continue;
        }
        let goad = prog
            .part(rec.routine, rec.part)
            .filter(|x| x.op == Op::Rule && x.p == GOAD)
            .is_some_and(|x| !live || live_goad(r, (v, prog), (rec, &x), (obj, who)));
        // Engine points: wrong, only the first goader counts (CR 701.15c), or
        // a goader's repeat goad counts again (CR 701.15d).
        if goad
            && !(gx_state::mutant::on("one-goader-counts") && p.total > 0)
            && (p.by(rec.controller()) == 0 || gx_state::mutant::on("repeat-goad-adds-requirement"))
        {
            p.add(rec.controller(), 1);
        }
    }
    if statics && prog.has_combat_checks() {
        static_goads(r, (v, prog, patches), (obj, who), &mut p);
    }
    p
}

/// Whether the record `rec`, a goad that holds no object and no set, reaches `obj` now: "creatures
/// your opponents control attack ... a player other than you if able" is read as attackers are
/// declared, so it holds a creature that came later too (CR 508.1d, 611.2c).
#[cold]
#[inline(never)]
fn live_goad<B: ?Sized>(
    r: &Regions<'_, B>,
    (v, prog): (&View<'_>, &dyn Program),
    (rec, part): (&CeRecord, &Part),
    (obj, who): (ObjRef, u8),
) -> bool {
    let (f, ctl) = (part.filter, rec.controller());
    let types = chars::get(v, usize::from(obj.slot)).map_or(0, |e| chars::types(&e));
    let src = store::resolve(r.slots, ObjRef::from_u32(rec.src));
    let whose = match f.ctl {
        Rel::Any => true,
        Rel::You => who == ctl,
        Rel::Opponent => who != ctl,
    };
    whose
        && !f.self_only
        && !f.attached
        && (f.types_any == 0 || types & f.types_any != 0)
        && !(f.other && src == Some(obj.slot))
        && prog
            .part_filter(rec.routine, rec.part)
            .is_none_or(|pf| passes_in(r, (v, prog), pf, obj, &read_by(r, ctl, src)))
}

/// The goads of the permanents that say "is goaded" (CR 701.15b).
#[cold]
#[inline(never)]
fn static_goads<B: ?Sized>(
    r: &Regions<'_, B>,
    (v, prog, patches): (&View<'_>, &dyn Program, &[Patch]),
    (obj, who): (ObjRef, u8),
    p: &mut Goads,
) {
    let copies = chars::copies(v.ce_orders);
    for &si in zone::segment(r.order, r.zones, r.index, zone::battlefield(r.n)) {
        for (row, list) in source_rows(prog, v, (copies, patches), r.slots, si) {
            for c in list.iter().filter(|c| c.kind == Kind::GoadedBySource) {
                let at = (row.slot, row.attached, row.ctl);
                if !in_scope(c.scope, at, (obj.slot, who))
                    || !(c.who.is_any()
                        || passes_in(r, (v, prog), &c.who, obj, &read_by(r, row.ctl, Some(si))))
                {
                    continue;
                }
                // Engine point (CR 701.15b): the wrong engine names the controller of
                // the object the source is attached to as the goader, not the source's.
                let goader = if gx_state::mutant::on("static-goad-avoids-host-controller") {
                    row.host_ctl
                } else {
                    row.ctl
                };
                // Engine point (CR 701.15d): the wrong engine counts each static again.
                if p.by(goader) == 0 || gx_state::mutant::on("static-goad-counts-twice") {
                    p.add(goader, 1);
                }
            }
        }
    }
}

/// The context a goad's own filter is read with: its controller and its source. The
/// compiler refuses a goad whose filter asks for more (`gx-compile::combat::goaded`).
fn read_by<B: ?Sized>(r: &Regions<'_, B>, ctl: u8, src: Option<u16>) -> FilterCx {
    let source = src.and_then(|slot| {
        let incarnation = r.slots.get(usize::from(slot))?.incarnation;
        Some(ObjRef { slot, incarnation }.to_u32())
    });
    FilterCx {
        controller: ctl,
        source: source.unwrap_or(0),
        ..FilterCx::EMPTY
    }
}

/// Sets [`defender::GOADED`](pf::defender::GOADED) in `c`, the creature in slot `si`, when
/// `f` asks and some player goads it (CR 701.15b). A filter that does not ask pays nothing
/// more than its scan for combat facts.
pub(crate) fn fill_goaded<B: ?Sized>(
    c: &mut pf::Candidate,
    f: &Filter,
    r: &Regions<'_, B>,
    (v, prog, patches): (&View<'_>, &dyn Program, &[Patch]),
    si: usize,
) {
    if !f.reads_goaded() {
        return;
    }
    let (Some(s), Some(e)) = (r.slots.get(si), chars::get(v, si)) else {
        return;
    };
    let obj = ObjRef {
        slot: si as u16,
        incarnation: s.incarnation,
    };
    let any = goads(r, (v, prog, patches), (obj, e.controller()), true).total > 0;
    // Engine points (CR 701.15b): every creature is goaded, or none is.
    if (any || gx_state::mutant::on("every-creature-reads-as-goaded"))
        && !gx_state::mutant::on("goaded-reads-as-no")
    {
        c.defender |= pf::defender::GOADED;
    }
}

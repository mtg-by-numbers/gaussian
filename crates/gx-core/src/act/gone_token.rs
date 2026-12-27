//! `gx-core::act::gone_token`: what is remembered of a token, or a copy of a spell, that leaves while
//! something waiting to act refers to it (CR 609.7a, 111.7, 608.2h).
//!
//! It ceases to exist, yet it is a legal choice of a source of damage, and the choice asks its
//! colours and types as it last existed. An ability that needs them holds a last-known-information
//! row; a spell that it paid for, a target, a shield or a delayed trigger holds none. So [`note`]
//! writes two link rows of the token before the batch moves it: `marks::link::GONE_CARD` and
//! `GONE_LOOKS`. `control::choose::departed` reads them.
//!
//! They are kept as long as something names the token ([`waits`]), also a trigger that has fired and is
//! not on the stack yet. [`forget`] frees the others: before
//! [`note`] writes more, so that a loop that uses up a token each time round looks the same each time
//! (CR 104.4b); and, by [`settle`], before the row of a paid object is written and as a source is chosen.
//! The turn sweep frees them too.
//!
//! Only a program with such a choice has them (`gx_prog::rare::SOURCE_PICK`). With no two free rows
//! nothing is written and the token is no choice: they never take a row from another record, and
//! any other record that finds the pool full takes theirs. The row of a payment that names the token by
//! its tag goes with it or before it, so the tag never comes to mean a later token.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md).

use gx_state::event::emit::Regions;
use gx_state::event::{EmitError, EmitStore, Event, EventKind as K, emit, next_batch, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, PullCx, Source, ViewId};

use super::{ActError, lki};
use crate::control::choose::departed::{card, has_older, is_named, looks, unrecorded};
use crate::marks::link::{GONE_CARD, GONE_LOOKS, PAID_OBJECT, tag};
use crate::marks::used_rows;
use crate::replace::ReplError;

/// The slot of the token or copy that `ev` moves: it exists nowhere else for long (CR 111.7, 704.5e).
fn ends<B: ?Sized>(r: &Regions<'_, B>, ev: &Event) -> Option<usize> {
    if !lki::is_object_move(ev) {
        return None;
    }
    let si = usize::from(resolve(r.slots, ObjRef::from_u32(ev.a))?);
    let s = r.slots.get(si)?;
    (s.status & (status::TOKEN | status::COPY) != 0 && s.stack_source == 0).then_some(si)
}

/// Whether link row `rec` is one of a token that something waiting to act still names, or a trigger that
/// will be put on the stack, so that the choice of a source of damage may read it yet (CR 609.7a).
pub(crate) fn waits<B: ?Sized>(
    r: &Regions<'_, B>,
    prog: &dyn Program,
    rec: &LinkedAbilityRecord,
) -> bool {
    matches!(rec.link, GONE_CARD | GONE_LOOKS)
        && (is_named(r, prog, rec.owner) || pends(r, rec.owner))
}

/// Whether the group of a trigger that waits to be put on the stack lists the object `raw` (CR 603.3).
fn pends<B: ?Sized>(r: &Regions<'_, B>, raw: u32) -> bool {
    let o = ObjRef::from_u32(raw);
    used_rows(r.pending_free, r.pending.len())
        .filter_map(|i| stack_word::run(r.pending.get(i)?.members_at()))
        .any(|(at, n)| r.targets.get(at..at + n).is_some_and(|t| t.contains(&o)))
}

/// Frees the rows of each token that is gone and that nothing names any more, in event batch `batch`, or
/// in a new one.
pub(crate) fn forget<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    prog: &dyn Program,
    mut batch: Option<u16>,
) -> Result<(), EmitError> {
    // Engine point (CR 104.4b, 609.7a): wrong, the rows of every token of this turn are kept.
    if gx_state::mutant::on("source-pick-remembers-a-token-nothing-names") {
        return Ok(());
    }
    loop {
        let row = {
            let r = g.regions();
            used_rows(r.links_free, r.links.len()).find(|&i| {
                r.links.get(i).is_some_and(|l| {
                    matches!(l.link, GONE_CARD | GONE_LOOKS)
                        && resolve(r.slots, ObjRef::from_u32(l.owner)).is_none()
                        && !waits(&r, prog, l)
                })
            })
        };
        let Some(row) = row else { return Ok(()) };
        let b = match batch {
            Some(b) => b,
            None => next_batch(g)?,
        };
        batch = Some(b);
        let clear = Event::new(K::LinkClear, b).with_c(row as u32);
        emit::<J, L, G>(g, d, log, &clear, &[])?;
    }
}

/// Brings the rows up to date, as a source of damage is chosen and before the row of a paid object is written: they are then of the tokens that something
/// names, and of no other. One that nothing named until it left, such as the object of the event of a
/// trigger, has no rows yet: they are written from its last-known-information row (CR 603.10a, 608.2h).
pub(crate) fn settle<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    prog: &dyn Program,
) -> Result<(), EmitError> {
    forget::<J, L, G>((&mut *g, &mut *d, &mut *log), prog, None)?;
    for row in 0..g.regions().lki.len() {
        let r = g.regions();
        let Some((o, card, looks)) = unrecorded(&r, prog, row).filter(|_| has_room(&r)) else {
            continue;
        };
        let b = next_batch(g)?;
        write::<J, L, G>((&mut *g, &mut *d, &mut *log), o, (card, looks), b)?;
    }
    Ok(())
}

/// Whether the pool has the two free rows a token needs.
fn has_room<B: ?Sized>(r: &Regions<'_, B>) -> bool {
    r.links.len() >= used_rows(r.links_free, r.links.len()).count() + 2
}

/// Writes the two rows of the token `o`: the card it was and how it looked.
fn write<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    o: u32,
    (card, looks): (u16, u16),
    batch: u16,
) -> Result<(), EmitError> {
    for (id, value) in [(GONE_CARD, card), (GONE_LOOKS, looks)] {
        let row = Event::new(K::LinkSet, batch)
            .with_a(o)
            .with_b(u32::from(id) | u32::from(value) << 16);
        emit::<J, L, G>(g, d, log, &row, &[])?;
    }
    Ok(())
}

/// Frees each row that names the token `o` by its tag, as it leaves with no room to be remembered: the
/// row names nothing any more, and a later token that the tag fits would be taken for it (CR 400.7, 609.7a).
fn unpay<J: Journal, L: FullLog + ?Sized, G: EmitStore>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    o: u32,
    batch: u16,
) -> Result<(), EmitError> {
    loop {
        let row = {
            let r = g.regions();
            let mut used = used_rows(r.links_free, r.links.len());
            // While an older token is remembered the tag means that one.
            let names = |l: &LinkedAbilityRecord| l.link == PAID_OBJECT && l.value == tag(o);
            used.find(|&i| r.links.get(i).is_some_and(names) && !has_older(&r, o))
        };
        let Some(row) = row else { return Ok(()) };
        let clear = Event::new(K::LinkClear, batch).with_c(row as u32);
        emit::<J, L, G>(g, d, log, &clear, &[])?;
    }
}

/// Remembers each token and copy that `rows` moves and something waiting to act names.
///
/// Cost: one test per row; for a token or copy, one read of what waits to act.
#[cold]
#[inline(never)]
pub(super) fn note<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let refused = |err| ActError::Emit { row: 0, err };
    for ev in rows {
        let (si, owner, spell) = {
            let r = g.regions();
            let Some(si) = ends(&r, ev) else { continue };
            // Engine point (CR 609.7a, 608.2h): wrong, a token that no ability needs is not remembered.
            if !is_named(&r, pcx.prog, ev.a)
                || gx_state::mutant::on("source-pick-remembers-no-token")
            {
                continue;
            }
            let spell = |s: &Slot| s.zone == zone::stack(r.n);
            let slot = r.slots.get(si);
            (si, slot.map_or(0, |s| s.owner()), slot.is_some_and(spell))
        };
        forget::<J, L, G>((&mut *g, &mut *d, &mut *log), pcx.prog, Some(batch)).map_err(refused)?;
        if !has_room(&g.regions()) {
            unpay::<J, L, G>((&mut *g, &mut *d, &mut *log), ev.a, batch).map_err(refused)?;
            continue;
        }
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        let Some(e) = chars::get(&d.view(), si) else {
            continue;
        };
        let known = (card(&e), looks(&e, owner, spell));
        write::<J, L, G>((&mut *g, &mut *d, &mut *log), ev.a, known, batch).map_err(refused)?;
    }
    Ok(())
}

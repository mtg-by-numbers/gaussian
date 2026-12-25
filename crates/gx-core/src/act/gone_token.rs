//! `gx-core::act::gone_token`: what is remembered of a token, or a copy of a spell, that leaves while
//! something waiting to act refers to it (CR 609.7a, 111.7, 608.2h).
//!
//! It ceases to exist, yet it is a legal choice of a source of damage, and the choice asks its
//! colours and types as it last existed. An ability that needs them holds a last-known-information
//! row; a spell that it paid for, a target, a shield or a delayed trigger holds none. So [`note`]
//! writes two link rows of the token before the batch moves it: `marks::link::GONE_CARD` and
//! `GONE_LOOKS`. `control::choose::departed` reads them. They are kept as long as something names
//! the token ([`waits`]): the turn sweep frees the others, and so does [`note`] before it writes
//! more, so a loop that uses up a token each time round looks the same each time (CR 104.4b).
//!
//! Only a program with such a choice has them (`gx_prog::rare::SOURCE_PICK`). With no two free rows
//! nothing is written and the token is no choice: they never take a row from another record, and
//! any other record that finds the pool full takes theirs.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md).

use gx_state::event::emit::Regions;
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone::{self, status};
use gx_view::chars;
use gx_view::derive::{Buffer, Program, PullCx, Source, ViewId};

use super::{ActError, lki};
use crate::control::choose::departed::{card, is_named, looks};
use crate::marks::link::{GONE_CARD, GONE_LOOKS};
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

/// Whether link row `rec` is one of a token that something waiting to act still names, so that the
/// choice of a source of damage may read it yet (CR 609.7a).
pub(crate) fn waits<B: ?Sized>(
    r: &Regions<'_, B>,
    prog: &dyn Program,
    rec: &LinkedAbilityRecord,
) -> bool {
    matches!(rec.link, GONE_CARD | GONE_LOOKS) && is_named(r, prog, rec.owner)
}

/// Frees the rows of each token that is gone and that nothing names any more.
fn forget<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    prog: &dyn Program,
    batch: u16,
) -> Result<(), ActError> {
    // Engine point (CR 104.4b): wrong, the rows of every token of this turn are kept.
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
        let clear = Event::new(K::LinkClear, batch).with_c(row as u32);
        emit::<J, L, G>(g, d, log, &clear, &[]).map_err(|err| ActError::Emit { row: 0, err })?;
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
        forget::<J, L, G>((&mut *g, &mut *d, &mut *log), pcx.prog, batch)?;
        let full = {
            let r = g.regions();
            r.links.len() < used_rows(r.links_free, r.links.len()).count() + 2
        };
        if full {
            return Ok(());
        }
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        let Some(e) = chars::get(&d.view(), si) else {
            continue;
        };
        for (id, value) in [(GONE_CARD, card(&e)), (GONE_LOOKS, looks(&e, owner, spell))] {
            let row = Event::new(K::LinkSet, batch)
                .with_a(ev.a)
                .with_b(u32::from(id) | u32::from(value) << 16);
            emit::<J, L, G>(g, d, log, &row, &[]).map_err(|err| ActError::Emit { row: 0, err })?;
        }
    }
    Ok(())
}

//! `gx-compile::routine::linked`: the cards a source's ability linked in exile
//! (CR 607.1, 607.2a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `Move(Zone { Exile, filter: ExiledWith { link } }, d)`, `d` a zone | `LINKED_SET s0, #link`; `MOVE_SET s0, #zone, #0` | 607.2a |
//! | `Move(One(Target(i)), Exile)` on a face that holds such a reader, or a static with `LinkedCreatureCard(link)` | `EXILE ri`; `LINK ri, #link` | 607.2a |
//!
//! The link id is the one the face's first reader names ([`face`]): every
//! `Move` to exile of a target on that face writes it. The IR does not say
//! which ability is the linking one; the front kind that does is left (CR
//! 607.2a), so the writer is the whole face's. `Filter::ExiledWith` as a test of
//! one object (a filter atom, a static scope, a target filter) stays refused
//! by [`exiled_with`]: a per-object test has no source to read the pool for.

use std::cell::Cell;

use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::{Destination, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, Zone};
use gx_ir::library::{Chosen, Library};
use gx_ir::statics::StaticCond;

pub(crate) mod partner;

use super::{Compiled, Text};
use crate::filter::{Lit, Refusal};

thread_local! {
    /// The link the face being compiled reads, set by [`face`].
    static FACE: Cell<Option<u8>> = const { Cell::new(None) };
}

/// Holds the face's link until dropped, then restores the previous one.
pub(crate) struct Face {
    link: Option<u8>,
    /// Dropped with the guard: restores the partner name ([`partner`]).
    _partner: partner::Held,
}

impl Drop for Face {
    fn drop(&mut self) {
        FACE.set(self.link);
    }
}

/// Marks `c`'s first linked-exile reader's link as the face's, for the
/// exiles compiled while the guard lives.
pub(crate) fn face(c: &Card) -> Face {
    Face {
        link: FACE.replace(card_link(c)),
        _partner: partner::hold(c),
    }
}

/// The link of the face currently being compiled, when it holds a reader.
pub(super) fn face_link() -> Option<u8> {
    FACE.get()
}

fn card_link(c: &Card) -> Option<u8> {
    c.abilities.iter().find_map(|a| {
        // CR 607.2a, 611.3a: a static that reads the link ("as long as a card
        // exiled with this is a creature card") makes the face's exile the writer.
        if let Ability::Static(s) = a
            && let Some(StaticCond::LinkedCreatureCard(n)) = s.cond
        {
            return Some(n);
        }
        let body = match a {
            Ability::Spell(b) | Ability::Activated { body: b, .. } => b,
            Ability::Triggered { body: b, .. } => b,
            _ => return None,
        };
        crate::walk::all(&body.effects)
            .into_iter()
            .find_map(|e| match e {
                Effect::Move(s, _) => reader(s),
                Effect::Library(b) => match &**b {
                    Library::Put {
                        from: Chosen::Set(s),
                        ..
                    } => reader(s),
                    _ => None,
                },
                _ => None,
            })
    })
}

/// The link of a set that is exactly the cards in exile linked to the source.
pub(super) fn reader(s: &ObjSet) -> Option<u8> {
    match s {
        ObjSet::Zone {
            zone: Zone::Exile,
            players: None,
            filter: Filter::ExiledWith { link },
        } => Some(*link),
        _ => None,
    }
}

/// `Move(s, d)` when `s` reads a link or `d` exiles a target on a face that
/// reads one: its ops, `None` when neither applies (CR 607.2a).
pub(super) fn line(
    s: &ObjSet,
    d: Destination,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Option<Result<(), Refusal>> {
    if let Some(link) = reader(s) {
        return Some(read(link, d, alone, c, t));
    }
    let link = FACE.get().filter(|_| d == Destination::Exile)?;
    Some(write(s, link, alone, c, t))
}

/// "Return the cards exiled with this": the linked set, then one move of it.
fn read(
    link: u8,
    d: Destination,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if alone || t.found_live {
        return Err("engine:linked set in a batch".into());
    }
    let op = super::dest::move_op(d, c)?;
    let Some(to) = op.strip_prefix("MOVE {o}, ") else {
        return Err("engine:linked set moved to exile".into());
    };
    t.lines.push(format!("LINKED_SET s0, #{link}"));
    t.lines.push(format!("MOVE_SET s0, {to}"));
    Ok(())
}

/// "Exile target card" on a face that reads link `link`: the exile, then the
/// link row of the card it made (the register `EXILE` leaves it in).
fn write(
    s: &ObjSet,
    link: u8,
    alone: bool,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let ObjSet::One(ObjRef::Target(i)) = s else {
        return Err("engine:linked exile of this object".into());
    };
    if alone {
        return Err("engine:linked exile in a batch".into());
    }
    super::each_obj(s, alone, true, t, c, |o| format!("EXILE {o}"))?;
    t.lines.push(format!("LINK r{i}, #{link}"));
    Ok(())
}

/// The test of `Filter::ExiledWith { link }` as one object's filter: not built
/// (the set read is [`line`]'s).
pub(crate) fn exiled_with(_link: u8) -> Result<Lit, Refusal> {
    Err("engine:exiled with not built".into())
}

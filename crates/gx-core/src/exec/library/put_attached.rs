//! `gx-core::exec::library::put_attached`: `PUT_ATTACHED o, seat, host`, an
//! effect that puts a permanent onto the battlefield attached to an object
//! (CR 303.4h, 303.4i, 301.5e).
//!
//! The legality is read when the op runs, as the object would enter (the
//! controller it enters under, `chars` of the card and of the host):
//!
//! - an object that is not an Aura, Equipment or Fortification enters
//!   unattached: no `Attach` row (CR 303.4h);
//! - an Aura whose host is undefined, gone, or not a legal object for it to
//!   enchant ([`aura::fits`]: its enchant restriction, "you control",
//!   protection) enters nowhere: it remains in its current zone, or, from the
//!   stack, is put into its owner's graveyard (CR 303.4i). Token Auras are
//!   made by `CREATE_TOKEN`, which this op never reaches;
//! - an Equipment or Fortification whose host does not fit enters unattached
//!   (CR 301.5e);
//! - otherwise the move carries an `Attach` row right after it, naming the
//!   object the move makes (as an Aura spell's does, CR 608.3c).
//!
//! Cost: only a routine that names the op pays; one `chars` pull and one
//! host read.

use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::attach;
use gx_view::derive::{Buffer, DeriveError, PullCx, Source, ViewId};

use super::super::{Exec, ExecError, Routine, derive_err};
use super::{Onto, put_flag};
use crate::act::entering::aura;
use crate::replace::ReplError;
use gx_prog::op::Arg;

/// What the host operand of `PUT_ATTACHED` decides.
pub(super) enum Host {
    /// The object enters, attached to nothing.
    Unattached,
    /// The object enters attached to this live host reference.
    Attach(u32),
    /// An Aura that may not enter: it stays where it is (CR 303.4i).
    Stays,
}

/// The `Attach` row riding the move of `o` onto the battlefield: it names the
/// object the move makes, the slot's next incarnation (CR 400.7).
pub(super) fn entering_attach(o: ObjRef, host: u32) -> Event {
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    };
    Event::new(K::Attach, 0).with_a(me.to_u32()).with_b(host)
}

/// Whether the object in slot `si`, entering under `seat` (on its back face when `back` is
/// true), could enchant or be attached to the permanent in slot `h`, by the characteristics of
/// both now (CR 303.4h, 301.5e, 712.11a).
fn fits<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (si, card, seat, back): (usize, u16, u8, bool),
    h: usize,
) -> Result<bool, DeriveError>
where
    G::Derived: Buffer,
{
    let prog = pcx.prog;
    pcx.pull(&*g, d, ViewId::Chars)?;
    let v = d.view();
    let mut e = if back {
        gx_view::chars::face_entry(prog, card, 1)
    } else {
        let Some(e) = gx_view::chars::get(&v, si) else {
            return Ok(false);
        };
        e
    };
    e.set_controller(seat);
    let r = g.regions();
    let patches = &*r.patches;
    Ok(aura::fits(&r, (&v, patches), prog, (si, &e), h))
}

/// Whether the Aura in slot `si`, entering under `seat` (on its back face when `back` is
/// true), could enchant player `host`, still in the game (CR 303.4h, 702.5d, 702.16c, 712.11a).
fn enchants_seat<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (si, card, seat, back): (usize, u16, u8, bool),
    host: u8,
) -> Result<bool, DeriveError>
where
    G::Derived: Buffer,
{
    let prog = pcx.prog;
    pcx.pull(&*g, d, ViewId::Chars)?;
    let v = d.view();
    let mut e = if back {
        gx_view::chars::face_entry(prog, card, 1)
    } else {
        let Some(e) = gx_view::chars::get(&v, si) else {
            return Ok(false);
        };
        e
    };
    e.set_controller(seat);
    let me = g.regions().slots.get(si).map_or(0, |s| {
        ObjRef {
            slot: si as u16,
            incarnation: s.incarnation,
        }
        .to_u32()
    });
    let barred = crate::control::player_rules::protected_seats(prog, g, &v, &(e, me));
    let left = zone::left_seats(&g.regions().header.seat_fields);
    Ok(aura::seat_fits(prog, !(left | barred), &e, host))
}

/// Whether the card `ev` puts onto the battlefield is an Aura that would stay where it is (CR 303.4g,
/// 303.4i): with `onto` a host, one it can't enchant; else nothing at all to enchant, the question its entry
/// asks ([`aura::decide`]). `staged` are the rows that ride the move (a face-down entry is no Aura).
pub(super) fn no_host<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    (ev, staged): (&Event, &[Event]),
    who: (usize, u16, u8, u16),
    onto: Onto,
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 303.4g, 608.2d): wrong, the Aura with nothing to enchant is offered.
    if !aura::is_entry(g, pcx.prog, staged, ev) || gx_state::mutant::on("aura-with-no-host-offered")
    {
        return Ok(false);
    }
    // Engine point (CR 303.4i, 608.2d): wrong, neither this nor the program's own question looks at the host.
    if gx_state::mutant::on("aura-return-never-checked") {
        return Ok(false);
    }
    let (si, card, seat, flags) = who;
    let who = (
        si,
        card,
        seat,
        flags & (put_flag::TRANSFORMED | put_flag::CONVERTED) != 0,
    );
    // Engine point (CR 303.4i, 608.2d): wrong, any host does for an Aura that enters attached to one.
    let onto = match onto {
        Onto::Host(_) if gx_state::mutant::on("aura-for-a-host-asks-for-any") => Onto::Any,
        onto => onto,
    };
    let fit = match onto {
        Onto::Unknown => true,
        Onto::Any => !aura::stays(g, d, pcx, ev)?,
        Onto::Host(None) => false,
        Onto::Host(Some(h)) if h < crate::exec::SEAT_LIMIT => {
            enchants_seat(g, d, pcx, who, h as u8).map_err(ReplError::Derive)?
        }
        Onto::Host(Some(h)) => match super::super::live_existing(g, h) {
            Some(h) => fits(g, d, pcx, who, h).map_err(ReplError::Derive)?,
            None => false,
        },
    };
    Ok(!fit)
}

impl Exec<'_> {
    /// CR 303.4i: the Aura `o` (register `a`, slot data `sl`) remains in its
    /// current zone; from the stack it goes to its owner's graveyard.
    pub(super) fn stays_put<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        (a, o, sl): (Arg, ObjRef, Slot),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        if sl.zone != zone::stack(g.regions().n) {
            return Ok(());
        }
        let gy = zone::graveyard(usize::from(sl.owner()));
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(gy, Pos::Top), Cause::Effect);
        self.stage(ev, pc)?;
        self.moved::<J, L, G>(g, d, log, a, o, pc)
    }

    /// The [`Host`] operand `c` gives the object in slot `sl` entering under
    /// `seat` (on its back face when `back` is true, CR 712.11a).
    pub(super) fn enter_host<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        c: Arg,
        (si, sl, seat, back): (usize, Slot, u8, bool),
        pc: u16,
    ) -> Result<Host, ExecError>
    where
        G::Derived: Buffer,
    {
        let prog = self.work.derive.prog;
        let face_idx = if back { 1 } else { sl.face };
        let kind = prog.face(sl.card, face_idx).attach;
        // The wrong engines (scoped points `PutAttachedNonAttachmentAttaches`
        // and `PutAttachedAuraIllegalHostEnters`) attach what may not be, and
        // let an Aura with no legal host enter.
        let wrong_none = gx_state::mutant::on("put-attached-non-attachment-attaches");
        if kind == attach::NONE && !wrong_none {
            return Ok(Host::Unattached);
        }
        let aura = kind == attach::AURA;
        let wrong_aura = aura && gx_state::mutant::on("put-attached-aura-illegal-host-enters");
        let miss = if aura && !wrong_aura {
            Host::Stays
        } else {
            Host::Unattached
        };
        let Some(h) = self.val(routine, c, pc, gx_prog::op::Opcode::PutAttached)? else {
            return Ok(miss);
        };
        if h < crate::exec::SEAT_LIMIT {
            // Engine point (CR 303.4h, 702.5d, wrong): nothing enters attached to a player.
            let fits = aura
                && !gx_state::mutant::on("put-attached-to-no-player")
                && enchants_seat(
                    g,
                    d,
                    &mut self.work.derive,
                    (si, sl.card, seat, back),
                    h as u8,
                )
                .map_err(derive_err(pc))?;
            let host = gx_state::event::emit::player_host(h as u8).to_u32();
            return Ok(if fits { Host::Attach(host) } else { miss });
        }
        let Some(h) = super::super::live_existing(g, h) else {
            return Ok(miss);
        };
        let host = g.regions().slots.get(h).map(|s| ObjRef {
            slot: h as u16,
            incarnation: s.incarnation,
        });
        match host {
            Some(host)
                if wrong_none
                    || wrong_aura
                    || fits(g, d, &mut self.work.derive, (si, sl.card, seat, back), h)
                        .map_err(derive_err(pc))? =>
            {
                Ok(Host::Attach(host.to_u32()))
            }
            _ => Ok(miss),
        }
    }

    /// [`set_op::ENTERS_ON`](super::super::sets::set_op::ENTERS_ON) of the card in slot `x` and the permanent in
    /// slot `h`: whether it could enter attached to it under the ability's controller; not when it is a permanent now.
    pub(in crate::exec) fn enters_on<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        (x, h): (usize, usize),
        pc: u16,
    ) -> Result<bool, ExecError>
    where
        G::Derived: Buffer,
    {
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        let there = r.slots.get(x).is_some_and(|s| s.zone == bf);
        let seat = self.ctx_of(gx_prog::op::Ctx::Controller) as u8;
        // Engine point (CR 303.4i, 608.2d, wrong): a permanent it can't be attached to is a choice too.
        let any = gx_state::mutant::on("put-attached-offers-any-host");
        Ok(!there
            && (any
                || fits(g, d, &mut self.work.derive, (x, 0, seat, false), h)
                    .map_err(derive_err(pc))?))
    }
}

//! `gx-core::exec` attachment ops (CR 701.3; 06 "Attachments"):
//! `ATTACH_TO obj, host` and `UNATTACH obj`.
//!
//! `ATTACH_TO` stages an `Attach` only when it can happen: both objects
//! are live permanents, the host is not the object itself, the object is
//! not already attached to that host (701.3c: nothing happens), and the
//! host is one the attachment may be attached to (701.3b, 303.4j-style
//! refusal: an Aura to what it can enchant, Equipment to a creature,
//! never to a permanent protected from it, 702.16c). An attach that
//! cannot happen does nothing; the object stays where it was.
//! `UNATTACH` stages an `Unattach` for an attached object (701.3d).
//!
//! Cost: these ops run only when a routine names them (equip, an Aura's
//! "attach"); `ATTACH_TO` pulls `chars` once and reads two entries and the
//! attachment's face.

use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, Cause};
use gx_view::ce::part::attach;
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine, live_existing};

impl Exec<'_> {
    /// Runs `ATTACH_TO` or `UNATTACH`.
    pub(super) fn attach_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, _] = ins.args;
        let Some(a_val) = self.val(routine, a, pc, op)? else {
            return Ok(());
        };
        let Some(x) = live_existing(g, a_val) else {
            if op == Opcode::AttachTo && self.open {
                return self.attach_entering_token(g, d, routine, (a, a_val, b), pc);
            }
            return Ok(());
        };
        let Some(xs) = g.regions().slots.get(x).copied() else {
            return Ok(());
        };
        let me = ObjRef {
            slot: x as u16,
            incarnation: xs.incarnation,
        };
        if op == Opcode::Unattach {
            // Engine point (CR 701.3d): wrong, an unattach does nothing.
            if xs.attached != ObjRef::NONE.to_u32() && !gx_state::mutant::on("unattach-ignored") {
                self.stage(Event::new(K::Unattach, 0).with_a(me.to_u32()), pc)?;
            }
            return Ok(());
        }
        let Some(h) = self
            .val(routine, b, pc, op)?
            .and_then(|v| live_existing(g, v))
        else {
            return Ok(());
        };
        let Some(hs) = g.regions().slots.get(h).copied() else {
            return Ok(());
        };
        let host = ObjRef {
            slot: h as u16,
            incarnation: hs.incarnation,
        };
        // Engine point (CR 701.3c): wrong, the object's own host takes it again.
        let same = !gx_state::mutant::on("reattach-to-same-host")
            && store::resolve(g.regions().slots, ObjRef::from_u32(xs.attached)) == Some(h as u16);
        if h == x && gx_state::mutant::on("aura-attaches-itself") {
            // Mutant: the self-attach takes the object off its host; a real
            // self-link would corrupt the attachment chain.
            if xs.attached != ObjRef::NONE.to_u32() {
                self.stage(Event::new(K::Unattach, 0).with_a(me.to_u32()), pc)?;
            }
            return Ok(());
        }
        if same || !self.can_attach(g, d, (x, h), pc)? {
            return Ok(());
        }
        self.attach_row(me, host, pc)
    }

    /// Stages that `me` is attached to `host`, a permanent or a player it can be attached to.
    fn attach_row(&mut self, me: ObjRef, host: ObjRef, pc: u16) -> Result<(), ExecError> {
        // Engine point (CR 701.3a): wrong, an attach that can happen does nothing.
        if gx_state::mutant::on("attach-does-nothing") {
            return Ok(());
        }
        let ev = Event::new(K::Attach, 0)
            .with_a(me.to_u32())
            .with_b(host.to_u32());
        self.stage(ev, pc)
    }

    /// `DESIGNATE obj, DESIGNATE_ATTACH_TO_PLAYER, seat` (CR 701.3a): attaches the permanent to the
    /// player, unless it already is there (CR 701.3b), can't enchant them (CR 303.4j) or they have left
    /// the game (CR 800.4a).
    pub(super) fn attach_to_player<G: EmitStore + Source, D: Buffer>(
        &mut self,
        g: &mut G,
        d: &mut D,
        (obj, seat): (u32, u32),
        pc: u16,
    ) -> Result<(), ExecError> {
        let seat = Self::seat(g, seat, pc, Opcode::Designate)?;
        let host = gx_state::event::emit::player_host(seat);
        let Some(x) = live_existing(g, obj) else {
            return Ok(());
        };
        let bf = zone::battlefield(g.regions().n);
        let Some(xs) = g.regions().slots.get(x).copied().filter(|s| s.zone == bf) else {
            return Ok(());
        };
        if super::each::left(g, seat) || xs.attached == host.to_u32() {
            return Ok(());
        }
        self.work
            .derive
            .pull(&*g, d, gx_view::derive::ViewId::Chars)
            .map_err(super::derive_err(pc))?;
        let prog = self.work.derive.prog;
        let v = d.view();
        let from = gx_view::chars::get(&v, x).map(|e| (e, obj));
        // CR 303.4j, 702.16c: its enchant ability, and protection of the player from it.
        let fits = from.as_ref().is_some_and(|f| {
            gx_view::sba_cand::attach::player_host_fits(prog, &f.0, seat)
                && crate::control::player_rules::protected_seats(prog, g, &v, f) >> seat & 1 == 0
        });
        // Engine point (CR 303.4j): wrong, what the Aura can enchant is not asked.
        let fits = fits || gx_state::mutant::on("aura-goes-to-any-player");
        if !fits {
            return Ok(());
        }
        let me = ObjRef {
            slot: x as u16,
            incarnation: xs.incarnation,
        };
        self.attach_row(me, host, pc)
    }

    /// Whether the permanent in slot `x` can be attached to the one in slot `h`
    /// now (CR 701.3b, 301.5, 301.5c, 303.4j, 702.16c): two different
    /// permanents on the battlefield, and `h` one it can enchant or equip.
    pub(super) fn can_attach<G: EmitStore + Source>(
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
        let (Some(xs), Some(hs)) = (r.slots.get(x), r.slots.get(h).copied()) else {
            return Ok(false);
        };
        if h == x || xs.zone != bf || hs.zone != bf {
            return Ok(false);
        }
        // A view stall is a counted `Capacity::View` stall (D5, #481), never
        // a stale read of `chars`.
        self.work
            .derive
            .pull(&*g, d, gx_view::derive::ViewId::Chars)
            .map_err(super::derive_err(pc))?;
        let v = d.view();
        let (Some(e), Some(he)) = (gx_view::chars::get(&v, x), gx_view::chars::get(&v, h)) else {
            return Ok(false);
        };
        let prog = self.work.derive.prog;
        // CR 607.2: the host's own entry choice, for a protection quality that
        // asks for it (702.16c, 702.16d).
        let chosen = if gx_view::chars::protection(&he) & gx_view::chars::PROTECTION_CHOSEN != 0 {
            let host = ObjRef {
                slot: h as u16,
                incarnation: hs.incarnation,
            };
            crate::chosen::choices(&g.regions()).marks(host.to_u32())
        } else {
            gx_view::chars::chosen::Marks::EMPTY
        };
        let r = g.regions();
        let patches = &*r.patches;
        let at = (&*r.slots, &v, patches);
        Ok(
            gx_view::sba_cand::attach::host_fits(prog, at, (x, h), &e, &he, chosen)
                || gx_state::mutant::on("effect-attach-ignores-enchant"),
        )
    }

    /// Handles `ATTACH_TO token, host` inside an open batch where `token` is a
    /// staged `Cause::Create` `ZoneMove` not yet committed to the store
    /// (CR 111.1, 303.4h, 303.4i, 301.5e, 400.7, 702.16c).
    fn attach_entering_token<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        routine: &Routine<'_>,
        (a, a_val, b): (Arg, u32, Arg),
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let staged = self.work.staged.get(..self.staged).unwrap_or(&[]);
        let Some(idx) = staged.iter().rposition(|ev| {
            ev.event_kind() == Some(K::ZoneMove)
                && ev.cause == Cause::Create as u8
                && g.regions().makes(Some(ev), a_val)
        }) else {
            return Ok(());
        };
        let ev_b = self.work.staged.get(idx).map_or(0, |ev| ev.b);
        let (card, face, seat) = (ev_b as u16, (ev_b >> 16) as u8, (ev_b >> 24) as u8);
        let kind = self.work.derive.prog.face(card, face).attach;
        if kind == attach::NONE {
            return Ok(());
        }
        let to = self.val(routine, b, pc, Opcode::AttachTo)?;
        self.work
            .derive
            .pull(&*g, d, gx_view::derive::ViewId::Chars)
            .map_err(super::derive_err(pc))?;
        let prog = self.work.derive.prog;
        let mut e = gx_view::chars::face_entry(prog, card, face);
        e.set_controller(seat);
        let host = to.and_then(|v| host_word(g, &d.view(), prog, (&e, a_val), v));
        if host.is_some() && gx_state::mutant::on("token-enters-unattached") {
            // Mutant: the created token enters with no host row (CR 303.4f).
            return Ok(());
        }
        if let Some(host) = host {
            let ev = Event::new(K::Attach, 0).with_a(a_val).with_b(host);
            return self.stage_after(idx, ev, pc);
        }
        if kind == attach::AURA {
            self.cancel_staged_create(idx, a);
        }
        Ok(())
    }

    /// Removes a staged `Cause::Create` row for an Aura token whose host is
    /// gone or illegal (CR 303.4i, 303.4g) and kills its destination register.
    fn cancel_staged_create(&mut self, idx: usize, a: Arg) {
        let slot = self
            .work
            .staged
            .get(idx)
            .map(|ev| usize::from(ObjRef::from_u32(ev.a).slot));
        if idx + 1 < self.staged {
            self.work.staged.copy_within(idx + 1..self.staged, idx);
        }
        self.staged = self.staged.saturating_sub(1);
        if let Some(last) = self.work.staged.get_mut(self.staged) {
            *last = Event::ZERO;
        }
        if let Some(s) = slot
            && s + 1 == self.create_floor
        {
            self.create_floor = s;
        }
        self.kill(a);
    }

    /// Inserts `ev` directly after staged row `idx`.
    fn stage_after(&mut self, idx: usize, ev: Event, pc: u16) -> Result<(), ExecError> {
        let at = idx + 1;
        if at >= self.staged {
            return self.stage(ev, pc);
        }
        if self.staged >= self.work.staged.len() {
            return Err(ExecError::Staging(pc));
        }
        self.work.staged.copy_within(at..self.staged, at + 1);
        if let Some(dst) = self.work.staged.get_mut(at) {
            *dst = ev;
        }
        self.staged += 1;
        Ok(())
    }
}

/// The host word of a token `me` that enters as `e` attached to `v`, a seat (CR 702.5d) or an object, or `None`
/// when it can't be attached to that (CR 303.4i, 301.5e).
fn host_word<G: EmitStore + Source>(
    g: &mut G,
    v: &gx_view::derive::View<'_>,
    prog: &dyn gx_view::derive::Program,
    (e, me): (&gx_state::store::d06_layers::ChEntry, u32),
    to: u32,
) -> Option<u32> {
    if to < super::SEAT_LIMIT {
        let open = crate::act::entering::aura::open_seats(g, v, prog, (e, me));
        // Engine point (CR 303.4f): wrong, the Aura is on the player who makes it.
        let own = gx_state::mutant::on("player-token-host-is-its-maker");
        let seat = u8::try_from(to)
            .ok()
            .filter(|_| !own)
            .or(own.then(|| e.controller()))?;
        let fits = crate::act::entering::aura::seat_fits(prog, open, e, seat);
        return fits.then(|| gx_state::event::emit::player_host(seat).to_u32());
    }
    let h = live_existing(g, to)?;
    let r = g.regions();
    let patches = &*r.patches;
    let host = ObjRef {
        slot: h as u16,
        incarnation: r.slots.get(h)?.incarnation,
    };
    crate::act::entering::aura::fits(&r, (v, patches), prog, (usize::MAX, e), h)
        .then(|| host.to_u32())
}

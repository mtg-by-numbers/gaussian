//! `gx-core::exec` library ops (CR 701.23, 400.6): `SEARCH` and
//! `PUT_ONTO_BATTLEFIELD`; `SCRY` and `SURVEIL` are [`ExecError::Unsupported`]
//! (not built: they need `emit` to fold `LibraryOrder`, a `gx-state` change
//! outside this family's files).
//!
//! - `SEARCH rN, #filter, seat`: `rN` holds the search's counts on entry,
//!   `max | min << 8` (a `LOAD` before the op), and is not written. The op
//!   stops the run with [`ExecError::Choose`] of kind `LIBRARY` for `seat`
//!   (the searcher) at the op after it: the `Resolve` frame suspends and
//!   `exec::choice::library_resolve` poses the choice over the cards of that
//!   seat's library that pass the filter. The picks, `min` to `max` of them,
//!   land in set register `s0` (`control::choose::library`); a search for a
//!   quality may find nothing even when a card could (CR 701.23b), so
//!   `min` is 0 unless the search names no quality and an exact count.
//!   With [`SEARCH_LOOK`] set in the counts the op is a look's choice, not
//!   a search (CR 701.20e): the candidates are the cards of set register
//!   `s1` (the looked-at cards a `TAKE_TOP` holds) that pass the filter, and
//!   no `LookAt` of the whole library is made (the routine's `LOOK_AT` ops
//!   showed the looked-at cards); `min` is then bits 8 to 14.
//!   A header word in the constants ([`PAIR_HEAD`]) names a pair search, or the zones a search of
//!   several zones looks through ([`zones_head`], `control::choose::library::zones`).
//! - `PUT_ATTACHED o, seat, host` (`put_attached`): `PUT_ONTO_BATTLEFIELD o, seat, #0`
//!   with the object attached to `host` as it enters (CR 303.4h, 303.4i).
//! - `PUT_ONTO_BATTLEFIELD o, seat, #flags`: one `ZoneMove` of `o` onto the
//!   battlefield by an effect (CR 400.6, cause `Effect`) under `seat`'s
//!   control (CR 110.2a). Flag bit 0: it enters tapped (CR 614.1d: the
//!   move's `b` carries `enter_face::TAPPED`, so it never "becomes
//!   tapped"); bit 3 or 4: it enters with one +1/+1 or -1/-1 counter (CR
//!   122.6: an `AddCounters` row naming the object the move makes, staged
//!   after the move in its batch); bit 5: under its owner's control, whatever
//!   `seat` says (CR 110.2a); bit 7: face down, with the profile of bits 8 to 11 (CR 708.2, 708.3: a
//!   `TurnFaceDown` row in the move's batch). It goes through `act` like every move, so the entering
//!   object's own entry and any replacement see it. A card enters under its
//!   owner's control: a `seat` that is not the owner is not built
//!   (`Unsupported`; the lowering never emits one). A dead or stale object,
//!   or one already on the battlefield, does nothing.
//!
//! Cost: none when absent (a routine without these ops); present, a
//! `SEARCH` is one error return to the `Resolve` frame and a `PUT` one
//! staged row.

use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::emit::enter_face;
use gx_state::event::{EmitStore, Event, EventKind};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Buffer, Source};

use super::{Exec, ExecError, Routine};
use crate::control::choose::kind;
use gx_view::ce::part::{Face, layout};

use super::faces::SPELL_TYPES;

mod mill;
mod put_attached;
mod scry;
pub(crate) use mill::asked as mill_asked;
pub(crate) use scry::{Cards, State as ScryState, offered};

/// `SEARCH`'s counts flag: a choice among the looked-at cards of `s1`
/// (the module doc).
pub const SEARCH_LOOK: u32 = gx_prog::op::search_look::LOOK;

/// The low byte of a pair search's header word (a filter count no filter has):
/// the constant a pair's `SEARCH` names is `PAIR_HEAD | n << 8`, then `n` (2 to
/// 5) filter rows (CR 701.23b).
pub const PAIR_HEAD: u32 = 0xFF;

/// The header bit of a shared land type search (CR 205.3i, 305.6, 701.23b):
/// its rows are the candidates' filter, then that filter with each of the five
/// basic land types; `n` is 5 and the picks must have a land type in common.
pub const PAIR_SHARED: u32 = 0x800;

/// The header bit of a search for cards with different names (CR 201.2c, 701.23b): one filter row
/// follows, and no two picks share a name. Bit 16 is another search's.
pub const HEAD_NAMES: u32 = 1 << 17;

/// The header bits of a search of several zones (CR 701.23a, 701.23b): the header's `n` is 0 with
/// one filter row, or a pair's filter count. No zone bit: the seat's library, as for a pair.
pub mod zones_head {
    /// The library is searched.
    pub const LIBRARY: u32 = 1 << 12;
    /// The graveyard is searched.
    pub const GRAVEYARD: u32 = 1 << 13;
    /// The hand is searched.
    pub const HAND: u32 = 1 << 14;
    /// The fewest cards found is the number of matches in the graveyard, up to the most cards
    /// (CR 400.2: a public zone hides no match).
    pub const PUBLIC: u32 = 1 << 15;
    /// The controller of the spell or ability searches the library of the player the op's seat
    /// argument names, which is a register (CR 701.23a). It is no zone bit.
    pub const OTHER: u32 = 1 << 16;
    /// The bits that name a zone.
    pub const ZONES: u32 = LIBRARY | GRAVEYARD | HAND;
}

/// The set register a [`SEARCH_LOOK`] choice offers the cards of.
pub(crate) const LOOK_SET: u8 = 1;

/// `PUT_ONTO_BATTLEFIELD`'s flag bits (`c`).
pub mod put_flag {
    /// It enters tapped (CR 614.1d).
    pub const TAPPED: u16 = 1;
    /// It enters transformed: back face up (CR 712.11a, 701.27j).
    pub const TRANSFORMED: u16 = 2;
    /// It enters converted: back face up (CR 712.11a, 701.28h).
    pub const CONVERTED: u16 = 4;
    /// It enters with one +1/+1 counter (CR 122.6, 702.93a).
    pub const PLUS_ONE: u16 = 8;
    /// It enters with one -1/-1 counter (CR 122.6, 702.79a).
    pub const MINUS_ONE: u16 = 16;
    /// It enters under its owner's control, whatever the seat operand
    /// (CR 110.2a).
    pub const OWNER: u16 = 32;
    /// It enters flipped (CR 110.5b, 710.2).
    pub const FLIPPED: u16 = 64;
    /// It enters face down (CR 708.3) with the profile in the bits [`PROFILE`].
    pub const FACE_DOWN: u16 = 1 << 7;
    /// The profile of a [`FACE_DOWN`] put (`gx_view::ce::part::face_down`), from bit 8.
    pub const PROFILE: u16 = 0xF << 8;
}

/// Every `PUT_ONTO_BATTLEFIELD` flag bit.
const KNOWN_FLAGS: u16 = put_flag::TAPPED
    | put_flag::TRANSFORMED
    | put_flag::CONVERTED
    | put_flag::PLUS_ONE
    | put_flag::MINUS_ONE
    | put_flag::OWNER
    | put_flag::FLIPPED
    | put_flag::FACE_DOWN
    | put_flag::PROFILE;

/// The `TurnFaceDown` row of a put with [`put_flag::FACE_DOWN`]: it names the object the move makes and
/// rides its batch, so the card is face down before anything sees it (CR 708.3).
fn face_down_row(o: ObjRef, flags: u16) -> Event {
    let made = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    };
    // Engine point (CR 708.2): wrong, it is the plain 2/2 whatever the effect lists.
    let plain = gx_state::mutant::on("face-down-put-is-plain");
    let profile = if plain {
        0
    } else {
        (flags & put_flag::PROFILE) >> 8
    };
    Event::new(EventKind::TurnFaceDown, 0)
        .with_a(made.to_u32())
        .with_cause(profile as u8)
}

/// The `AddCounters` row of the one counter a put object enters with (CR
/// 122.6, 614.1c): it names the object the move makes (CR 400.7) and follows
/// the move in its batch, so the permanent enters with it, put by the seat it
/// enters under (CR 122.6a).
/// `None` when the put names no counter.
#[inline]
fn entering_counter(o: ObjRef, flags: u16, seat: u8) -> Option<Event> {
    use gx_view::sba_cand::counter::{MINUS_ONE, PLUS_ONE};
    // Engine point: the counter is dropped, so it enters with none.
    if flags & (put_flag::PLUS_ONE | put_flag::MINUS_ONE) == 0
        || gx_state::mutant::on("put-counter-dropped")
    {
        return None;
    }
    let made = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    };
    let id = if flags & put_flag::PLUS_ONE != 0 {
        PLUS_ONE
    } else {
        MINUS_ONE
    };
    Some(
        Event::new(gx_state::event::EventKind::AddCounters, 0)
            .with_a(made.to_u32())
            .with_c(u32::from(id) | 1 << 8)
            .with_seat(seat),
    )
}

/// Whether the header word a `SEARCH` names with `f` says that the library is another player's
/// ([`zones_head::OTHER`]).
fn other_library(consts: &[u32], f: Arg) -> bool {
    let Arg::Imm(k) = f else {
        return false;
    };
    let w = consts.get(usize::from(k)).copied().unwrap_or(0);
    w & 0xff == PAIR_HEAD && w & zones_head::OTHER != 0
}

/// What a put that is asked about says of the host (CR 303.4f, 303.4i).
#[derive(Clone, Copy)]
pub(crate) enum Onto {
    /// Nothing: an Aura's controller chooses as it enters.
    Any,
    /// It enters attached to this object or player, `None` when that one is undefined.
    Host(Option<u32>),
    /// The host isn't known before the pick.
    Unknown,
}

/// Builds the `ZoneMove` row putting `o` (card `card`) onto battlefield `bf` under `seat` with
/// `flags` (CR 400.6, 614.1d, 712.11a, 710.2). Shared by [`entering_barred`] and
/// [`Exec::put_onto_battlefield`].
fn enter_event(
    prog: &dyn gx_view::derive::Program,
    (o, card): (ObjRef, u16),
    (bf, seat): (u8, u8),
    flags: u16,
) -> Event {
    let mut face = if flags & put_flag::TAPPED != 0
        && !gx_state::mutant::on("put-onto-battlefield-enters-untapped")
    {
        enter_face::TAPPED
    } else {
        0
    };
    if flags & (put_flag::TRANSFORMED | put_flag::CONVERTED) != 0 {
        face |= enter_face::TRANSFORMED | 1;
    }
    // Engine point (CR 710.2): wrong, it enters unflipped.
    if flags & put_flag::FLIPPED != 0
        && !super::faces::turn::noop(gx_state::event::emit::face_change::FLIP)
    {
        let half = prog.layout(card) == layout::FLIP;
        face |= enter_face::FLIPPED | u32::from(half);
    }
    Event::zone_move(0, o.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect)
        .with_seat(seat)
        .with_b(face)
}

/// Bit on `PUT_ATTACHED`'s seat operand asking the card to enter transformed
/// (CR 712.11a, 303.4h): seat numbers are `0..SEAT_LIMIT` (`<= 8`), so bit 8 is free.
pub(in crate::exec) const ATTACH_TRANSFORMED: u32 = 0x100;

/// Unpacks `(raw_seat, flags)` for `PUT_ONTO_BATTLEFIELD` or `PUT_ATTACHED`.
pub(in crate::exec) fn put_seat_flags(op: Opcode, s: u32, flags: u16) -> (u32, u16) {
    if op == Opcode::PutAttached && s & ATTACH_TRANSFORMED != 0 {
        // Engine point (CR 712.11a, 303.4h): wrong, a card put onto the battlefield transformed and
        // attached enters front-face up instead.
        let back = !gx_state::mutant::on("put-attached-transformed-front-face");
        (
            s & !ATTACH_TRANSFORMED,
            if back { put_flag::TRANSFORMED } else { 0 },
        )
    } else {
        (s, flags)
    }
}

/// The `(seat_arg, flags)` of a `PUT_ONTO_BATTLEFIELD` or `PUT_ATTACHED` op, shared by every
/// reader that asks whether a battlefield put can happen (CR 608.2d, 101.2, 614.17).
pub(in crate::exec) fn put_enter_spec(ins: &Instr) -> Option<(Arg, u16)> {
    match ins.op {
        Opcode::PutOntoBattlefield => Some((ins.args[1], Exec::imm(ins.args[2]))),
        Opcode::PutAttached => Some((ins.args[1], 0)),
        _ => None,
    }
}

/// Whether the card in slot `si` put onto the battlefield under `seat` is an Aura that
/// would stay where it is for want of a permanent to enchant (CR 303.4g, 303.4i), the
/// [`put_attached::no_host`] test that leaves it out of an offer.
pub fn aura_stays_unattached<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut gx_view::derive::PullCx<'_>,
    (si, seat): (usize, u8),
) -> Result<bool, crate::replace::ReplError>
where
    G::Derived: Buffer,
{
    let r = g.regions();
    let Some(sl) = r.slots.get(si).copied() else {
        return Ok(false);
    };
    let bf = zone::battlefield(r.n);
    let o = ObjRef {
        slot: si as u16,
        incarnation: sl.incarnation,
    };
    let ev = enter_event(pcx.prog, (o, sl.card), (bf, seat), 0);
    put_attached::no_host(g, d, pcx, (&ev, &[]), (si, sl.card, seat, 0), Onto::Any)
}

/// Whether `PUT_ONTO_BATTLEFIELD` / `PUT_ATTACHED` of the object in slot `si` under `seat` with
/// `flags` is forbidden by a `class::CANT` replacement (CR 608.2d, 101.2, 614.17), reusing
/// [`crate::replace::barred`], or whether that card is an Aura that would stay where it is, with
/// nothing to enchant there ([`put_attached::no_host`], CR 303.4g, 303.4i). A card that is no Aura
/// in a program without such a replacement costs one face read.
pub(crate) fn entering_barred<G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut gx_view::derive::PullCx<'_>,
    (si, seat, flags): (usize, u8, u16),
    onto: Onto,
) -> Result<bool, crate::replace::ReplError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 608.2d, 101.2, 614.17): wrong, a card that can't enter is still offered.
    if gx_state::mutant::on("barred-put-offered") {
        return Ok(false);
    }
    let r = g.regions();
    let Some(sl) = r.slots.get(si).copied() else {
        return Ok(false);
    };
    let bf = zone::battlefield(r.n);
    if sl.zone == bf || sl.zone == zone::NONE {
        return Ok(false);
    }
    let seat = if flags & put_flag::OWNER != 0 {
        sl.owner()
    } else {
        seat
    };
    let o = ObjRef {
        slot: si as u16,
        incarnation: sl.incarnation,
    };
    let ev = enter_event(pcx.prog, (o, sl.card), (bf, seat), flags);
    let pair = [ev, face_down_row(o, flags)];
    let staged: &[Event] = if flags & put_flag::FACE_DOWN != 0 {
        &pair
    } else {
        &[]
    };
    if pcx.prog.has_cant_enter() && crate::replace::barred(g, d, pcx, (&ev, staged))? {
        return Ok(true);
    }
    put_attached::no_host(g, d, pcx, (&ev, staged), (si, sl.card, seat, flags), onto)
}

impl Exec<'_> {
    /// The seat that the `SEARCH` `ins` at `pc` has search a library, and whether it searches another zone too
    /// (CR 701.23a); `None` for a look at some cards, for a search of other zones alone and for a dead seat.
    pub(in crate::exec) fn searcher<G: EmitStore>(
        &self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Option<(u8, bool)> {
        let [counts, f, seat] = ins.args;
        if self.val(routine, counts, pc, ins.op).ok()?? & SEARCH_LOOK != 0 {
            return None;
        }
        let head = match f {
            Arg::Imm(k) => routine.consts.get(usize::from(k)).copied(),
            _ => None,
        };
        let zones = head.filter(|w| w & 0xff == PAIR_HEAD).unwrap_or(0) & zones_head::ZONES;
        let library = zones == 0 || zones & zones_head::LIBRARY != 0;
        // The controller searches another player's library.
        let who = if other_library(routine.consts, f) {
            Self::copy_controller()
        } else {
            seat
        };
        let s = self.val(routine, who, pc, ins.op).ok()??;
        let s = Self::seat(g, s, pc, ins.op).ok()?;
        library.then_some((s, zones & !zones_head::LIBRARY != 0))
    }

    /// Runs `SEARCH`, `SCRY`, `SURVEIL` or `PUT_ONTO_BATTLEFIELD`.
    pub(super) fn library_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        match ins.op {
            Opcode::Search => self.search(g, routine, ins, pc),
            Opcode::PutOntoBattlefield | Opcode::PutAttached => {
                self.put_onto_battlefield::<J, L, G>(g, d, log, routine, ins, pc)
            }
            Opcode::Scry | Opcode::Surveil => {
                self.scry_step::<J, L, G>(g, d, log, routine, ins, pc)
            }
            other => Err(ExecError::Unsupported(other)),
        }
    }

    /// The seat a `PUT_ONTO_BATTLEFIELD` puts under: the card's `owner` with
    /// [`put_flag::OWNER`] (CR 110.2a), else the seat operand `s`.
    pub(super) fn put_seat<G: EmitStore>(
        g: &mut G,
        s: u32,
        owner: u8,
        flags: u16,
        pc: u16,
    ) -> Result<u8, ExecError> {
        if flags & put_flag::OWNER != 0 {
            return Ok(owner);
        }
        Self::seat(g, s, pc, Opcode::PutOntoBattlefield)
    }

    /// `SEARCH`: stops the run with the `LIBRARY` choice.
    fn search<G: EmitStore>(
        &mut self,
        g: &mut G,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        let op = ins.op;
        let [a, f, c] = ins.args;
        let bad = ExecError::Operand { pc, op };
        let Arg::Reg(_) = a else {
            return Err(bad);
        };
        let counts = self.val(routine, a, pc, op)?.ok_or(bad)?;
        let (mut max, mut min) = (counts as u8, (counts >> 8 & 0x7f) as u8);
        // Engine points `search-any-finds-one` and `search-any-must-find`: a
        // search for any number of cards (count word 255) goes wrong.
        if max == u8::MAX && gx_state::mutant::on("search-any-finds-one") {
            max = 1;
        }
        if max == u8::MAX && gx_state::mutant::on("search-any-must-find") {
            min = max;
        }
        let valid = counts <= 0xffff
            || (counts & SEARCH_LOOK != 0 && counts & !gx_prog::op::search_look::KNOWN == 0);
        if min > max || !valid {
            return Err(bad);
        }
        // A suspension inside an open batch would split it (D4).
        if self.open {
            return Err(ExecError::BatchNested(pc));
        }
        let Some(s) = self.val(routine, c, pc, op)? else {
            return Ok(());
        };
        let mut seat = Self::seat(g, s, pc, op)?;
        if max == 0 {
            return Ok(());
        }
        // CR 701.23a: the owner is found again from the op as the choice is posed.
        if other_library(routine.consts, f) {
            let you = self
                .val(routine, Self::copy_controller(), pc, op)?
                .ok_or(bad)?;
            seat = Self::seat(g, you, pc, op)?;
        }
        Err(ExecError::Choose {
            pc: pc.wrapping_add(1),
            kind: kind::LIBRARY,
            seat,
            min,
            max,
            reg: 0,
        })
    }

    /// `PUT_ONTO_BATTLEFIELD`: stages the move and follows register `a` to the
    /// new object (CR 400.7).
    fn put_onto_battlefield<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let op = ins.op;
        let [a, b, c] = ins.args;
        let bad = ExecError::Operand { pc, op };
        let Some(si) = self
            .val(routine, a, pc, op)?
            .and_then(|o| self.find_for_action(g, o))
        else {
            return Ok(());
        };
        let Some(s) = self.val(routine, b, pc, op)? else {
            return Ok(());
        };
        let attached = op == Opcode::PutAttached;
        let (s, flags) = put_seat_flags(op, s, if attached { 0 } else { Self::imm(c) });
        let back = flags & (put_flag::TRANSFORMED | put_flag::CONVERTED) != 0;
        if flags & !KNOWN_FLAGS != 0 {
            return Err(bad);
        }
        let n = g.regions().n;
        let sl = g.regions().slots.get(si).copied().ok_or(bad)?;
        let seat = Self::put_seat(g, s, sl.owner(), flags, pc)?;
        let departed = super::each::left(g, seat);
        // CR 110.2a, 400.6: the staged seat is the controller it enters under,
        // the owner or another seat; no layer-2 effect. A departed seat's
        // entry is dropped by `act::entering` (CR 800.4b).
        let bf = zone::battlefield(n);
        if sl.zone == bf {
            return Ok(());
        }
        let o = ObjRef {
            slot: si as u16,
            incarnation: sl.incarnation,
        };
        // CR 702.34a: a spell cast from a graveyard leaving the stack goes to
        // exile, not the battlefield.
        if let Some(to) = super::zone_move::stack_exit(&sl, n) {
            let ev = Event::zone_move(0, o.to_u32(), pack_dest(to, Pos::Top), Cause::Effect);
            self.stage(ev, pc)?;
            return self.moved::<J, L, G>(g, d, log, a, o, pc);
        }
        if back {
            // CR 712.11a: only a double-faced card (CR 712.1: transforming or
            // modal) may enter transformed or converted; any other card stays
            // in its current zone. CR 712.11b, 701.27j, 701.28h: nor does one
            // whose back face is an instant or sorcery enter, and from the
            // stack it goes to its owner's graveyard instead.
            // Engine point (CR 712.11a): wrong, any card with a second face
            // enters transformed.
            if !layout::double_faced(self.work.derive.prog.layout(sl.card))
                && !gx_state::mutant::on("put-transformed-any-layout")
            {
                return Ok(());
            }
            let row = self.prog_face(sl.card, 1);
            if row == Face::default() {
                return Ok(());
            }
            // Engine point (CR 701.27j, 701.28h): wrong, a card whose back face
            // is an instant or sorcery is not sent to the graveyard: the move is
            // tried with that face up.
            if row.types & SPELL_TYPES != 0 && !gx_state::mutant::on("spell-back-face-enters") {
                // Engine point (CR 712.11b): wrong, from any zone the card
                // goes to its owner's graveyard.
                if sl.zone != zone::stack(n)
                    && !gx_state::mutant::on("spell-back-face-leaves-its-zone")
                {
                    return Ok(());
                }
                let gy = zone::graveyard(usize::from(sl.owner()));
                let ev = Event::zone_move(0, o.to_u32(), pack_dest(gy, Pos::Top), Cause::Effect);
                self.stage(ev, pc)?;
                return self.moved::<J, L, G>(g, d, log, a, o, pc);
            }
        }
        // CR 303.4h, 303.4i: the host an effect puts it onto the battlefield
        // attached to, if it may be.
        let host = if attached && !departed {
            match self.enter_host(g, d, routine, c, (si, sl, seat, back), pc)? {
                put_attached::Host::Stays => {
                    return self.stays_put::<J, L, G>(g, d, log, (a, o, sl), pc);
                }
                put_attached::Host::Unattached => None,
                put_attached::Host::Attach(h) => Some(h),
            }
        } else {
            None
        };
        let ev = enter_event(self.work.derive.prog, (o, sl.card), (bf, seat), flags);
        self.stage(ev, pc)?;
        if let Some(h) = host {
            self.stage(put_attached::entering_attach(o, h), pc)?;
        }
        if departed {
            return Ok(());
        }
        if back {
            self.with_materials(g, o, pc)?;
        }
        if let Some(ev) = entering_counter(o, flags, seat) {
            self.stage(ev, pc)?;
        }
        if flags & put_flag::FACE_DOWN != 0 {
            self.stage(face_down_row(o, flags), pc)?;
        } else {
            self.battle_protector(g, sl.card, back, o, seat, pc)?;
        }
        if !self.open {
            self.arrival_no_abilities = self.arrival_removes_abilities(g, routine);
        }
        self.moved::<J, L, G>(g, d, log, a, o, pc)
    }

    /// The cards exiled to craft the card `o` in exile go with it as it returns transformed, in one batch with
    /// its entry: a size worked out from them is right as it enters (CR 702.167c, 614.12).
    fn with_materials<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        o: ObjRef,
        pc: u16,
    ) -> Result<(), ExecError> {
        // Engine point (CR 702.167c, 400.7): wrong, the link stays with the card in exile.
        if gx_state::mutant::on("craft-link-stays-in-exile") {
            return Ok(());
        }
        let r = g.regions();
        for ev in crate::control::cast::cost_link::carried((&*r.links, &*r.links_free), o) {
            self.stage(ev, pc)?;
        }
        Ok(())
    }

    /// CR 310.9a, 310.12a: a battle put onto the battlefield enters with its
    /// protector designated (controller for non-Siege; sole live opponent for
    /// Siege; 2+ opponents are chosen by SBA 704.5x before priority).
    fn battle_protector<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        card: u16,
        back: bool,
        o: ObjRef,
        seat: u8,
        pc: u16,
    ) -> Result<(), ExecError> {
        let face_idx = u8::from(back);
        if self.prog_face(card, face_idx).types & gx_view::sba_cand::ty::BATTLE != 0 {
            let siege_id = self.work.derive.prog.siege_subtype();
            let siege = siege_id != 0
                && self
                    .work
                    .derive
                    .prog
                    .subtypes(card, face_idx)
                    .contains(&siege_id);
            let prot = if !siege {
                Some(seat)
            } else {
                let n = super::seats(g).min(8);
                let left = g.regions().header.seat_fields.get(4).copied().unwrap_or(0);
                let live = (((1u16 << n) - 1) as u8) & !left;
                let opps = live & !(1u8 << seat);
                (opps.count_ones() == 1).then(|| opps.trailing_zeros() as u8)
            };
            if let Some(p) = prot {
                self.stage(
                    crate::control::resolve::battle::entering_protector(o, p),
                    pc,
                )?;
            }
        }
        Ok(())
    }
}

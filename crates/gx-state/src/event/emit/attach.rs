//! `Attach`, `Unattach` and `ControlChange` folds (CR 701.3, 613.1b;
//! 01 "Records", 03 status group).
//!
//! The attached-to link is the slot's `attached` ObjRef. Its reverse is a
//! chain per host slot: the host's `attach_head` names its first attached
//! object (slot + 1, 0 none) and each attached object's `attach_next` the
//! next one. The chain is keyed by slot, not by object: it stays through
//! the host's zone moves, so an Aura whose host left still sits in that
//! slot's chain with a stale `attached` until the state-based action takes
//! it out (704.5m). A member is attached to the host's current object only
//! when its `attached` resolves to it, so the chain is a superset readers
//! filter by one compare. Every write is journalled while a mark is open,
//! so rollback restores both directions.
//!
//! A player can be the host too (CR 701.3a, 303.4, 702.5d): the slot's
//! `attached` then holds a player host, `PLAYER_HOST | seat` at incarnation
//! 0 (owner decision 12-16 00:10Z, design-1215 #3247). No slot has that
//! number and incarnation 0 is never live, so it never resolves to an
//! object; it is never `ObjRef::NONE`, and the blob rewrite and diff leave
//! an incarnation-0 value as it is. A player has no chain: the attachment's
//! `attach_next` stays 0, and what is attached to a seat is found by a scan
//! of the battlefield, as a battle's protector is.
//!
//! Cost: `Attach` and `Unattach` walk one host's chain (its attachments,
//! a handful); `ZoneMove` pays one compare (`attached == NONE`) unless the
//! moved object is itself attached. A game with no attachments pays that
//! compare per move and nothing else.

use super::*;

/// `ControlChange` flags bits (03 row 16).
pub mod control_flag {
    /// The change happens as the turn begins (CR 611.2b): the permanent has
    /// been its new controller's continuously since the turn began, so it is
    /// not summoning sick (CR 302.6). `gx-core`'s turn start sets it
    /// (`follow::sync_as_turn_begins`).
    pub const AS_TURN_BEGINS: u8 = 1;
}

/// The slot field of a player host: `PLAYER_HOST | seat`, the seat in the
/// low three bits (seats 0..=7). No layout has this many slots.
pub const PLAYER_HOST: u16 = 0x8000;

/// The `attached` value of a host that is seat `seat` (CR 701.3a).
pub const fn player_host(seat: u8) -> ObjRef {
    ObjRef {
        slot: PLAYER_HOST | (seat & 7) as u16,
        incarnation: 0,
    }
}

/// The seat a stored `attached` (or `Attach` host operand) names, if it is a
/// player host. A stale object link, a seat number alone and `NONE` are not.
pub const fn host_seat(a: u32) -> Option<u8> {
    let r = ObjRef::from_u32(a);
    if r.incarnation == 0 && r.slot & !7 == PLAYER_HOST {
        Some((r.slot & 7) as u8)
    } else {
        None
    }
}

/// The chain encoding of slot `si`: slot + 1 (0 is the end).
const fn link_of(si: usize) -> u16 {
    (si as u16).wrapping_add(1)
}

/// The slot a chain word names, if any.
const fn slot_of(w: u16) -> Option<usize> {
    if w == 0 { None } else { Some(w as usize - 1) }
}

/// The objects attached to slot `host`'s chain whose link resolves to
/// `host` now: each attached object's slot, at most `slots.len()` of them
/// (a longer walk is a corrupt chain and stops).
pub fn attached_to(slots: &[Slot], host: usize) -> impl Iterator<Item = usize> + '_ {
    let mut at = slots.get(host).and_then(|h| slot_of(h.attach_head));
    let mut steps = 0usize;
    core::iter::from_fn(move || {
        while let Some(x) = at {
            steps += 1;
            if steps > slots.len() {
                return None;
            }
            let s = slots.get(x)?;
            at = slot_of(s.attach_next);
            if crate::store::resolve(slots, ObjRef::from_u32(s.attached)) == Some(host as u16) {
                return Some(x);
            }
        }
        None
    })
}

/// Whether what is attached in `s` counts: an attachment that is phased out is treated as though it does
/// not exist (CR 702.26b).
#[inline]
fn counts(s: &Slot) -> bool {
    // Engine point (CR 702.26b): wrong, it counts.
    s.status & status::PHASED_OUT == 0 || crate::mutant::on("phased-attachment-counts")
}

/// [`attached_to`] as the rules see it: the attachments of `host` that are not phased out. Who asks what
/// is attached to a permanent asks this; `attached_to` itself is for what keeps the links (the folds,
/// phasing).
pub fn attachments(slots: &[Slot], host: usize) -> impl Iterator<Item = usize> + '_ {
    attached_to(slots, host).filter(|&x| slots.get(x).is_some_and(counts))
}

/// The attachments of players, without the phased-out ones as in [`attachments`]: the slot of each and
/// its host's seat, over the permanents `field` lists (a player has no chain).
pub fn player_attachments<'a>(
    slots: &'a [Slot],
    field: &'a [u16],
) -> impl Iterator<Item = (usize, u8)> + 'a {
    field.iter().filter_map(|&x| {
        let s = slots.get(usize::from(x)).filter(|s| counts(s))?;
        host_seat(s.attached).map(|seat| (usize::from(x), seat))
    })
}

/// The host slots a change of one slot's `attached` link from `was` to
/// `now` sets dirty (06 "Incremental behaviour", CR 613.7e): the host it
/// joins and, when that differs, the one it leaves. A host's `chars` entry
/// is computed from its attachments' links, which live in the attachments'
/// slots, so a host whose chain the edit did not write (the attachment is
/// not its chain's head) holds no changed byte of its own. `emit` sets
/// these dirty after `Attach`, `Unattach` and a zone move, and rollback
/// after it restores an `attached` field: one function, so an undone edit
/// dirties exactly the hosts the forward edit did (W6-1). Two compares.
pub(super) fn hosts_moved(was: u32, now: u32) -> [Option<u16>; 2] {
    // A player host is no slot: it dirties no host's `chars`.
    let host = |a: u32| {
        (a != ObjRef::NONE.to_u32() && host_seat(a).is_none()).then_some(ObjRef::from_u32(a).slot)
    };
    [host(now), if was == now { None } else { host(was) }]
}

/// Every member of slot `host`'s chain, stale links included (what
/// `sba_cand` re-tests when the host changes, 704.5m to 704.5p).
pub fn chain_of(slots: &[Slot], host: usize) -> impl Iterator<Item = usize> + '_ {
    let mut at = slots.get(host).and_then(|h| slot_of(h.attach_head));
    let mut steps = 0usize;
    core::iter::from_fn(move || {
        let x = at?;
        steps += 1;
        if steps > slots.len() {
            return None;
        }
        at = slots.get(x).and_then(|s| slot_of(s.attach_next));
        Some(x)
    })
}

/// Where a slot sits in its host's chain ([`Regions::unchain_save`]).
#[derive(Clone, Copy)]
pub(super) enum Link {
    /// The host's `attach_head` names it.
    Head,
    /// Slot `p`'s `attach_next` names it.
    After(usize),
    /// No chain member names it: its host slot was freed (a host that
    /// ceased to exist unlinks its members, [`Regions::cease_chain_save`]),
    /// so the edit writes nothing but the slot's own link.
    Absent,
}

/// A planned chain edit ([`Regions::unchain_save`]).
#[derive(Clone, Copy)]
pub(super) struct Unchain {
    host: usize,
    at: Link,
    next: u16,
}

impl<B: MarkOps> Regions<'_, B> {
    /// Plans taking slot `x` out of its host's chain and saves every field
    /// the edit writes but `x`'s own (all or nothing: the caller writes
    /// after its last fallible step). `None` when `x` is not attached.
    pub(super) fn unchain_save(&mut self, x: usize, ev: u16) -> Result<Option<Unchain>, EmitError> {
        let s = self.slots.get(x).ok_or(EmitError::Stale(x as u32))?;
        if s.attached == ObjRef::NONE.to_u32() {
            return Ok(None);
        }
        // A player host has no chain: only the slot's own link is cleared.
        if host_seat(s.attached).is_some() {
            return Ok(Some(Unchain {
                host: 0,
                at: Link::Absent,
                next: 0,
            }));
        }
        let host = ObjRef::from_u32(s.attached).slot as usize;
        let next = s.attach_next;
        let me = link_of(x);
        let head = self.slots.get(host).map_or(0, |h| h.attach_head);
        let at = if head == me {
            self.save_slot(host, slot_at::ATTACH_HEAD, 2, ev)?;
            Link::Head
        } else {
            let p = chain_of(self.slots, host)
                .find(|&p| self.slots.get(p).is_some_and(|q| q.attach_next == me));
            match p {
                Some(p) => {
                    self.save_slot(p, slot_at::ATTACH_NEXT, 2, ev)?;
                    Link::After(p)
                }
                None => Link::Absent,
            }
        };
        Ok(Some(Unchain { host, at, next }))
    }

    /// Writes a planned [`Regions::unchain_save`] edit: the host's chain
    /// skips `x`. `x`'s own link is the caller's to clear.
    pub(super) fn unchain_put(&mut self, u: Unchain) {
        let w = match u.at {
            Link::Head => self.slots.get_mut(u.host).map(|h| &mut h.attach_head),
            Link::After(p) => self.slots.get_mut(p).map(|q| &mut q.attach_next),
            Link::Absent => None,
        };
        if let Some(w) = w {
            *w = u.next;
        }
    }

    /// Saves the `attach_next` of every member of slot `si`'s chain and
    /// returns the chain's head word, before slot `si` is freed (a host that
    /// ceases to exist, CR 400.7): [`Regions::cease_chain_put`] then clears
    /// each member's link, so no member stays linked to a free slot and a
    /// free slot is `FREE_SLOT`. Each member keeps its stale
    /// `attached`, which resolves to nothing, for 704.5m to 704.5p. The walk
    /// is the host's attachments; a host with none pays one load.
    pub(super) fn cease_chain_save(&mut self, si: usize, ev: u16) -> Result<u16, EmitError> {
        let head = self.slots.get(si).map_or(0, |h| h.attach_head);
        let mut at = slot_of(head);
        let mut steps = 0usize;
        while let Some(x) = at {
            steps += 1;
            if steps > self.slots.len() {
                break;
            }
            self.save_slot(x, slot_at::ATTACH_NEXT, 2, ev)?;
            at = self.slots.get(x).and_then(|s| slot_of(s.attach_next));
        }
        Ok(head)
    }

    /// Writes what [`Regions::cease_chain_save`] saved: every member of the
    /// chain that began at `head` is unlinked.
    pub(super) fn cease_chain_put(&mut self, head: u16) {
        let mut at = slot_of(head);
        let mut steps = 0usize;
        while let Some(x) = at {
            steps += 1;
            if steps > self.slots.len() {
                break;
            }
            at = self.slots.get_mut(x).and_then(|s| {
                let n = s.attach_next;
                s.attach_next = 0;
                slot_of(n)
            });
        }
    }

    /// Whether `seat` exists and has not left the game (CR 800.4a).
    pub(super) fn seat_in_game(&self, seat: u8) -> bool {
        (seat as usize) < self.n
            && u32::from(self.header.seat_fields[header_at::LEFT]) & (1 << seat) == 0
    }

    /// Takes slot `x` out of its host's chain and clears its link (saved
    /// first).
    fn unlink(&mut self, x: usize, ev: u16) -> Result<(), EmitError> {
        let Some(u) = self.unchain_save(x, ev)? else {
            return Ok(());
        };
        self.save_slot(x, slot_at::ATTACHED, 4, ev)?;
        self.save_slot(x, slot_at::ATTACH_NEXT, 2, ev)?;
        self.unchain_put(u);
        if let Some(s) = self.slots.get_mut(x) {
            s.attached = ObjRef::NONE.to_u32();
            s.attach_next = 0;
        }
        Ok(())
    }

    /// `Attach` (CR 701.3a, 613.7e): `a` becomes attached to host `b`,
    /// leaving any host it had, and takes a new timestamp. Attaching to
    /// itself is a bad operand; whether the host is legal is the op's and
    /// the state-based actions' question (701.3b, 704.5m), not the fold's.
    pub(super) fn fold_attach(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let x = self.live(ev.a)?;
        // The host: a live object, or a seat still in the game (CR 701.3a).
        let h = match host_seat(ev.b) {
            Some(seat) if self.seat_in_game(seat) => None,
            Some(_) => return Err(EmitError::BadOperand(K::Attach)),
            None => Some(self.live(ev.b)?),
        };
        if h == Some(x) {
            return Err(EmitError::BadOperand(K::Attach));
        }
        // Every save before any write, so a capacity stall changes nothing.
        let was = self.slots.get(x).map_or(0, |s| s.attached);
        let un = self.unchain_save(x, ev.batch)?;
        if let Some(h) = h {
            self.save_slot(h, slot_at::ATTACH_HEAD, 2, ev.batch)?;
        }
        self.save_slot(x, slot_at::TIMESTAMP, 4, ev.batch)?;
        self.save_slot(x, slot_at::ATTACHED, 4, ev.batch)?;
        self.save_slot(x, slot_at::ATTACH_NEXT, 2, ev.batch)?;
        self.save_header(header_at::NEXT_TS, 4, ev.batch)?;
        if let Some(u) = un {
            self.unchain_put(u);
        }
        let head = h.map_or(0, |h| self.slots.get(h).map_or(0, |s| s.attach_head));
        let ts = self.header.next_ts;
        self.header.next_ts = ts.wrapping_add(1);
        if let Some(s) = self.slots.get_mut(x) {
            s.attached = ev.b;
            s.attach_next = head;
            // Engine point (CR 613.7e): attaching keeps the old timestamp.
            if !crate::mutant::on("attach-keeps-timestamp") {
                s.timestamp = ts;
            }
        }
        if let Some(s) = h.and_then(|h| self.slots.get_mut(h)) {
            s.attach_head = link_of(x);
        }
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(x as u16),
                hosts: hosts_moved(was, ev.b),
                ..Touched::default()
            },
        ))
    }

    /// `Unattach` (CR 701.3d): `a` stops being attached; it stays where it is.
    pub(super) fn fold_unattach(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let x = self.live(ev.a)?;
        let was = self.slots.get(x).map_or(0, |s| s.attached);
        self.unlink(x, ev.batch)?;
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(x as u16),
                hosts: hosts_moved(was, ObjRef::NONE.to_u32()),
                ..Touched::default()
            },
        ))
    }

    /// `ControlChange` (CR 613.1b, 701.12): the store controller of `a`
    /// becomes `seat`, as layer 2 decided. A permanent that changes controller
    /// is removed from combat (506.4) and has not been under its new
    /// controller's control since that seat's most recent turn began (302.6),
    /// so it is summoning sick until then; before the first turn no turn has
    /// begun (10). A change made *as the turn begins* (CR 611.2b: the return of
    /// a "until your next turn" control effect, flags bit
    /// [`control_flag::AS_TURN_BEGINS`]) to that turn's active seat is the
    /// exception: the permanent has been its controller's since the turn began,
    /// so the fold clears its summoning sickness instead of setting it (302.6).
    /// The other exception is a return to the base controller of what the facts
    /// word says they have had since their turn began, while it was phased out
    /// ([`crate::facts::HELD_WHILE_OUT`], 702.26d).
    ///
    /// `ctl_base` keeps the controller layer 2 starts from (CR 110.2): the
    /// first change away from it saves it (seat + 1), a change back to it
    /// clears it, so `chars` still seeds layer 2 from the base while the
    /// store controller follows the effect, and an ended effect returns
    /// control the same way it took it.
    pub(super) fn fold_control_change(
        &mut self,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::ControlChange;
        let x = self.live(ev.a)?;
        let seat = self.seat(ev, k)? as u8;
        let s = self.slots.get(x).ok_or(EmitError::BadOperand(k))?;
        let prior = s.controller() as usize;
        if s.controller() == seat {
            return Ok((ObjRef::NONE, Touched::default()));
        }
        let row = self.combat_leave_save(x, ev.batch)?;
        self.save_slot(x, slot_at::OWNER, 1, ev.batch)?;
        self.save_slot(x, slot_at::STATUS, 2, ev.batch)?;
        self.save_slot(x, slot_at::CTL_BASE, 1, ev.batch)?;
        let sick = self.turn_plan.turn_no != 0;
        // CR 611.2b, 302.6: a change made as the turn begins, to that turn's
        // active seat, leaves the permanent its new controller's since the turn
        // began; any other change is mid-turn and makes it summoning sick.
        let as_begins =
            ev.flags() & control_flag::AS_TURN_BEGINS != 0 && seat == self.turn_plan.active;
        if let Some(s) = self.slots.get_mut(x) {
            let base = s.ctl_base & 0xF == seat + 1;
            s.ctl_base = match s.ctl_base & 0xF {
                0 => (prior as u8 + 1) | (s.ctl_base & 0xF0),
                b if b == seat + 1 => s.ctl_base & 0xF0,
                _ => s.ctl_base,
            };
            s.set_controller(seat);
            let held = |w: &u64| crate::facts::get(*w, crate::facts::HELD_WHILE_OUT) != 0;
            if as_begins || (base && self.facts.get(x).is_some_and(held)) {
                s.status &= !status::SICK;
            } else if sick {
                s.status |= status::SICK;
            }
            // 506.4: removed from combat, so no longer attacking or blocking.
            if row.is_some() {
                s.status &= !(status::ATTACKING | status::BLOCKING);
            }
        }
        self.combat_leave_put(row);
        let seats = if prior < self.n { 1 << prior } else { 0 } | 1 << seat;
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(x as u16),
                seats,
                ..Touched::default()
            },
        ))
    }
}

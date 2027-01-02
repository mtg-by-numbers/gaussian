//! Zone folds: `ZoneMove`, `Draw`, `PushSpell`, `PushAbility`, `PopStack`.

use super::*;
use crate::event::Gone;
use crate::event::verify::is_damaged;
use crate::zone::ZoneKind;

/// The zone a move from `from` to `to` ends in: `to` (CR 701.13a: an
/// exiled permanent goes to exile).
fn exiled_to(n: usize, (from, to): (u8, u8), owner: u8) -> u8 {
    // Engine point (CR 701.13a): wrong, an exiled permanent goes to its
    // owner's graveyard.
    if from == zone::battlefield(n) && to == zone::exile(n) && crate::mutant::on("exile-to-yard") {
        zone::graveyard(usize::from(owner))
    } else {
        to
    }
}

/// The permanent that the mutating spell `ev` ceases as a part of (CR 702.140f).
fn joins(ev: &Event, stack: bool) -> Option<ObjRef> {
    match ev.gone() {
        Some(Gone::Part(host)) if stack => Some(host),
        _ => None,
    }
}

impl<B: MarkOps> Regions<'_, B> {
    // ------------------------------------------------ zone moves

    /// Validates a move as `Parts::move_slot` will, and finds its segment edit.
    pub(super) fn plan_move(
        &self,
        slot: u16,
        from: u8,
        to: u8,
        pos: Pos,
    ) -> Result<MovePlan, EmitError> {
        let si = slot as usize;
        let Some(cur) = self.slots.get(si) else {
            return Err(MoveError::BadSlot.into());
        };
        if cur.zone != from {
            return Err(MoveError::NotInZone.into());
        }
        let hf = zone::header_of(self.index, from);
        let ht = zone::header_of(self.index, to);
        if (from != zone::NONE && hf.is_none()) || (to != zone::NONE && ht.is_none()) {
            return Err(MoveError::BadZone.into());
        }
        if from == zone::NONE && !zone::bit(self.free, si) {
            return Err(MoveError::NotFree.into());
        }
        if cur.incarnation == u16::MAX {
            return Err(incarnation_wrap());
        }
        let mut plan = MovePlan {
            slot,
            from,
            to,
            hf: None,
            pf: 0,
            ht: None,
            pt: 0,
        };
        let same = from == to;
        if !same || zone::repositions(from, self.n) {
            if let Some(h) = hf {
                plan.pf =
                    zone::position(self.order, self.zones, h, slot).ok_or(MoveError::NotInZone)?;
                plan.hf = Some(h);
            }
            if let Some(h) = ht {
                let len = self.zones.get(h).ok_or(MoveError::BadZone)?.len as usize - same as usize;
                plan.pt = match pos {
                    Pos::Top => 0,
                    Pos::Bottom => len,
                    Pos::FromTop(k) => (k as usize).min(len),
                };
                plan.ht = Some(h);
            }
        }
        Ok(plan)
    }

    /// Journals every field the move will write (D6).
    pub(super) fn journal_move(&mut self, p: &MovePlan, ev: u16) -> Result<(), EmitError> {
        if !self.mb.is_open() {
            return Ok(());
        }
        let si = p.slot as usize;
        let was = bytes::slot_to_bytes(self.slots.get(si).ok_or(MoveError::BadSlot)?);
        self.save_image::<{ region::SLOT }, _>(p.slot, 0, &was, ev)?;
        if p.hf.is_some() || p.ht.is_some() {
            let flags = if p.hf.is_some() { ORDER_REMOVED } else { 0 }
                | if p.ht.is_some() { ORDER_INSERTED } else { 0 };
            let pf = (p.pf as u16).to_le_bytes();
            let pt = (p.pt as u16).to_le_bytes();
            let rec = [
                flags,
                p.hf.unwrap_or(0) as u8,
                pf[0],
                pf[1],
                p.ht.unwrap_or(0) as u8,
                0,
                pt[0],
                pt[1],
            ];
            self.save::<{ region::ORDER }>(p.slot, 0, &rec, ev)?;
        }
        if p.from == zone::NONE || p.to == zone::NONE {
            self.save_word(pool::FREE, si / 32, ev)?;
        }
        if p.to != zone::NONE {
            self.save_header(header_at::NEXT_TS, 4, ev)?;
        }
        if p.from == zone::NONE && p.to != zone::NONE && p.slot >= self.header.slot_high {
            self.save_header(header_at::SLOT_HIGH, 2, ev)?;
        }
        let mut cell = self.slots.get(si).ok_or(MoveError::BadSlot)?.spill;
        let mut steps = 0;
        while cell != END && steps < self.counter_spill.len() {
            let Some(next) = self.counter_spill.get(cell as usize).map(|c| c.next) else {
                break;
            };
            self.save_cell(cell as usize, ev)?;
            self.save_word(pool::COUNTER_FREE, cell as usize / 32, ev)?;
            cell = next;
            steps += 1;
        }
        self.stickers_save(si, ev)?;
        let [free0, ..] = *self.locked_free;
        let mut live = !free0 & ((1u32 << ce_scope::SETS) - 1);
        if live != 0 {
            let sets = ce_scope::SETS as usize;
            let words = self.locked.len() / sets;
            while live != 0 {
                let set = live.trailing_zeros() as usize;
                live &= live - 1;
                let w = set * words + si / 32;
                if self
                    .locked
                    .get(w)
                    .is_some_and(|&x| x & (1 << (si % 32)) != 0)
                {
                    self.save_word(pool::LOCKED, w, ev)?;
                }
            }
        }
        Ok(())
    }

    /// CR 712.9, 712.11a: a move onto the battlefield may name the face the
    /// permanent enters with (`b`, [`enter_face`]; 0 from a `Create`, whose
    /// `b` is its card); in a library `b` says who knows the card there ([`seen`]), elsewhere it is
    /// ignored. With [`enter_face::TAPPED`]
    /// (or [`enter_face::CREATE_TAPPED`] in `flags` on `Create`) it enters
    /// tapped (CR 614.1d, 707.2): the status bit, no `Tap` event, so it never
    /// "becomes tapped" (701.26a). A `b` of that bit alone names no face.
    #[inline]
    fn enter_face_put(&mut self, si: usize, b: u32, flags: u8, to: u8, create: bool) {
        if create {
            if flags & enter_face::CREATE_TAPPED != 0
                && to == zone::battlefield(self.n)
                && let Some(sl) = self.slots.get_mut(si)
            {
                sl.status |= status::TAPPED;
            }
            return;
        }
        if b == 0 {
            return;
        }
        if to != zone::battlefield(self.n) {
            return self.seen_put(si, b, to);
        }
        if let Some(sl) = self.slots.get_mut(si) {
            if b & !enter_face::TAPPED != 0 {
                sl.face = (b & enter_face::FACE) as u8;
            }
            if b & enter_face::TAPPED != 0 {
                sl.status |= status::TAPPED;
            }
            if b & enter_face::FLIPPED != 0 {
                sl.status |= status::FLIPPED;
            }
        }
    }

    /// The card in slot `si`, just put into a library `to`, is known there to the seats `b` names ([`seen`]);
    /// one put into a hand that every player saw go (`seen::SHOWN`) is known there to all (CR 400.2, 701.20a).
    #[cold]
    #[inline(never)]
    fn seen_put(&mut self, si: usize, b: u32, to: u8) {
        let known = match zone::kind(to, self.n) {
            ZoneKind::Library => (b >> seen::SEATS) as u8,
            ZoneKind::Hand if b & seen::SHOWN != 0 && !zone::lost_in_hand() => {
                ((1u32 << self.n) - 1) as u8
            }
            _ => return,
        };
        if let Some(sl) = self.slots.get_mut(si) {
            sl.known = known;
        }
    }

    /// Engine points (CR 712.10, 712.11): a spell enters with the back face up
    /// whichever face was cast; a card put onto the battlefield from another
    /// zone enters with its back face up.
    #[cold]
    fn entry_face_mutants(&mut self, si: usize, (from, to): (u8, u8), b: u32, create: bool) {
        if !crate::mutant::LIVE || create || to != zone::battlefield(self.n) {
            return;
        }
        let stack = from == zone::stack(self.n);
        let Some(sl) = self.slots.get_mut(si) else {
            return;
        };
        let back = if stack {
            crate::mutant::on("spell-enters-back-face")
        } else {
            b == 0 && crate::mutant::on("put-dfc-enters-back-face")
        };
        if back {
            sl.face = 1;
        }
    }

    /// The card, face and owner of what a creation puts into slot `si`.
    #[inline]
    fn card_made(&mut self, si: usize, (card, face, owner): (u16, u8, u8)) {
        if let Some(sl) = self.slots.get_mut(si) {
            (sl.card, sl.face) = (card, face);
            sl.set_owner(owner);
        }
    }

    pub(super) fn fold_zone_move<const PILE: bool>(
        &mut self,
        ev: &Event,
        mut pile_ctx: Option<pile::PileCtx<'_, '_>>,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::ZoneMove;
        let cause = Cause::from_u8(ev.cause).ok_or(EmitError::BadOperand(k))?;
        let (to, pos) = zone::unpack_dest(pile::dest::<PILE>(ev, self.n));
        let create = cause == Cause::Create;
        let si = if create {
            ObjRef::from_u32(ev.a).slot as usize
        } else {
            self.live(ev.a)?
        };
        let Some(cur) = self.slots.get(si) else {
            return Err(MoveError::BadSlot.into());
        };
        let from = if create { zone::NONE } else { cur.zone };
        let to = exiled_to(self.n, (from, to), cur.owner());
        if (from == zone::NONE) != create || (to == zone::NONE) != (cause == Cause::Cease) {
            return Err(MoveError::BadCause.into());
        }
        let (card, face, owner, patch) = self.create_operands(ev, create)?;
        let cease = Self::cease_patch::<PILE>(to, cur);
        // The link before the move: the host it leaves goes dirty (attach.rs).
        let was = self.slots.get(si).map_or(0, |s| s.attached);
        let plan = self.plan_move(si as u16, from, to, pos)?;
        self.journal_move(&plan, ev.batch)?;
        let damaged = self.leave_damaged(si, create, K::ZoneMove, ev.batch)?;
        let (release, spell_lki) = self.stack_leave_save(si, from, ev.batch)?;
        let made = (
            ev.flags() & CREATE_TOKEN != 0,
            ev.flags() & CREATE_EXTRA == CREATE_COPY,
        );
        // On a destruction, and on a card put back where it is ([`NO_COLLECT`]), the bit has another meaning.
        let uncollected = cause == Cause::Destroy || (from == to && may_be_uncollected(ev.cause));
        let bad_tapped = !uncollected && ev.flags() & enter_face::CREATE_TAPPED != 0;
        if !create && (made.0 || made.1 || bad_tapped) {
            return Err(EmitError::BadOperand(k));
        }
        let carry = self.face_carry(si, (from, to, cause), (ev.b, ev.batch))?;
        let facts = self.facts_move_save(si, (from, to), ev.c(), ev.batch)?;
        // CR 506.4: a combatant that moves leaves combat in this fold (10).
        let combat = (!create).then(|| self.combat_leave_save(si, ev.batch));
        let combat = combat.transpose()?.flatten();
        // CR 903.9a: a commander's pending-return bit follows its move (13).
        let cmdr_to = self.commander_zone::<PILE>(pile_ctx.as_ref(), (si, to, ev));
        let cmdr = self.commander_move_save(si, cmdr_to, ev.batch, create)?;
        let joined = joins(ev, from == zone::stack(self.n));
        let carried = self.spell_carry_save(ev, (from, to), joined.is_some())?;
        let played = self.played_seat(ev, si, cause, to);
        if let Some(s) = played {
            self.save_seat(s, seat_at::LANDS_PLAYED, 1, ev.batch)?;
        }
        let links = if create {
            Links::default()
        } else {
            self.links_save(si, to, ev.batch)?
        };
        // CR 400.7: the trigger records naming the departing object are
        // freed with it (08 "Lifetimes").
        let stale = (!create).then_some(super::triggers::Sweep::Stale(ev.a));
        let swept = self.marks_sweep_save(stale, ev.batch)?;
        self.patch_move_save(patch, cease, k, ev.batch)?;
        let pile = self.pile_opt::<PILE>((si, &plan, ev), pile_ctx.as_deref_mut())?;
        // Write physical fields only after every fallible journal save has
        // succeeded so an error leaves `slots[si]` untouched (all or nothing).
        if create {
            self.card_made(si, (card, face, owner));
        }
        self.stickers_join(ev, si, cause)?;
        let r = self.apply_plan(&plan)?;
        self.pile_done::<PILE>((si, to), pile, pile_ctx);
        self.enter_under(ev, (si, from, to), cause);
        self.header.damaged = damaged;
        let (rekeyed, shields) = self.spell_carry_put(carried, ev.a, joined.unwrap_or(r));
        self.marks_sweep_put(swept);
        self.links_put(links);
        if let Some(s) = played
            && let Some(sd) = self.seats.get_mut(s)
        {
            sd.lands_played = sd.lands_played.saturating_add(1);
        }
        self.release_put(si, release);
        self.ability_lki_put(spell_lki);
        self.combat_leave_put(combat);
        let owner_seat = self.commander_move_put(cmdr);
        // CR 302.6: a permanent that enters is not yet under its controller's
        // control since that seat's most recent turn began. Before the first
        // `TurnBegin` no turn has begun, and each seat's first one clears it,
        // so the bit is set only once a turn is under way (10 "Summoning sickness").
        if to == zone::battlefield(self.n)
            && self.turn_plan.turn_no != 0
            && let Some(sl) = self.slots.get_mut(si)
        {
            sl.status |= status::SICK;
        }
        self.face_carry_put(si, carry);
        self.facts_move_put(si, facts);
        self.enter_face_put(si, ev.b, ev.flags(), to, create);
        self.entry_face_mutants(si, (from, to), ev.b, create);
        self.made_put(si, made, (ev.a >> 16) | (face as u32) << 16, patch, to);
        self.patch_move_put(patch, cease);
        let seats = owner_seat | played.map_or(0, |s| 1 << s);
        let hosts = super::attach::hosts_moved(was, self.slots.get(si).map_or(0, |s| s.attached));
        let touched = Touched {
            slot: Some(si as u16),
            seats,
            hosts,
            rekeyed,
            shields,
            marks: owner_seat != 0,
            ..Touched::default()
        };
        Ok((r, touched))
    }

    /// Saves the targets run and any paid-object LKI row freed when a spell leaves the stack.
    fn stack_leave_save(
        &mut self,
        si: usize,
        from: u8,
        batch: u16,
    ) -> Result<(Option<super::cast::Release>, [u16; 2]), EmitError> {
        if from != zone::stack(self.n) {
            return Ok((None, [super::triggers::NO_LKI; 2]));
        }
        let lki = self.ability_lki(si);
        self.ability_lki_save(lki, 0, batch)?;
        Ok((self.release_save(si, batch)?, lki))
    }

    /// CR 400.7a, 400.7b, 702.140f: journals live effect records and shield rows carried
    /// across stack-to-battlefield permanent-spell resolution.
    /// A spell that `joins` a permanent ([`joins`]) hands them to that one.
    fn spell_carry_save(
        &mut self,
        ev: &Event,
        (from, to): (u8, u8),
        joins: bool,
    ) -> Result<(bool, bool), EmitError> {
        let (old, bf, batch) = (ev.a, zone::battlefield(self.n), ev.batch);
        let create = ev.cause == Cause::Create as u8;
        if create || from != zone::stack(self.n) || to != bf && !joins {
            return Ok((false, false));
        }
        let ce = self.ce_carry_save(old, (from, bf), false, batch)?;
        let sh = self.shield_carry_save(old, (from, bf), false, batch)?;
        Ok((ce, sh))
    }

    /// Re-keys the carried effect records and shield rows saved by [`Self::spell_carry_save`].
    fn spell_carry_put(&mut self, (ce, sh): (bool, bool), old: u32, new: ObjRef) -> (bool, bool) {
        (
            ce && self.ce_carry_put(old, new),
            sh && self.shield_carry_put(old, new),
        )
    }

    /// A move's card, face, owner and patch operands (`b`; with `CREATE_PATCH`,
    /// `b`'s top byte is the patch id and `seat` the owner, CR 707.9b).
    fn create_operands(&self, ev: &Event, create: bool) -> Result<(u16, u8, u8, u8), EmitError> {
        let (card, face, top) = (ev.b as u16, (ev.b >> 16) as u8, (ev.b >> 24) as u8);
        let patched = create && ev.flags() & CREATE_PATCH != 0;
        let (owner, patch) = if patched { (ev.seat(), top) } else { (top, 0) };
        let made = ev.flags() & (CREATE_TOKEN | CREATE_COPY) != 0;
        if create && owner as usize >= self.n || patched && !made {
            return Err(EmitError::BadOperand(K::ZoneMove));
        }
        Ok((card, face, owner, patch))
    }

    /// The patch a token's or copy's `base` holds, dropped when it ceases (CR 111.7); a merged permanent's
    /// (`PILE`) as it leaves (CR 731.3).
    fn cease_patch<const PILE: bool>(to: u8, cur: &Slot) -> u8 {
        if PILE || to == zone::NONE && cur.status & status::CARRIED != 0 {
            patch::copy_val::patch(cur.base)
        } else {
            0
        }
    }

    /// CR 110.2a, 400.6, 305.1: an effect that puts a card onto the battlefield
    /// under another player's control names that seat, and a player who plays a
    /// land from exile or another zone puts it under their own control, whoever
    /// owns it (CR 108.3); the move's journal row covers the slot. Not a
    /// control-changing effect (no layer-2 record). What replaces who it enters under (CR 616.1b,
    /// [`zone::under`]) goes before all of these, for a resolving spell and a created token too.
    fn enter_under(&mut self, ev: &Event, (si, from, to): (usize, u8, u8), cause: Cause) {
        if to == zone::battlefield(self.n)
            && let Some(seat) = zone::under(ev.c())
            && usize::from(seat) < self.n
        {
            if let Some(s) = self.slots.get_mut(si) {
                s.set_controller(seat);
            }
        } else if matches!(cause, Cause::Effect | Cause::Play)
            && to == zone::battlefield(self.n)
            && from != zone::stack(self.n)
            && (ev.seat() as usize) < self.n
            && !crate::mutant::on("enters-under-its-owner")
            && let Some(s) = self.slots.get_mut(si)
        {
            s.set_controller(ev.seat());
        }
    }

    /// D20, CR 111.4, 707.10: what a made object is (`made`: token, copy),
    /// with its `base`; a zone move carries both.
    #[inline]
    fn made_put(&mut self, si: usize, made: (bool, bool), base: u32, patch: u8, to: u8) {
        if made.0 || made.1 {
            self.made_put_cold(si, made, base, patch, to);
        }
    }

    #[cold]
    #[inline(never)]
    fn made_put_cold(&mut self, si: usize, made: (bool, bool), base: u32, patch: u8, to: u8) {
        let back = patch != 0
            && made.0
            && to == zone::battlefield(self.n)
            && patch::enters_same_faces_back(self.patches, patch);
        if let Some(sl) = self.slots.get_mut(si) {
            sl.status |= if made.0 { status::TOKEN } else { 0 }
                | if made.1 { status::COPY } else { 0 }
                | if back { status::TRANSFORMED } else { 0 };
            sl.base = base | u32::from(patch) << 24;
        }
    }

    /// The header's `damaged` after slot `si` moves: the new object has no
    /// damage and no mark (CR 400.7, 514.2), so a damaged permanent leaving
    /// takes one off, journalled first ([`Self::damaged_after`]) under the
    /// moving fold `k` (`ZoneMove`, or `PushSpell` for a battlefield card
    /// cast as a spell).
    fn leave_damaged(&mut self, si: usize, create: bool, k: K, ev: u16) -> Result<u16, EmitError> {
        let hurt = !create && self.slots.get(si).is_some_and(|s| is_damaged(s, self.n));
        self.damaged_after(hurt, false, k, ev)
    }

    /// CR 305.2: the seat a land played counts toward (`lands_played`,
    /// cleared by that seat's `TurnBegin`): the row's seat, the player who
    /// played it, who need not be its owner; a row with no seat charges the
    /// card's controller (its hand's seat). A land that is put elsewhere instead was played all
    /// the same (CR 305.1, 614.6). `None` for any other move.
    fn played_seat(&self, ev: &Event, si: usize, cause: Cause, to: u8) -> Option<usize> {
        // Engine point (CR 305.2, 614.6): wrong, a land put elsewhere instead uses up no play.
        let entered = to == zone::battlefield(self.n);
        if cause != Cause::Play || !entered && crate::mutant::on("land-put-elsewhere-is-no-play") {
            return None;
        }
        match ev.seat() {
            SEAT_NONE => self.slots.get(si).map(|s| s.controller() as usize),
            p => Some(p as usize),
        }
        .filter(|&s| s < self.n)
    }

    /// Saves the attach-chain edits of moving slot `si` to `to` (CR 701.3,
    /// 400.7): an attached object leaves its host's chain (attach.rs); a
    /// host that ceases to exist frees its slot, so what was attached to it
    /// is unlinked and the free slot keeps no chain.
    fn links_save(&mut self, si: usize, to: u8, batch: u16) -> Result<Links, EmitError> {
        let unchain = self.unchain_save(si, batch)?;
        let orphans = if to == zone::NONE {
            self.cease_chain_save(si, batch)?
        } else {
            0
        };
        Ok(Links { unchain, orphans })
    }

    /// Writes what [`Self::links_save`] saved.
    fn links_put(&mut self, l: Links) {
        if let Some(u) = l.unchain {
            self.unchain_put(u);
        }
        self.cease_chain_put(l.orphans);
    }

    pub(super) fn fold_draw(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::Draw;
        let s = self.seat(ev, k)?;
        let lib = zone::library(s);
        let held = zone::cards(
            self.order,
            self.zones,
            self.index,
            self.slots,
            (lib, self.n),
        );
        let top = zone::drawn(held, 0);
        let t = Touched {
            seats: 1 << s,
            ..Touched::default()
        };
        match top {
            None => {
                if ev.a != 0 {
                    return Err(EmitError::Stale(ev.a));
                }
                self.save_seat(s, seat_at::FLAGS, 1, ev.batch)?;
                self.parts().draw(s)?;
                Ok((ObjRef::NONE, Touched { marks: true, ..t }))
            }
            Some(slot) => {
                let want = ObjRef {
                    slot,
                    incarnation: self
                        .slots
                        .get(slot as usize)
                        .ok_or(EmitError::Stale(ev.a))?
                        .incarnation,
                };
                if ev.a != want.to_u32() {
                    return Err(EmitError::Stale(ev.a));
                }
                let plan = self.plan_move(slot, lib, zone::hand(s), Pos::Bottom)?;
                self.journal_move(&plan, ev.batch)?;
                self.save_tally(s, tally::DRAWS, ev.batch)?;
                // Every seat sees that it is the top card: who knew it there knows it in the hand (CR 400.2).
                let lost = zone::lost_in_hand();
                let knew = self.slots.get(usize::from(slot));
                let knew = knew.map_or(0, |s| if lost { 0 } else { s.known });
                let r = self.apply_plan(&plan)?;
                if let Some(s) = self.slots.get_mut(usize::from(slot)).filter(|_| knew != 0) {
                    s.known |= knew;
                }
                if let Some(t) = self
                    .history
                    .get_mut(s)
                    .and_then(|h| h.get_mut(tally::DRAWS))
                {
                    *t = t.saturating_add(1);
                }
                Ok((
                    r,
                    Touched {
                        slot: Some(slot),
                        ..t
                    },
                ))
            }
        }
    }

    /// Whether cards are left in the hand `from` that a card has just been cast out of face down: nobody sees
    /// which one it was (CR 402.3).
    #[cold]
    #[inline(never)]
    fn cards_left_in_hand(&self, from: u8) -> bool {
        zone::kind(from, self.n) == ZoneKind::Hand
            && !zone::segment(self.order, self.zones, self.index, from).is_empty()
            && !zone::hand_stays_known()
    }

    /// `PushSpell` (CR 601.2a): card `a` moves to the top of the stack. Its
    /// routine `b` is the spell's `stack_ability` (a u16 routine id), and a
    /// `seat` other than none is its controller, the caster, who need not be
    /// its owner (601.2a: a player casting another's card from exile).
    ///
    /// As every zone move (CR 400.7), the move carries the card's faces (a
    /// card cast from its adventure in exile leaves it, 716.3d: its owner's
    /// `adventures` count drops), frees the trigger records naming the
    /// card and drops the header's damaged-permanent count when the
    /// card leaves the battlefield damaged. The face carry returns at once
    /// off the stack, the battlefield and exile; the sweep and the count are
    /// the ones a `ZoneMove` pays.
    pub(super) fn fold_push_spell(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::PushSpell;
        let si = self.live(ev.a)?;
        let routine = u16::try_from(ev.b).map_err(|_| EmitError::BadOperand(k))?;
        let caster = match ev.seat() {
            SEAT_NONE => None,
            _ => Some(self.seat(ev, k)? as u8),
        };
        let sl = self.slots.get(si).ok_or(EmitError::Stale(ev.a))?;
        if sl.pile != 0 {
            return Err(EmitError::BadOperand(k));
        }
        let (from, knew) = (sl.zone, sl.known);
        let stack = zone::stack(self.n);
        let plan = self.plan_move(si as u16, from, stack, Pos::Top)?;
        self.journal_move(&plan, ev.batch)?;
        let damaged = self.leave_damaged(si, false, K::PushSpell, ev.batch)?;
        // Not a resolution: `face_carry_of` reads only `Resolve` (there is
        // no cast cause), so `Effect` stands for the cast.
        let carry = self.face_carry(si, (from, stack, Cause::Effect), (0, ev.batch))?;
        let facts = self.facts_move_save(si, (from, stack), 0, ev.batch)?;
        let stale = Some(super::triggers::Sweep::Stale(ev.a));
        let swept = self.marks_sweep_save(stale, ev.batch)?;
        let r = self.apply_plan(&plan)?;
        self.header.damaged = damaged;
        self.marks_sweep_put(swept);
        self.face_carry_put(si, carry);
        self.facts_move_put(si, facts);
        // Engine point (CR 400.7g): wrong, the permission it was cast by stays
        // with the card; the stack object does not get it.
        let cast_as = if crate::mutant::on("cast-permission-dropped-on-stack") {
            0
        } else {
            (ev.c() >> 8) as u8
        };
        let down = cast_as == super::cast_as::FACE_DOWN;
        let one_of_a_hand = down && self.cards_left_in_hand(from);
        let sl = self.slots.get_mut(si).ok_or(EmitError::Stale(ev.a))?;
        sl.stack_ability = routine;
        // CR 601.2a, 709.3, 712.8a, 716.3: the face cast and its cast-as mode.
        sl.face = ev.c() as u8;
        sl.cast_as = cast_as;
        // Engine point (CR 712.8): a spell cast with no face named goes on the
        // stack back face up.
        if sl.face == 0 && sl.cast_as == 0 && crate::mutant::on("dfc-cast-back-by-default") {
            sl.face = 1;
        }
        // CR 708.4, 702.168b: a spell cast face down is face down with the
        // profile in `c` bits 16..23 (0 the plain 2/2, 2 disguised with ward
        // {2}) as it is put on the stack; the carry resolves it so.
        if down {
            sl.status |= status::FACE_DOWN;
            sl.down = (ev.c() >> 16) as u8;
            // CR 708.2, 708.5: it has none of the card's text, and the routine's number, which
            // every seat sees, would name the card.
            sl.stack_ability = 0;
        }
        if let Some(c) = caster {
            sl.set_controller(c);
        }
        // CR 708.5: its controller may look at a face-down spell, and who knew the card before
        // it was cast still does, but for a card out of a hand with others in it: nobody sees which it
        // is (402.3). Engine point: wrong, every seat knows it as any other spell.
        if down && !crate::mutant::on("face-down-cast-known-to-all") {
            let knew = if one_of_a_hand { 0 } else { knew };
            sl.known = knew | zone::widen_seat(sl.controller(), self.seat_facts);
        }
        Ok((
            r,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }

    /// `PushAbility` (CR 602.2a, 603.3): slot `a` (free) becomes a new
    /// ability object on top of the stack, controlled by `seat` (an ability has
    /// no owner; CR 113.8),
    /// with `stack_source` `b` and `stack_ability` `c` (the ability ordinal).
    pub(super) fn fold_push_ability(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::PushAbility;
        let s = self.seat(ev, k)?;
        let si = ObjRef::from_u32(ev.a).slot as usize;
        if si >= self.slots.len() || ev.c() > 0xffff {
            return Err(EmitError::BadOperand(k));
        }
        let stack = zone::stack(self.n);
        let plan = self.plan_move(si as u16, zone::NONE, stack, Pos::Top)?;
        self.journal_move(&plan, ev.batch)?;
        let r = self.apply_plan(&plan)?;
        let sl = self.slots.get_mut(si).ok_or(MoveError::BadSlot)?;
        sl.set_controller(s as u8);
        // CR 602.2 vs 603.3: the stack object says which kind of ability it is.
        if ev.flags() & crate::event::push_ability::ACTIVATED_FLAG != 0 {
            sl.cast_flags = crate::event::push_ability::ACTIVATED;
        } else if ev.flags() & crate::event::push_ability::PROGRAM_FLAG != 0 {
            sl.cast_flags = crate::event::push_ability::PROGRAM;
        }
        // A sourceless ability (an inherent triggered ability, `b` 0) keeps
        // a source that is never live, so the stack can tell it from a spell.
        sl.stack_source = if ev.b == 0 { SOURCELESS } else { ev.b };
        sl.stack_ability = ev.c() as u16;
        Ok((
            r,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }

    /// `PopStack` (CR 608.2n, 701.6, 800.4a): ability object `a` leaves the
    /// stack and ceases to exist; `cause` is `Resolve`, `Counter` or `Cease`
    /// (its controller left the game), each releasing what the
    /// object holds. A spell leaves by `ZoneMove`.
    pub(super) fn fold_pop_stack(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::PopStack;
        let cause = Cause::from_u8(ev.cause).ok_or(EmitError::BadOperand(k))?;
        if !matches!(cause, Cause::Resolve | Cause::Counter | Cause::Cease) {
            return Err(EmitError::BadOperand(k));
        }
        let si = self.live(ev.a)?;
        let stack = zone::stack(self.n);
        let sl = self.slots.get(si).ok_or(MoveError::BadSlot)?;
        if sl.zone != stack {
            return Err(MoveError::NotInZone.into());
        }
        // Only an ability (PushAbility gave it a source; a spell has none) with
        // no counter spill, so its move stays inside WRITES[PopStack]. A spell
        // leaves by ZoneMove.
        if sl.stack_source == 0 || sl.spill != zone::END {
            return Err(EmitError::BadOperand(k));
        }
        let (src, ability) = (sl.stack_source, sl.stack_ability);
        // An activated ability's `stack_ability` is a routine id, never a
        // trigger row's ability: it holds no state-trigger mark (CR 603.8).
        // A copy of the ability (CR 707.10) holds no state-trigger mark
        // either, so popping one never clears the mark of an original still
        // on the stack; another ability of the state trigger pending or on
        // the stack does (CR 603.8, 603.2d).
        let activated = sl.cast_flags & crate::event::push_ability::ACTIVATED != 0;
        let is_copy = sl.status & status::COPY != 0;
        let skip_mark = activated || is_copy || self.state_elsewhere(src, ability, None, Some(si));
        let pop_patch = Self::cease_patch::<false>(zone::NONE, sl);
        let src = if src == SOURCELESS { 0 } else { src };
        let plan = self.plan_move(si as u16, stack, zone::NONE, Pos::Top)?;
        self.journal_move(&plan, ev.batch)?;
        // The ability's targets run is freed (CR 608.2n), and a state
        // trigger leaving the stack may trigger again (CR 603.8). Both are
        // journalled before the move and written after it (all or nothing).
        let release = self.release_save(si, ev.batch)?;
        let mark = if skip_mark {
            None
        } else {
            self.mark_save(src, ability, false, ev.batch)?
        };
        // A triggered ability's LKI references (and any event-group run) leave
        // with it (D17, CR 603.2c).
        let lki = self.ability_lki(si);
        let group = triggers::ability_group_whole(self.slots, self.choices, si);
        let group_plan = match group {
            Some(g) => Some(self.pop_stack_group_save(si, lki, g, pop_patch, ev.batch)?),
            None => {
                self.ability_lki_save(lki, pop_patch, ev.batch)?;
                None
            }
        };
        // CR 400.7: the ability ceases to exist, so its facts word goes with
        // it. Journalled before the move and written after it (all or
        // nothing), like the releases above; the zero word is one load.
        let facts = self.facts_move_save(si, (stack, zone::NONE), 0, ev.batch)?;
        self.apply_plan(&plan)?;
        match group_plan {
            Some(gp) => self.pop_stack_group_put(gp),
            None => self.ability_lki_put(lki),
        }
        self.release_put(si, release);
        self.patch_drop_put(pop_patch);
        self.mark_put(mark, src, ability, false);
        self.facts_move_put(si, facts);
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }
}

/// A move's planned attach-chain edits ([`Regions::links_save`]).
#[derive(Clone, Copy, Default)]
struct Links {
    unchain: Option<super::attach::Unchain>,
    orphans: u16,
}

/// The `stack_source` of a sourceless ability on the stack (`PushAbility`
/// with `b` 0): slot 0xFFFF at incarnation 0, which is never live, so it
/// names no object yet is not 0, the mark of a spell.
pub const SOURCELESS: u32 = 0xFFFF;

/// `ZoneMove` cause `Create`, `flags` bit 0: the new object is a token (CR
/// 111.1); its `base` card is `a`'s high 16 bits, its face `b`'s face byte.
pub const CREATE_TOKEN: u8 = 1;
/// `ZoneMove` cause `Create`, `flags` bit 1: the new object is a copy of a
/// card or spell (CR 707.10); `base` as for a token.
pub const CREATE_COPY: u8 = 2;
/// `ZoneMove` cause `Create`, `flags` bits 0 and 1 together: a non-copy token
/// added by a replacement rider (`TOKEN_PLUS`, CR 614.1a, 111.1), never a
/// card/spell copy (`CREATE_COPY` alone). Leaves `status::TOKEN` only and is
/// skipped by a collect register carrying [`COLLECT_NO_EXTRA`].
pub const CREATE_EXTRA: u8 = CREATE_TOKEN | CREATE_COPY;
/// `ZoneMove` cause `Create`, `flags` bit 2: `b` bits 24..31 carry a 1-based
/// patch id (CR 707.9b) and `seat` carries the owner.
pub const CREATE_PATCH: u8 = 4;
/// `ZoneMove` cause `Discard`, `flags` bit 2: the card was discarded as the
/// cost of its own cycling (CR 702.29a, 702.29c, 702.29d), so "when you
/// cycle" and "whenever you cycle or discard" tell it from any discard.
pub const CYCLED: u8 = 4;
/// `ZoneMove` cause `Sacrifice`, `Discard` or `Exile`, `flags` bit 3: whether the move can happen is asked for
/// the cost of a spell or ability that its player would cast or activate, which causes it (CR 601.2h, 602.2b)
/// though it has not begun. No event that is emitted has it ([`super::emit`] checks that in a debug build).
pub const OWN_COST: u8 = 8;

/// Whether `ev` is a move that is only asked about for a cost of the player's own ([`OWN_COST`]).
#[inline]
pub fn asked_for_own_cost(ev: &Event) -> bool {
    let given = [Cause::Sacrifice, Cause::Discard, Cause::Exile];
    ev.kind == K::ZoneMove as u8
        && ev.flags() & OWN_COST != 0
        && given.iter().any(|&c| ev.cause == c as u8)
}

/// Checks in a debug build that `ev`, which is emitted, is no move that was only asked about.
#[inline(always)]
pub(super) fn not_only_asked(ev: &Event) {
    debug_assert!(
        !asked_for_own_cost(ev),
        "a move that was only asked about is emitted"
    );
}

/// `ZoneMove` cause `Destroy`, `flags` bit 2: the permanent can't be
/// regenerated, so no regeneration shield applies to this destruction (CR
/// 701.19c).
pub const NO_REGEN: u8 = 4;
/// `ZoneMove` cause `Destroy`, `Mill` or `Effect`, `flags` bit 3: a replacement staged or replaced
/// this destruction away from the resolving op's original batch (e.g., Umbra
/// Armor destroying its Aura, CR 702.89a, or a `qual::DESTROYED` redirect, CR
/// 614.1a), or put a card on its way out of a library back into it, so the stale-slot sweep does not
/// collect it (CR 608.2c, 400.7j).
pub const NO_COLLECT: u8 = 8;

/// Whether flag bit 3 of a move of `cause` is [`NO_COLLECT`].
pub(super) const fn may_be_uncollected(cause: u8) -> bool {
    cause == Cause::Destroy as u8 || cause == Cause::Mill as u8 || cause == Cause::Effect as u8
}

/// A slot whose u16 incarnation would wrap: a counted capacity stall (01
/// "Failure modes"), so an old ObjRef never resolves again (CR 400.7).
pub(super) fn incarnation_wrap() -> EmitError {
    CapacityExceeded {
        what: Capacity::Incarnation,
        need: 1,
        free: 0,
    }
    .into()
}

/// A `ZoneMove`'s `b` on a move into a library that is not a `Create`: who knows the card there. Beside
/// `pile`'s bits 0 and 1.
pub mod seen {
    use super::super::*;

    /// It goes there in a random order with other cards: nobody knows which is which. An instruction says
    /// so; [`of`] reads it.
    pub const RANDOM: u32 = 1 << 5;
    /// Every player sees which card it is that moves, so who knew it still does. An instruction says so;
    /// [`of`] reads it.
    pub const SHOWN: u32 = 1 << 6;
    /// The low bit of the mask of the seats that know it.
    pub const SEATS: u32 = 8;

    /// `ev.b` with the seats that know the card once `ev` has put it into a library
    /// ([`zone::known_in_library`]). `beside`: it goes to one place together with other cards, so only its
    /// owner, who arranges them, knows the order (CR 401.4). Asked before the row is emitted: the move
    /// itself does not look at what the card was, which every other move would pay for.
    pub fn of<B: ?Sized>(r: &Regions<'_, B>, ev: &Event, beside: bool) -> u32 {
        let Some(sl) = r.slots.get(usize::from(ObjRef::from_u32(ev.a).slot)) else {
            return ev.b;
        };
        let from = (sl.zone, ev.b & SHOWN != 0);
        let mut known = zone::known_in_library((sl.known, sl.owner()), from, r.n, r.seat_facts);
        if beside {
            known &= zone::widen_seat(sl.owner(), r.seat_facts);
        }
        if ev.b & RANDOM != 0 {
            known = 0;
        }
        // A move that a replacement sent here from the battlefield still names a face there.
        ev.b & !(0xff << SEATS) | u32::from(known) << SEATS
    }
}

/// A `ZoneMove`'s `b` on a move onto the battlefield that is not a
/// `Create` (events.toml): the face the permanent enters with (CR 712.9 a
/// modal card's land face, 712.11a a transforming card put onto the
/// battlefield transformed). 0 is the main face, so every other move is
/// unchanged; the fold's only cost is the `b != 0` test.
pub mod enter_face {
    /// The face index (low 4 bits).
    pub const FACE: u32 = 0xf;
    /// It enters transformed, with its back face up (712.11a); [`FACE`] says the face.
    pub const TRANSFORMED: u32 = 1 << 8;
    /// It enters tapped (the `TAPPED` status, 614.1d).
    pub const TAPPED: u32 = 1 << 9;
    /// It enters flipped (the `FLIPPED` status, CR 110.5b, 710.2); [`FACE`] says the face.
    pub const FLIPPED: u32 = 1 << 10;
    /// On a resolving spell's move into exile: what sends it there is that it was cast as an Adventure, so it
    /// goes on an adventure (CR 716.3d). Another effect that exiles it does not say so.
    pub const ON_ADVENTURE: u32 = 1 << 11;
    /// `ZoneMove` cause `Create`, `flags` bit 3: the created battlefield
    /// permanent enters tapped (CR 614.1d, 707.2); sets `status::TAPPED`
    /// without emitting `Tap`.
    pub const CREATE_TAPPED: u8 = 8;
}

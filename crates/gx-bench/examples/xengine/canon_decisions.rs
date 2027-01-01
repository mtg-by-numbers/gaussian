//! Non-priority decision handlers for `CanonSession`: attackers (in
//! `canon_attackers.rs`), blockers, trigger order, and `Choose` topics (mana
//! windows live in `canon_mana.rs`).

#[path = "canon_attackers.rs"]
mod canon_attackers;
#[path = "canon_order_index.rs"]
mod order_index;
pub(super) use order_index::{TrigRow, order_index};
#[path = "canon_crew.rs"]
mod crew;
#[path = "canon_flex_announce.rs"]
mod flex_announce;
#[path = "canon_may.rs"]
mod may;
#[path = "canon_paid_for.rs"]
mod paid_for;
#[path = "canon_replace.rs"]
mod replace_order;
#[path = "canon_reselect.rs"]
mod reselect;
#[path = "canon_tap_cost.rs"]
mod tap_cost;
#[path = "canon_types.rs"]
mod types;

use std::mem::offset_of;

use gx_core::control::choose::departed;
use gx_core::control::{
    Decision, DecisionKind, FrameKind, FrameRef, Outcome, StepError, Topic, activate, cast, combat,
    frame_at,
};
use gx_core::legal::operand::{Action, OBJECT_BASE, Ref, decode, object_base, target};
use gx_oracle::canon::{
    Pick, REF_NONE, act, kind, owner_flag, pack, seat_ref, target_ability_action, unpack,
};
use gx_oracle::trace::ExceptionClass;
use gx_prog::spell::MAX_TRIGGERS;
use gx_state::event::EmitStore;
use gx_state::event::emit::combat_role;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d09_sba::SbaFrame;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::sba_cand::obj as sba_obj;

use super::{Cand, CanonKind, CanonSession};
use crate::canon_state::stack_ability_pos;

/// One posed blocker: `(ref, slot, native index, native code, attacker row)`.
type BlockerRow = (u16, u16, u16, u32, u32);

impl<P: Program> CanonSession<'_, P> {
    pub(super) fn attacker_slot_of_row(&mut self, row: u32) -> Option<u16> {
        let r = EmitStore::regions(self.g);
        let rows = combat::rows(&*r.combat);
        let c = r.combatants.get(..rows)?.get(row as usize)?;
        if c.flags & combat_role::MASK != combat_role::ATTACKER {
            return None;
        }
        resolve(r.slots, ObjRef::from_u32(c.obj))
    }

    pub(super) fn handle_blockers(&mut self, d: Decision) -> Result<Outcome, StepError> {
        self.views.begin_declaration();
        let res = self.handle_blockers_inner(d);
        self.views.end_declaration();
        res
    }

    fn handle_blockers_inner(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut rows = std::mem::take(&mut self.blk_rows);
        let res = self.blockers_loop(d, &mut rows);
        self.blk_rows = rows;
        res
    }

    /// Poses the block declaration as one pick list: a `BLOCK` (blocker,
    /// attacker) option for every pair the engine lists now, and `DONE` while
    /// the engine offers it. A pick is applied and the list is posed again
    /// from the engine's next listing, until `DONE` ends the declaration (as
    /// `combat::block` poses it, CR 509.1). `rows` is the session's scratch
    /// list.
    ///
    /// `DONE` is withheld while the seat still owes a block (CR 509.1b,
    /// 509.1c): the list then holds only blocks, and a list that cannot close
    /// (a menace attacker's lone blocker, CR 702.111b) is the engine's own
    /// answer, so the walk stops with the listing rather than guess.
    fn blockers_loop(
        &mut self,
        mut d: Decision,
        rows: &mut Vec<BlockerRow>,
    ) -> Result<Outcome, StepError> {
        let seat = d.answerer;
        let mut buf = [0u32; 1024];
        loop {
            let n = self.list_codes(&d, &mut buf);
            let done_idx = buf[..n]
                .iter()
                .position(|&c| matches!(decode(c), Action::Done));
            rows.clear();
            for (i, &c) in buf[..n].iter().enumerate() {
                if let Action::Block { slot, attacker_row } = decode(c) {
                    let Some(r) = self.refs.ref_of(self.g, slot) else {
                        self.stop_with(ExceptionClass::Unencodable, "blocker has no ref");
                        return Ok(Outcome::Decision(d));
                    };
                    rows.push((r, slot, i as u16, c, attacker_row));
                }
            }
            if rows.is_empty() && done_idx.is_none() {
                let mut msg = [0u8; 160];
                let detail = no_done_detail(&buf[..n], &mut msg);
                self.stop_with(ExceptionClass::Unencodable, detail);
                return Ok(Outcome::Decision(d));
            }
            if self
                .block_cands(rows, done_idx.map(|i| (i as u16, buf[i])))
                .is_none()
            {
                return Ok(Outcome::Decision(d));
            }
            let Some(ch) = self.pose_canon(seat, kind::BLOCK, 0) else {
                return Ok(Outcome::Decision(d));
            };
            let u = unpack(ch.code);
            if u.act == act::DONE {
                return self.apply_native(&d, ch.native_idx);
            }
            self.views.push_declared(Pick {
                creature: u.a,
                other: u.b,
            });
            if self.policy == CanonKind::Heuristic && !self.views.decl_cached {
                if let Err(err) = self.capture_base_view(seat, &[]) {
                    self.stop_view_err(err);
                    return Ok(Outcome::Decision(d));
                }
                self.views.decl_cached = true;
            }
            match self.apply_native(&d, ch.native_idx)? {
                Outcome::Decision(nd)
                    if nd.kind == DecisionKind::DeclareBlockers && nd.answerer == seat =>
                {
                    d = nd;
                }
                other => return Ok(other),
            }
        }
    }

    /// Fills the candidate scratch: one `BLOCK` per listed pair, then `DONE`
    /// when the engine lists it (`done` is its native index and code).
    fn block_cands(&mut self, rows: &[BlockerRow], done: Option<(u16, u32)>) -> Option<()> {
        self.cands.clear();
        for &(cr_ref, slot, ni, nc, arow) in rows {
            let Some(atk_slot) = self.attacker_slot_of_row(arow) else {
                self.stop_with(ExceptionClass::Unencodable, "attacker row unresolved");
                return None;
            };
            let Some(atk_ref) = self.refs.ref_of(self.g, atk_slot) else {
                self.stop_with(ExceptionClass::Unencodable, "attacker has no ref");
                return None;
            };
            let flags = owner_flag(self.owner_of(slot));
            self.cands.push(Cand {
                code: pack(act::BLOCK, cr_ref, atk_ref, 0, flags),
                native_idx: ni,
                native_code: nc,
            });
        }
        if let Some((ni, nc)) = done {
            self.cands.push(Cand {
                code: pack(act::DONE, 0, 0, 0, 0),
                native_idx: ni,
                native_code: nc,
            });
        }
        Some(())
    }

    pub(super) fn handle_trigger_order(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut rows = std::mem::take(&mut self.trig_rows);
        rows.clear();
        let res = self.trigger_order_loop(d, &mut rows);
        self.trig_rows = rows;
        res
    }

    /// Poses the trigger order, numbering each source's rows from 0 (`rows` is
    /// the session's scratch list: a source, place and event key for each).
    fn trigger_order_loop(
        &mut self,
        d: Decision,
        rows: &mut Vec<TrigRow>,
    ) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        self.cands.clear();
        let mut pending = Vec::with_capacity(n);
        for &c in &buf[..n] {
            let Action::Order { row } = decode(c) else {
                self.stop_with(ExceptionClass::Unencodable, "non-order in TriggerOrder");
                return Ok(Outcome::Decision(d));
            };
            let Some(src_obj) = self.pending_source(row) else {
                self.stop_with(ExceptionClass::Unencodable, "trigger row out of range");
                return Ok(Outcome::Decision(d));
            };
            pending.push((c, row, src_obj));
        }
        let sources: Vec<ObjRef> = pending.iter().map(|p| p.2).collect();
        self.refs.name_gone(self.g, &sources);
        for (i, &(c, row, src_obj)) in pending.iter().enumerate() {
            // An inherent trigger of a designation (CR 726.2, 727.2) has no
            // source object (CR 113.8): `REF_NONE` stands for it with no owner
            // flag, the way the other engine's option for it reads (its option
            // has no object), so it orders beside the permanents' triggers.
            // The owner of a permanent's trigger rides with the ref: a source
            // that has left (a token ceased by 704.5d) answers from the ref
            // table, not its reused slot (canon grain rule 10).
            let found = if src_obj == ObjRef::NONE {
                Some((REF_NONE, None))
            } else if let Some(owner) = self.refs.owner_of_nameless(self.g, src_obj) {
                // An emblem has no ref either, but it has an owner (CR 114.2).
                Some((REF_NONE, Some(owner)))
            } else {
                self.refs.ref_and_owner_of_objref(self.g, src_obj)
            };
            let Some((src_ref, owner)) = found else {
                self.stop_with(ExceptionClass::Unencodable, "trigger source has no ref");
                return Ok(Outcome::Decision(d));
            };
            rows.push((src_ref, self.trigger_place(row), 0));
            self.cands.push(Cand {
                code: pack(act::ORDER, src_ref, 0, 0, owner_flag(owner)),
                native_idx: i as u16,
                native_code: c,
            });
        }
        // The objects the events name are read only where two triggers share a source and a place,
        // the one case they order: reading one can give it a ref.
        let tied = |i: usize| {
            rows[..i]
                .iter()
                .any(|r| (r.0, r.1) == (rows[i].0, rows[i].1))
        };
        if (0..rows.len()).any(tied) {
            let subjects: Vec<ObjRef> = pending
                .iter()
                .filter_map(|p| self.pending_subject(p.1))
                .collect();
            self.refs.name_gone(self.g, &subjects);
            for (r, p) in rows.iter_mut().zip(&pending) {
                r.2 = self.pending_event_key(p.1);
            }
        }
        for (i, c) in self.cands.iter_mut().enumerate() {
            let before = order_index(rows, i);
            c.code = pack(act::ORDER, rows[i].0, 0, before, (c.code & 0xff) as u8);
        }
        let Some(ch) = self.pose_canon(d.answerer, kind::ORDER, 0) else {
            return Ok(Outcome::Decision(d));
        };
        self.apply_native(&d, ch.native_idx)
    }

    /// The object the event of pending `row` names.
    fn pending_subject(&mut self, row: u32) -> Option<ObjRef> {
        let p = EmitStore::regions(self.g).pending.get(row as usize)?;
        Some(ObjRef::from_u32(p.subject)).filter(|&o| o != ObjRef::NONE)
    }

    fn pending_source(&mut self, row: u32) -> Option<ObjRef> {
        let r = EmitStore::regions(self.g);
        let p = r.pending.get(row as usize)?;
        Some(ObjRef::from_u32(p.source))
    }

    /// Where the trigger of pending `row` stands among its source's (`canon.rs` grain rule 6): 0 for one another object
    /// grants it, else its place in the printed order, from 1.
    fn trigger_place(&mut self, row: u32) -> u8 {
        let r = EmitStore::regions(self.g);
        let Some(p) = r.pending.get(row as usize) else {
            return 0;
        };
        let (routine, source) = (p.ability, ObjRef::from_u32(p.source));
        let Some((card, face, _)) = self.slot_ability_face(source.slot) else {
            return 0;
        };
        let book = self.book;
        (0..MAX_TRIGGERS)
            .find(|&i| {
                book.trigger(card, face, i)
                    .is_some_and(|t| t.effect.routine == routine)
            })
            .map_or(0, |i| i + 1)
    }

    fn purpose_of(&mut self, d: &Decision) -> u64 {
        self.purpose_at(d.frame)
    }

    /// The purpose of the cast frame on top of the stack, for a caller that has
    /// no decision in hand: the announce comes before the window, so a test
    /// names the cast's Grain Rule 10 code this way for the script it builds.
    #[cfg(test)]
    pub(super) fn cast_purpose(&mut self) -> u64 {
        let at = {
            let r = EmitStore::regions(self.g);
            frame_at(r.frames, r.control.used, r.control.top).map(|f| f.at)
        };
        match at {
            Some(at) => self.purpose_at(at),
            None => 0,
        }
    }

    /// Grain Rule 10's code for the frame at `at`: the cast or activation the
    /// decision belongs to, or 0 for a decision outside one. A `Choose` frame
    /// pushed above a `Cast` or `Activate` (crew, saddle, a cast's pick list)
    /// resolves to its `dest` frame (CR 601.2h, 602.2b).
    pub(super) fn purpose_at(&mut self, at: u16) -> u64 {
        let info = {
            let r = EmitStore::regions(self.g);
            frame_at(r.frames, r.control.used, at)
                .and_then(|f| {
                    if f.kind != FrameKind::Choose {
                        return Some(f);
                    }
                    let off = usize::from(f.at) + offset_of!(FrameChoose, dest);
                    let d = r
                        .frames
                        .get(off..off + 2)
                        .map(|s| u16::from_le_bytes([s[0], s[1]]))?;
                    frame_at(r.frames, r.control.used, d)
                        .filter(|g| matches!(g.kind, FrameKind::Cast | FrameKind::Activate))
                })
                .and_then(|f| paid_for::under_mana_ability(r.frames, r.control.used, f))
                .map(|f| {
                    let off = usize::from(f.at) + offset_of!(CastFrame, obj);
                    let w = r
                        .frames
                        .get(off..off + 4)
                        .map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
                    let fl = r
                        .frames
                        .get(usize::from(f.at) + offset_of!(CastFrame, flags))
                        .copied()
                        .unwrap_or(0);
                    (f.kind, fl, ObjRef::from_u32(w))
                })
        };
        let Some((fk, flags, obj)) = info else {
            return 0;
        };
        let act_opt = match fk {
            FrameKind::Cast => Some((act::CAST, obj)),
            // A cost-only `Activate` frame pays a cost an instruction makes
            // while another object resolves (CR 118.12, 608.2c): the
            // activation window is closed there, so a pick it poses is a
            // resolution choice (grain rule 10), not an activation's.
            FrameKind::Activate if flags & activate::flag::COST_ONLY == 0 => {
                Some((act::ACTIVATE, obj))
            }
            FrameKind::TriggerOrder => self.top_stack_source().map(|s| (act::ORDER, s)),
            _ => None,
        };
        if let Some((a, o)) = act_opt
            && let Some((r, owner)) = self.refs.ref_and_owner_of_objref(self.g, o)
        {
            pack(a, r, 0, 0, owner_flag(owner))
        } else if let Some((act::ORDER, _)) = act_opt {
            // A command-zone source (the monarch marker, a dungeon, an emblem) takes no ref (canon.rs): `REF_NONE`, no owner
            // flag, as its candidate in the order row reads.
            pack(act::ORDER, REF_NONE, 0, 0, owner_flag(None))
        } else {
            0
        }
    }

    fn top_stack_source(&mut self) -> Option<ObjRef> {
        let r = EmitStore::regions(self.g);
        let &sl = zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).first()?;
        r.slots
            .get(usize::from(sl))
            .map(|s| ObjRef::from_u32(s.stack_source))
    }

    pub(super) fn frame_ref(&mut self, at: u16) -> Option<FrameRef> {
        let r = EmitStore::regions(self.g);
        frame_at(r.frames, r.control.used, at)
    }

    pub(super) fn handle_choose(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        let purpose = self.purpose_of(&d);
        if let Some(i) = self.alt_answer(&d, &buf[..n]) {
            return self.apply_native(&d, i);
        }
        // XPAY2b: the hybrid and Phyrexian announce is settled by the payment,
        // not by the policy (design §4.3 step 5), so it is answered here and
        // posed to nobody (`canon_flex_announce.rs`).
        if let Some(pick) = self.flex_announce(&d, &buf[..n], purpose) {
            return match pick {
                Ok(i) => self.apply_native(&d, i),
                Err(detail) => {
                    self.stop_with(ExceptionClass::Follow, &detail);
                    Ok(Outcome::Decision(d))
                }
            };
        }
        if let Some(res) = self.altpay_pick_answer(&d, &buf[..n]) {
            return res;
        }
        if let Some(i) = self.shield_split(&d, &buf[..n]) {
            return i.map_or(Ok(Outcome::Decision(d)), |i| self.apply_native(&d, i));
        }
        if let Some(i) = self.object_pick(&d, &buf[..n]) {
            return self.apply_native(&d, i);
        }
        if let Some(i) = self.cost_choice_answer(&d, &buf[..n], purpose) {
            return self.apply_native(&d, i);
        }
        if let Some(i) = self.kick_answer(&d, &buf[..n]) {
            return self.apply_native(&d, i);
        }
        let forced = match self.power_owed(&d) {
            Some(owed) => self.crew_pick(owed, &buf[..n]),
            None => self.forced_pick(&d, &buf[..n]),
        };
        if let Some(i) = forced {
            return self.apply_native(&d, i);
        }
        if self.encode_choose_options(&d, &buf[..n]).is_none() {
            return Ok(Outcome::Decision(d));
        }
        self.crew_options(&d);
        if let Some(i) = self.tap_cost_options(&d) {
            return self.apply_native(&d, i);
        }
        // CR 616.1: a replacement order is its own kind, purpose 0 (canon.rs).
        let (k, purpose) = if self
            .cands
            .first()
            .is_some_and(|c| unpack(c.code).act == act::REPLACE)
        {
            (kind::REPLACE, 0)
        } else {
            (kind::CHOOSE, purpose)
        };
        let Some(ch) = self.pose_canon(d.answerer, k, purpose) else {
            return Ok(Outcome::Decision(d));
        };
        if d.topic == Topic::Replacement && unpack(ch.code).act == act::DONE {
            return self.apply_replacement_decline(&d, &buf[..n], ch);
        }
        if k == kind::REPLACE && replace_order::declines(ch.native_code) {
            return self.apply_protection(&d, ch);
        }
        self.apply_native(&d, ch.native_idx)
    }

    /// Fills the session's candidate scratch from the listing (the caller
    /// poses it). `None` once the listing stopped the game.
    pub(super) fn encode_choose_options(&mut self, d: &Decision, codes: &[u32]) -> Option<()> {
        match d.topic {
            Topic::Target => self.encode_targets(codes),
            Topic::YesNo if self.is_spell_pay_ask(d) => self.encode_spell_pay(codes),
            Topic::YesNo => self.encode_yes_no(codes),
            Topic::Announce => self.encode_announce(d, codes),
            Topic::Hand | Topic::Permanent | Topic::Library => {
                if d.topic == Topic::Permanent && self.is_fixed_pay_may(d) && codes.len() == 2 {
                    return self.encode_fixed_pay(codes, act::YES, act::NO);
                }
                let base = self
                    .frame_ref(d.frame)
                    .and_then(|f| object_base(d.topic, f.kind, f.pc, 0))
                    .unwrap_or(0);
                self.encode_picks(codes, base)
            }
            Topic::StateBased => self.encode_sba(d, codes),
            Topic::Plain => self.encode_plain_choose(d, codes),
            Topic::Replacement => self.encode_replacement(d, codes),
            Topic::Mana => None,
        }
    }

    fn encode_targets(&mut self, codes: &[u32]) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let n = match decode(c) {
                Action::Choose { n } => n,
                // "Up to N targets": the listing holds the stop action beside
                // the targets once the minimum is met; gorge's pick list
                // poses it as DONE in the same decision.
                Action::Done => {
                    self.cands.push(Cand {
                        code: pack(act::DONE, 0, 0, 0, 0),
                        native_idx: i as u16,
                        native_code: c,
                    });
                    continue;
                }
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "non-choose in target");
                    return None;
                }
            };
            let code = match target(n) {
                Ref::Seat(s) => pack(act::TARGET, 0, seat_ref(s), 0, 0),
                Ref::Object(sl) => match self.refs.ref_of(self.g, sl) {
                    Some(r) => pack(act::TARGET, 0, r, 0, owner_flag(self.owner_of(sl))),
                    None => {
                        // A target that is an ability on the stack has no ref in
                        // the contract (CR 113, #3720): encode it as REF_NONE
                        // with `x` set to its 0-based position from the bottom
                        // over all uncopied abilities on the stack (#7878).
                        let Some(pos) = stack_ability_pos(self.g, sl) else {
                            self.stop_with(
                                ExceptionClass::Unencodable,
                                "target without ref is not a stack ability",
                            );
                            return None;
                        };
                        // An ability has no owner (CR 113.8): the flags
                        // carry its controller.
                        let slots = EmitStore::regions(self.g).slots;
                        let by = slots.get(usize::from(sl)).map(|s| s.controller());
                        target_ability_action(pos, by)
                    }
                },
            };
            self.cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(())
    }

    fn encode_yes_no(&mut self, codes: &[u32]) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let code = match decode(c) {
                Action::Mana { .. } => continue,
                Action::Choose { n: 0 } => pack(act::NO, 0, 0, 0, 0),
                Action::Choose { n: 1 } => pack(act::YES, 0, 0, 0, 0),
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "unexpected yes/no code");
                    return None;
                }
            };
            self.cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(())
    }

    fn live_seat_pick(&mut self, n: u32) -> Option<u8> {
        let s = u8::try_from(n).ok()?;
        if usize::from(s) >= self.seats {
            return None;
        }
        let left = EmitStore::regions(self.g).header.seat_fields[offset_of!(SeatHeader, left)];
        (left & (1 << s) == 0).then_some(s)
    }

    fn in_command_zone(&mut self, slot: u16) -> bool {
        let r = EmitStore::regions(self.g);
        let zone = r.slots.get(usize::from(slot)).map(|s| s.zone);
        zone == Some(zone::command(r.n))
    }

    /// The ref and owner of the departed source that the picked ability in `slot` stands
    /// for in a choice of a source of damage (CR 609.7a, 111.7).
    fn departed_source(&mut self, slot: u16) -> Option<(u16, Option<u8>)> {
        let source = departed::shown(&self.g.regions_ref().into(), slot)?.obj;
        self.refs.name_gone(self.g, &[source]);
        self.refs.ref_and_owner_of_objref(self.g, source)
    }

    fn encode_picks(&mut self, codes: &[u32], base: u32) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let code = match decode(c) {
                Action::Done => pack(act::DONE, 0, 0, 0, 0),
                Action::Choose { n } if n < base => {
                    let Some(s) = self.live_seat_pick(n) else {
                        self.stop_with(ExceptionClass::Unencodable, "pick slot out of range");
                        return None;
                    };
                    pack(act::PICK, seat_ref(s), 0, 0, 0)
                }
                Action::Choose { n } => {
                    let Some(sl) = n.checked_sub(base).and_then(|v| u16::try_from(v).ok()) else {
                        self.stop_with(ExceptionClass::Unencodable, "pick slot out of range");
                        return None;
                    };
                    // An object of the command zone that is no card has no ref
                    // (canon.rs): its owner names it (CR 114.1, 609.7a).
                    let mut r = self.refs.ref_of(self.g, sl);
                    let mut owner = self.owner_of(sl);
                    if r.is_none() && self.in_command_zone(sl) {
                        r = Some(REF_NONE);
                    } else if r.is_none()
                        && let Some((gone, of)) = self.departed_source(sl)
                    {
                        (r, owner) = (Some(gone), of);
                    }
                    let Some(r) = r else {
                        self.stop_with(ExceptionClass::Unencodable, "pick object has no ref");
                        return None;
                    };
                    pack(act::PICK, r, 0, 0, owner_flag(owner))
                }
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "unexpected pick code");
                    return None;
                }
            };
            self.cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(())
    }

    fn encode_numbers(&mut self, codes: &[u32], act_byte: u8) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let Action::Choose { n } = decode(c) else {
                self.stop_with(ExceptionClass::Unencodable, "non-choose in number/mode");
                return None;
            };
            let Ok(v) = u16::try_from(n) else {
                self.stop_with(ExceptionClass::Unencodable, "number/mode exceeds u16");
                return None;
            };
            self.cands.push(Cand {
                code: pack(act_byte, 0, 0, v, 0),
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(())
    }

    fn encode_modes(&mut self, codes: &[u32]) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let code = match decode(c) {
                Action::Done => pack(act::DONE, 0, 0, 0, 0),
                Action::Choose { n } => {
                    let Ok(v) = u16::try_from(n) else {
                        self.stop_with(ExceptionClass::Unencodable, "number/mode exceeds u16");
                        return None;
                    };
                    pack(act::MODE, 0, 0, v, 0)
                }
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "non-choose in number/mode");
                    return None;
                }
            };
            self.cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(())
    }

    /// Whether the face's additional cost pays an X no mana symbol shows, or
    /// compares with the announced X (`gx-core` `x_leg::announces`).
    fn cost_names_x(&self, card: u16, face: u8) -> bool {
        self.book.has_casting()
            && self.book.casting(card, face).iter().any(|c| {
                c.flags & gx_prog::casting::flag::ADDITIONAL != 0
                    && (gx_prog::spell_legs::pays_x(c.alt.kind) || c.alt.filter.reads_x())
            })
    }

    fn encode_announce(&mut self, d: &Decision, codes: &[u32]) -> Option<()> {
        let Some(f) = self.frame_ref(d.frame) else {
            self.stop_with(ExceptionClass::Unencodable, "missing announce frame");
            return None;
        };
        match f.kind {
            // A modal trigger's mode, chosen as it is put on the stack
            // (CR 603.3c, 700.2a): gorge poses it as a KModes ask, one MODE per
            // mode index.
            FrameKind::TriggerOrder => return self.encode_modes(codes),
            // A modal activated ability's mode (CR 602.2b, 700.2a), in the printed order.
            FrameKind::Activate if f.pc == activate::stage::MODE => {
                return self.encode_modes(codes);
            }
            // An activated ability's X (CR 602.2b, 107.3a): gorge poses it as
            // a NUMBER pick over the amounts.
            FrameKind::Activate => return self.encode_numbers(codes, act::NUMBER),
            _ => {}
        }
        if f.pc == cast::stage::DIVIDE {
            return self.encode_numbers(codes, act::NUMBER);
        }
        let (card, face, part, flags) = {
            let r = EmitStore::regions(self.g);
            let at = usize::from(f.at);
            let off = at + offset_of!(CastFrame, obj);
            let ob = r.frames.get(off..off + 4)?;
            let o = ObjRef::from_u32(u32::from_le_bytes([ob[0], ob[1], ob[2], ob[3]]));
            let part = *r.frames.get(at + offset_of!(CastFrame, part))?;
            let flags = *r.frames.get(at + offset_of!(CastFrame, flags))?;
            let sl = r.slots.get(usize::from(o.slot))?;
            (sl.card, sl.face, part, flags)
        };
        let kicker = part == 0
            && self.book.has_casting()
            && self.book.casting(card, face).iter().any(|c| c.is_kick());
        // The gift promise (CR 601.2b, 702.174a) is asked once, after the kicker.
        if !kicker
            && flags & cast::flag::GIFT_ASKED == 0
            && self.book.spell(card, face).is_some_and(|s| s.gift)
        {
            return self.encode_gift(codes);
        }
        if kicker {
            if codes.len() <= 2
                && codes
                    .iter()
                    .all(|&c| matches!(decode(c), Action::Choose { n: 0 | 1 }))
            {
                return self.encode_yes_no(codes);
            }
            return self.encode_numbers(codes, act::NUMBER);
        }
        if let Some(sp) = self.book.spell(card, face) {
            if sp.modes > 0 && part < 2 {
                let same = self.book.mode_same(sp.routine);
                return self.encode_modes(codes).map(|()| self.printed_modes(same));
            }
            // An X only the additional cost names ("pay X life"; CR 107.3a,
            // 601.2b) is announced at the same stage as a mana {X}.
            if (sp.x != 0 || self.cost_names_x(card, face)) && part < 3 {
                return self.encode_numbers(codes, act::NUMBER);
            }
        }
        self.stop_with(ExceptionClass::Unencodable, "unsupported cast announce");
        None
    }

    fn encode_sba(&mut self, d: &Decision, codes: &[u32]) -> Option<()> {
        let choice = {
            let r = EmitStore::regions(self.g);
            let f = frame_at(r.frames, r.control.used, d.frame)?;
            r.frames
                .get(usize::from(f.at) + offset_of!(SbaFrame, choice))
                .map(|&c| usize::from(c))
        };
        match choice {
            Some(sba_obj::LEGEND) => {
                let base = object_base(Topic::StateBased, FrameKind::Sba, 0, sba_obj::LEGEND as u8)
                    .unwrap_or(OBJECT_BASE);
                self.encode_picks(codes, base)
            }
            Some(sba_obj::COMMANDER_RETURN) => self.encode_yes_no(codes),
            _ => {
                self.stop_with(ExceptionClass::Unencodable, "unsupported SBA choice");
                None
            }
        }
    }
}

#[cfg(test)]
#[path = "canon_decisions_pick_tests.rs"]
mod pick_tests;
#[cfg(test)]
#[path = "canon_replace_tests.rs"]
mod replace_tests;
#[cfg(test)]
#[path = "canon_decisions_tests.rs"]
pub(super) mod tests;

/// `blockers ended without DONE, native kinds [...]`: the listing's action
/// codes as eight lowercase hex digits each, comma separated. Never
/// allocates, so it is safe on the stop path of an armed handler.
fn no_done_detail<'a>(codes: &[u32], out: &'a mut [u8; 160]) -> &'a str {
    const PREFIX: &[u8] = b"blockers ended without DONE, native kinds [";
    let mut n = 0usize;
    while let Some(&b) = PREFIX.get(n).filter(|_| n < out.len()) {
        out[n] = b;
        n += 1;
    }
    for (k, &c) in codes.iter().enumerate() {
        if k > 0 {
            push_byte(out, &mut n, b',');
        }
        for shift in (0..32).step_by(4).rev() {
            let d = ((c >> shift) & 0xf) as u8;
            push_byte(out, &mut n, if d < 10 { b'0' + d } else { b'a' + d - 10 });
        }
    }
    push_byte(out, &mut n, b']');
    str::from_utf8(&out[..n]).unwrap_or("blockers ended without DONE")
}

/// Appends `b` to `out` at `n` when the buffer has room.
fn push_byte(out: &mut [u8], n: &mut usize, b: u8) {
    if let Some(dst) = out.get_mut(*n) {
        *dst = b;
        *n += 1;
    }
}
#[cfg(test)]
#[path = "canon_conformance_tests.rs"]
mod conformance_tests;

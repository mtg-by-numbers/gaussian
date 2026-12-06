//! Non-priority decision handlers for `CanonSession`: attackers (in
//! `canon_attackers.rs`), blockers, trigger order, and `Choose` topics (mana
//! windows live in `canon_mana.rs`).

#[path = "canon_attackers.rs"]
mod canon_attackers;
#[path = "canon_flex_announce.rs"]
mod flex_announce;
#[path = "canon_may.rs"]
mod may;

use std::mem::offset_of;

use gx_core::control::{
    Decision, DecisionKind, FrameKind, FrameRef, Outcome, StepError, Topic, activate, cast, choose,
    combat, frame_at, replace,
};
use gx_core::legal::operand::{Action, OBJECT_BASE, Ref, decode, object_base, target};
use gx_core::replace::DECLINE;
use gx_oracle::canon::{Pick, act, kind, owner_flag, pack, seat_ref, unpack};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::EmitStore;
use gx_state::event::emit::combat_role;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d09_sba::SbaFrame;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;
use gx_view::repl_index;
use gx_view::sba_cand::obj as sba_obj;

use super::{Cand, CanonKind, CanonSession};

/// One posed blocker: `(ref, slot, native index, native code, attacker row)`.
type BlockerRow = (u16, u16, u16, u32, u32);

impl<P: Program> CanonSession<'_, P> {
    fn attacker_slot_of_row(&mut self, row: u32) -> Option<u16> {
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
        let mut asked = std::mem::take(&mut self.asked);
        asked.clear();
        let res = self.blockers_loop(d, &mut rows, &mut asked);
        self.blk_rows = rows;
        self.asked = asked;
        res
    }

    /// Poses one blocker at a time, in the listing's order, until the
    /// engine's own `DONE`. `rows` and `asked` are the session's scratch
    /// lists.
    ///
    /// A creature may decline only while the engine offers `DONE`: with
    /// `DONE` withheld the seat still owes a block (CR 509.1b, 509.1c), and
    /// the engine lists only the blocks that keep that requirement reachable,
    /// so each one it offers is a block the seat must name. When a pass over
    /// the listing ends with `DONE` still withheld (a duty the earlier picks
    /// left owed, such as a menace attacker's second blocker), the walk asks
    /// the blockers the engine still offers again rather than abandoning the
    /// declaration.
    fn blockers_loop(
        &mut self,
        mut d: Decision,
        rows: &mut Vec<BlockerRow>,
        asked: &mut Vec<u16>,
    ) -> Result<Outcome, StepError> {
        let seat = d.answerer;
        let mut buf = [0u32; 1024];
        let mut passes = 0usize;
        loop {
            let n = self.list_codes(&d, &mut buf);
            let has_done = buf[..n].iter().any(|&c| matches!(decode(c), Action::Done));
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
            rows.sort_unstable_by_key(|&(r, slot, ..)| (r, slot));
            // The first group whose creature has not been asked in this pass.
            let mut i = 0;
            while i < rows.len() && asked.contains(&rows[i].0) {
                i += 1;
            }
            if i == rows.len() {
                if let Some(done_idx) = buf[..n]
                    .iter()
                    .position(|&c| matches!(decode(c), Action::Done))
                {
                    return self.apply_native(&d, done_idx as u16);
                }
                // The engine offers no `DONE` and no block: no declaration can
                // end here (an engine defect). Each pass that cleared `asked`
                // applied at least one block, so a bounded number of passes
                // covers every blocker the seat has (CR 509.1a).
                if rows.is_empty() || passes >= rows.len() {
                    let mut msg = [0u8; 160];
                    let detail = no_done_detail(&buf[..n], &mut msg);
                    self.stop_with(ExceptionClass::Unencodable, detail);
                    return Ok(Outcome::Decision(d));
                }
                passes += 1;
                asked.clear();
                continue;
            }
            let (cr_ref, slot) = (rows[i].0, rows[i].1);
            let mut j = i + 1;
            while j < rows.len() && rows[j].0 == cr_ref && rows[j].1 == slot {
                j += 1;
            }
            // Whether this is the last group this pass has not asked yet.
            let mut unasked_groups = 0u16;
            let mut prev: Option<u16> = None;
            for &(r, ..) in &rows[i..] {
                if prev != Some(r) {
                    if !asked.contains(&r) {
                        unasked_groups += 1;
                    }
                    prev = Some(r);
                }
            }
            let last_unasked = unasked_groups == 1;
            if self
                .blocker_cands(cr_ref, slot, (&rows[i..j], &rows[j..], asked), has_done)
                .is_none()
            {
                return Ok(Outcome::Decision(d));
            }
            asked.push(cr_ref);
            let Some(ch) = self.pose_canon(seat, kind::BLOCK, 0) else {
                return Ok(Outcome::Decision(d));
            };
            let u = unpack(ch.code);
            if u.act == act::BLOCK {
                self.views.push_declared(Pick {
                    creature: u.a,
                    other: u.b,
                });
            }
            if ch.native_idx != u16::MAX {
                if self.policy == CanonKind::Heuristic && !last_unasked && !self.views.decl_cached {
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
    }

    fn blocker_cands(
        &mut self,
        cr_ref: u16,
        slot: u16,
        (rows, later, asked): (&[BlockerRow], &[BlockerRow], &[u16]),
        allow_none: bool,
    ) -> Option<()> {
        let flags = owner_flag(self.owner_of(slot));
        self.cands.clear();
        for &(_, _, ni, nc, arow) in rows {
            let Some(atk_slot) = self.attacker_slot_of_row(arow) else {
                self.stop_with(ExceptionClass::Unencodable, "attacker row unresolved");
                return None;
            };
            let Some(atk_ref) = self.refs.ref_of(self.g, atk_slot) else {
                self.stop_with(ExceptionClass::Unencodable, "attacker has no ref");
                return None;
            };
            // A NO_BLOCK pick is final, so a block on a menace attacker with
            // no blocker yet is offered only while a creature not yet asked
            // can be its second blocker (CR 509.1b, 702.111b).
            let partner = later.iter().any(|l| l.4 == arow && !asked.contains(&l.0));
            if !partner && self.menace_unblocked(atk_slot, atk_ref) {
                continue;
            }
            self.cands.push(Cand {
                code: pack(act::BLOCK, cr_ref, atk_ref, 0, flags),
                native_idx: ni,
                native_code: nc,
            });
        }
        if self.cands.is_empty() && !allow_none {
            // The engine withholds DONE for a duty only this block could meet
            // (a menace attacker's second blocker): no re-ask can serve it.
            self.stop_with(
                ExceptionClass::Unencodable,
                "menace second blocker unreachable with DONE withheld",
            );
            return None;
        }
        if allow_none {
            self.cands.push(Cand {
                code: pack(act::NO_BLOCK, cr_ref, 0, 0, flags),
                native_idx: u16::MAX,
                native_code: 0,
            });
        }
        Some(())
    }

    /// Whether the attacker in `atk_slot` has menace (702.111b) and no
    /// blocker declared yet in this walk.
    fn menace_unblocked(&mut self, atk_slot: u16, atk_ref: u16) -> bool {
        if self.views.declared.iter().any(|p| p.other == atk_ref) {
            return false;
        }
        if gx_view::chars::pull(&*self.g, &mut *self.d, self.book, &mut *self.x).is_err() {
            return false;
        }
        let v = self.d.view();
        gx_view::chars::get(&v, usize::from(atk_slot))
            .is_some_and(|e| gx_view::chars::keywords(&e) & gx_view::chars::kw::MENACE != 0)
    }

    pub(super) fn handle_trigger_order(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut occ = std::mem::take(&mut self.src_occ);
        occ.clear();
        let res = self.trigger_order_loop(d, &mut occ);
        self.src_occ = occ;
        res
    }

    /// Poses the trigger order, numbering each source's rows from 0 (`occ` is
    /// the session's scratch source list).
    fn trigger_order_loop(
        &mut self,
        d: Decision,
        occ: &mut Vec<(u16, u16)>,
    ) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        self.cands.clear();
        for (i, &c) in buf[..n].iter().enumerate() {
            let Action::Order { row } = decode(c) else {
                self.stop_with(ExceptionClass::Unencodable, "non-order in TriggerOrder");
                return Ok(Outcome::Decision(d));
            };
            let Some(src_obj) = self.pending_source(row) else {
                self.stop_with(ExceptionClass::Unencodable, "trigger row out of range");
                return Ok(Outcome::Decision(d));
            };
            // The owner rides with the ref: a source that has left (a token
            // ceased by 704.5d) answers from the ref table, not its reused
            // slot (canon grain rule 10).
            let Some((src_ref, owner)) = self.refs.ref_and_owner_of_objref(self.g, src_obj) else {
                self.stop_with(ExceptionClass::Unencodable, "trigger source has no ref");
                return Ok(Outcome::Decision(d));
            };
            let occ_n = match occ.iter_mut().find(|(r, _)| *r == src_ref) {
                Some((_, k)) => {
                    let got = *k;
                    *k += 1;
                    got
                }
                None => {
                    occ.push((src_ref, 1));
                    0
                }
            };
            self.cands.push(Cand {
                code: pack(act::ORDER, src_ref, 0, occ_n, owner_flag(owner)),
                native_idx: i as u16,
                native_code: c,
            });
        }
        let Some(ch) = self.pose_canon(d.answerer, kind::ORDER, 0) else {
            return Ok(Outcome::Decision(d));
        };
        self.apply_native(&d, ch.native_idx)
    }

    fn pending_source(&mut self, row: u32) -> Option<ObjRef> {
        let r = EmitStore::regions(self.g);
        let p = r.pending.get(row as usize)?;
        Some(ObjRef::from_u32(p.source))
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
    /// decision belongs to, or 0 for a decision outside one.
    pub(super) fn purpose_at(&mut self, at: u16) -> u64 {
        let info = {
            let r = EmitStore::regions(self.g);
            frame_at(r.frames, r.control.used, at).map(|f| {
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

    fn frame_ref(&mut self, at: u16) -> Option<FrameRef> {
        let r = EmitStore::regions(self.g);
        frame_at(r.frames, r.control.used, at)
    }

    pub(super) fn handle_choose(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        let purpose = self.purpose_of(&d);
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
        if let Some(i) = self.kick_answer(&d, &buf[..n]) {
            return self.apply_native(&d, i);
        }
        if let Some(i) = self.forced_pick(&d, &buf[..n]) {
            return self.apply_native(&d, i);
        }
        if self.encode_choose_options(&d, &buf[..n]).is_none() {
            return Ok(Outcome::Decision(d));
        }
        let Some(ch) = self.pose_canon(d.answerer, kind::CHOOSE, purpose) else {
            return Ok(Outcome::Decision(d));
        };
        self.apply_native(&d, ch.native_idx)
    }

    /// Fills the session's candidate scratch from the listing (the caller
    /// poses it). `None` once the listing stopped the game.
    fn encode_choose_options(&mut self, d: &Decision, codes: &[u32]) -> Option<()> {
        match d.topic {
            Topic::Target => self.encode_targets(codes),
            Topic::YesNo if self.is_spell_pay_ask(d) => self.encode_spell_pay(codes),
            Topic::YesNo => self.encode_yes_no(codes),
            Topic::Announce => self.encode_announce(d, codes),
            Topic::Hand | Topic::Permanent | Topic::Library => {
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
                Ref::Object(sl) => {
                    let Some(r) = self.refs.ref_of(self.g, sl) else {
                        self.stop_with(ExceptionClass::Unencodable, "target has no ref");
                        return None;
                    };
                    pack(act::TARGET, 0, r, 0, owner_flag(self.owner_of(sl)))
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

    fn encode_yes_no(&mut self, codes: &[u32]) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let code = match decode(c) {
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

    fn encode_picks(&mut self, codes: &[u32], base: u32) -> Option<()> {
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let code = match decode(c) {
                Action::Done => pack(act::DONE, 0, 0, 0, 0),
                Action::Choose { n } => {
                    let Some(sl) = n.checked_sub(base).and_then(|v| u16::try_from(v).ok()) else {
                        self.stop_with(ExceptionClass::Unencodable, "pick slot out of range");
                        return None;
                    };
                    let Some(r) = self.refs.ref_of(self.g, sl) else {
                        self.stop_with(ExceptionClass::Unencodable, "pick object has no ref");
                        return None;
                    };
                    pack(act::PICK, r, 0, 0, owner_flag(self.owner_of(sl)))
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
            // An activated ability's X (CR 602.2b, 107.3a): gorge poses it as
            // a NUMBER pick over the amounts.
            FrameKind::Activate => return self.encode_numbers(codes, act::NUMBER),
            _ => {}
        }
        if f.pc == cast::stage::DIVIDE {
            return self.encode_numbers(codes, act::NUMBER);
        }
        let (card, face, part) = {
            let r = EmitStore::regions(self.g);
            let at = usize::from(f.at);
            let off = at + offset_of!(CastFrame, obj);
            let ob = r.frames.get(off..off + 4)?;
            let o = ObjRef::from_u32(u32::from_le_bytes([ob[0], ob[1], ob[2], ob[3]]));
            let part = *r.frames.get(at + offset_of!(CastFrame, part))?;
            let sl = r.slots.get(usize::from(o.slot))?;
            (sl.card, sl.face, part)
        };
        if part == 0
            && self.book.has_casting()
            && self.book.casting(card, face).iter().any(|c| c.is_kick())
        {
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
                return self.encode_modes(codes);
            }
            if sp.x && part < 3 {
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

    fn encode_replacement(&mut self, d: &Decision, codes: &[u32]) -> Option<()> {
        let entry = self
            .frame_ref(d.frame)
            .filter(|f| f.kind == FrameKind::Replace)
            .and_then(|f| {
                let cand = replace::choices(self.g, f);
                if repl_index::count(&cand) != 1 {
                    return None;
                }
                let i = repl_index::first(&cand)?;
                let idx = repl_index::pull(&*self.g, &mut *self.d, self.book, &mut *self.x).ok()?;
                repl_index::commander::owner_decides(&idx.entry(i)).then_some(i as u16)
            });
        let Some(entry) = entry else {
            self.stop_with(ExceptionClass::Unencodable, "replacement choice");
            return None;
        };
        let apply_n = u32::from(entry);
        let decline_n = u32::from(DECLINE | entry);
        self.cands.clear();
        for (i, &c) in codes.iter().enumerate() {
            let code = match decode(c) {
                Action::Choose { n } if n == apply_n => pack(act::YES, 0, 0, 0, 0),
                Action::Choose { n } if n == decline_n => pack(act::NO, 0, 0, 0, 0),
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "replacement choice");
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

    fn encode_plain_choose(&mut self, d: &Decision, codes: &[u32]) -> Option<()> {
        let ckind = {
            let r = EmitStore::regions(self.g);
            let f = frame_at(r.frames, r.control.used, d.frame)?;
            (f.kind == FrameKind::Choose)
                .then(|| {
                    r.frames
                        .get(usize::from(f.at) + offset_of!(FrameChoose, ckind))
                        .map(|&c| c & 0x0f)
                })
                .flatten()
        };
        match ckind {
            Some(choose::kind::DAMAGE) => self.encode_numbers(codes, act::NUMBER),
            Some(choose::kind::OBJECT) => self.encode_picks(codes, OBJECT_BASE),
            Some(choose::kind::COLOUR) => self.encode_numbers(codes, act::MODE),
            _ => {
                self.stop_with(ExceptionClass::Unencodable, "unsupported plain choose");
                None
            }
        }
    }
}

#[cfg(test)]
#[path = "canon_decisions_pick_tests.rs"]
mod pick_tests;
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

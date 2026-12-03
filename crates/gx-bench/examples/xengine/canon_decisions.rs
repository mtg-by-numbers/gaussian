//! Non-priority decision handlers for `CanonSession`: attackers, blockers,
//! trigger order, and `Choose` topics (mana windows live in `canon_mana.rs`).

use std::mem::offset_of;

use gx_bench::transition::n4::St;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, FrameRef, Outcome, StepError, Topic, cast, choose,
    combat, frame_at, replace,
};
use gx_core::legal;
use gx_core::legal::operand::{Action, OBJECT_BASE, Ref, decode, object_base, target};
use gx_core::replace::DECLINE;
use gx_oracle::canon::{Pick, act, kind, owner_flag, pack, seat_ref, unpack};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::EmitStore;
use gx_state::event::emit::combat_role;
use gx_state::journal::NoJournal;
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d09_sba::SbaFrame;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::repl_index;
use gx_view::sba_cand::obj as sba_obj;

use super::{Cand, CanonKind, CanonSession};
use crate::canon_state::CountingRng;

/// One posed attacker: `(ref, slot, native index, native code, target)`.
type AttackerRow = (u16, u16, u16, u32, Ref);
/// One posed blocker: `(ref, slot, native index, native code, attacker row)`.
type BlockerRow = (u16, u16, u16, u32, u32);

impl<P: Program> CanonSession<'_, P> {
    pub(super) fn handle_attackers(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut rows = std::mem::take(&mut self.atk_rows);
        let mut chosen = std::mem::take(&mut self.atk_chosen);
        chosen.clear();
        let res = self.attackers_loop(d, &mut rows, &mut chosen);
        self.atk_rows = rows;
        self.atk_chosen = chosen;
        res
    }

    /// Poses every eligible attacker in ascending ref (grain rule 7, CR 508.1a)
    /// and applies the chosen attacks in ascending slot, then `DONE`. `rows`
    /// and `chosen` are the session's scratch lists, so a warm session
    /// allocates nothing here.
    fn attackers_loop(
        &mut self,
        d: Decision,
        rows: &mut Vec<AttackerRow>,
        chosen: &mut Vec<(u16, u32)>,
    ) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let mut owed: combat::SlotSet = [0; _];
        let Some(n) = self.list_every_attacker(&d, &mut buf, &mut owed) else {
            return Ok(Outcome::Decision(d));
        };
        rows.clear();
        for (i, &c) in buf[..n].iter().enumerate() {
            if let Action::Attack { slot, target } = decode(c) {
                let Some(r) = self.refs.ref_of(self.g, slot) else {
                    self.stop_with(ExceptionClass::Unencodable, "attacker has no ref");
                    return Ok(Outcome::Decision(d));
                };
                rows.push((r, slot, i as u16, c, target));
            }
        }
        rows.sort_unstable_by_key(|&(r, slot, ..)| (r, slot));
        self.views.begin_declaration();
        let mut i = 0;
        while i < rows.len() {
            let (cr_ref, slot) = (rows[i].0, rows[i].1);
            let mut j = i + 1;
            while j < rows.len() && rows[j].0 == cr_ref && rows[j].1 == slot {
                j += 1;
            }
            let must = owed
                .get(slot as usize / 32)
                .is_some_and(|w| w & (1 << (slot % 32)) != 0);
            if self.attacker_cands(cr_ref, &rows[i..j], must).is_none() {
                self.views.end_declaration();
                return Ok(Outcome::Decision(d));
            }
            let Some(ch) = self.pose_canon(d.answerer, kind::ATTACK, 0) else {
                self.views.end_declaration();
                return Ok(Outcome::Decision(d));
            };
            let u = unpack(ch.code);
            if u.act == act::ATTACK {
                self.views.push_declared(Pick {
                    creature: u.a,
                    other: u.b,
                });
            }
            if ch.native_idx != u16::MAX {
                chosen.push((slot, ch.native_code));
            }
            i = j;
        }
        self.views.end_declaration();
        chosen.sort_unstable_by_key(|&(sl, _)| sl);
        self.apply_chosen_attacks(d, chosen, &mut buf)
    }

    /// Every `ATTACK` code from the frame cursor (CR 508.1d's ordering cut is
    /// the engine's list, not the driver's) and the slots that must attack.
    fn list_every_attacker(
        &mut self,
        d: &Decision,
        out: &mut [u32; 1024],
        owed: &mut combat::SlotSet,
    ) -> Option<usize> {
        let mut fail: Option<(ExceptionClass, &'static str)> = None;
        let mut count = 0usize;
        {
            let mut env = Env::new(&mut self.rng, self.book, &mut *self.x);
            let mut log = ();
            let mut cx =
                Ctx::<NoJournal, (), St, CountingRng>::new(self.g, self.d, &mut log, &mut env);
            if let Some(f) = cx.frame(d.frame) {
                if combat::pull(&mut cx).is_err() {
                    fail = Some((ExceptionClass::Stall, "chars derive"));
                } else {
                    let mut sink = legal::Sink::all(&mut out[..]);
                    combat::attack::every_candidate(&mut cx, f, &mut sink, owed);
                    count = sink.count() as usize;
                    if count > out.len() {
                        fail = Some((
                            ExceptionClass::Unencodable,
                            "attackers exceed the code buffer",
                        ));
                    }
                }
            }
        }
        if let Some((class, detail)) = fail {
            self.stop_with(class, detail);
            return None;
        }
        Some(count)
    }

    fn apply_chosen_attacks(
        &mut self,
        mut d: Decision,
        chosen: &[(u16, u32)],
        buf: &mut [u32; 1024],
    ) -> Result<Outcome, StepError> {
        let mut o = Outcome::Decision(d);
        for &(_, nc) in chosen {
            let Outcome::Decision(cur) = o else {
                return Ok(o);
            };
            if cur.kind != DecisionKind::DeclareAttackers {
                return Ok(o);
            }
            d = cur;
            let m = self.list_codes(&d, buf);
            let Some(idx) = buf[..m].iter().position(|&c| c == nc) else {
                self.stop_with(ExceptionClass::Error, "chosen attack not offered");
                return Ok(Outcome::Decision(d));
            };
            self.attackers += 1;
            o = self.apply_native(&d, idx as u16)?;
        }
        if let Outcome::Decision(cur) = o
            && cur.kind == DecisionKind::DeclareAttackers
        {
            let m = self.list_codes(&cur, buf);
            match buf[..m]
                .iter()
                .position(|&c| matches!(decode(c), Action::Done))
            {
                Some(done_idx) => return self.apply_native(&cur, done_idx as u16),
                None => {
                    self.stop_with(
                        ExceptionClass::Error,
                        "attack declaration cannot end: a required attacker was not chosen",
                    );
                    return Ok(Outcome::Decision(cur));
                }
            }
        }
        Ok(o)
    }

    fn attacker_cands(&mut self, cr_ref: u16, rows: &[AttackerRow], must: bool) -> Option<()> {
        self.cands.clear();
        for &(_, _, ni, nc, tgt) in rows {
            let (def_ref, flags) = match tgt {
                Ref::Seat(s) => (seat_ref(s), 0u8),
                Ref::Object(os) => {
                    let Some(or) = self.refs.ref_of(self.g, os) else {
                        self.stop_with(ExceptionClass::Unencodable, "defender has no ref");
                        return None;
                    };
                    (or, owner_flag(self.owner_of(os)))
                }
            };
            self.cands.push(Cand {
                code: pack(act::ATTACK, cr_ref, def_ref, 0, flags),
                native_idx: ni,
                native_code: nc,
            });
        }
        if !must {
            self.cands.push(Cand {
                code: pack(act::NO_ATTACK, cr_ref, 0, 0, 0),
                native_idx: u16::MAX,
                native_code: 0,
            });
        }
        Some(())
    }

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

    /// Poses one blocker at a time, in the listing's order, until `DONE`.
    /// `rows` and `asked` are the session's scratch lists.
    fn blockers_loop(
        &mut self,
        mut d: Decision,
        rows: &mut Vec<BlockerRow>,
        asked: &mut Vec<u16>,
    ) -> Result<Outcome, StepError> {
        let seat = d.answerer;
        let mut buf = [0u32; 1024];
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
            // The first group whose creature has not been asked yet, and
            // whether it is the last such group.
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
                self.stop_with(ExceptionClass::Unencodable, "blockers ended without DONE");
                return Ok(Outcome::Decision(d));
            }
            let (cr_ref, slot) = (rows[i].0, rows[i].1);
            let mut j = i + 1;
            while j < rows.len() && rows[j].0 == cr_ref && rows[j].1 == slot {
                j += 1;
            }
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
            let allow_none = has_done || !last_unasked;
            if self
                .blocker_cands(cr_ref, slot, &rows[i..j], allow_none)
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
        rows: &[BlockerRow],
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
            self.cands.push(Cand {
                code: pack(act::BLOCK, cr_ref, atk_ref, 0, flags),
                native_idx: ni,
                native_code: nc,
            });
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
            let Some((src_obj, owner)) = self.pending_source(row) else {
                self.stop_with(ExceptionClass::Unencodable, "trigger row out of range");
                return Ok(Outcome::Decision(d));
            };
            let Some(src_ref) = self.refs.ref_of_objref(self.g, src_obj) else {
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

    fn pending_source(&mut self, row: u32) -> Option<(ObjRef, Option<u8>)> {
        let r = EmitStore::regions(self.g);
        let p = r.pending.get(row as usize)?;
        let o = ObjRef::from_u32(p.source);
        let own = r.slots.get(usize::from(o.slot)).map(|s| s.owner());
        Some((o, own))
    }

    fn purpose_of(&mut self, d: &Decision) -> u64 {
        let info = {
            let r = EmitStore::regions(self.g);
            frame_at(r.frames, r.control.used, d.frame).map(|f| {
                let off = usize::from(f.at) + offset_of!(CastFrame, obj);
                let w = r
                    .frames
                    .get(off..off + 4)
                    .map_or(0, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]));
                (f.kind, ObjRef::from_u32(w))
            })
        };
        let Some((fk, obj)) = info else {
            return 0;
        };
        let act_opt = match fk {
            FrameKind::Cast => Some((act::CAST, obj)),
            FrameKind::Activate => Some((act::ACTIVATE, obj)),
            FrameKind::TriggerOrder => self.top_stack_source().map(|s| (act::ORDER, s)),
            _ => None,
        };
        if let Some((a, o)) = act_opt
            && let Some(r) = self.refs.ref_of_objref(self.g, o)
        {
            pack(a, r, 0, 0, owner_flag(self.owner_of(o.slot)))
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
            let Action::Choose { n } = decode(c) else {
                self.stop_with(ExceptionClass::Unencodable, "non-choose in target");
                return None;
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

    fn encode_announce(&mut self, d: &Decision, codes: &[u32]) -> Option<()> {
        let Some(f) = self.frame_ref(d.frame) else {
            self.stop_with(ExceptionClass::Unencodable, "missing announce frame");
            return None;
        };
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
                return self.encode_numbers(codes, act::MODE);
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
            _ => {
                self.stop_with(ExceptionClass::Unencodable, "unsupported plain choose");
                None
            }
        }
    }
}

#[cfg(test)]
#[path = "canon_decisions_tests.rs"]
mod tests;

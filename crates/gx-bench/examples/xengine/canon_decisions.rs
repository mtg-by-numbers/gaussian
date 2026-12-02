//! Non-priority decision handlers for `CanonSession`: mana windows (canonical
//! payment rule), attackers, blockers, trigger order, and `Choose` topics.

use std::collections::BTreeMap;
use std::mem::offset_of;

use gx_core::control::cast::autopay::pure_ops;
use gx_core::control::{
    Decision, DecisionKind, FrameKind, FrameRef, Outcome, StepError, Topic, activate, cast, choose,
    combat, frame_at,
};
use gx_core::legal::operand::{Action, Ref, decode, target};
use gx_oracle::canon::{Pick, REF_NONE, act, kind, owner_flag, pack, seat_ref, unpack};
use gx_oracle::trace::ExceptionClass;
use gx_state::event::emit::combat_role;
use gx_state::event::{EmitStore, mana as unit};
use gx_state::store::d04_control_stack::FrameChoose;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::d09_sba::SbaFrame;
use gx_state::store::{ObjRef, resolve};
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::sba_cand::obj as sba_obj;

use super::{Cand, CanonKind, CanonSession};

type AttackTarget = (u16, u32, Ref);
type BlockOption = (u16, u32, u32);
type BlockerGroup = (u16, u16, Vec<BlockOption>, bool);

impl<P: Program> CanonSession<'_, P> {
    pub(super) fn handle_mana_window(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        let codes = &buf[..n];
        if let Some(i) = codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Done))
        {
            return self.apply_native(&d, i as u16);
        }
        let want = self
            .locked_pips(&d)
            .and_then(|p| self.short_mana_type(d.seat, &p));
        let pick = self.pick_canonical_mana(codes, want);
        if let Some((idx, code)) = pick {
            self.used_mana.push(code);
            return self.apply_native(&d, idx);
        }
        let fallback = codes
            .iter()
            .position(|&c| matches!(decode(c), Action::Abandon))
            .unwrap_or(0) as u16;
        self.apply_native(&d, fallback)
    }

    fn pick_canonical_mana(&mut self, codes: &[u32], want: Option<u8>) -> Option<(u16, u32)> {
        let mut best_match: Option<(bool, u16, u8, u16, u32)> = None;
        let mut best_any: Option<(bool, u16, u8, u16, u32)> = None;
        for (i, &c) in codes.iter().enumerate() {
            if self.used_mana.contains(&c) {
                continue;
            }
            let Action::Mana { slot, ability } = decode(c) else {
                continue;
            };
            let (card, face) = EmitStore::regions(self.g)
                .slots
                .get(usize::from(slot))
                .map_or((0, 0), |s| (s.card, s.face));
            let Some(ab) = self.book.ability(card, face, ability) else {
                continue;
            };
            let key = (
                ab.cost != [0; 8],
                self.refs.ref_of(self.g, slot).unwrap_or(REF_NONE),
                ability,
                i as u16,
                c,
            );
            if best_any.is_none_or(|b| (key.0, key.1, key.2) < (b.0, b.1, b.2)) {
                best_any = Some(key);
            }
            if want.is_some_and(|t| pure_ops(&ab) & (1 << t) != 0)
                && best_match.is_none_or(|b| (key.0, key.1, key.2) < (b.0, b.1, b.2))
            {
                best_match = Some(key);
            }
        }
        best_match.or(best_any).map(|(_, _, _, i, c)| (i, c))
    }

    fn locked_pips(&mut self, d: &Decision) -> Option<[u8; 8]> {
        let r = EmitStore::regions(self.g);
        let f = frame_at(r.frames, r.control.used, d.frame)?;
        let off = match f.kind {
            FrameKind::Cast | FrameKind::Activate => {
                usize::from(f.at) + offset_of!(CastFrame, plan)
            }
            _ => return None,
        };
        let mut pips = [0u8; 8];
        pips.copy_from_slice(r.frames.get(off..off + 8)?);
        Some(pips)
    }

    fn short_mana_type(&mut self, seat: u8, pips: &[u8; 8]) -> Option<u8> {
        let cells = gx_core::mana::pool(self.g, seat);
        (0..unit::TYPES as u8).find(|&t| {
            let have: u32 = cells
                .iter()
                .filter(|&&c| {
                    let k = unit::key_of(c);
                    unit::class(k) == 0 && unit::ty(k) == t
                })
                .map(|&c| u32::from(unit::count(c)))
                .sum();
            u32::from(pips[usize::from(t)]) > have
        })
    }

    pub(super) fn handle_attackers(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        let codes = &buf[..n];
        let has_done = codes.iter().any(|&c| matches!(decode(c), Action::Done));
        let mut by_ref: BTreeMap<(u16, u16), Vec<AttackTarget>> = BTreeMap::new();
        for (i, &c) in codes.iter().enumerate() {
            if let Action::Attack { slot, target } = decode(c) {
                let Some(r) = self.refs.ref_of(self.g, slot) else {
                    self.stop_with(ExceptionClass::Unencodable, "attacker has no ref");
                    return Ok(Outcome::Decision(d));
                };
                by_ref
                    .entry((r, slot))
                    .or_default()
                    .push((i as u16, c, target));
            }
        }
        let max_slot = by_ref.keys().map(|&(_, sl)| sl).max();
        let mut chosen: Vec<(u16, u32)> = Vec::new();
        self.views.begin_declaration();
        for ((cr_ref, slot), targets) in by_ref {
            let Some(cands) =
                self.attacker_cands(cr_ref, slot, &targets, has_done, max_slot, &chosen)
            else {
                self.views.end_declaration();
                return Ok(Outcome::Decision(d));
            };
            let Some(ch) = self.pose_canon(d.answerer, kind::ATTACK, 0, cands) else {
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
        }
        self.views.end_declaration();
        chosen.sort_unstable_by_key(|&(sl, _)| sl);
        self.apply_chosen_attacks(d, &chosen, &mut buf)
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
            if let Some(idx) = buf[..m].iter().position(|&c| c == nc) {
                self.attackers += 1;
                o = self.apply_native(&d, idx as u16)?;
            }
        }
        if let Outcome::Decision(cur) = o
            && cur.kind == DecisionKind::DeclareAttackers
        {
            let m = self.list_codes(&cur, buf);
            if let Some(done_idx) = buf[..m]
                .iter()
                .position(|&c| matches!(decode(c), Action::Done))
            {
                return self.apply_native(&cur, done_idx as u16);
            }
            if chosen.is_empty() {
                self.stop_with(ExceptionClass::Unencodable, "attackers ended without DONE");
            }
        }
        Ok(o)
    }

    fn attacker_cands(
        &mut self,
        cr_ref: u16,
        slot: u16,
        targets: &[(u16, u32, Ref)],
        has_done: bool,
        max_slot: Option<u16>,
        chosen: &[(u16, u32)],
    ) -> Option<Vec<Cand>> {
        let mut cands = Vec::with_capacity(targets.len() + 1);
        for &(ni, nc, tgt) in targets {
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
            cands.push(Cand {
                code: pack(act::ATTACK, cr_ref, def_ref, 0, flags),
                native_idx: ni,
                native_code: nc,
            });
        }
        if has_done || Some(slot) != max_slot || !chosen.is_empty() {
            cands.push(Cand {
                code: pack(act::NO_ATTACK, cr_ref, 0, 0, 0),
                native_idx: u16::MAX,
                native_code: 0,
            });
        }
        Some(cands)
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

    fn handle_blockers_inner(&mut self, mut d: Decision) -> Result<Outcome, StepError> {
        let seat = d.answerer;
        let mut asked: Vec<u16> = Vec::new();
        let mut buf = [0u32; 1024];
        loop {
            let n = self.list_codes(&d, &mut buf);
            let codes = &buf[..n];
            let has_done = codes.iter().any(|&c| matches!(decode(c), Action::Done));
            let Some(next) = self.next_blocker_group(codes, &asked) else {
                if let Some(done_idx) = codes
                    .iter()
                    .position(|&c| matches!(decode(c), Action::Done))
                {
                    return self.apply_native(&d, done_idx as u16);
                }
                self.stop_with(ExceptionClass::Unencodable, "blockers ended without DONE");
                return Ok(Outcome::Decision(d));
            };
            let (cr_ref, slot, blocks, last_unasked) = next;
            let Some(cands) = self.blocker_cands(cr_ref, slot, &blocks, has_done || !last_unasked)
            else {
                return Ok(Outcome::Decision(d));
            };
            asked.push(cr_ref);
            let Some(ch) = self.pose_canon(seat, kind::BLOCK, 0, cands) else {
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
                    if let Err(detail) = self.capture_base_view(seat, &[]) {
                        self.stop_with(ExceptionClass::Unencodable, detail);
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

    fn next_blocker_group(&mut self, codes: &[u32], asked: &[u16]) -> Option<BlockerGroup> {
        let mut by_ref: BTreeMap<(u16, u16), Vec<BlockOption>> = BTreeMap::new();
        for (i, &c) in codes.iter().enumerate() {
            if let Action::Block { slot, attacker_row } = decode(c) {
                let Some(r) = self.refs.ref_of(self.g, slot) else {
                    self.stop_with(ExceptionClass::Unencodable, "blocker has no ref");
                    return None;
                };
                if !asked.contains(&r) {
                    by_ref
                        .entry((r, slot))
                        .or_default()
                        .push((i as u16, c, attacker_row));
                }
            }
        }
        let last = by_ref.len() == 1;
        by_ref
            .into_iter()
            .next()
            .map(|((r, sl), v)| (r, sl, v, last))
    }

    fn blocker_cands(
        &mut self,
        cr_ref: u16,
        slot: u16,
        blocks: &[(u16, u32, u32)],
        allow_none: bool,
    ) -> Option<Vec<Cand>> {
        let flags = owner_flag(self.owner_of(slot));
        let mut cands = Vec::with_capacity(blocks.len() + 1);
        for &(ni, nc, arow) in blocks {
            let Some(atk_slot) = self.attacker_slot_of_row(arow) else {
                self.stop_with(ExceptionClass::Unencodable, "attacker row unresolved");
                return None;
            };
            let Some(atk_ref) = self.refs.ref_of(self.g, atk_slot) else {
                self.stop_with(ExceptionClass::Unencodable, "attacker has no ref");
                return None;
            };
            cands.push(Cand {
                code: pack(act::BLOCK, cr_ref, atk_ref, 0, flags),
                native_idx: ni,
                native_code: nc,
            });
        }
        if allow_none {
            cands.push(Cand {
                code: pack(act::NO_BLOCK, cr_ref, 0, 0, flags),
                native_idx: u16::MAX,
                native_code: 0,
            });
        }
        Some(cands)
    }

    pub(super) fn handle_trigger_order(&mut self, d: Decision) -> Result<Outcome, StepError> {
        let mut buf = [0u32; 1024];
        let n = self.list_codes(&d, &mut buf);
        let mut occ_by_src: BTreeMap<u16, u16> = BTreeMap::new();
        let mut cands = Vec::with_capacity(n);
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
            let occ = occ_by_src.entry(src_ref).or_insert(0);
            cands.push(Cand {
                code: pack(act::ORDER, src_ref, 0, *occ, owner_flag(owner)),
                native_idx: i as u16,
                native_code: c,
            });
            *occ += 1;
        }
        let Some(ch) = self.pose_canon(d.answerer, kind::ORDER, 0, cands) else {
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
        if let Some((fk, obj)) = info {
            let act_opt = match fk {
                FrameKind::Cast => Some((act::CAST, obj)),
                FrameKind::Activate => Some((act::ACTIVATE, obj)),
                FrameKind::TriggerOrder => self.top_stack_source().map(|s| (act::ORDER, s)),
                _ => None,
            };
            if let Some((a, o)) = act_opt
                && let Some(r) = self.refs.ref_of_objref(self.g, o)
            {
                return pack(a, r, 0, 0, owner_flag(self.owner_of(o.slot)));
            }
        }
        if self.ctx_src != REF_NONE {
            pack(self.ctx_act, self.ctx_src, 0, 0, owner_flag(self.ctx_owner))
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
        let Some(cands) = self.encode_choose_options(&d, &buf[..n]) else {
            return Ok(Outcome::Decision(d));
        };
        let Some(ch) = self.pose_canon(d.answerer, kind::CHOOSE, purpose, cands) else {
            return Ok(Outcome::Decision(d));
        };
        self.apply_native(&d, ch.native_idx)
    }

    fn encode_choose_options(&mut self, d: &Decision, codes: &[u32]) -> Option<Vec<Cand>> {
        match d.topic {
            Topic::Target => self.encode_targets(codes),
            Topic::YesNo => self.encode_yes_no(codes),
            Topic::Announce => self.encode_announce(d, codes),
            Topic::Hand | Topic::Permanent | Topic::Library => {
                let base = match self.frame_ref(d.frame) {
                    Some(f) if f.kind == FrameKind::Activate && f.pc == activate::stage::COSTS => {
                        16
                    }
                    _ => 0,
                };
                self.encode_picks(codes, base)
            }
            Topic::StateBased => self.encode_sba(d, codes),
            Topic::Plain => self.encode_plain_choose(d, codes),
            Topic::Replacement => {
                self.stop_with(ExceptionClass::Unencodable, "replacement choice");
                None
            }
            Topic::Mana => None,
        }
    }

    fn encode_targets(&mut self, codes: &[u32]) -> Option<Vec<Cand>> {
        let mut cands = Vec::with_capacity(codes.len());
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
            cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(cands)
    }

    fn encode_yes_no(&mut self, codes: &[u32]) -> Option<Vec<Cand>> {
        let mut cands = Vec::with_capacity(codes.len());
        for (i, &c) in codes.iter().enumerate() {
            let code = match decode(c) {
                Action::Choose { n: 0 } => pack(act::NO, 0, 0, 0, 0),
                Action::Choose { n: 1 } => pack(act::YES, 0, 0, 0, 0),
                _ => {
                    self.stop_with(ExceptionClass::Unencodable, "unexpected yes/no code");
                    return None;
                }
            };
            cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(cands)
    }

    fn encode_picks(&mut self, codes: &[u32], base: u32) -> Option<Vec<Cand>> {
        let mut cands = Vec::with_capacity(codes.len());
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
            cands.push(Cand {
                code,
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(cands)
    }

    fn encode_numbers(&mut self, codes: &[u32], act_byte: u8) -> Option<Vec<Cand>> {
        let mut cands = Vec::with_capacity(codes.len());
        for (i, &c) in codes.iter().enumerate() {
            let Action::Choose { n } = decode(c) else {
                self.stop_with(ExceptionClass::Unencodable, "non-choose in number/mode");
                return None;
            };
            let Ok(v) = u16::try_from(n) else {
                self.stop_with(ExceptionClass::Unencodable, "number/mode exceeds u16");
                return None;
            };
            cands.push(Cand {
                code: pack(act_byte, 0, 0, v, 0),
                native_idx: i as u16,
                native_code: c,
            });
        }
        Some(cands)
    }

    fn encode_announce(&mut self, d: &Decision, codes: &[u32]) -> Option<Vec<Cand>> {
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

    fn encode_sba(&mut self, d: &Decision, codes: &[u32]) -> Option<Vec<Cand>> {
        let choice = {
            let r = EmitStore::regions(self.g);
            let f = frame_at(r.frames, r.control.used, d.frame)?;
            r.frames
                .get(usize::from(f.at) + offset_of!(SbaFrame, choice))
                .map(|&c| usize::from(c))
        };
        match choice {
            Some(sba_obj::LEGEND) => self.encode_picks(codes, 0),
            Some(sba_obj::COMMANDER_RETURN) => self.encode_yes_no(codes),
            _ => {
                self.stop_with(ExceptionClass::Unencodable, "unsupported SBA choice");
                None
            }
        }
    }

    fn encode_plain_choose(&mut self, d: &Decision, codes: &[u32]) -> Option<Vec<Cand>> {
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
            Some(choose::kind::OBJECT) => self.encode_picks(codes, 0),
            _ => {
                self.stop_with(ExceptionClass::Unencodable, "unsupported plain choose");
                None
            }
        }
    }
}

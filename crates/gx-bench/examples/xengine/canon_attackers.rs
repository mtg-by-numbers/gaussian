//! Attacker declaration handler for `CanonSession` (CR 508.1a-508.1j, grain rule 7).

use gx_bench::transition::n4::{Dv, St};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StepError, activate, combat};
use gx_core::legal;
use gx_core::legal::operand::{Action, Ref, decode};
use gx_core::mana::{self, Supply};
use gx_oracle::canon::{Pick, act, kind, owner_flag, pack, seat_ref, unpack};
use gx_oracle::trace::ExceptionClass;
use gx_prog::combat::{Check, Kind as CombatCheckKind, Scope as CombatScope};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::{Ability, Pips, leg};
use gx_state::event::{EmitStore, mana as unit};
use gx_state::journal::NoJournal;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::ce::part::Program;
use gx_view::chars::{self, ch_flag};
use gx_view::derive::Buffer;

use super::super::mana::never_paid;
use super::super::{Cand, CanonSession};
use crate::canon_state::CountingRng;

/// One posed attacker: `(ref, slot, native index, native code, target)`.
pub(super) type AttackerRow = (u16, u16, u16, u32, Ref);

/// Maximum active attack-cost checks tracked on one battlefield (matches
/// `gx_core::control::combat::checks::MAX_ACTIVE`).
const MAX_ACTIVE_CHECKS: usize = 32;

#[derive(Clone, Copy)]
struct TaxRow {
    slot: u16,
    attached: u16,
    ctl: u8,
    check: Check,
}

/// Cumulative attack-tax state tracked across a single `attackers_loop`
/// declaration (CR 508.1f, 508.1h): committed mana tax plus the slots of
/// non-vigilance attackers already chosen (which tap in CR 508.1f before the
/// CR 508.1i mana window). Stack-allocated, zero heap allocations.
struct AttackTaxState {
    seat: u8,
    rows: [TaxRow; MAX_ACTIVE_CHECKS],
    n_rows: usize,
    mana_codes: [u32; 1024],
    n_mana: usize,
    committed_tax: Pips,
    tapped_attackers: combat::SlotSet,
}

#[inline]
fn is_zero_pips(p: &Pips) -> bool {
    *p == [0; 8]
}

fn add_pips(a: &mut Pips, b: &Pips) {
    for (x, y) in a.iter_mut().zip(b) {
        *x = x.saturating_add(*y);
    }
}

#[inline]
fn slot_in(set: &combat::SlotSet, slot: u16) -> bool {
    set.get(usize::from(slot) / 32)
        .is_some_and(|w| w & (1 << (slot % 32)) != 0)
}

#[inline]
fn set_slot(set: &mut combat::SlotSet, slot: u16) {
    if let Some(w) = set.get_mut(usize::from(slot) / 32) {
        *w |= 1 << (slot % 32);
    }
}

fn has_vigilance(d: &Dv, slot: u16) -> bool {
    let v = d.view();
    chars::get(&v, usize::from(slot))
        .is_some_and(|e| chars::keywords(&e) & combat::kw::VIGILANCE != 0)
}

/// Whether `ab` makes mana for its `{T}` or its own sacrifice, its conditions met by the list that offers it: "any type a
/// land could produce" is one (CR 106.7, 605.1a).
fn is_free_mana(ab: &Ability<'_>) -> bool {
    ab.mana
        && ab.cost == [0; 8]
        && ab
            .costs
            .iter()
            .all(|l| l.kind == leg::SACRIFICE_SELF || never_paid(l.kind))
}

#[inline]
const fn is_flow_op(op: Op) -> bool {
    op.is(Opcode::Jump)
        || op.is(Opcode::JumpIf)
        || op.is(Opcode::JumpIfNot)
        || op.is(Opcode::ForEachObj)
        || op.is(Opcode::ForEachSeat)
        || op.is(Opcode::ForEachIn)
        || op.is(Opcode::Next)
}

fn yield_of(op: Op, consts: &[u32]) -> Option<u32> {
    if !op.is(Opcode::AddMana) {
        return None;
    }
    let ins = Instr::decode(op).ok()?;
    match ins.args.get(1)? {
        Arg::Const(k) => consts.get(usize::from(*k)).copied(),
        Arg::Imm(v) => Some(u32::from(*v)),
        _ => None,
    }
}

fn one_unit_of(ab: &Ability<'_>) -> Option<u16> {
    let mut out = None;
    for &op in ab.effect.ops {
        if is_flow_op(op) {
            return None;
        }
        if let Some(w) = yield_of(op, ab.effect.consts) {
            let k = unit::key_of(w);
            if out.is_some() || ((w >> 16) & 0xff) != 1 || usize::from(unit::ty(k)) >= unit::TYPES {
                return None;
            }
            out = Some(k);
        }
    }
    out
}

/// The mana a constant-yield ability adds in all (0 with a flow op).
fn total_yield(ab: &Ability<'_>) -> u32 {
    if ab.effect.ops.iter().any(|&op| is_flow_op(op)) {
        return 0;
    }
    ab.effect
        .ops
        .iter()
        .filter_map(|&op| yield_of(op, ab.effect.consts))
        .map(|w| (w >> 16) & 0xff)
        .sum()
}

fn merge_constant_ops(cells: &mut [u32; unit::CELLS], ab: &Ability<'_>) {
    if ab.effect.ops.iter().any(|&op| is_flow_op(op)) {
        return;
    }
    for &op in ab.effect.ops {
        if let Some(w) = yield_of(op, ab.effect.consts) {
            mana::merge(cells, w);
        }
    }
}

struct SlotManaAccum<'a> {
    slot: u16,
    first: Option<Ability<'a>>,
    /// The alternative adding the most mana (CR 605.1a: a source taps once, so one of them).
    best: Option<Ability<'a>>,
    count: u8,
    units: bool,
    rest: Option<u16>,
    mask: u8,
}

impl<'a> SlotManaAccum<'a> {
    const fn new(slot: u16) -> Self {
        Self {
            slot,
            first: None,
            best: None,
            count: 0,
            units: true,
            rest: None,
            mask: 0,
        }
    }

    fn note_alt(&mut self, ab: &Ability<'_>) {
        match one_unit_of(ab) {
            Some(k) if self.units && self.rest.is_none_or(|r| r == k & 0xf0ff) => {
                self.rest = Some(k & 0xf0ff);
                self.mask |= 1 << unit::ty(k);
            }
            _ => self.units = false,
        }
    }

    fn note(&mut self, ab: Ability<'a>) {
        self.count = self.count.saturating_add(1);
        if self.best.is_none_or(|b| total_yield(&ab) > total_yield(&b)) {
            self.best = Some(ab);
        }
        if self.count == 1 {
            self.first = Some(ab);
        } else if self.count == 2 {
            if let Some(first) = self.first {
                self.note_alt(&first);
            }
            self.note_alt(&ab);
        } else {
            self.note_alt(&ab);
        }
    }

    fn flush(self, supply: &mut Supply) {
        let Some(best) = self.best else {
            return;
        };
        let same = self.units && self.mask.count_ones() == 1;
        if self.count >= 2
            && !same
            && self.units
            && supply.flex.push_counted(self.rest.unwrap_or(0), self.mask)
        {
            return;
        }
        merge_constant_ops(&mut supply.cells, &best);
    }
}

impl AttackTaxState {
    fn collect<P: Program>(
        cx: &mut Ctx<'_, '_, NoJournal, (), St, CountingRng>,
        book: &P,
        seat: u8,
    ) -> Option<Self> {
        if !book.has_combat_checks() {
            return None;
        }
        let mut rows = [TaxRow {
            slot: 0,
            attached: u16::MAX,
            ctl: 0,
            check: Check::NONE,
        }; MAX_ACTIVE_CHECKS];
        let mut n_rows = 0usize;
        {
            let v = cx.d.view();
            let copies = chars::copies(v.ce_orders);
            let r = EmitStore::regions(cx.g);
            let bf = zone::battlefield(r.n);
            for &si in zone::segment(r.order, r.zones, r.index, bf) {
                let Some(s) = r.slots.get(usize::from(si)) else {
                    continue;
                };
                if s.status & status::PHASED_OUT != 0 {
                    continue;
                }
                let Some((card, face)) =
                    chars::ability_face(book, copies, s, v.chars, usize::from(si))
                else {
                    continue;
                };
                let list = book.combat_checks(card, face);
                if list.is_empty() {
                    continue;
                }
                let Some(e) = chars::get(&v, usize::from(si)) else {
                    continue;
                };
                if e.flags & ch_flag::LOST_ALL != 0 {
                    continue;
                }
                let attached =
                    store::resolve(r.slots, ObjRef::from_u32(s.attached)).unwrap_or(u16::MAX);
                let ctl = e.controller();
                let tapped = s.status & status::TAPPED != 0;
                for &check in list {
                    // CR 611.3a: "as long as this is untapped" taxes nothing
                    // while its source is tapped (the core's `Row::active`).
                    if check.flags & gx_prog::combat::flags::SOURCE_UNTAPPED != 0 && tapped {
                        continue;
                    }
                    // CR 702.195b: "as long as you have an enduring story", likewise.
                    if check.flags & gx_prog::combat::flags::ENDURING_STORY != 0
                        && r.seats.get(usize::from(ctl)).is_none_or(|p| {
                            p.designations & 1 << gx_state::event::designation::ENDURING_STORY == 0
                        })
                    {
                        continue;
                    }
                    // Not priced here: a number that is counted, and a quality that the creature must have.
                    if check.kind == CombatCheckKind::AttackCost
                        && !is_zero_pips(&check.pips)
                        && let Some(dst) = rows.get_mut(n_rows)
                    {
                        *dst = TaxRow {
                            slot: si,
                            attached,
                            ctl,
                            check,
                        };
                        n_rows += 1;
                    }
                }
            }
        }
        if n_rows == 0 {
            return None;
        }
        let mut mana_codes = [0u32; 1024];
        let mut sink = legal::Sink::all(&mut mana_codes[..]);
        activate::list_paying(cx, seat, &mut sink);
        let n_mana = (sink.count() as usize).min(mana_codes.len());
        Some(Self {
            seat,
            rows,
            n_rows,
            mana_codes,
            n_mana,
            committed_tax: [0; 8],
            tapped_attackers: [0; _],
        })
    }

    fn marginal_tax(&self, g: &mut St, d: &Dv, slot: u16, tgt: Ref) -> Pips {
        let v = d.view();
        let atk_ctl = chars::get(&v, usize::from(slot)).map_or(self.seat, |e| e.controller());
        let (target_seat, target_is_player, target_is_walker) = match tgt {
            Ref::Seat(s) => (s, true, false),
            Ref::Object(os) => {
                let (s, walker) = {
                    let r = EmitStore::regions(g);
                    let sl = r.slots.get(usize::from(os));
                    let prot = sl.and_then(|s| gx_state::event::emit::protector_of(s.cmdr));
                    match chars::get(&v, usize::from(os)) {
                        Some(e) if chars::types(&e) & combat::ty::BATTLE != 0 => {
                            (prot.unwrap_or(0), false)
                        }
                        Some(e) => (
                            e.controller(),
                            chars::types(&e) & combat::ty::PLANESWALKER != 0,
                        ),
                        None => (sl.map_or(0, |s| s.controller()), false),
                    }
                };
                (s, false, walker)
            }
        };
        let mut total = [0u8; 8];
        for row in self.rows.iter().take(self.n_rows) {
            let hit = match row.check.scope {
                CombatScope::AttackingYou => target_is_player && target_seat == row.ctl,
                // CR 508.1h: the seat itself, or a planeswalker it controls.
                CombatScope::AttackingYouOrYours => {
                    target_seat == row.ctl && (target_is_player || target_is_walker)
                }
                CombatScope::AttackingYours => target_seat == row.ctl && target_is_walker,
                CombatScope::SelfOnly => slot == row.slot,
                CombatScope::Attached => row.attached != u16::MAX && slot == row.attached,
                CombatScope::YourCreatures => atk_ctl == row.ctl,
                CombatScope::OpponentsCreatures => atk_ctl != row.ctl,
                CombatScope::AllCreatures => true,
                // No cost to attack is about one of these.
                CombatScope::BlockingThis
                | CombatScope::BlockingAttached
                | CombatScope::BlockingYours
                | CombatScope::ThatPlayers => false,
            };
            if hit {
                add_pips(&mut total, &row.check.pips);
            }
        }
        total
    }

    fn can_afford<P: Program>(
        &self,
        g: &mut St,
        d: &Dv,
        book: &P,
        slot: u16,
        marginal: &Pips,
    ) -> bool {
        let mut need = self.committed_tax;
        add_pips(&mut need, marginal);
        if is_zero_pips(&need) {
            return true;
        }
        let mut excluded = self.tapped_attackers;
        if !has_vigilance(d, slot) {
            set_slot(&mut excluded, slot);
        }
        let supply = self.supply_without(g, d, book, &excluded);
        mana::pays(&supply, &need, 0)
    }

    fn supply_without<P: Program>(
        &self,
        g: &mut St,
        d: &Dv,
        book: &P,
        excluded: &combat::SlotSet,
    ) -> Supply {
        let mut supply = Supply::of(mana::pool(g, self.seat));
        let v = d.view();
        let copies = chars::copies(v.ce_orders);
        let r = EmitStore::regions(g);
        let mut cur: Option<SlotManaAccum<'_>> = None;
        for &c in &self.mana_codes[..self.n_mana] {
            let Action::Mana { slot, ability } = decode(c) else {
                continue;
            };
            let Some(s) = r.slots.get(usize::from(slot)) else {
                continue;
            };
            let Some((card, face)) =
                chars::ability_face(book, copies, s, v.chars, usize::from(slot))
            else {
                continue;
            };
            let Some(ab) = book.ability(card, face, ability) else {
                continue;
            };
            if !is_free_mana(&ab) || (ab.tap && slot_in(excluded, slot)) {
                continue;
            }
            match cur.as_mut() {
                Some(acc) if acc.slot == slot => acc.note(ab),
                Some(_) => {
                    if let Some(prev) = cur.take() {
                        prev.flush(&mut supply);
                    }
                    let mut next = SlotManaAccum::new(slot);
                    next.note(ab);
                    cur = Some(next);
                }
                None => {
                    let mut next = SlotManaAccum::new(slot);
                    next.note(ab);
                    cur = Some(next);
                }
            }
        }
        if let Some(prev) = cur {
            prev.flush(&mut supply);
        }
        supply
    }

    fn record_attack(&mut self, g: &mut St, d: &Dv, slot: u16, native_code: u32) {
        if let Action::Attack { target, .. } = decode(native_code) {
            let marginal = self.marginal_tax(g, d, slot, target);
            add_pips(&mut self.committed_tax, &marginal);
            if !has_vigilance(d, slot) {
                set_slot(&mut self.tapped_attackers, slot);
            }
        }
    }
}

impl<P: Program> CanonSession<'_, P> {
    pub(in super::super) fn handle_attackers(&mut self, d: Decision) -> Result<Outcome, StepError> {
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
        let mut tax_state: Option<AttackTaxState> = None;
        let Some(n) = self.list_every_attacker(&d, &mut buf, &mut owed, &mut tax_state) else {
            return Ok(Outcome::Decision(d));
        };
        // CR 508.1f: a required non-vigilance attacker taps as it is declared,
        // before attack-tax mana abilities are activated (CR 508.1i), so its
        // `{T}` mana never funds another attacker's tax.
        if let Some(ts) = tax_state.as_mut() {
            for slot in 0..owed.len() as u16 * 32 {
                if slot_in(&owed, slot) && !has_vigilance(self.d, slot) {
                    set_slot(&mut ts.tapped_attackers, slot);
                }
            }
        }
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
            let must = slot_in(&owed, slot);
            if self
                .attacker_cands_filtered(cr_ref, &rows[i..j], must, tax_state.as_ref())
                .is_none()
            {
                self.views.end_declaration();
                return Ok(Outcome::Decision(d));
            }
            if self.cands.is_empty() {
                i = j;
                continue;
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
                if let Some(ts) = tax_state.as_mut() {
                    ts.record_attack(self.g, self.d, slot, ch.native_code);
                }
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
        tax_state: &mut Option<AttackTaxState>,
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
                    } else {
                        *tax_state = AttackTaxState::collect(&mut cx, self.book, d.answerer);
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

    #[cfg(test)]
    pub(super) fn attacker_cands(
        &mut self,
        cr_ref: u16,
        rows: &[AttackerRow],
        must: bool,
    ) -> Option<()> {
        self.attacker_cands_filtered(cr_ref, rows, must, None)
    }

    fn attacker_cands_filtered(
        &mut self,
        cr_ref: u16,
        rows: &[AttackerRow],
        must: bool,
        tax_state: Option<&AttackTaxState>,
    ) -> Option<()> {
        self.cands.clear();
        let mut any_attack = false;
        let mut any_free = false;
        for &(_, slot, ni, nc, tgt) in rows {
            if let Some(ts) = tax_state {
                let marginal = ts.marginal_tax(self.g, self.d, slot, tgt);
                if !ts.can_afford(self.g, self.d, self.book, slot, &marginal) {
                    continue;
                }
                if is_zero_pips(&marginal) {
                    any_free = true;
                }
            }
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
            any_attack = true;
        }
        if !any_attack {
            return Some(());
        }
        let eff_must = if tax_state.is_some() {
            must && any_free
        } else {
            must
        };
        if !eff_must {
            self.cands.push(Cand {
                code: pack(act::NO_ATTACK, cr_ref, 0, 0, 0),
                native_idx: u16::MAX,
                native_code: 0,
            });
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::{Ability, is_free_mana, leg};
    use gx_prog::spell::Leg;

    /// "Any color a land an opponent controls could produce" is a condition, not a cost (CR 106.7, 605.1a): the rock pays
    /// an attack's cost. A life payment is a cost.
    #[test]
    fn a_condition_of_a_mana_ability_is_no_cost() {
        let free = |kind| {
            let costs = [Leg {
                kind,
                n: 1,
                filter: gx_prog::filter::Filter::ANY,
            }];
            is_free_mana(&Ability {
                tap: true,
                mana: true,
                costs: &costs,
                ..Ability::default()
            })
        };
        assert!(free(gx_prog::spell_legs::COULD_PRODUCE));
        assert!(free(leg::SACRIFICE_SELF));
        assert!(!free(leg::LIFE));
    }
}

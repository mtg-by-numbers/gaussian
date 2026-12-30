//! `gx-server::shadow::choice_eval`: `gx-shadow` + `gx-search` `Evaluator`
//! (`gxnet/2` + material leaf) scorer for `choose_target`, `choose_cost_target`,
//! and `select_object` SpellBench v2 choice decisions.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use gx_front::json::Value;
use gx_prog::op::{Arg, Instr, Opcode, d02_ir_program_filters::Op};
use gx_prog::{spell::MAX_TRIGGERS, spell::On, subtype_kinds::ty};
use gx_search::eval::{Evaluator, Spec};
use gx_state::event::{
    EmitDerived, EmitStore, Event, EventKind, emit::emit, facet, verify::Damaged,
};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_state::{journal::NoJournal, scratch::n4::Scratch, store::ObjRef, store::n4};
use gx_view::{ce::part::Program, chars, derive::Buffer, sba_cand::counter as ctr};

use crate::sbagent::msg::{Candidate, Choose, Player, Semantic};
use crate::shadow::{ShadowSession, StagedState, choice_other, search::facts_for_eval, stage};

pub(super) type Work = (n4::Store, n4::Derived, Scratch);
pub(super) const DISC_KWS: &str = "madness flashback jump-start unearth";
const PUMP_KWS: &str = "gets +|+1/+1|equip|enchant creature you control|hexproof|indestructible|lifelink|deathtouch|flying|trample|vigilance|first strike|double strike|haste|menace|protection|regenerate|can't be blocked|proliferate";
pub(super) fn is_prevent(t: &str) -> bool {
    t.split(|c: char| !c.is_ascii_alphabetic())
        .any(|w| w == "prevent")
        && !any_kw(t, "can't be prevented|cannot be prevented")
}
pub(super) fn is_cr_only(t: &str) -> bool {
    const PL: &str = "any target|target player|each player|or player|target opponent|each opponent|or opponent|to an opponent|to opponents|opponent loses|opponents lose";
    (t.contains("creature") || t.contains("fight")) && !any_kw(t, PL)
}
pub(super) fn is_fin(k: &str) -> bool {
    k.starts_with("finish_")
}
pub(super) fn any_kw(t: &str, kws: &str) -> bool {
    kws.split('|').any(|k| t.contains(k))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Eff {
    Dmg(i32),
    Kill(bool),
    Exile,
    Counter,
    Return(bool),
    Pump(u32),
    Debuff(i32),
    Gain(i32),
    Tap,
    Untap,
    Discard,
    Draw(u32),
    Keep,
    Search(bool),
}

struct Ctx<'a>(
    &'a ShadowSession,
    Option<&'a Player>,
    &'a StagedState,
    (usize, Eff, bool, &'a [Candidate]),
);

/// Evaluates `choose_target`, `choose_cost_target`, and `select_object` choices
/// by mutating a cloned `StagedState` and scoring via `Evaluator`.
pub fn evaluate_choice(
    sess: &ShadowSession,
    req: &Choose,
    seed: u64,
    (spec, reads_keys): (&Spec, bool),
) -> Option<u64> {
    let cs = &req.decision.candidates;
    if cs.len() < 2 || req.decision.observation.players.is_empty() {
        return None;
    }
    let f = cs.iter().find(|c| !is_fin(&c.semantic.kind))?;
    let k = f.semantic.kind.as_str();
    let base = stage::stage_board(sess, req, seed);
    let mut eval = spec.resolve().with_facts(facts_for_eval(&base, reads_keys));
    let mut w = alloc_work();
    let seat = ["p0", "p1"][base.seat as usize];
    let ps = &req.decision.observation.players;
    let own = ps.iter().find(|x| x.seat == seat);
    let bf = own.map_or(&[][..], |x| &x.battlefield);
    let lands = bf.iter().filter(|b| ci(&b.obj.types, "land")).count();
    if !matches!(k, "choose_target" | "choose_cost_target" | "select_object") {
        return choice_other::In(sess, req, &base, own, lands).eval(k, &mut w, &mut eval);
    }
    let eff = classify_req(sess, req, &base, k, f);
    let ctx = Ctx(sess, own, &base, (lands, eff, k == "choose_target", cs));
    let (mut best, mut mapped) = (None::<(i64, u64)>, 0usize);
    for c in cs {
        reset_work(&base, &mut w);
        if let Some((sc, ok)) = ctx.score_cand(c, &mut w, &mut eval) {
            mapped += usize::from(ok);
            if best.is_none_or(|(b, _)| sc > b) {
                best = Some((sc, c.candidate_id));
            }
        }
    }
    (mapped > 0).then_some(best)?.map(|(_, id)| id)
}

impl Ctx<'_> {
    fn score(&self, eval: &mut Evaluator, w: &mut Work) -> i64 {
        let (p, vw) = (&self.2.prog, self.2.seat);
        let _ = chars::pull(&w.0, &mut w.1, p, &mut w.2);
        eval.value(&mut w.0, &mut w.1, p, &mut w.2, vw)[usize::from(vw)]
    }
    fn score_cand(&self, c: &Candidate, w: &mut Work, ev: &mut Evaluator) -> Option<(i64, bool)> {
        if is_fin(&c.semantic.kind) {
            return Some((self.score(ev, w), false));
        }
        let r = &c.semantic.raw_semantic;
        let tp = c.semantic.target_player.as_deref();
        if let Some(s) = tp.or_else(|| rstr(r.get("target").unwrap_or(r), "player")) {
            let p = u8::from(s == "p1");
            return self.on_player(p, w, ev).map(|v| (v, true));
        }
        let id = tgt_obj(&c.semantic, self.3.2);
        let obj = id.and_then(|i| Some((i, *self.2.v2_to_obj.get(i)?)));
        let adj = match (self.3.1, obj) {
            (Eff::Search(bf), _) => self.on_search(c, w, bf)?,
            (Eff::Keep, _) => self.on_keep(c, w)?,
            (_, Some((id, o))) => self.on_obj(id, o, c, w)?,
            (e, None) => self.on_search(c, w, matches!(e, Eff::Return(true)))?,
        };
        Some((self.score(ev, w).saturating_add(adj), true))
    }
    fn on_player(&self, seat: u8, w: &mut Work, ev: &mut Evaluator) -> Option<i64> {
        use Eff as E;
        let (opp, s) = (seat != self.2.seat, usize::from(seat));
        let (sgn, uk) = ([-1i64, 1][opp as usize], opp.then_some(self.0.unknown_card));
        let (lb, hd, gy) = (zone::library(s), zone::hand(s), zone::graveyard(s));
        let adj = match self.3.1 {
            E::Dmg(n) if !lose_life(w, seat, n) => {
                return Some([i64::MIN + 1, i64::MAX][opp as usize]);
            }
            E::Dmg(_) => 0,
            E::Gain(n) => [0, 0][em(w, Event::gain_life(0, seat, n.max(0) as u32, 0)) as usize],
            E::Draw(n) => {
                let m = mv_top(w, (lb, hd, n as usize), Cause::Effect, None);
                if m < i64::from(n) {
                    return Some([i64::MIN + 1, i64::MAX][opp as usize]);
                }
                -sgn * 120 * i64::from(n)
            }
            E::Discard => [sgn * 150; 2][(mv_top(w, (hd, gy, 1), Cause::Discard, uk) > 0) as usize],
            E::Exile => {
                let m = mv_top(w, (gy, zone::exile(n4::N), 16), Cause::Exile, None);
                sgn * (40 + m * 35)
            }
            E::Kill(true) => {
                let o = find_perm(self.2, w, (seat, true, ty::CREATURE));
                o.map_or(0, |x| mv(w, x, gy, Cause::Sacrifice)) + sgn * 180
            }
            E::Pump(_) | E::Untap | E::Return(_) | E::Keep | E::Search(_) => -sgn * 300,
            _ => [sgn * 120; 2][lose_life(w, seat, 2) as usize],
        };
        Some(self.score(ev, w).saturating_add(adj))
    }
    fn on_keep(&self, c: &Candidate, w: &mut Work) -> Option<i64> {
        let kid = tgt_obj(&c.semantic, false)?;
        for x in self.3.3 {
            let id = tgt_obj(&x.semantic, false).filter(|&i| i != kid);
            if let Some(&o) = id.and_then(|i| self.2.v2_to_obj.get(i)) {
                let ow = usize::from(w.0.regions().slots[usize::from(o.slot)].owner());
                mv(w, o, zone::graveyard(ow), Cause::Sba);
            }
        }
        self.2.v2_to_obj.get(kid).map(|_| 0)
    }
    fn on_obj(&self, id: &str, o: ObjRef, c: &Candidate, w: &mut Work) -> Option<i64> {
        use Eff as E;
        let (si, v, vw) = (usize::from(o.slot), self.2.buf.1.view(), self.2.seat);
        let sl = *w.0.regions().slots.get(si)?;
        let (ow, card, e) = (sl.owner(), sl.card, chars::get(&v, si));
        let ctl = chars::controller_at(&v, si).unwrap_or_else(|| sl.controller());
        let ind = e.is_some_and(|x| chars::has(&x, chars::kw::INDESTRUCTIBLE));
        let (gy, bf) = (zone::graveyard(usize::from(ow)), zone::battlefield(n4::N));
        let sgn = [1i64, -1][usize::from(ctl == vw)];
        match self.3.1 {
            E::Dmg(n) => Some(self.on_dmg(o, si, ctl, n, w)),
            E::Kill(false) if ind => Some(0),
            E::Kill(sac) => {
                let ca = [Cause::Destroy, Cause::Sacrifice][usize::from(sac)];
                Some(mv(w, o, gy, ca) + self.trig(card, ctl, 0))
            }
            E::Exile => {
                let tr = [0, self.trig(card, ctl, 1)][usize::from(sl.zone == bf)];
                let g = i64::from(sl.zone == gy) * sgn;
                let v0 = g * (50 + i64::from(self.2.prog.face(card, 0).mana_value) * 20);
                Some(mv(w, o, zone::exile(n4::N), Cause::Exile) + tr + v0)
            }
            E::Discard => {
                let tb = self.discard_tb(id, c).unwrap_or(0);
                Some(mv(w, o, gy, Cause::Discard) + self.trig(card, ow, 3) + tb)
            }
            E::Counter if sl.zone == zone::stack(n4::N) => {
                mv(w, o, gy, Cause::Counter);
                Some(sgn * (1000 + i64::from(self.2.prog.face(card, 0).mana_value) * 200))
            }
            E::Return(to_bf) => {
                let d = [zone::hand(usize::from(ow)), bf][usize::from(to_bf)];
                mv(w, o, d, Cause::Effect);
                if to_bf {
                    w.0.regions().slots[si].set_controller(vw);
                    w.1.regions().bump(facet::CONTROLLER);
                    return Some(0);
                }
                let f = self.2.prog.face(card, 0);
                let val = 50 + i64::from(f.mana_value) * 20 + i64::from(f.power.max(0)) * 25;
                let g = [-val, val][usize::from(ow == vw)];
                Some([g, self.trig(card, ctl, 2)][usize::from(sl.zone == bf)])
            }
            E::Pump(_) | E::Gain(_) | E::Draw(_) => {
                let k = if let E::Pump(k) = self.3.1 { k } else { 1 };
                Some(emit_ctr(w, o, EventKind::AddCounters, ctr::PLUS_ONE, k) - sgn * 60)
            }
            E::Tap | E::Untap => {
                let (un, tap) = (self.3.1 == E::Untap, sl.status & zone::status::TAPPED != 0);
                let ev = [Event::tap(0, o.to_u32()), Event::untap(0, o.to_u32())][un as usize];
                em(w, ev);
                let b = 200 + e.map_or(0, |x| i64::from(x.power.max(0))) * 50;
                Some([[sgn * b, 0][tap as usize], [0, -sgn * b][tap as usize]][un as usize])
            }
            E::Debuff(n) => {
                if let Some(x) = e
                    && chars::types(&x) & ty::CREATURE != 0
                    && i32::from(x.toughness) <= n
                {
                    return Some(mv(w, o, gy, Cause::Sba) + self.trig(card, ctl, 0));
                }
                let k = EventKind::AddCounters;
                Some(emit_ctr(w, o, k, ctr::MINUS_ONE, n.max(1) as u32) + sgn * 80)
            }
            E::Counter => {
                Some(emit_ctr(w, o, EventKind::RemoveCounters, ctr::PLUS_ONE, 1) + sgn * 110)
            }
            _ => Some(mv(w, o, gy, Cause::Effect)),
        }
    }
    fn on_dmg(&self, o: ObjRef, si: usize, ctl: u8, n: i32, w: &mut Work) -> i64 {
        let sl = w.0.regions().slots[si];
        let e = chars::get(&self.2.buf.1.view(), si);
        let cr = e.is_some_and(|x| chars::types(&x) & ty::CREATURE != 0);
        let ind = e.is_some_and(|x| chars::has(&x, chars::kw::INDESTRUCTIBLE));
        let tot = i32::from(sl.damage).saturating_add(n);
        if cr && tot >= e.map_or(0, |x| i32::from(x.toughness)) && !ind {
            let gy = zone::graveyard(usize::from(sl.owner()));
            return mv(w, o, gy, Cause::Sba) + self.trig(sl.card, ctl, 0);
        }
        w.0.regions().slots[si].damage = tot.min(i32::from(u16::MAX)) as u16;
        w.0.recount_damaged();
        w.1.regions().bump(facet::DAMAGE);
        [1i64, -1][usize::from(ctl == self.2.seat)] * (40 + i64::from(n) * 15)
    }
    fn on_search(&self, c: &Candidate, w: &mut Work, bf: bool) -> Option<i64> {
        let vw = self.2.seat;
        let dst = [zone::hand(usize::from(vw)), zone::battlefield(n4::N)][usize::from(bf)];
        let ex = tgt_obj(&c.semantic, false).and_then(|i| self.2.v2_to_obj.get(i));
        let card = if let Some(&o) = ex {
            mv(w, o, dst, Cause::Effect);
            w.0.regions().slots[usize::from(o.slot)].card
        } else {
            let card = cand_card(self.0, self.2, c).unwrap_or(self.0.unknown_card);
            create_in(w, vw, dst, card)?;
            card
        };
        let f = self.2.prog.face(card, 0);
        let land = f.types & ty::LAND != 0 || c.display_text.to_ascii_lowercase().contains("land");
        let nl = 120 + i64::from(f.mana_value) * 15 + i64::from(f.power.max(0)) * 20;
        let sc = [nl, [40, 240][usize::from(self.3.0 < 4)]][usize::from(land)];
        Some([sc, 0][usize::from(bf)])
    }
    fn discard_tb(&self, id: &str, c: &Candidate) -> Option<i64> {
        let o = self.1?.hand.iter().find(|o| o.object_id == id)?;
        let (d, lands) = (c.display_text.to_ascii_lowercase(), self.3.0);
        let dk = |k| ci(&o.keywords, k) || d.contains(k);
        if DISC_KWS.split(' ').any(dk) {
            return Some(250);
        }
        if ci(&o.types, "land") {
            return Some([-180, 180][usize::from(lands >= 3)]);
        }
        let mv = o.mana_value as usize;
        let pw = i64::from(o.power.unwrap_or(0).max(0));
        let lo = [-(20 + pw * 15), -80][usize::from(mv <= 2 && lands <= 3)];
        Some([lo, 40 + (mv as i64) * 10][usize::from(mv > lands + 1)])
    }
    fn trig(&self, card: u16, ctl: u8, cls: u8) -> i64 {
        use On::*;
        if card >= self.2.prog.stub_base() {
            return 0;
        }
        let dr = |o: &Op| Opcode::from_u8(o.opcode) == Some(Opcode::Draw);
        let hit = |on| match cls {
            0 => matches!(on, Die | Leave | ToGraveyard),
            1 => matches!(on, Leave | LeaveAlive | ToExile(_)),
            2 => matches!(
                on,
                Leave | LeaveAlive | LeaveToHand | LeaveToCommand | ToHand(_)
            ),
            _ => matches!(on, Discard | ToGraveyard),
        };
        let ts = (0..MAX_TRIGGERS).map_while(|i| self.2.prog.trigger(card, 0, i));
        let score_t =
            |t: gx_prog::spell::Trigger<'_>| [350, 1400][usize::from(t.effect.ops.iter().any(dr))];
        let b = ts.filter(|t| hit(t.on)).map(score_t).max().unwrap_or(0);
        [-b, b][usize::from(ctl == self.2.seat)]
    }
}

fn classify_req(s: &ShadowSession, req: &Choose, b: &StagedState, k: &str, f: &Candidate) -> Eff {
    let c = &req.decision.context;
    let g = |key| rstr(&f.semantic.raw_semantic, key).unwrap_or("");
    let (tx, pu) = (
        c.text.as_deref().unwrap_or(""),
        c.purpose.as_deref().unwrap_or(""),
    );
    let t = format!("{tx} {pu} {} {}", g("cost_kind"), g("purpose")).to_ascii_lowercase();
    let is_t = k == "choose_target";
    cls_text(&t, is_t)
        .or_else(|| is_t.then(|| undercity_hunter_eff(req)).flatten())
        .or_else(|| is_t.then(|| source_ops_eff(s, req, b, f)).flatten())
        .unwrap_or_else(|| infer_by_zone(req, b, k, &t))
}
fn undercity_hunter_eff(req: &Choose) -> Option<Eff> {
    if !req
        .decision
        .context
        .text
        .as_deref()
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        return None;
    }
    let is_hunter_trig = req.decision.observation.stack.first().is_some_and(|st| {
        matches!(st.stack_kind.as_str(), "triggered_ability" | "trigger")
            && st.card_name.as_deref() == Some("Avenging Hunter")
    });
    if !is_hunter_trig {
        return None;
    }
    let (mut any, mut all_obj, mut all_pl) = (false, true, true);
    for c in &req.decision.candidates {
        if is_fin(&c.semantic.kind) {
            continue;
        }
        any = true;
        all_obj &= c.semantic.target_player.is_none() && c.semantic.target_object.is_some();
        all_pl &= c.semantic.target_player.is_some();
    }
    if any && all_obj {
        Some(Eff::Pump(2))
    } else if any && all_pl {
        Some(Eff::Dmg(5))
    } else {
        None
    }
}
pub(super) fn cls_text(t: &str, is_tgt: bool) -> Option<Eff> {
    let (h, b) = (|w| any_kw(t, w), t.contains("battlefield"));
    let ret = h("return|bounce") && (!is_tgt || b || h("graveyard|hand|bounce"));
    let ctr_sp = h("counter target|counter spell|counter activated|counter triggered");
    let un = t
        .split(|c: char| !c.is_ascii_alphabetic())
        .any(|w| w == "untap");
    let tap = h(["tap", "tap target"][is_tgt as usize])
        || h("doesn't untap|can't attack|can't block|convoke|improvise|crew");
    let dmg = h("damage|deals |fight");
    let deb = h("gets -|-1/-1|-2/-2|-3/-3|-4/-4|-x/-x");
    let rules = [
        (!is_tgt && h("search|tutor"), Eff::Search(b)),
        (!is_tgt && h("keep|legend"), Eff::Keep),
        (is_prevent(t), Eff::Pump(1)),
        (dmg, Eff::Dmg(parse_num(t, "damage", 2))),
        (deb, Eff::Debuff(parse_num(t, "/-", 2))),
        (ret, Eff::Return(b)),
        (h("destroy|gain control|exchange control"), Eff::Kill(false)),
        (h("exile"), Eff::Exile),
        (ctr_sp, Eff::Counter),
        (h("sacrifice"), Eff::Kill(true)),
        (h("discard|mill"), Eff::Discard),
        (un, Eff::Untap),
        (h(PUMP_KWS), Eff::Pump(parse_num(t, "/", 1) as u32)),
        (h("lose") && h("life"), Eff::Dmg(parse_num(t, "life", 2))),
        (h("draw"), Eff::Draw(parse_num(t, "card", 1) as u32)),
        (h("gain") && h(" life"), Eff::Gain(parse_num(t, "life", 3))),
        (h("remove") && h("counter"), Eff::Counter),
        (tap, Eff::Tap),
    ];
    rules.into_iter().find_map(|(ok, e)| ok.then_some(e))
}
fn source_ops_eff(s: &ShadowSession, r: &Choose, b: &StagedState, f: &Candidate) -> Option<Eff> {
    let stk = r.decision.observation.stack.first();
    let sid = stk
        .and_then(|x| x.source_id.as_deref())
        .or(r.decision.context.source_id.as_deref())
        .or(f.semantic.source_id.as_deref());
    let nm = stk
        .and_then(|x| x.card_name.as_deref())
        .and_then(|n| s.lookup_card(n, false));
    let c = nm.or_else(|| Some(b.buf.0.slots[usize::from(b.v2_to_obj.get(sid?)?.slot)].card))?;
    let p = &s.prog;
    let sp = p.spell(c, 0).and_then(|x| ops_eff(x.ops));
    sp.or_else(|| (0..8).find_map(|i| ops_eff(p.ability(c, 0, i)?.effect.ops)))
        .or_else(|| (0..MAX_TRIGGERS).find_map(|i| ops_eff(p.trigger(c, 0, i)?.effect.ops)))
}
fn infer_by_zone(req: &Choose, base: &StagedState, k: &str, t: &str) -> Eff {
    let (vw, bf) = (usize::from(base.seat), t.contains("battlefield"));
    let (mut pl, mut zh) = (false, None);
    for c in &req.decision.candidates {
        let (s, r) = (&c.semantic, &c.semantic.raw_semantic);
        if is_fin(&s.kind) {
            continue;
        }
        let hp = s.target_player.is_some();
        let hp = hp || rstr(r.get("target").unwrap_or(r), "player").is_some();
        pl |= hp;
        if !hp && zh.is_none() {
            let o = tgt_obj(s, k == "choose_target").and_then(|i| base.v2_to_obj.get(i));
            zh = o.map(|o| base.buf.0.slots[usize::from(o.slot)].zone);
        }
    }
    let (hd, gy, co) = (zone::hand(vw), zone::graveyard(vw), k != "choose_target");
    let rules = [
        (zh == Some(zone::stack(n4::N)), Eff::Counter),
        (co && zh == Some(hd), Eff::Discard),
        (k == "choose_cost_target" && zh == Some(gy), Eff::Exile),
        (co && zh.is_some_and(|z| z != gy), Eff::Kill(true)),
        (zh == Some(gy), Eff::Return(bf)),
        (zh == Some(zone::graveyard(1 - vw)), Eff::Exile),
        (zh.is_none() && k == "select_object", Eff::Search(bf)),
        (zh.is_none() && k == "choose_cost_target", Eff::Kill(true)),
    ];
    let hit = rules.into_iter().find_map(|(ok, e)| ok.then_some(e));
    hit.unwrap_or([Eff::Kill(false), Eff::Dmg(2)][pl as usize])
}
fn ops_eff(ops: &[Op]) -> Option<Eff> {
    use Opcode as O;
    let imm = |a, d| match a {
        Arg::Imm(v) => [d, i32::from(v)][usize::from(v > 0)],
        _ => d,
    };
    let dec = ops.iter().filter_map(|&o| Instr::decode(o).ok());
    dec.into_iter().find_map(|i| match i.op {
        O::DealDamage | O::DealDamageUnpreventable | O::DealDamageExcess => {
            Some(Eff::Dmg(imm(i.args[2], 2)))
        }
        O::Fight | O::FightEach | O::LoseLife => Some(Eff::Dmg(imm(i.args[1], 2))),
        O::Destroy | O::DestroyNoRegen | O::ExchangeControl => Some(Eff::Kill(false)),
        O::Sacrifice => Some(Eff::Kill(true)),
        O::Exile | O::ImpulseExile | O::Airbend => Some(Eff::Exile),
        O::Counter | O::RemoveCounters => Some(Eff::Counter),
        O::Tap => Some(Eff::Tap),
        O::Untap => Some(Eff::Untap),
        O::AddCounters | O::Regenerate | O::Shield | O::AttachTo => Some(Eff::Pump(1)),
        O::GainLife => Some(Eff::Gain(imm(i.args[1], 3))),
        O::Draw => Some(Eff::Draw(imm(i.args[1], 1) as u32)),
        O::Discard | O::Mill => Some(Eff::Discard),
        O::PutOntoBattlefield | O::ReturnEndStep => Some(Eff::Return(true)),
        O::Move => Some(Eff::Return(false)),
        O::Search => Some(Eff::Search(false)),
        _ => None,
    })
}
#[inline(never)]
fn alloc_work() -> Box<Work> {
    Box::new((n4::Store::EMPTY, n4::Derived::ZERO, Scratch::ZERO))
}
pub(super) fn reset_work(base: &StagedState, w: &mut Work) {
    w.0 = base.buf.0;
    w.1 = base.buf.1;
}
pub(super) fn score_state(base: &StagedState, ev: &mut Evaluator, w: &mut Work) -> i64 {
    let (p, vw) = (&base.prog, base.seat);
    let _ = chars::pull(&w.0, &mut w.1, p, &mut w.2);
    ev.value(&mut w.0, &mut w.1, p, &mut w.2, vw)[usize::from(vw)]
}
pub(super) fn em(w: &mut Work, ev: Event) -> bool {
    emit::<NoJournal, (), n4::Store>(&mut w.0, &mut w.1, &mut (), &ev, &[]).is_ok()
}
fn emit_ctr(w: &mut Work, o: ObjRef, k: EventKind, id: u8, n: u32) -> i64 {
    let c = u32::from(id) | (n.min(0xffff) << 8);
    em(w, Event::new(k, 0).with_a(o.to_u32()).with_c(c));
    0
}
pub(super) fn lose_life(w: &mut Work, seat: u8, n: i32) -> bool {
    em(w, Event::lose_life(0, seat, n.max(0) as u32, 0));
    w.0.regions().seats[usize::from(seat)].life > 0
}
pub(super) fn mv(w: &mut Work, o: ObjRef, to: u8, c: Cause) -> i64 {
    let ev = Event::zone_move(0, o.to_u32(), pack_dest(to, Pos::Bottom), c);
    em(w, ev);
    0
}
pub(super) fn create_in(w: &mut Work, seat: u8, to: u8, card: u16) -> Option<ObjRef> {
    let sl = (0..w.0.regions().slots.len()).find(|&i| zone::bit(w.0.regions().free, i))?;
    let ev = Event::zone_move(0, sl as u32, pack_dest(to, Pos::Bottom), Cause::Create);
    let ev = ev.with_b(u32::from(card) | (u32::from(seat) << 24));
    emit::<NoJournal, (), n4::Store>(&mut w.0, &mut w.1, &mut (), &ev, &[]).ok()
}
pub(super) fn mv_top(w: &mut Work, (f, to, n): (u8, u8, usize), c: Cause, mk: Option<u16>) -> i64 {
    let mut moved = 0i64;
    while (moved as usize) < n {
        let r = w.0.regions();
        let Some(&si) = zone::segment(r.order, r.zones, r.index, f).first() else {
            break;
        };
        let sl = &mut r.slots[usize::from(si)];
        sl.card = mk.unwrap_or(sl.card);
        let o = ObjRef::from_u32(u32::from(si) | (u32::from(sl.incarnation) << 16));
        mv(w, o, to, c);
        moved += 1;
    }
    moved
}
pub(super) fn find_perm(
    b: &StagedState,
    w: &mut Work,
    (s, ch, m): (u8, bool, u16),
) -> Option<ObjRef> {
    let r = w.0.regions();
    let bf = zone::segment(r.order, r.zones, r.index, zone::battlefield(n4::N));
    let sc = |&si: &u16| {
        let sl = r.slots[usize::from(si)];
        let f = b.prog.face(sl.card, 0);
        let ok = sl.controller() == s && (m == 0 || f.types & m != 0);
        let v = i64::from(f.mana_value) * 15 + i64::from(f.power.max(0)) * 20;
        let o = ObjRef::from_u32(u32::from(si) | (u32::from(sl.incarnation) << 16));
        ok.then_some(([v, -v][ch as usize], o))
    };
    bf.iter()
        .filter_map(sc)
        .max_by_key(|&(k, _)| k)
        .map(|(_, o)| o)
}
pub(super) fn cand_card(sess: &ShadowSession, base: &StagedState, c: &Candidate) -> Option<u16> {
    if let Some(&o) = tgt_obj(&c.semantic, false).and_then(|i| base.v2_to_obj.get(i)) {
        return Some(base.buf.0.slots[usize::from(o.slot)].card);
    }
    let r = &c.semantic.raw_semantic;
    let co = r.get("card").or_else(|| r.get("object")).unwrap_or(r);
    let nm = rstr(co, "card_name")
        .or_else(|| rstr(co, "name"))
        .unwrap_or(&c.display_text);
    sess.lookup_card(nm, false)
}
fn ci(xs: &[String], w: &str) -> bool {
    xs.iter().any(|s| s.eq_ignore_ascii_case(w))
}
pub(super) fn rstr<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::str)
}
fn tgt_obj(sem: &Semantic, is_tgt: bool) -> Option<&str> {
    let r = &sem.raw_semantic;
    let fk = "target object choice candidate card permanent subject cost_target selected"
        .split(' ')
        .find_map(|k| {
            let x = r.get(k).map(|v| v.get("object").unwrap_or(v))?;
            x.str().or_else(|| rstr(x, "object_id"))
        });
    let s = (!is_tgt).then_some(sem.source_id.as_deref()).flatten();
    sem.target_object
        .as_deref()
        .or(fk)
        .or_else(|| rstr(r, "object_id").or_else(|| rstr(r, "target_id")))
        .or(s)
}
pub(super) fn parse_num(t: &str, kw: &str, def: i32) -> i32 {
    t.match_indices(kw)
        .find_map(|(i, _)| {
            t[..i]
                .split_whitespace()
                .last()?
                .trim_start_matches(['+', '-'])
                .parse::<i32>()
                .ok()
                .filter(|&n| n > 0)
        })
        .map_or(def, |n| n.min(99))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mv_top_pops_top_of_six_card_library_not_bottom() {
        let mut w = alloc_work();
        let (lb, hd) = (zone::library(0), zone::hand(0));
        // `create_in` uses `Pos::Bottom`, so card 10 lands at seg[0] (top) and 15 at seg[5] (bottom).
        for card in 10u16..16 {
            assert!(create_in(&mut w, 0, lb, card).is_some());
        }
        assert_eq!(mv_top(&mut w, (lb, hd, 2), Cause::Effect, None), 2);
        let r = w.0.regions();
        let hand_cards: Vec<u16> = zone::segment(r.order, r.zones, r.index, hd)
            .iter()
            .map(|&si| r.slots[usize::from(si)].card)
            .collect();
        let lib_cards: Vec<u16> = zone::segment(r.order, r.zones, r.index, lb)
            .iter()
            .map(|&si| r.slots[usize::from(si)].card)
            .collect();
        assert_eq!(hand_cards, vec![10, 11]);
        assert_eq!(lib_cards, vec![12, 13, 14, 15]);
    }

    #[test]
    fn cls_text_prevent_beats_damage_but_unpreventable_still_damages() {
        assert_eq!(
            cls_text(
                "prevent the next 3 damage that would be dealt to target creature.",
                true
            ),
            Some(Eff::Pump(1))
        );
        assert_eq!(
            cls_text(
                "prevent all combat damage that would be dealt this turn.",
                true
            ),
            Some(Eff::Pump(1))
        );
        assert_eq!(
            cls_text(
                "damage can't be prevented this turn. deals 3 damage to target player.",
                true
            ),
            Some(Eff::Dmg(3))
        );
        assert!(is_cr_only(
            "target creature you control deals damage equal to twice its power to target creature you don't control."
        ));
        assert!(is_cr_only(
            "deals 3 damage to target creature an opponent controls."
        ));
        assert!(!is_cr_only("deals 3 damage to any target."));
        assert!(!is_cr_only("deals 3 damage to target creature or player."));
    }
}

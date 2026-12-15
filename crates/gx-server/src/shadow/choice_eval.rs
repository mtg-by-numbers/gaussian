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
use crate::shadow::{ShadowSession, StagedState, search::facts_for_eval, stage};

type Work = (n4::Store, n4::Derived, Scratch);
const DISC_KWS: &str = "madness flashback jump-start unearth";
const PUMP_KWS: &str = "gets +|+1/+1|equip|enchant creature you control";
fn is_fin(k: &str) -> bool {
    matches!(k, "finish_target_selection" | "finish_selection")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Eff {
    Dmg(i32),
    Kill(bool),
    Exile,
    Counter,
    Return(bool),
    Pump(u32),
    Gain(i32),
    Tap,
    Discard,
    Search(bool),
}

struct Ctx<'a>(
    &'a ShadowSession,
    Option<&'a Player>,
    &'a StagedState,
    (usize, Eff, bool),
);

/// Evaluates `choose_target`, `choose_cost_target`, and `select_object` choices
/// by mutating a cloned `StagedState` and scoring via `Evaluator`.
pub fn evaluate_choice(
    sess: &ShadowSession,
    req: &Choose,
    seed: u64,
    (spec, reads_keys): (&Spec, bool),
) -> Option<u64> {
    let (k, eff) = classify_req(sess, req)?;
    let base = stage::stage_observation(sess, req, seed).ok()?;
    let mut eval = spec.resolve().with_facts(facts_for_eval(&base, reads_keys));
    let mut w = Box::new((base.buf.0, base.buf.1, Scratch::ZERO));
    let seat = ["p0", "p1"][base.seat as usize];
    let ps = &req.decision.observation.players;
    let own = ps.iter().find(|x| x.seat == seat);
    let bf = own.map_or(&[][..], |x| &x.battlefield);
    let lands = bf.iter().filter(|b| ci(&b.obj.types, "land")).count();
    let ctx = Ctx(sess, own, &base, (lands, eff, k == "choose_target"));
    let (mut best, mut mapped) = (None::<(i64, u64)>, 0usize);
    for c in &req.decision.candidates {
        (w.0, w.1) = (base.buf.0, base.buf.1);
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
        let adj = match self.3.1 {
            Eff::Search(bf) => self.on_search(c, w, bf)?,
            _ => {
                let id = tgt_obj(&c.semantic, self.3.2)?;
                self.on_obj(id, *self.2.v2_to_obj.get(id)?, c, w)?
            }
        };
        Some((self.score(ev, w).saturating_add(adj), true))
    }
    fn on_player(&self, seat: u8, w: &mut Work, ev: &mut Evaluator) -> Option<i64> {
        let (k, n) = match self.3.1 {
            Eff::Dmg(n) => (EventKind::LoseLife, n),
            Eff::Gain(n) => (EventKind::GainLife, n),
            _ => return None,
        };
        em(w, Event::new(k, 0).with_seat(seat).with_b(n.max(0) as u32));
        if k == EventKind::LoseLife && w.0.regions().seats[usize::from(seat)].life <= 0 {
            return Some([i64::MIN + 1, i64::MAX][usize::from(seat != self.2.seat)]);
        }
        Some(self.score(ev, w))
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
                Some(mv(w, o, zone::exile(n4::N), Cause::Exile) + tr)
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
            E::Pump(k) => {
                let cw = u32::from(ctr::PLUS_ONE) | (k.min(0xffff) << 8);
                let ev = Event::new(EventKind::AddCounters, 0).with_a(o.to_u32());
                em(w, ev.with_c(cw));
                Some(0)
            }
            E::Tap => {
                em(w, Event::tap(0, o.to_u32()));
                let pw = e.map_or(0, |x| i64::from(x.power.max(0)));
                Some([sgn * (200 + pw * 50), 0][usize::from(sl.status & zone::status::TAPPED != 0)])
            }
            _ => None,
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
            let r = &c.semantic.raw_semantic;
            let co = r.get("card").unwrap_or(r);
            let dt = (!c.display_text.is_empty()).then_some(c.display_text.as_str());
            let nm = rstr(co, "card_name").or_else(|| rstr(co, "name")).or(dt)?;
            let &card = self.0.name_to_card.get(nm)?;
            let sl = (0..w.0.regions().slots.len()).find(|&i| zone::bit(w.0.regions().free, i))?;
            let ev = Event::zone_move(0, sl as u32, pack_dest(dst, Pos::Bottom), Cause::Create);
            em(w, ev.with_b(u32::from(card) | (u32::from(vw) << 24))).then_some(card)?
        };
        let f = self.2.prog.face(card, 0);
        let nl = 120 + i64::from(f.mana_value) * 15 + i64::from(f.power.max(0)) * 20;
        let sc = [nl, [40, 240][usize::from(self.3.0 < 4)]][usize::from(f.types & ty::LAND != 0)];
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
            1 => matches!(on, Leave | LeaveToExile),
            2 => matches!(on, Leave | LeaveToHand),
            _ => matches!(on, Discard | ToGraveyard),
        };
        let ts = (0..MAX_TRIGGERS).map_while(|i| self.2.prog.trigger(card, 0, i));
        let score_t =
            |t: gx_prog::spell::Trigger<'_>| [350, 1400][usize::from(t.effect.ops.iter().any(dr))];
        let b = ts.filter(|t| hit(t.on)).map(score_t).max().unwrap_or(0);
        [-b, b][usize::from(ctl == self.2.seat)]
    }
}

fn classify_req<'a>(sess: &ShadowSession, req: &'a Choose) -> Option<(&'a str, Eff)> {
    let (cs, obs) = (&req.decision.candidates, &req.decision.observation);
    if cs.len() < 2 || obs.players.is_empty() {
        return None;
    }
    let f = cs.iter().find(|c| !is_fin(&c.semantic.kind))?;
    let k = f.semantic.kind.as_str();
    if !matches!(k, "choose_target" | "choose_cost_target" | "select_object") {
        return None;
    }
    let c = &req.decision.context;
    let g = |key| rstr(&f.semantic.raw_semantic, key).unwrap_or("");
    let (tx, pu) = (
        c.text.as_deref().unwrap_or(""),
        c.purpose.as_deref().unwrap_or(""),
    );
    let t = format!("{tx} {pu} {} {}", g("cost_kind"), g("purpose")).to_ascii_lowercase();
    let h = |w| t.contains(w);
    let cost = match (h("sacrifice"), h("discard"), h("exile")) {
        (true, ..) => Some(Eff::Kill(true)),
        (_, true, _) => Some(Eff::Discard),
        (.., true) => Some(Eff::Exile),
        _ => None,
    };
    let eff = match k {
        "choose_cost_target" => cost,
        "select_object" => cost.or_else(|| cls_text(&t, false)),
        _ => cls_text(&t, true).or_else(|| {
            let nm = obs.stack.last()?.card_name.as_deref()?;
            ops_eff(sess.prog.spell(*sess.name_to_card.get(nm)?, 0)?.ops)
        }),
    }?;
    Some((k, eff))
}
fn cls_text(t: &str, is_tgt: bool) -> Option<Eff> {
    let h = |w| t.contains(w);
    if !is_tgt && (h("search") || h("tutor")) {
        return Some(Eff::Search(h("battlefield")));
    }
    if is_tgt && (h("damage") || h("deals ")) {
        return Some(Eff::Dmg(parse_num(t, "damage", 2)));
    }
    if h("return") {
        let bf = h("battlefield");
        return (!is_tgt || bf || h("graveyard") || h("hand")).then_some(Eff::Return(bf));
    }
    if is_tgt && PUMP_KWS.split('|').any(h) {
        return Some(Eff::Pump(parse_num(t, "/", 1) as u32));
    }
    if is_tgt && h("gain") && h("life") {
        return Some(Eff::Gain(parse_num(t, "life", 3)));
    }
    let ctr_sp = h("counter target") || h("counter spell");
    let tap = h(["tap", "tap target"][usize::from(is_tgt)]);
    match (h("destroy"), h("exile"), ctr_sp, tap) {
        (true, ..) => Some(Eff::Kill(false)),
        (_, true, ..) => Some(Eff::Exile),
        (.., true, _) => Some(Eff::Counter),
        (.., true) => Some(Eff::Tap),
        _ => None,
    }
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
        O::Destroy | O::DestroyNoRegen => Some(Eff::Kill(false)),
        O::Exile | O::ImpulseExile => Some(Eff::Exile),
        O::Counter => Some(Eff::Counter),
        O::Tap => Some(Eff::Tap),
        O::AddCounters => Some(Eff::Pump(1)),
        O::GainLife => Some(Eff::Gain(imm(i.args[1], 3))),
        _ => None,
    })
}
fn em(w: &mut Work, ev: Event) -> bool {
    emit::<NoJournal, (), n4::Store>(&mut w.0, &mut w.1, &mut (), &ev, &[]).is_ok()
}
fn mv(w: &mut Work, o: ObjRef, to: u8, c: Cause) -> i64 {
    let ev = Event::zone_move(0, o.to_u32(), pack_dest(to, Pos::Bottom), c);
    em(w, ev);
    0
}
fn ci(xs: &[String], w: &str) -> bool {
    xs.iter().any(|s| s.eq_ignore_ascii_case(w))
}
fn rstr<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::str)
}
fn tgt_obj(sem: &Semantic, is_tgt: bool) -> Option<&str> {
    let r = &sem.raw_semantic;
    let fk = ["target", "object", "choice", "candidate", "card"]
        .into_iter()
        .find_map(|k| {
            let x = r.get(k).map(|v| v.get("object").unwrap_or(v))?;
            x.str().or_else(|| rstr(x, "object_id"))
        });
    let s = (!is_tgt).then_some(sem.source_id.as_deref()).flatten();
    sem.target_object
        .as_deref()
        .or(fk)
        .or_else(|| rstr(r, "object_id"))
        .or(s)
}
fn parse_num(t: &str, kw: &str, def: i32) -> i32 {
    let tok = t.find(kw).and_then(|i| t[..i].split_whitespace().last());
    tok.and_then(|s| s.trim_start_matches('+').parse::<i32>().ok())
        .filter(|&n| n > 0)
        .map_or(def, |n| n.min(99))
}

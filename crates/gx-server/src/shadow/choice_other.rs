//! `gx-server::shadow::choice_other`: shadow + `Evaluator` (`gxnet/2`) scoring for non-target choices.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use crate::sbagent::choice::{color_demand, color_idx};
use crate::sbagent::msg::{Candidate, Choose, Player};
use crate::shadow::choice_eval::{Eff as E, Work, *};
use crate::shadow::{ShadowSession, StagedState};
use gx_front::json::Value;
use gx_prog::op::{Instr, Opcode, d02_ir_program_filters::Op};
use gx_prog::{spell::MAX_TRIGGERS, subtype_kinds::ty};
use gx_search::eval::Evaluator;
use gx_state::event::{Event, EventKind, mana};
use gx_state::{store::n4, zone, zone::Cause};
use gx_view::ce::part::Program;
const KINDS: &str = "arrange_card|choose_color|choose_option|choose_spell_mode|optional_cost|choose_boolean|optional_cast|choose_cost_option|choose_cast_method|choose_number";
pub(super) struct In<'a>(
    pub &'a ShadowSession,
    pub &'a Choose,
    pub &'a StagedState,
    pub Option<&'a Player>,
    pub usize,
);
impl In<'_> {
    pub(super) fn eval(&self, k: &str, w: &mut Work, ev: &mut Evaluator) -> Option<u64> {
        KINDS.split('|').any(|x| x == k).then_some(())?;
        let (c, dem) = (&self.1.decision.context, color_demand(self.3));
        let tx = c.text.as_deref().unwrap_or("");
        let txt = format!("{tx} {}", c.purpose.as_deref().unwrap_or("")).to_ascii_lowercase();
        let mut best: Option<(i64, u64)> = None;
        for x in &self.1.decision.candidates {
            reset_work(self.2, w);
            let res = match k {
                "arrange_card" => Ok(self.arrange(x, w)),
                "choose_color" => Ok(self.color(&txt, &dem, x, w)),
                "choose_number" => self.number(&txt, x, w),
                "choose_option" | "choose_spell_mode" => {
                    let ot = opt_text(x);
                    let sk = is_fin(&x.semantic.kind) || any_kw(&ot, "done|finish|decline|none");
                    Ok(if sk {
                        0
                    } else if ot.trim().is_empty() {
                        self.blank_option(x, w)
                    } else {
                        self.apply(&ot, w, true).unwrap_or(-2000)
                    })
                }
                _ => self.bool_cost(k, &txt, x, w),
            };
            let sc = res.map_or_else(|h| h, |a| score_state(self.2, ev, w) + a);
            if best.is_none_or(|(b, _)| sc > b) {
                best = Some((sc, x.candidate_id));
            }
        }
        best.map(|(_, id)| id)
    }
    fn arrange(&self, c: &Candidate, w: &mut Work) -> i64 {
        let (vw, s) = (self.2.seat, usize::from(self.2.seat));
        let r = &c.semantic.raw_semantic;
        let raw = rstr(r, "destination").or_else(|| rstr(r, "to"));
        let d = raw.unwrap_or(&c.display_text).to_ascii_lowercase();
        let dt = c.display_text.to_ascii_lowercase();
        let card = cand_card(self.0, self.2, c).unwrap_or(self.0.unknown_card);
        let ch = r.get("card").map(|v| v.get("characteristics").unwrap_or(v));
        let has = |k, t: &str| {
            let eq = |x: &Value| x.str().is_some_and(|u| u.eq_ignore_ascii_case(t));
            ch.and_then(|v| v.get(k))
                .and_then(Value::arr)
                .is_some_and(|a| a.iter().any(eq))
        };
        let syn = DISC_KWS
            .split(' ')
            .any(|k| dt.contains(k) || has("keywords", k));
        let kn = card < self.2.prog.stub_base();
        let land = [
            has("types", "land") || dt.contains("land"),
            self.2.prog.face(card, 0).types & ty::LAND != 0,
        ][kn as usize];
        let cv = [-200i64, 200][((land && self.4 < 3) || !land) as usize];
        let (hd, uk) = (zone::hand(s), self.0.unknown_card);
        if d.contains("battlefield") {
            return create_in(w, vw, zone::battlefield(n4::N), card).map_or(0, |_| 300);
        }
        if any_kw(&d, "top|hand") {
            return create_in(w, vw, hd, card).map_or(cv, |_| cv);
        }
        let _ = create_in(w, vw, hd, uk);
        if d.contains("graveyard") {
            let _ = create_in(w, vw, zone::graveyard(s), card);
            return [30 - cv, 280][syn as usize];
        }
        i64::from(any_kw(&d, "bottom|exile")) * -cv
    }
    fn color(&self, t: &str, d: &[i32; 5], c: &Candidate, w: &mut Work) -> i64 {
        let r = &c.semantic.raw_semantic;
        let raw = rstr(r, "color").or_else(|| rstr(r, "value"));
        let Some(i) = color_idx(raw.unwrap_or(&c.display_text)) else {
            return -100;
        };
        let (vw, me) = (self.2.seat, ["p0", "p1"][usize::from(self.2.seat)]);
        let wd = mana::word(mana::key(0, i as u8, mana::GENERIC), 1);
        let ev = Event::new(EventKind::AddMana, 0).with_seat(vw).with_c(wd);
        em(w, ev);
        let mut opp = 0i64;
        for p in &self.1.decision.observation.players {
            for b in p.battlefield.iter().filter(|_| p.seat != me) {
                opp += i64::from(b.obj.colors.iter().any(|x| color_idx(x) == Some(i)));
            }
        }
        [i64::from(d[i]) * 25, opp * 120][t.contains("protection") as usize]
    }
    fn bool_cost(&self, k: &str, t: &str, c: &Candidate, w: &mut Work) -> Result<i64, i64> {
        let ot = opt_text(c);
        match k {
            "choose_cast_method" => {
                let hi = any_kw(&ot, "flashback|madness|foretell|free|overload|kicker");
                Ok([[100, 180][hi as usize], -180][any_kw(&ot, "evoke|sacrifice") as usize])
            }
            "choose_cost_option" => self.apply(&ot, w, true).ok_or(i64::MIN + 1),
            _ if c.semantic.pay.or(c.semantic.cast_it).or(c.semantic.value) != Some(true) => Ok(0),
            "optional_cast" => {
                let card = cand_card(self.0, self.2, c).unwrap_or(self.0.unknown_card);
                let _ = create_in(w, self.2.seat, zone::battlefield(n4::N), card);
                Ok(120)
            }
            _ => self.apply(t, w, false).ok_or(i64::MIN + 1),
        }
    }
    fn number(&self, t: &str, c: &Candidate, w: &mut Work) -> Result<i64, i64> {
        let r = &c.semantic.raw_semantic;
        let u = r
            .get("value")
            .or_else(|| r.get("number"))
            .and_then(Value::uint);
        let n = u
            .map(|x| x as i32)
            .or_else(|| c.display_text.trim().parse().ok());
        let Some(n) = n else {
            return Ok(0);
        };
        let (vw, opp, s) = (self.2.seat, 1 - self.2.seat, usize::from(self.2.seat));
        let pay_l = any_kw(t, "pay|lose") && t.contains("life");
        let lib = self.3.map_or(20, |p| p.library_count) as i32;
        match () {
            _ if pay_l && !lose_life(w, vw, n) => Err(i64::MIN + 1),
            _ if t.contains("draw") && n >= lib => Err(i64::MIN + 2),
            _ if t.contains("draw") => {
                let m = (zone::library(s), zone::hand(s), n.max(0) as usize);
                Ok([0; 2][(mv_top(w, m, Cause::Effect, None) > 0) as usize])
            }
            _ if any_kw(t, "discard|sacrifice") => Ok(-i64::from(n) * 200),
            _ if (t.contains("damage") || !pay_l) && !lose_life(w, opp, n) => {
                Err((i64::MAX / 2).saturating_add(i64::from(n)))
            }
            _ => Ok(i64::from(n) * 40),
        }
    }
    fn blank_option(&self, c: &Candidate, w: &mut Work) -> i64 {
        let r = &c.semantic.raw_semantic;
        let idx = r.get("option_index").and_then(Value::uint);
        let cnt = r.get("option_count").and_then(Value::uint);
        if cnt == Some(2) && self.source_has_may_draw(c) {
            return match idx {
                Some(1) => self.apply("draw a card", w, true).unwrap_or(-2000),
                _ => 0,
            };
        }
        0
    }
    fn source_has_may_draw(&self, c: &Candidate) -> bool {
        let Some(card) = self.option_source_card(c) else {
            return false;
        };
        let p = &self.0.prog;
        if p.spell(card, 0).is_some_and(|s| ops_may_draw(s.ops)) {
            return true;
        }
        if (0..8).any(|i| {
            p.ability(card, 0, i)
                .is_some_and(|a| ops_may_draw(a.effect.ops))
        }) {
            return true;
        }
        (0..MAX_TRIGGERS).any(|i| {
            p.trigger(card, 0, i)
                .is_some_and(|t| ops_may_draw(t.effect.ops))
        })
    }
    fn option_source_card(&self, c: &Candidate) -> Option<u16> {
        let src = c.semantic.raw_semantic.get("source");
        let name = src.and_then(|s| rstr(s, "card_name")).or(self
            .1
            .decision
            .context
            .source_name
            .as_deref());
        if let Some(id) = name.and_then(|n| self.0.lookup_card(n, false)) {
            return Some(id);
        }
        let sid = src.and_then(|s| rstr(s, "object_id")).or(self
            .1
            .decision
            .context
            .source_id
            .as_deref())?;
        let obj = self.2.v2_to_obj.get(sid)?;
        Some(self.2.buf.0.slots[usize::from(obj.slot)].card)
    }
    fn apply(&self, t: &str, w: &mut Work, opt: bool) -> Option<i64> {
        let (vw, opp, s) = (self.2.seat, 1 - self.2.seat, usize::from(self.2.seat));
        let (gy, hd, ot) = (zone::graveyard(s), zone::hand(s), t.contains("opponent"));
        let mut adj = 0i64;
        if !ot && any_kw(t, "pay|lose") && t.contains("life") {
            lose_life(w, vw, parse_num(t, "life", 2)).then_some(())?;
        }
        if !ot && t.contains("sacrifice") {
            let p = find_perm(self.2, w, (vw, true, 0));
            adj += p.map_or(-450, |x| mv(w, x, gy, Cause::Sacrifice));
        }
        if !ot && t.contains("discard") {
            adj += [-350, 0][(mv_top(w, (hd, gy, 1), Cause::Discard, None) > 0) as usize];
        }
        let eff = cls_text(t, true);
        let ben = match eff {
            _ if any_kw(t, "create|token") || matches!(eff, Some(E::Return(true))) => {
                create_in(w, vw, zone::battlefield(n4::N), self.0.unknown_card).map_or(0, |_| 160)
            }
            Some(E::Draw(n)) if self.3.map_or(20, |p| p.library_count) <= n => -3000,
            Some(E::Draw(n)) => {
                let m = (zone::library(s), hd, n as usize);
                [120; 2][(mv_top(w, m, Cause::Effect, None) > 0) as usize]
            }
            Some(E::Dmg(n)) if !t.contains("pay") || ot => [100; 2][lose_life(w, opp, n) as usize],
            Some(E::Gain(_) | E::Pump(_)) => 100,
            Some(E::Kill(true) | E::Discard) => [120, -120][(opt && !ot) as usize],
            Some(E::Dmg(_)) | Some(E::Return(false)) if !opt || t.contains("pay") => 0,
            Some(_) => {
                let m = [0, ty::ARTIFACT][t.contains("artifact") as usize]
                    | [0, ty::CREATURE][t.contains("creature") as usize];
                let z = [zone::graveyard(usize::from(opp)), zone::exile(n4::N)];
                let p = find_perm(self.2, w, (opp, false, m));
                let dst = z[t.contains("exile") as usize];
                p.map_or(0, |o| mv(w, o, dst, Cause::Effect) + 140)
            }
            None => [0, 80][any_kw(t, "scry|surveil|search|mana|add {") as usize],
        };
        let v = adj + ben;
        Some(v + i64::from(!opt && v == 0 && !any_kw(t, "pay|lose|sacrifice|discard")) * 90)
    }
}
fn opt_text(c: &Candidate) -> String {
    let r = &c.semantic.raw_semantic;
    let ks = "text label description option mode method cost_kind name value".split(' ');
    let ex: Vec<_> = ks.filter_map(|k| rstr(r, k)).collect();
    format!("{} {}", c.display_text, ex.join(" ")).to_ascii_lowercase()
}
fn ops_may_draw(ops: &[Op]) -> bool {
    let mut saw_may = false;
    for &op in ops {
        let Ok(ins) = Instr::decode(op) else {
            continue;
        };
        if ins.op == Opcode::ChooseMay {
            saw_may = true;
        } else if saw_may && ins.op == Opcode::Draw {
            return true;
        }
    }
    false
}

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
use gx_state::event::{EmitDerived, EmitStore, Event, EventKind, facet, mana, verify::Damaged};
use gx_state::{store::ObjRef, store::n4, zone, zone::Cause};
use gx_view::{ce::part::Program, chars, derive::Buffer};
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
        let defensive =
            t.contains("protection")
                || is_prevent(t)
                || self
                    .1
                    .decision
                    .context
                    .source_name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case("Prismatic Strands"))
                || self.1.decision.observation.stack.iter().any(|st| {
                    st.controller_seat == me && st.text.as_deref().is_some_and(is_prevent)
                });
        if !defensive {
            return i64::from(d[i]) * 25;
        }
        let mut opp = 0i64;
        for p in &self.1.decision.observation.players {
            for b in p.battlefield.iter().filter(|_| p.seat != me) {
                if b.obj.colors.iter().any(|x| color_idx(x) == Some(i)) {
                    opp += if b.attacking { 3 } else { 1 };
                }
            }
        }
        let cbit = 1u8 << i;
        for st in &self.1.decision.observation.stack {
            if st.controller_seat != me
                && let Some(name) = st.card_name.as_deref()
                && let Some(card) = self.0.lookup_card(name, false)
                && card < self.2.prog.stub_base()
                && (self.2.prog.face(card, 0).colours & cbit) != 0
            {
                opp += 3;
            }
        }
        opp * 120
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
        let ot = t.contains("opponent");
        let pay_l = !ot && any_kw(t, "pay|lose") && t.contains("life");
        let opp_dmg = (t.contains("damage") && !is_prevent(t) && !is_cr_only(t))
            || (ot && t.contains("lose") && t.contains("life"));
        let lib = self.3.map_or(20, |p| p.library_count) as i32;
        match () {
            _ if pay_l && !lose_life(w, vw, n) => Err(i64::MIN + 1),
            _ if t.contains("draw") && n > lib => Err(i64::MIN + 2),
            _ if t.contains("draw") => {
                let m = (zone::library(s), zone::hand(s), n.max(0) as usize);
                Ok([0; 2][(mv_top(w, m, Cause::Effect, None) > 0) as usize])
            }
            _ if any_kw(t, "discard|sacrifice") => Ok([-1, 1][ot as usize] * i64::from(n) * 200),
            _ if opp_dmg && !lose_life(w, opp, n) => {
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
        let (vw, s, ot) = (
            self.2.seat,
            usize::from(self.2.seat),
            t.contains("opponent"),
        );
        let (gy, hd) = (zone::graveyard(s), zone::hand(s));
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
        let v = adj + self.apply_benefit(t, ot, opt, w);
        if opt && v == 0 {
            return Some(self.option_fallback(t));
        }
        Some(v + i64::from(!opt && v == 0 && !any_kw(t, "pay|lose|sacrifice|discard")) * 90)
    }
    fn option_fallback(&self, t: &str) -> i64 {
        let mut words = t.split_whitespace().peekable();
        if words.peek().is_none() {
            return 0;
        }
        if words.clone().all(|w| w == "land" || w == "lands") {
            return if self.4 < 3 { 120 } else { 0 };
        }
        if words.all(|w| w == "creature" || w == "creatures") {
            return if self.4 >= 3 { 120 } else { 60 };
        }
        0
    }
    fn apply_benefit(&self, t: &str, ot: bool, opt: bool, w: &mut Work) -> i64 {
        let (vw, opp, s) = (self.2.seat, 1 - self.2.seat, usize::from(self.2.seat));
        let eff = cls_text(t, true);
        let mk_tok = t.contains("create")
            && t.contains("token")
            && !any_kw(t, "opponent creates|controller creates|that player creates");
        match eff {
            _ if mk_tok || matches!(eff, Some(E::Return(true))) => {
                create_in(w, vw, zone::battlefield(n4::N), self.0.unknown_card).map_or(0, |_| 160)
            }
            Some(E::Draw(n)) if self.3.map_or(20, |p| p.library_count) < n => -3000,
            Some(E::Draw(n)) => {
                let m = (zone::library(s), zone::hand(s), n as usize);
                [120; 2][(mv_top(w, m, Cause::Effect, None) > 0) as usize]
            }
            Some(E::Dmg(n)) if is_cr_only(t) => self.dmg_opp_creature(t, n, w),
            Some(E::Dmg(n)) if !t.contains("pay") || ot => [100; 2][lose_life(w, opp, n) as usize],
            Some(E::Gain(_) | E::Pump(_)) => 100,
            Some(E::Kill(true) | E::Discard) => [120, -120][(opt && !ot) as usize],
            Some(E::Dmg(_)) | Some(E::Return(false)) if !opt || t.contains("pay") => 0,
            Some(E::Exile) if t.contains("graveyard") => {
                let gy_o = zone::graveyard(usize::from(opp));
                let m = mv_top(w, (gy_o, zone::exile(n4::N), 16), Cause::Exile, None);
                if m == 0 { 0 } else { 40 + m * 35 }
            }
            Some(_) => {
                let m = [0, ty::ARTIFACT][t.contains("artifact") as usize]
                    | [0, ty::CREATURE][t.contains("creature") as usize]
                    | [0, ty::ENCHANTMENT][t.contains("enchantment") as usize];
                let z = [zone::graveyard(usize::from(opp)), zone::exile(n4::N)];
                let p = find_perm(self.2, w, (opp, false, m));
                let dst = z[t.contains("exile") as usize];
                p.map_or(0, |o| mv(w, o, dst, Cause::Effect) + 140)
            }
            None => [0, 80][any_kw(t, "scry|surveil|search|mana|add {") as usize],
        }
    }
    fn own_creature_dmg(&self, t: &str, n: i32, w: &mut Work) -> i32 {
        let by_cnt = t.contains("number of creatures");
        let by_pow = t.contains("power") || t.contains("fight");
        if !by_cnt && !by_pow {
            return n;
        }
        let (vw, v, r) = (self.2.seat, self.2.buf.1.view(), w.0.regions());
        let bf = zone::segment(r.order, r.zones, r.index, zone::battlefield(n4::N));
        let (mut cnt, mut max_p) = (0i32, 0i32);
        for &si in bf {
            let (sl, idx) = (r.slots[usize::from(si)], usize::from(si));
            let (e, f) = (chars::get(&v, idx), self.2.prog.face(sl.card, 0));
            let is_cr = e.map_or(f.types & ty::CREATURE != 0, |x| {
                chars::types(&x) & ty::CREATURE != 0
            });
            let ctl = chars::controller_at(&v, idx).unwrap_or_else(|| sl.controller());
            if is_cr && ctl == vw {
                cnt += 1;
                max_p = max_p.max(e.map_or(i32::from(f.power), |x| i32::from(x.power)));
            }
        }
        let base = if by_cnt { cnt } else { max_p };
        base * if t.contains("twice") { 2 } else { 1 }
    }
    fn dmg_opp_creature(&self, t: &str, n: i32, w: &mut Work) -> i64 {
        let dmg = self.own_creature_dmg(t, n, w);
        if dmg <= 0 {
            return 0;
        }
        let (opp, v) = (1 - self.2.seat, self.2.buf.1.view());
        let kill = {
            let r = w.0.regions();
            let bf = zone::segment(r.order, r.zones, r.index, zone::battlefield(n4::N));
            bf.iter()
                .filter_map(|&si| {
                    let (sl, idx) = (r.slots[usize::from(si)], usize::from(si));
                    let (e, f) = (chars::get(&v, idx), self.2.prog.face(sl.card, 0));
                    let is_cr = e.map_or(f.types & ty::CREATURE != 0, |x| {
                        chars::types(&x) & ty::CREATURE != 0
                    });
                    let ctl = chars::controller_at(&v, idx).unwrap_or_else(|| sl.controller());
                    let ind = e.is_some_and(|x| chars::has(&x, chars::kw::INDESTRUCTIBLE));
                    let tgh = e.map_or(i32::from(f.toughness), |x| i32::from(x.toughness));
                    let ok = is_cr
                        && ctl == opp
                        && !ind
                        && i32::from(sl.damage).saturating_add(dmg) >= tgh;
                    let val = i64::from(f.mana_value) * 15 + i64::from(f.power.max(0)) * 20;
                    let o = ObjRef::from_u32(u32::from(si) | (u32::from(sl.incarnation) << 16));
                    ok.then_some((val, o))
                })
                .max_by_key(|&(val, _)| val)
                .map(|(_, o)| o)
        };
        if let Some(o) = kill {
            let ow = usize::from(w.0.regions().slots[usize::from(o.slot)].owner());
            return mv(w, o, zone::graveyard(ow), Cause::Sba) + 140;
        }
        let Some(o) = find_perm(self.2, w, (opp, false, ty::CREATURE)) else {
            return 0;
        };
        let si = usize::from(o.slot);
        let tot = i32::from(w.0.regions().slots[si].damage).saturating_add(dmg);
        w.0.regions().slots[si].damage = tot.min(i32::from(u16::MAX)) as u16;
        w.0.recount_damaged();
        w.1.regions().bump(facet::DAMAGE);
        40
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sbagent::msg::{parse_choose, parse_game_start};
    use crate::shadow::{ShadowCatalog, stage};
    use gx_front::json::parse;
    use gx_state::scratch::n4::Scratch;
    use gx_view::ce::part::NoProgram;
    use std::sync::Arc;

    #[test]
    fn apply_and_number_do_not_corrupt_opp_life_or_create_fake_tokens() {
        let cat = ShadowCatalog::custom(Arc::new(NoProgram), Vec::new());
        let gs = parse_game_start(
            &parse(br#"{"game_id":"co","seat":"p0","agent_seed":1,"own_deck":{"deck_id":"d0","name":"D0","decklist":[]},"opponent_deck":{"deck_id":"d1","name":"D1","decklist":[]}}"#).unwrap(),
        );
        let sess = cat.build_session(&gs, 1);
        let req = parse_choose(
            &parse(br#"{"game_id":"co","decision":{"acting_seat":"p0","seat_step":1,"context":{"kind":"choice","text":""},"observation":{"viewer":"p0","turn":4,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{"seat":"p0","life":20,"lands_played_this_turn":0,"mana_pool":{},"hand_count":0,"library_count":5,"hand":[],"battlefield":[],"graveyard":[],"exile":[]},{"seat":"p1","life":20,"lands_played_this_turn":0,"mana_pool":{},"hand_count":0,"library_count":5,"hand":[],"battlefield":[],"graveyard":[],"exile":[]}],"stack":[],"known":[]},"candidates":[{"candidate_id":1,"semantic":{"kind":"choose_number","value":4}}]}}"#).unwrap(),
        );
        let base = stage::stage_board(&sess, &req, 7);
        let inp = In(
            &sess,
            &req,
            &base,
            req.decision.observation.players.first(),
            0,
        );
        let mut w = Box::new((n4::Store::EMPTY, n4::Derived::ZERO, Scratch::ZERO));
        let opp_life = |w: &mut Work| w.0.regions().seats[1].life;
        let bf_len = |w: &mut Work| {
            let r = w.0.regions();
            zone::segment(r.order, r.zones, r.index, zone::battlefield(n4::N)).len()
        };

        // Thraben Charm mode 1 must not subtract opponent life.
        reset_work(&base, &mut w);
        let tc = "target creature you control deals damage equal to twice its power to target creature you don't control.";
        assert_eq!(inp.apply(tc, &mut w, true), Some(0));
        assert_eq!(opp_life(&mut w), 20);

        // Prevent damage must not subtract opponent life.
        reset_work(&base, &mut w);
        assert_eq!(
            inp.apply("prevent the next 3 damage.", &mut w, true),
            Some(100)
        );
        assert_eq!(opp_life(&mut w), 20);

        // Destroy/Exile target token must not create a token for self.
        for txt in ["destroy target token.", "exile target token."] {
            reset_work(&base, &mut w);
            assert_eq!(inp.apply(txt, &mut w, true), Some(0));
            assert_eq!(bf_len(&mut w), 0);
        }

        // Create a token DOES create a permanent on our battlefield.
        reset_work(&base, &mut w);
        assert_eq!(
            inp.apply("create a 1/1 white soldier creature token.", &mut w, true),
            Some(160)
        );
        assert_eq!(bf_len(&mut w), 1);

        // Non-damage / creature-only / prevent choose_number must not subtract opponent life.
        let cand = &req.decision.candidates[0];
        for txt in [
            "choose a number.",
            "deal x damage to target creature.",
            "prevent the next x damage.",
        ] {
            reset_work(&base, &mut w);
            assert_eq!(inp.number(txt, cand, &mut w), Ok(160));
            assert_eq!(opp_life(&mut w), 20);
        }

        // Face damage choose_number still subtracts opponent life.
        reset_work(&base, &mut w);
        assert_eq!(inp.number("deal x damage.", cand, &mut w), Ok(160));
        assert_eq!(opp_life(&mut w), 16);
    }

    #[test]
    fn prevent_damage_choose_color_picks_opponent_threat_color() {
        let cat = ShadowCatalog::custom(Arc::new(NoProgram), Vec::new());
        let gs = parse_game_start(
            &parse(br#"{"game_id":"ps","seat":"p0","agent_seed":1,"own_deck":{"deck_id":"d0","name":"D0","decklist":[]},"opponent_deck":{"deck_id":"d1","name":"D1","decklist":[]}}"#).unwrap(),
        );
        let sess = cat.build_session(&gs, 1);
        let req = parse_choose(
            &parse(br#"{"game_id":"ps","decision":{"acting_seat":"p0","seat_step":1,"context":{"kind":"choice","purpose":"effect","text":"Prevent all damage that sources of the chosen color would deal this turn.","source":{"card_name":"Prismatic Strands"}},"observation":{"viewer":"p0","turn":4,"phase_step":"declare_attackers","active_seat":"p1","priority_seat":"p0","passed_seats":[],"players":[{"seat":"p0","life":10,"lands_played_this_turn":0,"mana_pool":{},"hand_count":2,"library_count":40,"hand":[{"object_id":"h1","card_name":"Squadron Hawk","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["Creature"],"colors":["W"],"mana_cost":"{1}{W}","mana_value":2}},{"object_id":"h2","card_name":"Thraben Inspector","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["Creature"],"colors":["W"],"mana_cost":"{W}","mana_value":1}}],"battlefield":[],"graveyard":[],"exile":[]},{"seat":"p1","life":20,"lands_played_this_turn":0,"mana_pool":{},"hand_count":2,"library_count":40,"hand":[],"battlefield":[{"object_id":"r1","card_name":"Monastery Swiftspear","owner_seat":"p1","controller_seat":"p1","zone":"battlefield","characteristics":{"types":["Creature"],"colors":["R"],"power":1,"toughness":2},"permanent":{"attacking":true}}],"graveyard":[],"exile":[]}],"stack":[],"known":[]},"candidates":[{"candidate_id":10,"display_text":"White","semantic":{"kind":"choose_color","color":"W"}},{"candidate_id":20,"display_text":"Red","semantic":{"kind":"choose_color","color":"R"}}]}}"#).unwrap(),
        );
        let pick = evaluate_choice(&sess, &req, 7, (&gx_search::eval::Spec::default(), false));
        assert_eq!(
            pick,
            Some(20),
            "Prismatic Strands must pick opponent Red over own White"
        );
    }

    #[test]
    fn winding_way_choose_option_picks_land_early_and_creature_later() {
        let cat = ShadowCatalog::custom(Arc::new(NoProgram), Vec::new());
        let gs = parse_game_start(
            &parse(br#"{"game_id":"ww","seat":"p0","agent_seed":1,"own_deck":{"deck_id":"d0","name":"D0","decklist":[]},"opponent_deck":{"deck_id":"d1","name":"D1","decklist":[]}}"#).unwrap(),
        );
        let sess = cat.build_session(&gs, 1);
        for (lands, want) in [(1usize, 2u64), (3usize, 1u64)] {
            let bf: Vec<String> = (0..lands)
                .map(|k| {
                    format!(
                        r#"{{"object_id":"l{k}","card_name":"Forest","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{{"types":["Land"]}}}}"#
                    )
                })
                .collect();
            let raw = format!(
                r#"{{"game_id":"ww","decision":{{"acting_seat":"p0","seat_step":1,"context":{{"kind":"choice","purpose":"effect_option","text":"Choose creature or land.","source":{{"card_name":"Winding Way"}}}},"observation":{{"viewer":"p0","turn":2,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{{"seat":"p0","life":20,"lands_played_this_turn":0,"mana_pool":{{}},"hand_count":3,"library_count":40,"hand":[],"battlefield":[{}],"graveyard":[],"exile":[]}},{{"seat":"p1","life":20,"lands_played_this_turn":0,"mana_pool":{{}},"hand_count":3,"library_count":40,"hand":[],"battlefield":[],"graveyard":[],"exile":[]}}],"stack":[],"known":[]}},"candidates":[{{"candidate_id":1,"display_text":"Creature","semantic":{{"kind":"choose_option","option":"creature"}}}},{{"candidate_id":2,"display_text":"Land","semantic":{{"kind":"choose_option","option":"land"}}}}]}}}}"#,
                bf.join(",")
            );
            let req = parse_choose(&parse(raw.as_bytes()).unwrap());
            let pick = evaluate_choice(&sess, &req, 7, (&gx_search::eval::Spec::default(), false));
            assert_eq!(pick, Some(want), "Winding Way with {lands} lands");
        }
    }
}

//! `gx-server::sbagent::choice`: clean-room generic evaluator for non-priority SpellBench v2 choices.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use crate::sbagent::msg::{Candidate, Choose, ObjRec, Observation, PermanentRec, Player, Semantic};
use gx_front::json::Value;

const FRIENDLY: &str = "gets +|+1/+1|gain |equip|enchant creature you control|untap|hexproof|indestructible|lifelink|deathtouch|trample|from your graveyard";
const DISCARD_KWS: &str = "madness flashback jump-start unearth";
const BASIC_SUBS: &str = "plains island swamp mountain forest";

/// Scores non-priority SpellBench v2 choices; returns `None` for priority, mulligan, and combat.
pub fn choose(req: &Choose) -> Option<u64> {
    let cs = &req.decision.candidates;
    let k = cs
        .iter()
        .map(|c| c.semantic.kind.as_str())
        .find(|&k| !matches!(k, "finish_target_selection" | "finish_selection"))
        .unwrap_or(&cs.first()?.semantic.kind);
    let ctx = Ctx::new(req);
    let sc: fn(&Ctx<'_>, &Candidate) -> i32 = match k {
        "choose_target" | "finish_target_selection" => score_target,
        "choose_cost_target" | "select_object" | "finish_selection" => score_select,
        "arrange_card" => score_arrange,
        "choose_color" => score_color,
        "choose_boolean" | "optional_cost" | "optional_cast" => {
            return Some(pick_bool(&ctx, k, cs));
        }
        _ => return None,
    };
    let pick = cs.iter().fold((i32::MIN, cs[0].candidate_id), |b, c| {
        let s = sc(&ctx, c);
        if s > b.0 { (s, c.candidate_id) } else { b }
    });
    Some(pick.1)
}

struct Ctx<'a> {
    obs: &'a Observation,
    me: &'a str,
    txt: String,
    my_life: i32,
    opp_life: i32,
    my_lands: usize,
    demand: [i32; 5],
}
impl<'a> Ctx<'a> {
    fn new(req: &'a Choose) -> Self {
        let obs = &req.decision.observation;
        let seat = req.decision.acting_seat.as_str();
        let me = if seat.is_empty() { &obs.viewer } else { seat };
        let my_p = obs.players.iter().find(|p| p.seat == me);
        let opp_p = obs.players.iter().find(|p| p.seat != me);
        let lands = my_p.map_or(0, |p| {
            p.battlefield
                .iter()
                .filter(|b| ci(&b.obj.types, "land"))
                .count()
        });
        let c = &req.decision.context;
        let txt = format!(
            "{} {}",
            c.text.as_deref().unwrap_or(""),
            c.purpose.as_deref().unwrap_or("")
        )
        .to_ascii_lowercase();
        Self {
            obs,
            me,
            txt,
            my_life: my_p.map_or(20, |p| p.life),
            opp_life: opp_p.map_or(20, |p| p.life),
            my_lands: lands,
            demand: color_demand(my_p),
        }
    }
    fn perm(&self, id: &str) -> Option<(&'a str, &'a PermanentRec)> {
        self.obs.players.iter().find_map(|p| {
            let b = p.battlefield.iter().find(|b| b.obj.object_id == id)?;
            Some((p.seat.as_str(), b))
        })
    }
    fn gy(&self, id: &str) -> Option<(&'a str, &'a ObjRec)> {
        self.obs.players.iter().find_map(|p| {
            let o = p.graveyard.iter().find(|o| o.object_id == id)?;
            Some((p.seat.as_str(), o))
        })
    }
    fn any(&self, id: &str) -> Option<&'a ObjRec> {
        let mut it = self.obs.players.iter().flat_map(|p| {
            p.hand
                .iter()
                .chain(p.battlefield.iter().map(|b| &b.obj))
                .chain(&p.graveyard)
                .chain(&p.exile)
        });
        it.find(|o| o.object_id == id)
    }
    fn own(&self, seat: &str, p: &PermanentRec) -> bool {
        let c = &p.obj.controller_seat;
        [c == self.me, seat == self.me][c.is_empty() as usize]
    }
}

fn ci(xs: &[String], w: &str) -> bool {
    xs.iter().any(|s| s.eq_ignore_ascii_case(w))
}
fn rstr<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::str)
}
fn obj_id<'a>(sem: &'a Semantic) -> Option<&'a str> {
    let r = &sem.raw_semantic;
    let oid = |v: &'a Value| {
        let x = v.get("object").unwrap_or(v);
        x.str().or_else(|| rstr(x, "object_id"))
    };
    let ks = ["target", "object", "choice", "candidate", "card"];
    sem.target_object
        .as_deref()
        .or(sem.source_id.as_deref())
        .or_else(|| ks.into_iter().find_map(|k| r.get(k).and_then(oid)))
        .or_else(|| rstr(r, "object_id"))
}
fn threat(p: &PermanentRec) -> i32 {
    let (o, b) = (&p.obj, i32::from);
    let (pw, tg) = (o.power.unwrap_or(0), o.toughness.unwrap_or(0));
    let kw = b(ci(&o.keywords, "flying")) * 8 + b(ci(&o.keywords, "haste")) * 4;
    let tc = b(ci(&o.types, "creature")) * 20 + b(ci(&o.types, "land")) * 2 - b(o.is_token) * 6;
    pw * 12 + tg * 4 + kw + tc + (o.mana_value as i32) * 5
}

fn score_target(ctx: &Ctx<'_>, c: &Candidate) -> i32 {
    if c.semantic.kind == "finish_target_selection" {
        return 0;
    }
    let fr = FRIENDLY.split('|').any(|k| ctx.txt.contains(k));
    let r = &c.semantic.raw_semantic;
    let tp = c.semantic.target_player.as_deref();
    if let Some(seat) = tp.or_else(|| rstr(r.get("target").unwrap_or(r), "player")) {
        let opp = [500, 2000][(ctx.opp_life <= 4) as usize];
        return match (fr, seat == ctx.me) {
            (true, true) => 500,
            (false, false) => opp,
            _ => -2000,
        };
    }
    let Some(id) = obj_id(&c.semantic) else {
        return -50;
    };
    if let Some(s) = ctx.obs.stack.iter().find(|s| s.object_id == id) {
        let own = [s.controller_seat == ctx.me, s.owner_seat == ctx.me]
            [s.controller_seat.is_empty() as usize];
        return [-1000, 1000 + s.mana_value as i32][(fr == own) as usize];
    }
    if let Some((seat, p)) = ctx.perm(id) {
        return score_perm(ctx, seat, p, fr);
    }
    ctx.gy(id).map_or(0, |(seat, g)| {
        let own = seat == ctx.me;
        let gy_fr = fr || (own && ctx.txt.contains("return target"));
        let val = 300 + (g.mana_value as i32) * 10 + i32::from(ci(&g.types, "creature")) * 50;
        [-500, val][(gy_fr == own) as usize]
    })
}
fn score_perm(ctx: &Ctx<'_>, seat: &str, p: &PermanentRec, fr: bool) -> i32 {
    let (own, o) = (ctx.own(seat, p), &p.obj);
    if ctx.txt.contains("destroy target land") && ctx.txt.contains("search") {
        let basic = ci(&o.supertypes, "basic") || ci(&o.types, "basic");
        return match (own, ci(&o.types, "land")) {
            (true, true) if ci(&o.keywords, "indestructible") => 1500,
            (false, true) => [800, 400][basic as usize],
            (true, _) => -1000,
            _ => 200,
        };
    }
    let (th, cr) = (threat(p), ci(&o.types, "creature"));
    if fr {
        let bonus = i32::from(cr && (!p.tapped || p.attacking)) * 40;
        return [-1000, 400 + th + bonus][own as usize];
    }
    let dmg = ctx.txt.contains("damage") || ctx.txt.contains("deals ");
    let clean = i32::from(dmg && cr && o.toughness.is_some_and(|t| t <= 3)) * 60;
    [400 + th + clean, -1000 - th][own as usize]
}

fn score_select(ctx: &Ctx<'_>, c: &Candidate) -> i32 {
    if c.semantic.kind == "finish_selection" {
        return 0;
    }
    let r = &c.semantic.raw_semantic;
    let ck = rstr(r, "cost_kind").unwrap_or("");
    let pr = rstr(r, "purpose").unwrap_or("");
    let tag = format!("{ck} {pr} {}", ctx.txt).to_ascii_lowercase();
    let h = "exile destroy return tap";
    if tag.contains("sacrifice") {
        score_sac(ctx, c)
    } else if tag.contains("discard") {
        score_discard(ctx, c)
    } else if tag.contains("search") || tag.contains("tutor") {
        score_search(ctx, c)
    } else if h.split(' ').any(|k| tag.contains(k)) {
        score_hostile_sel(ctx, c, tag.contains("return"))
    } else {
        let o = obj_id(&c.semantic).and_then(|id| ctx.any(id));
        o.map_or(50, |o| 100 + (o.mana_value as i32) * 5)
    }
}
fn score_sac(ctx: &Ctx<'_>, c: &Candidate) -> i32 {
    let Some((_, p)) = obj_id(&c.semantic).and_then(|id| ctx.perm(id)) else {
        return 0;
    };
    let (o, t) = (&p.obj, &p.obj.types);
    let (pw, tg, cr) = (
        o.power.unwrap_or(0),
        o.toughness.unwrap_or(0),
        ci(t, "creature"),
    );
    match (o.is_token, cr, ci(t, "artifact"), ci(t, "land")) {
        (true, ..) => 400 - pw * 10,
        (_, false, true, _) if o.mana_value <= 2 => 300 - (o.mana_value as i32) * 10,
        (_, true, ..) if pw <= 1 => 150 - tg * 5,
        (_, true, ..) => -pw * 30 - tg * 10,
        (.., true) => [-120, 40][(ctx.my_lands > 4) as usize],
        _ => 50 - (o.mana_value as i32) * 20,
    }
}
fn score_discard(ctx: &Ctx<'_>, c: &Candidate) -> i32 {
    let Some(o) = obj_id(&c.semantic).and_then(|id| ctx.any(id)) else {
        return 0;
    };
    let d = c.display_text.to_ascii_lowercase();
    let val = |k| ci(&o.keywords, k) || d.contains(k);
    if DISCARD_KWS.split(' ').any(val) {
        return 200;
    }
    if ci(&o.types, "land") {
        return [-150, 150][(ctx.my_lands >= 3) as usize];
    }
    let mv = o.mana_value as usize;
    if mv > ctx.my_lands + 1 {
        40 + (mv as i32) * 15
    } else if mv <= 2 && ctx.my_lands <= 3 {
        -20
    } else {
        (mv as i32) * 5
    }
}
fn score_search(ctx: &Ctx<'_>, c: &Candidate) -> i32 {
    let Some(o) = obj_id(&c.semantic).and_then(|id| ctx.any(id)) else {
        let land = c.display_text.to_ascii_lowercase().contains("land");
        return [180, 260][(land && ctx.my_lands < 4) as usize];
    };
    let b = i32::from;
    if ci(&o.types, "land") {
        let basic = ci(&o.supertypes, "basic") || ci(&o.types, "basic");
        let ok = |(i, s)| ctx.demand[i] > 0 && ci(&o.subtypes, s);
        let help = BASIC_SUBS.split(' ').enumerate().any(ok);
        let sc = 250 + b(!basic) * 80 + b(ci(&o.subtypes, "gate")) * 30 + b(help) * 50;
        return [sc, 50][(ctx.my_lands >= 4) as usize];
    }
    200 + (o.mana_value as i32) * 15 + o.power.unwrap_or(0) * 10 + b(ci(&o.types, "creature")) * 30
}
fn score_hostile_sel(ctx: &Ctx<'_>, c: &Candidate, is_ret: bool) -> i32 {
    let Some(id) = obj_id(&c.semantic) else {
        return 0;
    };
    if let Some((seat, g)) = ctx.gy(id) {
        return [-300, 300 + (g.mana_value as i32) * 10][((seat == ctx.me) == is_ret) as usize];
    }
    ctx.perm(id).map_or(0, |(seat, p)| {
        let th = threat(p);
        [400 + th, -400 - th][ctx.own(seat, p) as usize]
    })
}

fn score_arrange(ctx: &Ctx<'_>, c: &Candidate) -> i32 {
    let raw = rstr(&c.semantic.raw_semantic, "destination").unwrap_or(&c.display_text);
    let dest = raw.to_ascii_lowercase();
    let keep = dest.contains("top") || dest.contains("hand") || dest.contains("battlefield");
    let ship = dest.contains("bottom") || dest.contains("graveyard") || dest.contains("exile");
    let (land, mv) = arranged_card(ctx, c);
    let want = (land && ctx.my_lands < 3) || (!land && (ctx.my_lands >= 2 || mv <= 3));
    let s = [-1, 1][want as usize];
    match (keep, ship) {
        (true, _) => s * (200 - i32::from(!land) * (mv as i32) * 5),
        (_, true) => -s * 200,
        _ => 0,
    }
}
fn arranged_card(ctx: &Ctx<'_>, c: &Candidate) -> (bool, u32) {
    if let Some(o) = obj_id(&c.semantic).and_then(|id| ctx.any(id)) {
        return (ci(&o.types, "land"), o.mana_value);
    }
    let r = &c.semantic.raw_semantic;
    let ch = r.get("card").map(|v| v.get("characteristics").unwrap_or(v));
    if let Some(ts) = ch.and_then(|v| v.get("types")).and_then(Value::arr) {
        let is_l = |v: &Value| v.str().is_some_and(|s| s.eq_ignore_ascii_case("land"));
        let mv = ch.and_then(|v| v.get("mana_value")).and_then(Value::uint);
        return (ts.iter().any(is_l), mv.unwrap_or(0) as u32);
    }
    (c.display_text.to_ascii_lowercase().contains("land"), 0)
}
fn score_color(ctx: &Ctx<'_>, c: &Candidate) -> i32 {
    let raw = rstr(&c.semantic.raw_semantic, "color").unwrap_or(&c.display_text);
    color_idx(raw).map_or(-1, |i| ctx.demand[i])
}
fn pick_bool(ctx: &Ctx<'_>, kind: &str, cs: &[Candidate]) -> u64 {
    let risk = ctx.my_life <= 6 && (ctx.txt.contains("pay life") || ctx.txt.contains("lose life"));
    let bad = ctx.txt.contains("sacrifice") || ctx.txt.contains("discard") || risk;
    let want = match kind {
        "optional_cast" => true,
        "optional_cost" => !risk,
        _ => ctx.txt.contains("draw") || !bad,
    };
    let ok =
        |c: &&Candidate| c.semantic.cast_it.or(c.semantic.pay).or(c.semantic.value) == Some(want);
    cs.iter().find(ok).unwrap_or(&cs[0]).candidate_id
}

pub(crate) fn color_demand(pl: Option<&Player>) -> [i32; 5] {
    let (mut d, Some(pl)) = ([0; 5], pl) else {
        return [0; 5];
    };
    let mut add = |o: &ObjRec, w: i32| match o.mana_cost.as_deref() {
        Some(mc) => mc.bytes().filter_map(cbyte).for_each(|i| d[i] += w),
        None => o
            .colors
            .iter()
            .filter_map(|c| color_idx(c))
            .for_each(|i| d[i] += w),
    };
    pl.hand.iter().for_each(|o| add(o, 10));
    for b in &pl.battlefield {
        if !ci(&b.obj.types, "land") {
            add(&b.obj, 1);
        }
    }
    d
}
fn cbyte(b: u8) -> Option<usize> {
    "WUBRG".bytes().position(|c| c == b.to_ascii_uppercase())
}
pub(crate) fn color_idx(s: &str) -> Option<usize> {
    let (t, ns) = (s.trim(), "white blue black red green");
    if t.len() == 1 {
        return cbyte(t.as_bytes()[0]);
    }
    ns.split(' ').position(|n| t.eq_ignore_ascii_case(n))
}

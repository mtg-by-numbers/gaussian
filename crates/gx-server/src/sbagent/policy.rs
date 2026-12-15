//! `gx-server::sbagent::policy`: SpellBench v2 agent policy trait and built-in policies.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use crate::sbagent::msg::{Candidate, Choose, GameOver, GameStart, PermanentRec};

pub trait Policy {
    fn game_start(&mut self, _start: &GameStart) {}
    fn choose(&mut self, req: &Choose) -> u64;
    fn game_over(&mut self, _over: &GameOver) {}
    fn stats_json(&self) -> Option<String> {
        None
    }
}

#[derive(Clone, Debug, Default)]
pub struct First;
impl Policy for First {
    fn choose(&mut self, req: &Choose) -> u64 {
        pick(&req.decision.candidates, |_| true)
    }
}

#[derive(Clone, Debug)]
pub struct Random(u64, u64);
impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed, seed)
    }
}
impl Policy for Random {
    fn game_start(&mut self, s: &GameStart) {
        self.1 = s.agent_seed ^ self.0;
    }
    fn choose(&mut self, req: &Choose) -> u64 {
        let cs = &req.decision.candidates;
        if cs.is_empty() {
            return 0;
        }
        self.1 = self.1.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.1 ^ (self.1 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        cs[((z ^ (z >> 31)) as usize) % cs.len()].candidate_id
    }
}

#[derive(Clone, Debug, Default)]
pub struct Heuristic(String);
impl Policy for Heuristic {
    fn game_start(&mut self, s: &GameStart) {
        self.0 = s.seat.clone();
    }
    fn choose(&mut self, req: &Choose) -> u64 {
        let cs = &req.decision.candidates;
        let Some(first) = cs.first() else { return 0 };
        if cs.len() == 1 {
            return first.candidate_id;
        }
        if let Some(cid) = super::choice::choose(req) {
            return cid;
        }
        let s: &str = if self.0.is_empty() {
            &req.decision.acting_seat
        } else {
            &self.0
        };
        match first.semantic.kind.as_str() {
            "mulligan" => pick_mull(req, s, cs),
            "choose_starting_player" => {
                pick(cs, |c| c.semantic.starting_seat.as_deref() == Some(s))
            }
            "declare_attack" => pick(cs, |c| c.semantic.defender_present),
            "declare_block" => pick_block(req, s, cs),
            _ => {
                let pri = [
                    "play_land",
                    "cast_spell",
                    "activate_ability",
                    "activate_mana_ability",
                ];
                let rk = |c: &&Candidate| pri.iter().position(|&k| k == c.semantic.kind);
                let m = cs.iter().filter(|c| rk(c).is_some()).min_by_key(rk);
                m.map_or(first.candidate_id, |c| c.candidate_id)
            }
        }
    }
}

fn pick(cs: &[Candidate], p: impl Fn(&Candidate) -> bool) -> u64 {
    let f = cs.first().map_or(0, |c| c.candidate_id);
    cs.iter().find(|c| p(c)).map_or(f, |c| c.candidate_id)
}
fn pt(p: &PermanentRec) -> (i32, i32) {
    (p.obj.power.unwrap_or(0), p.obj.toughness.unwrap_or(0))
}

fn pick_mull(req: &Choose, seat: &str, cs: &[Candidate]) -> u64 {
    let ps = &req.decision.observation.players;
    let (lands, n) = ps.iter().find(|p| p.seat == seat).map_or((0, 7), |p| {
        let h = &p.hand;
        let ls = h
            .iter()
            .filter(|o| o.types.iter().any(|t| t == "land"))
            .count();
        (ls, h.len().max(p.hand_count as usize))
    });
    let keep = (n >= 7 && (2..=5).contains(&lands)) || (n <= 6 && lands >= 1) || n <= 4;
    pick(cs, |c| c.semantic.keep == Some(keep))
}

fn pick_block(req: &Choose, seat: &str, cs: &[Candidate]) -> u64 {
    let ps = &req.decision.observation.players;
    let life = ps.iter().find(|p| p.seat == seat).map_or(20, |p| p.life);
    let all: Vec<_> = ps.iter().flat_map(|p| &p.battlefield).collect();
    let mut inc = 0i32;
    for b in all
        .iter()
        .filter(|b| b.attacking && b.obj.controller_seat != seat)
    {
        inc += pt(b).0.max(0);
    }
    let find = |id: &Option<String>| all.iter().find(|p| Some(&p.obj.object_id) == id.as_ref());
    let mut best: Option<(u8, i32, u64)> = None;
    for c in cs.iter().filter(|c| c.semantic.attacker_present) {
        let (Some(b), Some(a)) = (find(&c.semantic.source_id), find(&c.semantic.target_object))
        else {
            continue;
        };
        let ((bp, bt), (ap, at)) = (pt(b), pt(a));
        let sc = (bp >= at && bt > ap)
            .then_some(3u8)
            .or_else(|| (inc >= life && ap > 0).then_some(2))
            .unwrap_or(u8::from(bp >= at && ap >= bp));
        if sc > 0 && best.is_none_or(|x| (sc, ap) > (x.0, x.1)) {
            best = Some((sc, ap, c.candidate_id));
        }
    }
    best.map_or_else(|| pick(cs, |c| !c.semantic.attacker_present), |x| x.2)
}

//! `gx-server::shadow::belief`: per-game `x_public_history_v1` Spec 6.7
//! public-history tracker and hidden-decklist Bayesian posterior inference.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use std::collections::{BTreeMap, BTreeSet};

use gx_front::json::{Value, parse};
use gx_prog::subtype_kinds::ty;
use gx_view::ce::part::Program;

use crate::sbagent::msg::{Choose, Deck, DeckEntry, HistEvent, Observation};
use crate::shadow::prog::{ShadowProgram, splitmix64};

/// `round(1000 * log2(n))` for `n = 0..=64` (pure integer hypergeometric math).
const LOG2_MILLI: [i64; 65] = [
    0, 0, 1000, 1585, 2000, 2322, 2585, 2807, 3000, 3170, 3322, 3459, 3585, 3700, 3807, 3907, 4000,
    4087, 4170, 4248, 4322, 4392, 4459, 4524, 4585, 4644, 4700, 4755, 4807, 4858, 4907, 4954, 5000,
    5044, 5087, 5129, 5170, 5209, 5248, 5285, 5322, 5358, 5392, 5426, 5459, 5492, 5524, 5555, 5585,
    5615, 5644, 5672, 5700, 5728, 5755, 5781, 5807, 5833, 5858, 5883, 5907, 5931, 5954, 5977, 6000,
];

/// `round(1024 * 2^(k / 8))` for `k = 0..=8` (piecewise `2^x` for integer weights).
const POW2_EIGHTH: [u64; 9] = [1024, 1117, 1218, 1328, 1448, 1579, 1722, 1878, 2048];

/// Current-turn public tallies tracked across `x_public_history_v1` deltas and life changes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TurnTallies {
    pub life_gained: [u16; 2],
    pub life_lost: [u16; 2],
    pub draws: [u16; 2],
    pub casts: [u16; 2],
    pub creatures_died: [u16; 2],
    pub damage_taken: [u16; 2],
    pub nonland_entered: [u16; 2],
}

/// Per-game public-information belief tracker stored inside [`crate::shadow::ShadowSession`].
#[derive(Clone, Debug, Default)]
pub struct BeliefState {
    own_seat: usize,
    last_seat_step: Option<u64>,
    pending_history_events: u64,
    turn_key: Option<(u32, usize)>,
    prev_life: Option<[i32; 2]>,
    turn_tallies: TurnTallies,
    hist_hand: [Vec<String>; 2],
    hist_lib_top: [BTreeMap<usize, String>; 2],
    hist_lib_bottom: [BTreeMap<usize, String>; 2],
    opp_ever_seen_max: BTreeMap<u16, u32>,
    opp_seen_lands: BTreeSet<u16>,
    catalog_decks: Vec<Vec<(u16, u32)>>,
}

impl BeliefState {
    pub fn new(own_seat: u8, catalog_decks: Vec<Vec<(u16, u32)>>) -> Self {
        Self {
            own_seat: usize::from(own_seat),
            catalog_decks,
            ..Self::default()
        }
    }

    pub fn take_new_history_events(&mut self) -> u64 {
        core::mem::take(&mut self.pending_history_events)
    }

    pub fn opp_ever_seen(&self) -> &BTreeMap<u16, u32> {
        &self.opp_ever_seen_max
    }

    pub(crate) fn last_seat_step(&self) -> Option<u64> {
        self.last_seat_step
    }

    pub(crate) fn turn_tallies_for(&self, turn: u32, active: usize) -> TurnTallies {
        if self.turn_key == Some((turn, active)) {
            self.turn_tallies
        } else {
            TurnTallies::default()
        }
    }

    pub(crate) fn hist_hand(&self, seat: usize) -> &[String] {
        &self.hist_hand[seat]
    }

    pub(crate) fn hist_lib_top(&self, seat: usize) -> &BTreeMap<usize, String> {
        &self.hist_lib_top[seat]
    }

    pub(crate) fn hist_lib_bottom(&self, seat: usize) -> &BTreeMap<usize, String> {
        &self.hist_lib_bottom[seat]
    }

    /// Absorbs `req.decision.public_history` and visible opponent cards once per `seat_step`.
    pub fn observe(
        &mut self,
        req: &Choose,
        lookup: impl Fn(&str) -> Option<u16>,
        prog: &ShadowProgram,
    ) {
        let step = req.decision.seat_step;
        if self.last_seat_step == Some(step) {
            return;
        }
        self.last_seat_step = Some(step);

        let obs = &req.decision.observation;
        let opp = 1 - self.own_seat;
        let events = &req.decision.public_history;
        self.pending_history_events += events.len() as u64;
        self.sync_turn_key(obs, events);

        let mut batch_reveals: BTreeMap<String, u32> = BTreeMap::new();
        let mut batch_unnamed_lib_to_hand = 0u32;
        for ev in events {
            self.apply_event(
                ev,
                &lookup,
                prog,
                (&mut batch_reveals, &mut batch_unnamed_lib_to_hand),
            );
        }
        fold_turn_history_events(&mut self.turn_tallies, events, &lookup, prog);
        self.update_life_tallies(obs);
        self.reconcile_batch_reveals(opp, &batch_reveals, batch_unnamed_lib_to_hand);
        self.record_visible_opponent(obs, opp, &lookup, prog);
    }

    fn sync_turn_key(&mut self, obs: &Observation, events: &[HistEvent]) {
        let key = (obs.turn, seat_of(&obs.active_seat, 0));
        let has_begin = events.iter().any(|e| e.kind == "turn_began");
        if self.turn_key != Some(key) {
            if !has_begin {
                self.turn_tallies = TurnTallies::default();
            }
            (self.prev_life, self.turn_key) = (None, Some(key));
        } else if has_begin {
            self.prev_life = None;
        }
    }

    fn update_life_tallies(&mut self, obs: &Observation) {
        if obs.players.len() < 2 {
            return;
        }
        let mut cur = [20i32; 2];
        for p in &obs.players {
            cur[seat_of(&p.seat, 0)] = p.life;
        }
        if let Some(prev) = self.prev_life {
            for s in 0..2 {
                let d = cur[s] - prev[s];
                let mag = d.unsigned_abs().min(u32::from(u16::MAX)) as u16;
                let dst = if d > 0 {
                    &mut self.turn_tallies.life_gained[s]
                } else {
                    &mut self.turn_tallies.life_lost[s]
                };
                *dst = dst.saturating_add(mag);
            }
        }
        self.prev_life = Some(cur);
    }

    fn apply_event(
        &mut self,
        ev: &HistEvent,
        lookup: &impl Fn(&str) -> Option<u16>,
        prog: &ShadowProgram,
        batch: (&mut BTreeMap<String, u32>, &mut u32),
    ) {
        let (batch_reveals, batch_unnamed_lib) = batch;
        let opp = 1 - self.own_seat;
        match ev.kind.as_str() {
            "draw" => self.apply_draw(ev, opp, lookup, prog),
            "zone_move" => self.apply_zone_move(ev, lookup, prog, batch_unnamed_lib),
            "card_revealed" => {
                let ow = seat_opt(ev.owner_seat.as_deref(), opp);
                if ow == opp
                    && ev.zone.as_deref() == Some("hand")
                    && let Some(c) = &ev.card
                {
                    self.note_opp_card(&c.card_name, lookup, prog);
                    *batch_reveals.entry(c.card_name.clone()).or_default() += 1;
                }
            }
            "library_shuffled" => {
                let ow = seat_opt(ev.owner_seat.as_deref(), opp);
                self.hist_lib_top[ow].clear();
                self.hist_lib_bottom[ow].clear();
            }
            "library_rearranged" => {
                let ow = seat_opt(ev.owner_seat.as_deref(), opp);
                let top = ev.top_count.unwrap_or(0) as usize;
                let bot = ev.bottom_count.unwrap_or(0) as usize;
                apply_rearranged(
                    &mut self.hist_lib_top[ow],
                    &mut self.hist_lib_bottom[ow],
                    top,
                    bot,
                );
            }
            "looked_at" => self.apply_looked_at(ev, opp, lookup, prog),
            _ => {}
        }
    }

    fn apply_draw(
        &mut self,
        ev: &HistEvent,
        opp: usize,
        lookup: &impl Fn(&str) -> Option<u16>,
        prog: &ShadowProgram,
    ) {
        let s = seat_opt(ev.seat.as_deref(), self.own_seat);
        if let Some(nm) = pop_lib_pos(&mut self.hist_lib_top[s], 0)
            && s != self.own_seat
        {
            self.hist_hand[s].push(nm);
        }
        if let Some(c) = &ev.card
            && s == opp
        {
            self.note_opp_card(&c.card_name, lookup, prog);
        }
    }

    fn apply_looked_at(
        &mut self,
        ev: &HistEvent,
        opp: usize,
        lookup: &impl Fn(&str) -> Option<u16>,
        prog: &ShadowProgram,
    ) {
        let ow = seat_opt(ev.owner_seat.as_deref(), self.own_seat);
        for entry in &ev.cards {
            let Some(c) = &entry.card else { continue };
            if ow == opp {
                self.note_opp_card(&c.card_name, lookup, prog);
            }
            if let Some(p) = entry.position_from_top {
                self.hist_lib_top[ow].insert(p as usize, c.card_name.clone());
            } else if let Some(b) = entry.position_from_bottom {
                self.hist_lib_bottom[ow].insert(b as usize, c.card_name.clone());
            }
        }
    }

    fn apply_zone_move(
        &mut self,
        ev: &HistEvent,
        lookup: &impl Fn(&str) -> Option<u16>,
        prog: &ShadowProgram,
        batch_unnamed_lib: &mut u32,
    ) {
        let opp = 1 - self.own_seat;
        let ow = seat_opt(ev.owner_seat.as_deref(), opp);
        let from_z = ev.from.as_ref().map_or("", |z| z.zone.as_str());
        let to_z = ev.to.as_ref().map_or("", |z| z.zone.as_str());
        if ow == opp
            && let Some(c) = &ev.card
        {
            self.note_opp_card(&c.card_name, lookup, prog);
        }
        if from_z == "library" {
            self.apply_lib_exit(ev, ow, to_z, opp, batch_unnamed_lib);
        }
        if to_z == "library" {
            self.apply_lib_enter(ev, ow);
        }
        if ow == opp {
            self.apply_opp_hand_move(ev, ow, from_z, to_z);
        }
    }

    fn apply_lib_exit(
        &mut self,
        ev: &HistEvent,
        ow: usize,
        to_z: &str,
        opp: usize,
        batch_unnamed_lib: &mut u32,
    ) {
        let removed = if let Some(pos) = ev.from.as_ref().and_then(|z| z.position_from_top) {
            pop_lib_pos(&mut self.hist_lib_top[ow], pos as usize)
        } else if let Some(b) = ev.from.as_ref().and_then(|z| z.position_from_bottom) {
            pop_lib_pos(&mut self.hist_lib_bottom[ow], b as usize)
        } else {
            self.hist_lib_top[ow].clear();
            self.hist_lib_bottom[ow].clear();
            None
        };
        if to_z == "hand" && ow == opp {
            if let Some(nm) = removed.or_else(|| ev.card.as_ref().map(|c| c.card_name.clone())) {
                self.hist_hand[ow].push(nm);
            } else {
                *batch_unnamed_lib = batch_unnamed_lib.saturating_add(1);
            }
        }
    }

    fn apply_lib_enter(&mut self, ev: &HistEvent, ow: usize) {
        let nm = ev.card.as_ref().map(|c| c.card_name.clone());
        if let Some(pos) = ev.to.as_ref().and_then(|z| z.position_from_top) {
            insert_lib_pos(&mut self.hist_lib_top[ow], pos as usize, nm);
        } else if let Some(b) = ev.to.as_ref().and_then(|z| z.position_from_bottom) {
            insert_lib_pos(&mut self.hist_lib_bottom[ow], b as usize, nm);
        } else {
            self.hist_lib_top[ow].clear();
            self.hist_lib_bottom[ow].clear();
        }
    }

    fn apply_opp_hand_move(&mut self, ev: &HistEvent, ow: usize, from_z: &str, to_z: &str) {
        if to_z == "hand"
            && is_public_zone(from_z)
            && let Some(c) = &ev.card
        {
            self.hist_hand[ow].push(c.card_name.clone());
        }
        if from_z != "hand" || to_z == "hand" {
            return;
        }
        if is_public_zone(to_z) {
            if let Some(c) = &ev.card
                && let Some(i) = self.hist_hand[ow].iter().position(|n| n == &c.card_name)
            {
                self.hist_hand[ow].remove(i);
            }
        } else {
            drop_one_per_distinct_name(&mut self.hist_hand[ow]);
        }
    }

    fn reconcile_batch_reveals(
        &mut self,
        opp: usize,
        batch_reveals: &BTreeMap<String, u32>,
        mut unnamed_lib_budget: u32,
    ) {
        if batch_reveals.is_empty() {
            return;
        }
        let mut have: BTreeMap<&str, u32> = BTreeMap::new();
        for n in &self.hist_hand[opp] {
            *have.entry(n.as_str()).or_default() += 1;
        }
        let mut to_add = Vec::new();
        for (nm, &cnt) in batch_reveals {
            let cur = have.get(nm.as_str()).copied().unwrap_or(0);
            let add = if unnamed_lib_budget > 0 {
                let from_tutor = cnt.min(unnamed_lib_budget);
                unnamed_lib_budget -= from_tutor;
                let extra = cnt.saturating_sub(from_tutor).saturating_sub(cur);
                from_tutor + extra
            } else {
                cnt.saturating_sub(cur)
            };
            for _ in 0..add {
                to_add.push(nm.clone());
            }
        }
        self.hist_hand[opp].extend(to_add);
    }

    fn note_opp_card(
        &mut self,
        name: &str,
        lookup: &impl Fn(&str) -> Option<u16>,
        prog: &ShadowProgram,
    ) -> Option<u16> {
        let cid = lookup(name)?;
        let e = self.opp_ever_seen_max.entry(cid).or_default();
        *e = (*e).max(1);
        if is_land_card(prog, cid) {
            self.opp_seen_lands.insert(cid);
        }
        Some(cid)
    }

    fn record_visible_opponent(
        &mut self,
        obs: &Observation,
        opp: usize,
        lookup: &impl Fn(&str) -> Option<u16>,
        prog: &ShadowProgram,
    ) {
        let mut cur: BTreeMap<u16, u32> = BTreeMap::new();
        for p in &obs.players {
            let pseat = seat_of(&p.seat, 0);
            let objs = p
                .battlefield
                .iter()
                .map(|b| &b.obj)
                .chain(&p.graveyard)
                .chain(&p.exile);
            for rec in objs {
                if !rec.is_token
                    && seat_of(&rec.owner_seat, pseat) == opp
                    && let Some(nm) = rec.card_name.as_deref()
                {
                    bump_seen(
                        nm,
                        has_type(&rec.types, "land"),
                        lookup,
                        prog,
                        (&mut cur, &mut self.opp_seen_lands),
                    );
                }
            }
        }
        for st in &obs.stack {
            if st.stack_kind == "spell"
                && !st.copy
                && seat_of(&st.owner_seat, seat_of(&st.controller_seat, 0)) == opp
                && let Some(nm) = st.card_name.as_deref()
            {
                bump_seen(
                    nm,
                    false,
                    lookup,
                    prog,
                    (&mut cur, &mut self.opp_seen_lands),
                );
            }
        }
        for k in &obs.known {
            if seat_of(&k.owner_seat, 0) == opp {
                bump_seen(
                    &k.card_name,
                    false,
                    lookup,
                    prog,
                    (&mut cur, &mut self.opp_seen_lands),
                );
            }
        }
        for (cid, n) in cur {
            let e = self.opp_ever_seen_max.entry(cid).or_default();
            *e = (*e).max(n);
        }
    }

    /// Infers a deterministic opponent decklist when `start.opponent_deck` is absent.
    pub fn infer_opp_deck(&self, seed: u64) -> Option<Vec<(u16, u32)>> {
        if !self.catalog_decks.is_empty() {
            return Some(sample_catalog_posterior(
                &self.catalog_decks,
                &self.opp_ever_seen_max,
                seed,
            ));
        }
        if self.opp_ever_seen_max.is_empty() {
            return None;
        }
        Some(empirical_opp_deck(
            &self.opp_ever_seen_max,
            &self.opp_seen_lands,
        ))
    }
}

fn bump_seen(
    nm: &str,
    is_land_rec: bool,
    lookup: &impl Fn(&str) -> Option<u16>,
    prog: &ShadowProgram,
    (cur, lands): (&mut BTreeMap<u16, u32>, &mut BTreeSet<u16>),
) {
    if let Some(cid) = lookup(nm) {
        *cur.entry(cid).or_default() += 1;
        if is_land_rec || is_land_card(prog, cid) {
            lands.insert(cid);
        }
    }
}

fn score_catalog_deck(
    deck: &[(u16, u32)],
    seen: &BTreeMap<u16, u32>,
    total_seen: u32,
) -> (u32, i64) {
    let map: BTreeMap<u16, u32> = deck.iter().copied().collect();
    let n_tot: u32 = deck.iter().map(|&(_, c)| c).sum();
    let (mut missing, mut score) = (0u32, 0i64);
    for (&cid, &k) in seen {
        let have = map.get(&cid).copied().unwrap_or(0);
        if have < k {
            missing += k - have;
            score += log2_comb_milli(have, have);
        } else {
            score += log2_comb_milli(have, k);
        }
    }
    if missing == 0 {
        score -= log2_comb_milli(n_tot, total_seen.min(n_tot));
    } else {
        score -= 8000 * i64::from(missing);
    }
    (missing, score)
}

fn sample_catalog_posterior(
    catalog: &[Vec<(u16, u32)>],
    seen: &BTreeMap<u16, u32>,
    seed: u64,
) -> Vec<(u16, u32)> {
    let total_seen: u32 = seen.values().copied().sum();
    let scored: Vec<(usize, u32, i64)> = catalog
        .iter()
        .enumerate()
        .map(|(idx, deck)| {
            let (m, s) = score_catalog_deck(deck, seen, total_seen);
            (idx, m, s)
        })
        .collect();
    let any_exact = scored.iter().any(|&(_, m, _)| m == 0);
    let best = scored
        .iter()
        .filter(|&&(_, m, _)| !any_exact || m == 0)
        .map(|&(_, _, s)| s)
        .max()
        .unwrap_or(0);
    let (mut weights, mut sum_w) = (Vec::new(), 0u64);
    for &(idx, m, sc) in &scored {
        if any_exact && m > 0 {
            continue;
        }
        let delta = sc - best;
        if delta > -12_000 {
            let w = pow2_milli(12_000 + delta).max(1);
            sum_w = sum_w.saturating_add(w);
            weights.push((idx, w));
        }
    }
    if sum_w == 0 {
        return catalog[0].clone();
    }
    let mut r = splitmix64(seed ^ 0x243f_6a88_85a3_08d3) % sum_w;
    for (idx, w) in weights {
        if r < w {
            return catalog[idx].clone();
        }
        r -= w;
    }
    catalog[0].clone()
}

fn empirical_opp_deck(seen: &BTreeMap<u16, u32>, lands: &BTreeSet<u16>) -> Vec<(u16, u32)> {
    let mut out: BTreeMap<u16, u32> = BTreeMap::new();
    let mut seen_lands_total = 0u32;
    for (&cid, &cnt) in seen {
        if lands.contains(&cid) {
            seen_lands_total += cnt;
            out.insert(cid, cnt);
        } else {
            out.insert(cid, cnt.max(4));
        }
    }
    if !lands.is_empty() && seen_lands_total < 20 {
        let extra = 20 - seen_lands_total;
        let k = lands.len() as u32;
        for (i, &lid) in lands.iter().enumerate() {
            let add = extra / k + u32::from((i as u32) < (extra % k));
            *out.entry(lid).or_default() += add;
        }
    }
    out.into_iter().collect()
}

/// Parses a SpellBench v2 deck catalog JSON file (`{"catalog":[...]}` or `[...]`).
pub fn parse_deck_catalog_json(bytes: &[u8]) -> Result<Vec<Deck>, String> {
    let v = parse(bytes).map_err(|e| format!("bad deck catalog JSON: {e:?}"))?;
    let arr = v
        .get("catalog")
        .and_then(Value::arr)
        .or_else(|| v.arr())
        .ok_or("deck catalog JSON missing array")?;
    let mut decks = Vec::with_capacity(arr.len());
    for item in arr {
        let name = item
            .get("name")
            .or_else(|| item.get("catalog_id"))
            .and_then(Value::str)
            .unwrap_or("")
            .to_owned();
        let deck_id = item
            .get("deck_id")
            .or_else(|| item.get("catalog_id"))
            .and_then(Value::str)
            .unwrap_or(&name)
            .to_owned();
        let Some(entries) = item.get("decklist").and_then(Value::arr) else {
            continue;
        };
        let decklist: Vec<DeckEntry> = entries
            .iter()
            .filter_map(|e| {
                let nm = e.get("name").and_then(Value::str)?.to_owned();
                let cnt = u32::try_from(e.get("count").and_then(Value::uint)?).ok()?;
                Some(DeckEntry {
                    name: nm,
                    count: cnt,
                })
            })
            .collect();
        if !decklist.is_empty() {
            decks.push(Deck {
                deck_id,
                name,
                decklist,
            });
        }
    }
    Ok(decks)
}

fn log2_fact_milli(n: u32) -> i64 {
    let lim = (n as usize).min(LOG2_MILLI.len() - 1);
    LOG2_MILLI[1..=lim].iter().copied().sum()
}

fn log2_comb_milli(n: u32, k: u32) -> i64 {
    if k == 0 || k >= n {
        return 0;
    }
    log2_fact_milli(n) - log2_fact_milli(k) - log2_fact_milli(n - k)
}

fn pow2_milli(milli: i64) -> u64 {
    if milli <= 0 {
        return 1;
    }
    let whole = (milli / 1000).min(20) as u32;
    let frac = (milli % 1000) as u64;
    let seg = ((frac * 8) / 1000).min(7) as usize;
    let rem = (frac * 8) % 1000;
    let lo = POW2_EIGHTH[seg];
    let hi = POW2_EIGHTH[seg + 1];
    let interp = lo + ((hi - lo) * rem) / 1000;
    (interp << whole) >> 10
}

fn pop_lib_pos(map: &mut BTreeMap<usize, String>, pos: usize) -> Option<String> {
    let removed = map.remove(&pos);
    let old = core::mem::take(map);
    for (k, v) in old {
        map.insert(if k > pos { k - 1 } else { k }, v);
    }
    removed
}

fn insert_lib_pos(map: &mut BTreeMap<usize, String>, pos: usize, name: Option<String>) {
    let old = core::mem::take(map);
    for (k, v) in old {
        map.insert(if k >= pos { k + 1 } else { k }, v);
    }
    if let Some(nm) = name {
        map.insert(pos, nm);
    }
}

fn apply_rearranged(
    top_map: &mut BTreeMap<usize, String>,
    bot_map: &mut BTreeMap<usize, String>,
    top: usize,
    bot: usize,
) {
    let prefix = top + bot;
    let old_top = core::mem::take(top_map);
    let single_known = (prefix == 1).then(|| old_top.get(&0).cloned()).flatten();
    for (pos, nm) in old_top {
        if pos >= prefix {
            top_map.insert(pos - bot, nm);
        }
    }
    if bot > 0 {
        let old_bot = core::mem::take(bot_map);
        for (b, nm) in old_bot {
            bot_map.insert(b + bot, nm);
        }
    }
    if let Some(nm) = single_known {
        if bot == 1 {
            bot_map.insert(0, nm);
        } else {
            top_map.insert(0, nm);
        }
    }
}

fn drop_one_per_distinct_name(hand: &mut Vec<String>) {
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut kept = Vec::new();
    for nm in hand.drain(..).rev() {
        if seen.contains(&nm) {
            kept.push(nm);
        } else {
            seen.insert(nm);
        }
    }
    kept.reverse();
    *hand = kept;
}

fn is_public_zone(z: &str) -> bool {
    matches!(
        z,
        "battlefield" | "graveyard" | "stack" | "exile" | "command"
    )
}

pub(crate) fn fold_turn_history_events(
    t: &mut TurnTallies,
    events: &[HistEvent],
    lookup: &impl Fn(&str) -> Option<u16>,
    prog: &ShadowProgram,
) {
    let bump = |x: &mut u16| *x = x.saturating_add(1);
    for ev in events {
        let cid = ev.card.as_ref().and_then(|c| lookup(&c.card_name));
        match ev.kind.as_str() {
            "turn_began" => *t = TurnTallies::default(),
            "draw" => {
                if let Some(s) = ev.seat.as_deref().map(|x| seat_of(x, 0)) {
                    bump(&mut t.draws[s]);
                }
            }
            "token_created" => {
                let ctl = seat_opt(
                    ev.controller_seat.as_deref().or(ev.owner_seat.as_deref()),
                    0,
                );
                if cid.is_none_or(|c| !is_land_card(prog, c)) {
                    bump(&mut t.nonland_entered[ctl]);
                }
            }
            "zone_move" => {
                let ow = seat_opt(ev.owner_seat.as_deref(), 0);
                let from = ev.from.as_ref().map_or("", |z| z.zone.as_str());
                let to = ev.to.as_ref().map_or("", |z| z.zone.as_str());
                if to == "stack" && from != "stack" {
                    bump(&mut t.casts[ow]);
                }
                if from == "battlefield"
                    && to == "graveyard"
                    && cid.is_some_and(|c| prog.face(c, 0).types & ty::CREATURE != 0)
                {
                    bump(&mut t.creatures_died[ow]);
                }
                if to == "battlefield"
                    && from != "battlefield"
                    && cid.is_some_and(|c| !is_land_card(prog, c))
                {
                    bump(&mut t.nonland_entered[ow]);
                }
            }
            _ => {}
        }
    }
}

fn is_land_card(prog: &ShadowProgram, cid: u16) -> bool {
    prog.face(cid, 0).types & ty::LAND != 0
}

fn has_type(types: &[String], want: &str) -> bool {
    types.iter().any(|t| t.eq_ignore_ascii_case(want))
}

pub(crate) fn seat_of(s: &str, fb: usize) -> usize {
    match s {
        "p0" => 0,
        "p1" => 1,
        _ => fb,
    }
}

fn seat_opt(s: Option<&str>, fb: usize) -> usize {
    s.map_or(fb, |x| seat_of(x, fb))
}

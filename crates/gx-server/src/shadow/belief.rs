//! `gx-server::shadow::belief`: per-game `x_public_history_v1` Spec 6.7
//! public-history tracker for hidden-zone redeal conditioning.
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use std::collections::{BTreeMap, BTreeSet};

use crate::sbagent::msg::{Choose, HistEvent};

/// Per-game public-information belief tracker stored inside [`crate::shadow::ShadowSession`].
#[derive(Clone, Debug, Default)]
pub struct BeliefState {
    own_seat: usize,
    last_seat_step: Option<u64>,
    pending_history_events: u64,
    hist_hand: [Vec<String>; 2],
    hist_lib_top: [BTreeMap<usize, String>; 2],
    hist_lib_bottom: [BTreeMap<usize, String>; 2],
}

impl BeliefState {
    pub fn new(own_seat: u8) -> Self {
        Self {
            own_seat: usize::from(own_seat),
            ..Self::default()
        }
    }

    pub fn take_new_history_events(&mut self) -> u64 {
        core::mem::take(&mut self.pending_history_events)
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

    /// Absorbs `req.decision.public_history` once per `seat_step`.
    pub fn observe(&mut self, req: &Choose) {
        let step = req.decision.seat_step;
        if self.last_seat_step == Some(step) {
            return;
        }
        self.last_seat_step = Some(step);

        let opp = 1 - self.own_seat;
        let events = &req.decision.public_history;
        self.pending_history_events += events.len() as u64;

        let mut batch_reveals: BTreeMap<String, u32> = BTreeMap::new();
        let mut batch_unnamed_lib_to_hand = 0u32;
        for ev in events {
            self.apply_event(ev, (&mut batch_reveals, &mut batch_unnamed_lib_to_hand));
        }
        self.reconcile_batch_reveals(opp, &batch_reveals, batch_unnamed_lib_to_hand);
    }

    fn apply_event(&mut self, ev: &HistEvent, batch: (&mut BTreeMap<String, u32>, &mut u32)) {
        let (batch_reveals, batch_unnamed_lib) = batch;
        let opp = 1 - self.own_seat;
        match ev.kind.as_str() {
            "draw" => self.apply_draw(ev),
            "zone_move" => self.apply_zone_move(ev, batch_unnamed_lib),
            "card_revealed" => {
                let ow = seat_opt(ev.owner_seat.as_deref(), opp);
                if ow == opp
                    && ev.zone.as_deref() == Some("hand")
                    && let Some(c) = &ev.card
                {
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
            "looked_at" => self.apply_looked_at(ev),
            _ => {}
        }
    }

    fn apply_draw(&mut self, ev: &HistEvent) {
        let s = seat_opt(ev.seat.as_deref(), self.own_seat);
        if let Some(nm) = pop_lib_pos(&mut self.hist_lib_top[s], 0)
            && s != self.own_seat
        {
            self.hist_hand[s].push(nm);
        }
    }

    fn apply_looked_at(&mut self, ev: &HistEvent) {
        let ow = seat_opt(ev.owner_seat.as_deref(), self.own_seat);
        for entry in &ev.cards {
            let Some(c) = &entry.card else { continue };
            if let Some(p) = entry.position_from_top {
                self.hist_lib_top[ow].insert(p as usize, c.card_name.clone());
            } else if let Some(b) = entry.position_from_bottom {
                self.hist_lib_bottom[ow].insert(b as usize, c.card_name.clone());
            }
        }
    }

    fn apply_zone_move(&mut self, ev: &HistEvent, batch_unnamed_lib: &mut u32) {
        let opp = 1 - self.own_seat;
        let ow = seat_opt(ev.owner_seat.as_deref(), opp);
        let from_z = ev.from.as_ref().map_or("", |z| z.zone.as_str());
        let to_z = ev.to.as_ref().map_or("", |z| z.zone.as_str());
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

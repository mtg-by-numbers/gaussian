//! `gx-server::shadow::redeal`: legacy uniform and belief-conditioned
//! hidden-zone redeal planners (exact positional library placement and
//! unpinned searching scatter).
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use std::collections::BTreeMap;

use crate::sbagent::msg::{Observation, Player};
use crate::shadow::belief::seat_of;
use crate::shadow::prog::{ShadowSession, splitmix64};

type CardEntry<'a> = (u16, Option<&'a str>);

/// Per-stage belief activation counters folded into [`crate::shadow::ShadowStats`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BeliefStageStats {
    pub active: bool,
    pub known_hand_cards: u32,
    pub known_top_cards: u32,
    pub known_bottom_cards: u32,
    pub deck_inferred: bool,
}

#[derive(Default)]
struct KnownAcc<'a> {
    hand: Vec<CardEntry<'a>>,
    pinned_lib: BTreeMap<usize, CardEntry<'a>>,
    unpinned_lib: Vec<CardEntry<'a>>,
}

/// Planned hidden-zone contents for one seat after redeal conditioning.
#[derive(Clone, Debug, Default)]
pub struct SeatRedealPlan<'a> {
    pub hand: Vec<CardEntry<'a>>,
    pub library: Vec<CardEntry<'a>>,
}

/// Legacy uniform hidden-zone redeal (bit-identical baseline when `belief_redeal == false`).
pub fn plan_legacy_redeal<'a>(
    sess: &ShadowSession,
    obs: &'a Observation,
    p: &Player,
    vis: &BTreeMap<u16, u32>,
    (s, viewer, seed): (usize, usize, u64),
) -> SeatRedealPlan<'a> {
    let deck = if s == usize::from(sess.own_seat) {
        &sess.own_deck_counts
    } else {
        &sess.opp_deck_counts
    };
    let mut rem: BTreeMap<u16, u32> = deck.iter().copied().collect();
    for (&c, &u) in vis {
        if let Some(v) = rem.get_mut(&c) {
            *v = v.saturating_sub(u);
        }
    }
    let (mut kh, mut kl) = (Vec::new(), Vec::new());
    for k in obs.known.iter().filter(|k| seat_of(&k.owner_seat, 0) == s) {
        let cid = sess
            .lookup_card(&k.card_name, false)
            .unwrap_or(sess.unknown_card);
        dec_rem(&mut rem, cid);
        if k.zone == "hand" {
            kh.push((cid, k.object_id.as_deref()));
        } else if k.zone == "library" {
            kl.push((cid, k.object_id.as_deref()));
        }
    }
    let mut pool: Vec<u16> = rem
        .into_iter()
        .flat_map(|(c, n)| core::iter::repeat_n(c, n as usize))
        .collect();
    let mut rng = seed ^ (s as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    shuffle(&mut pool, &mut rng);
    let mut it = pool.into_iter();
    let fb = sess.unknown_card;
    let mut hand = Vec::new();
    if s != viewer && p.hand.is_empty() {
        let need = p.hand_count as usize;
        hand.extend(kh.into_iter().take(need));
        while hand.len() < need {
            hand.push((it.next().unwrap_or(fb), None));
        }
    }
    let lib_need = p.library_count as usize;
    let mut library: Vec<CardEntry<'a>> = kl.into_iter().take(lib_need).collect();
    while library.len() < lib_need {
        library.push((it.next().unwrap_or(fb), None));
    }
    SeatRedealPlan { hand, library }
}

/// Plans belief-conditioned hand and positional library cards for seat `s`.
pub fn plan_seat_redeal<'a>(
    sess: &ShadowSession,
    obs: &'a Observation,
    p: &Player,
    vis: &BTreeMap<u16, u32>,
    (s, viewer, seed): (usize, usize, u64),
    stats: &mut BeliefStageStats,
) -> SeatRedealPlan<'a> {
    stats.active = true;
    let base_deck: Vec<(u16, u32)> = if s == usize::from(sess.own_seat) {
        sess.own_deck_counts.clone()
    } else if !sess.opp_deck_counts.is_empty() {
        sess.opp_deck_counts.clone()
    } else if let Some(inferred) = sess.belief.infer_opp_deck(seed) {
        stats.deck_inferred = true;
        inferred
    } else {
        Vec::new()
    };
    let mut rem: BTreeMap<u16, u32> = base_deck.into_iter().collect();
    for (&c, &u) in vis {
        if let Some(v) = rem.get_mut(&c) {
            *v = v.saturating_sub(u);
        }
    }

    let hand_need = if s != viewer && p.hand.is_empty() {
        p.hand_count as usize
    } else {
        0
    };
    let lib_need = p.library_count as usize;
    let mut acc = KnownAcc::default();

    collect_obs_known(
        sess,
        obs,
        (s, viewer, hand_need, lib_need),
        &mut rem,
        &mut acc,
    );
    if !sess.engine_known_cards {
        merge_history_known(sess, (s, viewer, hand_need, lib_need), &mut rem, &mut acc);
    }

    if s != viewer {
        stats.known_hand_cards = stats.known_hand_cards.saturating_add(acc.hand.len() as u32);
    }
    for &idx in acc.pinned_lib.keys() {
        if idx < 4 {
            stats.known_top_cards = stats.known_top_cards.saturating_add(1);
        } else {
            stats.known_bottom_cards = stats.known_bottom_cards.saturating_add(1);
        }
    }

    let mut pool: Vec<u16> = rem
        .into_iter()
        .flat_map(|(c, n)| core::iter::repeat_n(c, n as usize))
        .collect();
    let mut rng = seed ^ (s as u64).wrapping_mul(0x517c_c1b7_2722_0a95);

    let hand = build_hand_plan(sess.unknown_card, hand_need, acc.hand, &mut pool, &mut rng);
    shuffle(&mut pool, &mut rng);
    let library = build_library_plan(
        sess.unknown_card,
        lib_need,
        acc.pinned_lib,
        acc.unpinned_lib,
        pool,
        &mut rng,
    );
    SeatRedealPlan { hand, library }
}

fn collect_obs_known<'a>(
    sess: &ShadowSession,
    obs: &'a Observation,
    (s, viewer, hand_need, lib_need): (usize, usize, usize, usize),
    rem: &mut BTreeMap<u16, u32>,
    acc: &mut KnownAcc<'a>,
) {
    for k in obs.known.iter().filter(|k| seat_of(&k.owner_seat, 0) == s) {
        let cid = sess
            .lookup_card(&k.card_name, false)
            .unwrap_or(sess.unknown_card);
        if k.zone == "hand" {
            if s != viewer && acc.hand.len() < hand_need {
                dec_rem(rem, cid);
                acc.hand.push((cid, k.object_id.as_deref()));
            }
        } else if k.zone == "library" {
            let pos = resolve_lib_pos(k.position_from_top, k.position_from_bottom, lib_need);
            if let Some(idx) = pos {
                acc.pinned_lib.entry(idx).or_insert_with(|| {
                    dec_rem(rem, cid);
                    (cid, k.object_id.as_deref())
                });
            } else if acc.unpinned_lib.len() + acc.pinned_lib.len() < lib_need {
                dec_rem(rem, cid);
                acc.unpinned_lib.push((cid, k.object_id.as_deref()));
            }
        }
    }
}

fn merge_history_known(
    sess: &ShadowSession,
    (s, viewer, hand_need, lib_need): (usize, usize, usize, usize),
    rem: &mut BTreeMap<u16, u32>,
    acc: &mut KnownAcc<'_>,
) {
    let has_deck = !rem.is_empty();
    if s != viewer {
        merge_history_hand(sess, (s, hand_need, has_deck), rem, &mut acc.hand);
    }
    for (&pos, nm) in sess.belief.hist_lib_top(s) {
        if pos < lib_need
            && !acc.pinned_lib.contains_key(&pos)
            && let Some(cid) = sess.lookup_card(nm, false)
            && (!has_deck || rem.get(&cid).copied().unwrap_or(0) > 0)
        {
            dec_rem(rem, cid);
            acc.pinned_lib.insert(pos, (cid, None));
        }
    }
    for (&b, nm) in sess.belief.hist_lib_bottom(s) {
        if let Some(pos) = lib_need.checked_sub(1 + b)
            && !acc.pinned_lib.contains_key(&pos)
            && let Some(cid) = sess.lookup_card(nm, false)
            && (!has_deck || rem.get(&cid).copied().unwrap_or(0) > 0)
        {
            dec_rem(rem, cid);
            acc.pinned_lib.insert(pos, (cid, None));
        }
    }
}

fn merge_history_hand(
    sess: &ShadowSession,
    (s, hand_need, has_deck): (usize, usize, bool),
    rem: &mut BTreeMap<u16, u32>,
    kh: &mut Vec<CardEntry<'_>>,
) {
    let mut cur_hand: BTreeMap<u16, u32> = BTreeMap::new();
    for &(cid, _) in kh.iter() {
        *cur_hand.entry(cid).or_default() += 1;
    }
    let mut hist_counts: BTreeMap<u16, u32> = BTreeMap::new();
    for nm in sess.belief.hist_hand(s) {
        if let Some(cid) = sess.lookup_card(nm, false) {
            *hist_counts.entry(cid).or_default() += 1;
        }
    }
    for (cid, hcnt) in hist_counts {
        let already = cur_hand.get(&cid).copied().unwrap_or(0);
        let mut want = hcnt.saturating_sub(already);
        if has_deck {
            want = want.min(rem.get(&cid).copied().unwrap_or(0));
        }
        for _ in 0..want {
            if kh.len() >= hand_need {
                break;
            }
            dec_rem(rem, cid);
            kh.push((cid, None));
        }
    }
}

fn build_hand_plan<'a>(
    fb: u16,
    hand_need: usize,
    mut kh: Vec<CardEntry<'a>>,
    pool: &mut Vec<u16>,
    rng: &mut u64,
) -> Vec<CardEntry<'a>> {
    if hand_need == 0 {
        return Vec::new();
    }
    kh.truncate(hand_need);
    let unk = hand_need.saturating_sub(kh.len());
    if unk == 0 {
        return kh;
    }
    shuffle(pool, rng);
    let take = unk.min(pool.len());
    for cid in pool.drain(..take) {
        kh.push((cid, None));
    }
    while kh.len() < hand_need {
        kh.push((fb, None));
    }
    kh
}

fn build_library_plan<'a>(
    fb: u16,
    lib_need: usize,
    pinned_lib: BTreeMap<usize, CardEntry<'a>>,
    unpinned_lib: Vec<CardEntry<'a>>,
    pool: Vec<u16>,
    rng: &mut u64,
) -> Vec<CardEntry<'a>> {
    let mut slots: Vec<Option<CardEntry<'a>>> = vec![None; lib_need];
    for (idx, entry) in pinned_lib {
        if idx < lib_need {
            slots[idx] = Some(entry);
        }
    }
    if !unpinned_lib.is_empty() {
        let mut free: Vec<usize> = slots
            .iter()
            .enumerate()
            .filter_map(|(i, v)| v.is_none().then_some(i))
            .collect();
        shuffle_usize(&mut free, rng);
        for (entry, idx) in unpinned_lib.into_iter().zip(free) {
            slots[idx] = Some(entry);
        }
    }
    let mut it = pool.into_iter();
    slots
        .into_iter()
        .map(|s| s.unwrap_or_else(|| (it.next().unwrap_or(fb), None)))
        .collect()
}

fn resolve_lib_pos(top: Option<u32>, bot: Option<u32>, len: usize) -> Option<usize> {
    if let Some(p) = top {
        let idx = p as usize;
        return (idx < len).then_some(idx);
    }
    if let Some(b) = bot {
        return len.checked_sub(1 + b as usize);
    }
    None
}

fn dec_rem(rem: &mut BTreeMap<u16, u32>, cid: u16) {
    if let Some(v) = rem.get_mut(&cid) {
        *v = v.saturating_sub(1);
    }
}

fn shuffle(v: &mut [u16], rng: &mut u64) {
    for i in (1..v.len()).rev() {
        *rng = splitmix64(*rng);
        v.swap(i, (*rng as usize) % (i + 1));
    }
}

fn shuffle_usize(v: &mut [usize], rng: &mut u64) {
    for i in (1..v.len()).rev() {
        *rng = splitmix64(*rng);
        v.swap(i, (*rng as usize) % (i + 1));
    }
}

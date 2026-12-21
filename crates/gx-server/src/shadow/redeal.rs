//! `gx-server::shadow::redeal`: legacy uniform and belief-conditioned
//! hidden-zone redeal planners (exact positional library placement and
//! unpinned searching scatter).
//! Design: [28-rl-interface-spec.md](../../../../docs/hld/28-rl-interface-spec.md).

use std::collections::{BTreeMap, BTreeSet};

use crate::sbagent::msg::{ObjRec, Observation, Player};
use crate::shadow::belief::seat_of;
use crate::shadow::prog::{ShadowSession, splitmix64};

type CardEntry<'a> = (u16, Option<&'a str>);

#[derive(Default)]
struct ExplicitHand<'a> {
    ids: BTreeSet<&'a str>,
    counts: BTreeMap<u16, u32>,
    named_total: u32,
}

fn explicit_hand<'a>(sess: &ShadowSession, hand: &'a [ObjRec]) -> ExplicitHand<'a> {
    let mut out = ExplicitHand::default();
    for rec in hand {
        if !rec.object_id.is_empty() {
            out.ids.insert(rec.object_id.as_str());
        }
        if let Some(nm) = rec.card_name.as_deref().filter(|s| !s.is_empty()) {
            let cid = sess.lookup_card(nm, false).unwrap_or(sess.unknown_card);
            *out.counts.entry(cid).or_default() += 1;
            out.named_total += 1;
        }
    }
    out
}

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

/// One planned hidden-zone card ready for [`crate::shadow::stage`] materialization.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlannedCard<'a> {
    pub card: u16,
    pub object_id: Option<&'a str>,
    pub known_to_viewer: bool,
}

impl PlannedCard<'_> {
    const fn hidden(card: u16) -> Self {
        Self {
            card,
            object_id: None,
            known_to_viewer: false,
        }
    }
}

/// Planned hidden-zone contents for one seat after redeal conditioning.
#[derive(Clone, Debug, Default)]
pub struct SeatRedealPlan<'a> {
    pub hand: Vec<PlannedCard<'a>>,
    pub library: Vec<PlannedCard<'a>>,
    pub spare_pool: Vec<u16>,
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
    let exp = explicit_hand(sess, &p.hand);
    let mut unmatched_exp = exp.counts.clone();
    let lib_need = p.library_count as usize;
    let (mut kh, mut kl) = (Vec::new(), Vec::new());
    for k in obs.known.iter().filter(|k| seat_of(&k.owner_seat, 0) == s) {
        let cid = sess
            .lookup_card(&k.card_name, false)
            .unwrap_or(sess.unknown_card);
        if k.zone == "hand" {
            if skip_explicit_hand(&exp.ids, &mut unmatched_exp, cid, k.object_id.as_deref()) {
                continue;
            }
            dec_rem(&mut rem, cid);
            kh.push(PlannedCard {
                card: cid,
                object_id: k.object_id.as_deref(),
                known_to_viewer: true,
            });
        } else if k.zone == "library" {
            dec_rem(&mut rem, cid);
            let at = kl.len();
            kl.push(PlannedCard {
                card: cid,
                object_id: k.object_id.as_deref(),
                known_to_viewer: resolve_lib_pos(
                    k.position_from_top,
                    k.position_from_bottom,
                    lib_need,
                ) == Some(at),
            });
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
    if s != viewer {
        let need = (p.hand_count as usize).saturating_sub(p.hand.len());
        hand.extend(kh.into_iter().take(need));
        while hand.len() < need {
            hand.push(PlannedCard::hidden(it.next().unwrap_or(fb)));
        }
    }
    let mut library: Vec<PlannedCard<'a>> = kl.into_iter().take(lib_need).collect();
    while library.len() < lib_need {
        library.push(PlannedCard::hidden(it.next().unwrap_or(fb)));
    }
    SeatRedealPlan {
        hand,
        library,
        spare_pool: it.collect(),
    }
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

    let exp = explicit_hand(sess, &p.hand);
    let hand_need = if s != viewer {
        (p.hand_count as usize).saturating_sub(p.hand.len())
    } else {
        0
    };
    let lib_need = p.library_count as usize;
    let mut acc = KnownAcc::default();

    collect_obs_known(
        sess,
        obs,
        &exp,
        (s, viewer, hand_need, lib_need),
        &mut rem,
        &mut acc,
    );
    if !sess.engine_known_cards {
        merge_history_known(
            sess,
            &exp.counts,
            (s, viewer, hand_need, lib_need),
            &mut rem,
            &mut acc,
        );
    }

    if s != viewer {
        stats.known_hand_cards = stats
            .known_hand_cards
            .saturating_add(exp.named_total.saturating_add(acc.hand.len() as u32));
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
    let (library, spare_pool) = build_library_plan(
        sess.unknown_card,
        lib_need,
        acc.pinned_lib,
        acc.unpinned_lib,
        pool,
        &mut rng,
    );
    SeatRedealPlan {
        hand,
        library,
        spare_pool,
    }
}

fn skip_explicit_hand(
    ids: &BTreeSet<&str>,
    unmatched: &mut BTreeMap<u16, u32>,
    cid: u16,
    oid: Option<&str>,
) -> bool {
    if oid.is_some_and(|id| !id.is_empty() && ids.contains(id)) {
        dec_rem(unmatched, cid);
        return true;
    }
    if oid.is_none_or(str::is_empty) && unmatched.get(&cid).copied().unwrap_or(0) > 0 {
        dec_rem(unmatched, cid);
        return true;
    }
    false
}

fn collect_obs_known<'a>(
    sess: &ShadowSession,
    obs: &'a Observation,
    exp: &ExplicitHand<'_>,
    (s, viewer, hand_need, lib_need): (usize, usize, usize, usize),
    rem: &mut BTreeMap<u16, u32>,
    acc: &mut KnownAcc<'a>,
) {
    let mut unmatched = exp.counts.clone();
    for k in obs.known.iter().filter(|k| seat_of(&k.owner_seat, 0) == s) {
        let cid = sess
            .lookup_card(&k.card_name, false)
            .unwrap_or(sess.unknown_card);
        if k.zone == "hand" {
            if skip_explicit_hand(&exp.ids, &mut unmatched, cid, k.object_id.as_deref()) {
                continue;
            }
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
    explicit_counts: &BTreeMap<u16, u32>,
    (s, viewer, hand_need, lib_need): (usize, usize, usize, usize),
    rem: &mut BTreeMap<u16, u32>,
    acc: &mut KnownAcc<'_>,
) {
    let has_deck = !rem.is_empty();
    if s != viewer {
        merge_history_hand(
            sess,
            explicit_counts,
            (s, hand_need, has_deck),
            rem,
            &mut acc.hand,
        );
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
    explicit_counts: &BTreeMap<u16, u32>,
    (s, hand_need, has_deck): (usize, usize, bool),
    rem: &mut BTreeMap<u16, u32>,
    kh: &mut Vec<CardEntry<'_>>,
) {
    let mut cur_hand: BTreeMap<u16, u32> = explicit_counts.clone();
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
) -> Vec<PlannedCard<'a>> {
    if hand_need == 0 {
        return Vec::new();
    }
    kh.truncate(hand_need);
    let mut out: Vec<PlannedCard<'a>> = kh
        .into_iter()
        .map(|(card, object_id)| PlannedCard {
            card,
            object_id,
            known_to_viewer: true,
        })
        .collect();
    let unk = hand_need.saturating_sub(out.len());
    if unk == 0 {
        return out;
    }
    shuffle(pool, rng);
    let take = unk.min(pool.len());
    for card in pool.drain(..take) {
        out.push(PlannedCard::hidden(card));
    }
    while out.len() < hand_need {
        out.push(PlannedCard::hidden(fb));
    }
    out
}

fn build_library_plan<'a>(
    fb: u16,
    lib_need: usize,
    pinned_lib: BTreeMap<usize, CardEntry<'a>>,
    unpinned_lib: Vec<CardEntry<'a>>,
    pool: Vec<u16>,
    rng: &mut u64,
) -> (Vec<PlannedCard<'a>>, Vec<u16>) {
    let mut slots: Vec<Option<PlannedCard<'a>>> = vec![None; lib_need];
    for (idx, (card, object_id)) in pinned_lib {
        if idx < lib_need {
            slots[idx] = Some(PlannedCard {
                card,
                object_id,
                known_to_viewer: true,
            });
        }
    }
    if !unpinned_lib.is_empty() {
        let mut free: Vec<usize> = slots
            .iter()
            .enumerate()
            .filter_map(|(i, v)| v.is_none().then_some(i))
            .collect();
        shuffle_usize(&mut free, rng);
        for ((card, object_id), idx) in unpinned_lib.into_iter().zip(free) {
            slots[idx] = Some(PlannedCard {
                card,
                object_id,
                known_to_viewer: false,
            });
        }
    }
    let mut it = pool.into_iter();
    let lib = slots
        .into_iter()
        .map(|s| s.unwrap_or_else(|| PlannedCard::hidden(it.next().unwrap_or(fb))))
        .collect();
    (lib, it.collect())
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

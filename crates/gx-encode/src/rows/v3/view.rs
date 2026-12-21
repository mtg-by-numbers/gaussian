//! Fused live [`SeatView`] -> `rows/3` `u7` feature encoder (zero heap allocation).

use gx_state::store::d01_store_identity_zones::Slot;
use gx_view::chars::kw;
use gx_view::seat_view;

use super::{
    ATTACHMENTS3, EdgesV3, EncodedV3, GAME3_DIM, KeysV3, NO_OBJ, NO_SEAT, OBJ3_DIM, OPT3_DIM,
    OptCtx, OutV3, SEAT3_DIM, SEAT3_LEFT, SEAT3_LIFE, SEATS3, SeatSummary, check_edges_v3,
    check_keys_v3, check_out_v3, clamp7, on, pool_group_3, write_object_ext, write_option_v3,
    write_seat_ext,
};
use crate::encoder::EncodeError;
use crate::facts::{CardFacts, FaceFacts};
use crate::rows::{MAX_OBJECTS, OBJECT, ROWS_2, SEAT};
use crate::view::{Act, Named, Options, Pending, Place, SeatFacts, SeatView};

/// Stack-resident per-object metadata needed only when encoding options.
struct LiveObjCache {
    card: [u16; MAX_OBJECTS as usize],
    known: [bool; MAX_OBJECTS as usize],
    ctrl: [u8; MAX_OBJECTS as usize],
    power: [i16; MAX_OBJECTS as usize],
    tough: [i16; MAX_OBJECTS as usize],
    dt: [bool; MAX_OBJECTS as usize],
}

impl LiveObjCache {
    fn new() -> Self {
        LiveObjCache {
            card: [0; MAX_OBJECTS as usize],
            known: [false; MAX_OBJECTS as usize],
            ctrl: [NO_SEAT; MAX_OBJECTS as usize],
            power: [0; MAX_OBJECTS as usize],
            tough: [0; MAX_OBJECTS as usize],
            dt: [false; MAX_OBJECTS as usize],
        }
    }
}

/// Stack-resident combat and stack-target counts collected from a live [`SeatView`].
struct LiveCounts {
    seat_attackers: [u16; SEATS3],
    seat_targeted: [u16; SEATS3],
    obj_blockers: [u8; MAX_OBJECTS as usize],
    obj_targeted: [u8; MAX_OBJECTS as usize],
    n_targets: usize,
    n_target_seats: usize,
    has_attacks: bool,
    has_blocks: bool,
}

impl LiveCounts {
    fn collect(
        v: &SeatView<'_>,
        seats: usize,
        objs: usize,
        mut edges: Option<&mut EdgesV3<'_>>,
    ) -> Self {
        let mut c = LiveCounts {
            seat_attackers: [0; SEATS3],
            seat_targeted: [0; SEATS3],
            obj_blockers: [0; MAX_OBJECTS as usize],
            obj_targeted: [0; MAX_OBJECTS as usize],
            n_targets: 0,
            n_target_seats: 0,
            has_attacks: false,
            has_blocks: false,
        };
        if let Some(e) = edges.as_deref_mut() {
            e.obj_attached[..objs].fill(NO_OBJ);
            e.obj_blocking[..objs].fill(NO_OBJ);
            e.obj_attack_seat[..objs].fill(NO_SEAT);
        }
        c.collect_attacks(v, seats, objs, edges.as_deref_mut());
        c.collect_blocks(v, objs, edges.as_deref_mut());
        c.collect_targets(v, seats, objs, edges);
        c
    }

    fn collect_attacks(
        &mut self,
        v: &SeatView<'_>,
        seats: usize,
        objs: usize,
        mut edges: Option<&mut EdgesV3<'_>>,
    ) {
        for a in v.attacks() {
            let Named::Seat(r) = a.target else {
                continue;
            };
            let ru = usize::from(r);
            if ru < seats {
                self.seat_attackers[ru] = self.seat_attackers[ru].saturating_add(1);
            }
            if let Some(e) = edges.as_deref_mut()
                && ru < SEATS3
                && usize::from(a.attacker) < objs
            {
                e.obj_attack_seat[usize::from(a.attacker)] = r;
                self.has_attacks = true;
            }
        }
    }

    fn collect_blocks(
        &mut self,
        v: &SeatView<'_>,
        objs: usize,
        mut edges: Option<&mut EdgesV3<'_>>,
    ) {
        for b in v.blocks() {
            let i = usize::from(b.attacker);
            if i < objs {
                self.obj_blockers[i] = self.obj_blockers[i].saturating_add(1);
            }
            if let Some(e) = edges.as_deref_mut() {
                let blk = usize::from(b.blocker);
                if blk < objs && i < objs && e.obj_blocking[blk] == NO_OBJ {
                    e.obj_blocking[blk] = b.attacker;
                    self.has_blocks = true;
                }
            }
        }
    }

    fn collect_targets(
        &mut self,
        v: &SeatView<'_>,
        seats: usize,
        objs: usize,
        mut edges: Option<&mut EdgesV3<'_>>,
    ) {
        for t in v.stack_targets() {
            let src = usize::from(t.source);
            match t.target {
                Named::Object(i) if usize::from(i) < objs => {
                    self.obj_targeted[usize::from(i)] =
                        self.obj_targeted[usize::from(i)].saturating_add(1);
                    if let Some(e) = edges.as_deref_mut()
                        && src < objs
                        && self.n_targets < e.targets.len()
                    {
                        e.targets[self.n_targets] = (t.source, i);
                        self.n_targets += 1;
                    }
                }
                Named::Seat(r) if usize::from(r) < seats => {
                    self.seat_targeted[usize::from(r)] =
                        self.seat_targeted[usize::from(r)].saturating_add(1);
                    if let Some(e) = edges.as_deref_mut()
                        && src < objs
                        && self.n_target_seats < e.target_seats.len()
                    {
                        e.target_seats[self.n_target_seats] = (t.source, r);
                        self.n_target_seats += 1;
                    }
                }
                _ => {}
            }
        }
    }
}

/// Fused live `SeatView` -> `rows/3` `u7` feature encoder.
///
/// Bypasses intermediate `i32` `Obs` materialisation and allocates nothing on
/// the heap. Reads `CardFacts` from `facts`, falling back to `v.facts()` and
/// then `p.and_then(|p| p.facts)`.
pub fn encode_view_v3(
    v: &SeatView<'_>,
    p: Option<&Pending<'_>>,
    facts: Option<&CardFacts>,
    out: &mut OutV3<'_>,
) -> Result<EncodedV3, EncodeError> {
    encode_view_v3_edges(v, p, facts, out, None)
}

/// [`encode_view_v3`] with `facts` alone: `None` encodes no card fact,
/// whatever `v` and `p` carry, as a record encoded without them.
pub fn encode_view_v3_with(
    v: &SeatView<'_>,
    p: Option<&Pending<'_>>,
    facts: Option<&CardFacts>,
    out: &mut OutV3<'_>,
) -> Result<EncodedV3, EncodeError> {
    encode_view_v3_with_edges(v, p, facts, out, None)
}

/// Like [`encode_view_v3`], also populating caller-owned relation edge buffers
/// when `edges` is `Some`. Zero heap allocation.
pub fn encode_view_v3_edges(
    v: &SeatView<'_>,
    p: Option<&Pending<'_>>,
    facts: Option<&CardFacts>,
    out: &mut OutV3<'_>,
    edges: Option<&mut EdgesV3<'_>>,
) -> Result<EncodedV3, EncodeError> {
    let facts = facts
        .or_else(|| v.facts())
        .or_else(|| p.and_then(|p| p.facts));
    encode_view_v3_with_edges(v, p, facts, out, edges)
}

/// Expands `objs` encoded `rows/3` object rows in-place from stride [`OBJ3_DIM`] (72)
/// to [`super::OBJ3_CARDLIB_DIM`] (136), appending each known object's frozen 64D
/// card-library vector from `facts` (or zeros when unknown / absent). Zero allocation.
pub fn expand_objs_cardlib_view(
    v: &SeatView<'_>,
    objs: usize,
    facts: Option<&CardFacts>,
    objs_buf: &mut [u8],
) {
    super::cardlib::expand_objs_cardlib_view_fallback(v, objs, facts, None, objs_buf);
}

/// Writes each listed object's `rows/4` stable card key (`v.facts().key(card)`,
/// `0` when unknown or unkeyed) into `keys[..objs]` with zero heap allocation.
pub fn write_view_card_keys(v: &SeatView<'_>, objs: usize, keys: &mut [i32]) {
    let kf = v.facts();
    v.for_each_v3_slot(objs, |i, _place, sl, known, _, _| {
        if i < keys.len() {
            keys[i] = if known {
                kf.map_or(0, |f| f.key(sl.card))
            } else {
                0
            };
        }
    });
}

/// [`encode_view_v3_edges`] with `facts` alone: `None` encodes no card fact,
/// whatever `v` and `p` carry, as a record encoded without them. Zero heap allocation.
pub fn encode_view_v3_with_edges(
    v: &SeatView<'_>,
    p: Option<&Pending<'_>>,
    facts: Option<&CardFacts>,
    out: &mut OutV3<'_>,
    edges: Option<&mut EdgesV3<'_>>,
) -> Result<EncodedV3, EncodeError> {
    encode_view_v3_with_edges_keys(v, p, facts, out, edges, None)
}

/// [`encode_view_v3_with_edges`], also populating caller-owned `rows/4` object
/// and option key buffers in the same [`SeatView`] traversal when `keys` is
/// `Some`. Zero heap allocation.
pub fn encode_view_v3_with_edges_keys(
    v: &SeatView<'_>,
    p: Option<&Pending<'_>>,
    facts: Option<&CardFacts>,
    out: &mut OutV3<'_>,
    mut edges: Option<&mut EdgesV3<'_>>,
    mut keys: Option<&mut KeysV3<'_>>,
) -> Result<EncodedV3, EncodeError> {
    let objs = v.object_count();
    if objs > usize::from(MAX_OBJECTS) {
        return Err(EncodeError::Capacity { block: 2 });
    }
    let seats = v.seats().min(SEATS3);
    let opts_iter = match p {
        Some(p) => Some(v.options(p)?),
        None => None,
    };
    let n_opts = opts_iter.as_ref().map_or(0, |o| o.len());
    if n_opts > ROWS_2.options.rows.max() {
        return Err(EncodeError::Capacity {
            block: ROWS_2.blocks.len(),
        });
    }
    check_out_v3(seats, objs, n_opts, out)?;
    if let Some(e) = edges.as_deref() {
        check_edges_v3(objs, e)?;
    }
    if let Some(k) = keys.as_deref() {
        check_keys_v3(objs, n_opts, k)?;
    }

    write_live_game(v, seats, objs, out.game);

    let mut summary = SeatSummary::default();
    let (seat_f, seat_ids) = collect_live_seats(v, seats, &mut summary);

    let has_edges = edges.is_some();
    let counts = LiveCounts::collect(v, seats, objs, edges.as_deref_mut());
    let mut cache = (n_opts > 0).then(LiveObjCache::new);
    let key_facts = v.facts().or_else(|| p.and_then(|p| p.facts)).or(facts);
    let sink = ObjSink {
        cache: cache.as_mut(),
        obj_attached: edges.map(|e| &mut e.obj_attached[..objs]),
        obj_keys: keys.as_deref_mut().map(|k| &mut k.obj_keys[..objs]),
    };
    let any_attached = write_live_objects(
        v,
        objs,
        (facts, key_facts),
        &counts,
        &mut summary,
        sink,
        out,
    );
    summary.compute_ranks(seats);

    for (r, f) in seat_f.iter().enumerate().take(seats) {
        let dst = &mut out.seats[r * SEAT3_DIM..(r + 1) * SEAT3_DIM];
        write_live_seat_head(v, f, counts.seat_attackers[r], counts.seat_targeted[r], dst);
        write_seat_ext(dst, r, f.commander_casts, &summary);
    }

    if let (Some(p), Some(opts), Some(cache)) = (p, opts_iter, cache.as_ref()) {
        let ok = keys.and_then(|k| {
            (!k.opt_keys.is_empty())
                .then(|| (&mut k.opt_keys[..n_opts], &k.obj_keys[..objs], key_facts))
        });
        write_live_options(p, &opts, (seats, objs), (cache, &summary), facts, ok, out);
    }

    let posing_obj = p
        .and_then(|p| v.posing_context(p).source_object)
        .filter(|&i| usize::from(i) < objs)
        .unwrap_or(NO_OBJ);

    Ok(EncodedV3 {
        seats,
        objects: objs,
        options: n_opts,
        posing_obj,
        seat_ids,
        n_targets: counts.n_targets,
        n_target_seats: counts.n_target_seats,
        has_obj_edges: has_edges && (any_attached || counts.has_blocks || counts.n_targets > 0),
        has_attack_edges: has_edges && counts.has_attacks,
    })
}

fn collect_live_seats(
    v: &SeatView<'_>,
    seats: usize,
    summary: &mut SeatSummary,
) -> ([SeatFacts; SEATS3], [u8; SEATS3]) {
    let (mut seat_f, mut seat_ids) = ([SeatFacts::default(); SEATS3], [NO_SEAT; SEATS3]);
    for (r, sf) in seat_f.iter_mut().enumerate().take(seats) {
        let f = v.seat_facts(r as u8);
        (*sf, seat_ids[r]) = (f, r as u8);
        (summary.life[r], summary.left[r]) = (f.life, f.left);
        summary.mana_pool[r] = f
            .mana
            .iter()
            .fold(f.mana_other, |a, &b| a.saturating_add(b));
    }
    (seat_f, seat_ids)
}

fn write_live_game(v: &SeatView<'_>, seats: usize, objs: usize, out: &mut [u8; GAME3_DIM]) {
    out[0] = clamp7(i64::from(v.turn() as i32) * 4);
    out[1] = clamp7(i64::from(v.step()) * 8);
    out[2] = clamp7(i64::from(v.stack_len() as i32) * 16);
    out[3] = clamp7(i64::from(objs as i32) >> 2);
    out[4] = clamp7(i64::from(seats as i32) * 16);
    out[5] = on(v.active() == 0);
    out[6] = on(v.priority() == 0);
    out[7] = 0;
}

struct ObjSink<'a> {
    cache: Option<&'a mut LiveObjCache>,
    obj_attached: Option<&'a mut [u16]>,
    obj_keys: Option<&'a mut [i32]>,
}

#[inline(always)]
fn bump_host(objs: usize, h: u16, objects: &mut [u8]) {
    let hi = usize::from(h);
    if hi < objs {
        let a = &mut objects[hi * OBJ3_DIM + ATTACHMENTS3];
        *a = a.saturating_add(32).min(127);
    }
}

struct AttAcc {
    any: bool,
    overflow: bool,
    n: usize,
    local: [u16; 64],
}

impl AttAcc {
    #[inline(always)]
    fn new() -> Self {
        Self {
            any: false,
            overflow: false,
            n: 0,
            local: [0; 64],
        }
    }

    #[inline(always)]
    fn note(&mut self, i: usize, h: u16, objs: usize, dst: Option<&mut [u16]>) {
        if usize::from(h) >= objs {
            return;
        }
        if let Some(att) = dst {
            att[i] = h;
        } else if self.n < self.local.len() {
            self.local[self.n] = h;
            self.n += 1;
        } else {
            self.overflow = true;
        }
        self.any = true;
    }

    #[inline(always)]
    fn apply(&self, v: &SeatView<'_>, objs: usize, dst: Option<&[u16]>, objects: &mut [u8]) {
        if !self.any {
            return;
        }
        if let Some(a) = dst {
            for &h in a {
                bump_host(objs, h, objects);
            }
        } else if !self.overflow {
            for &h in &self.local[..self.n] {
                bump_host(objs, h, objects);
            }
        } else {
            v.for_each_attached(objs, |h| bump_host(objs, h, objects));
        }
    }
}

fn write_live_objects(
    v: &SeatView<'_>,
    objs: usize,
    (facts, key_facts): (Option<&CardFacts>, Option<&CardFacts>),
    counts: &LiveCounts,
    summary: &mut SeatSummary,
    mut sink: ObjSink<'_>,
    out: &mut OutV3<'_>,
) -> bool {
    let kf = sink.obj_keys.as_ref().and(key_facts);
    let mut att = AttAcc::new();
    v.for_each_v3_slot(objs, |i, place, s, known, ch, attached| {
        let card = if known {
            s.card
        } else {
            seat_view::UNKNOWN_CARD
        };
        let controller = v.rel(s.controller());
        let status = s.status & seat_view::PUBLIC_STATUS;
        let on_bf = place == Place::Battlefield;
        let types = ch.map_or(0, |e| e.types);
        let keywords = ch.map_or(0, |e| e.keywords);
        let colours = ch.map_or(0, |e| e.colours);
        let mana_value = ch.map_or(0, |e| e.mana_value);

        if let Some(keys) = sink.obj_keys.as_deref_mut() {
            keys[i] = if known {
                kf.map_or(0, |f| f.key(s.card))
            } else {
                0
            };
        }
        if let Some(h) = attached {
            att.note(i, h, objs, sink.obj_attached.as_deref_mut());
        }
        let ff = (known && card != 0)
            .then(|| facts.and_then(|f| f.get(card, 0)))
            .flatten();
        let (power, tough) = if on_bf {
            ch.map_or((0, 0), |e| (e.power, e.toughness))
        } else {
            ff.map_or((0, 0), |f| (f.power, f.toughness))
        };
        if let Some(c) = sink.cache.as_deref_mut() {
            (c.card[i], c.known[i], c.ctrl[i]) = (card, known, controller);
            (c.dt[i], c.power[i], c.tough[i]) = (keywords & kw::DEATHTOUCH != 0, power, tough);
        }
        if on_bf {
            summary.note_bf_object(
                usize::from(controller),
                types,
                status & 1 != 0,
                power,
                tough,
                ff,
            );
        }
        let o = &mut out.objects[i * OBJ3_DIM..(i + 1) * OBJ3_DIM];
        write_live_slot_v3(
            v,
            (
                i as u16,
                place,
                s,
                known,
                controller,
                status,
                attached.is_some(),
            ),
            (types, keywords, colours, mana_value, power, tough),
            (counts.obj_blockers[i], counts.obj_targeted[i]),
            ff,
            o,
        );
        out.groups[i] = pool_group_3(i32::from(controller), place as i32);
    });

    att.apply(v, objs, sink.obj_attached.as_deref(), out.objects);
    att.any
}

type OptKeysOut<'a> = (&'a mut [(i32, [u8; 4])], &'a [i32], Option<&'a CardFacts>);

#[inline(always)]
fn opt_key_of(a: &Act, obj_keys: &[i32], opt_facts: Option<&CardFacts>) -> (i32, [u8; 4]) {
    let key = match a.subject {
        Named::Object(i) => obj_keys.get(usize::from(i)).copied().unwrap_or(0),
        Named::Card { card, .. } => opt_facts.map_or(0, |f| f.key(card)),
        _ => 0,
    };
    (key, [a.class, a.ability, a.face, a.mode])
}

fn write_live_options(
    p: &Pending<'_>,
    opts: &Options<'_, '_>,
    counts: (usize, usize),
    state: (&LiveObjCache, &SeatSummary),
    facts: Option<&CardFacts>,
    mut opt_keys: Option<OptKeysOut<'_>>,
    out: &mut OutV3<'_>,
) {
    let (seats, objs) = counts;
    let (cache, summary) = state;
    let viewer_mana = i64::from(summary.untapped_mana[0]) + i64::from(summary.mana_pool[0]);
    let viewer_row = if seats > 0 { 0 } else { NO_SEAT };
    for (j, a) in opts.iter().enumerate() {
        let subj = match a.subject {
            Named::Object(i) if usize::from(i) < objs => Some(usize::from(i)),
            _ => None,
        };
        let tgt = match a.target {
            Named::Object(i) if usize::from(i) < objs => Some(usize::from(i)),
            _ => None,
        };
        let att = match a.attacker {
            Named::Object(i) if usize::from(i) < objs => Some(usize::from(i)),
            _ => None,
        };
        let named_seat = match (a.subject, a.target) {
            (Named::Seat(r), _) | (_, Named::Seat(r)) if usize::from(r) < seats => r,
            _ => NO_SEAT,
        };
        out.opt_refs[j] = [
            subj.map_or(NO_OBJ, |x| x as u16),
            tgt.map_or(NO_OBJ, |x| x as u16),
            att.map_or(NO_OBJ, |x| x as u16),
        ];
        out.opt_seats[j] = [named_seat, viewer_row];
        if let Some((ok, obj_keys, opt_facts)) = opt_keys.as_mut() {
            ok[j] = opt_key_of(&a, obj_keys, *opt_facts);
        }

        let ff = subj.and_then(|si| {
            if cache.known[si] && cache.card[si] != 0 {
                facts.and_then(|f| {
                    f.get(cache.card[si], a.face)
                        .or_else(|| f.get(cache.card[si], 0))
                })
            } else {
                None
            }
        });
        let target_seat = match a.target {
            Named::Seat(r) => Some(r),
            Named::Object(i) if usize::from(i) < objs => {
                let c = cache.ctrl[usize::from(i)];
                (c != NO_SEAT).then_some(c)
            }
            _ => None,
        };
        let block_kills = match (subj, att) {
            (Some(si), Some(ai)) => {
                cache.power[si] >= cache.tough[ai] || (cache.dt[si] && cache.power[si] > 0)
            }
            _ => false,
        };
        let ctx = opt_ctx_from_act(
            &a,
            p,
            ff,
            target_seat,
            block_kills,
            viewer_mana,
            summary.leader_opp,
        );
        write_option_v3(&ctx, &mut out.options[j * OPT3_DIM..(j + 1) * OPT3_DIM]);
    }
}

#[inline]
fn opt_ctx_from_act<'a>(
    a: &Act,
    p: &Pending<'_>,
    ff: Option<&'a FaceFacts>,
    target_seat: Option<u8>,
    block_kills: bool,
    viewer_mana: i64,
    leader_opp: u8,
) -> OptCtx<'a> {
    let kind_of = |n: Named| match n {
        Named::Seat(_) => SEAT,
        Named::Object(_) => OBJECT,
        _ => 0,
    };
    OptCtx {
        class: a.class,
        subject_kind: kind_of(a.subject),
        target_kind: kind_of(a.target),
        ability: a.ability,
        face: a.face,
        mode: a.mode,
        value: a.value,
        topic: p.topic as i32,
        decision_kind: p.kind as i32,
        ff,
        target_seat,
        block_kills,
        viewer_mana,
        leader_opp,
    }
}

#[inline]
fn write_live_seat_head(
    v: &SeatView<'_>,
    f: &SeatFacts,
    attackers: u16,
    targeted: u16,
    out: &mut [u8],
) {
    let rel = f.rel;
    out[0] = on(rel == 0);
    out[1] = on(rel == 1);
    out[2] = on(rel == 2);
    out[3] = on(rel == 3);
    out[4] = on((4..=7).contains(&rel));
    out[SEAT3_LEFT] = on(f.left);
    out[SEAT3_LIFE] = clamp7(i64::from(f.life) * 2);
    out[7] = clamp7(i64::from(f.poison) * 12);
    out[8] = clamp7(i64::from(f.hand) * 12);
    out[9] = clamp7(i64::from(f.library));
    out[10] = clamp7(i64::from(f.graveyard) * 4);
    out[11] = clamp7(i64::from(f.lands_played) * 64);
    let mana = i64::from(f.mana[0])
        + i64::from(f.mana[1])
        + i64::from(f.mana[2])
        + i64::from(f.mana[3])
        + i64::from(f.mana[4])
        + i64::from(f.mana[5])
        + i64::from(f.mana_other);
    out[12] = clamp7(mana * 16);
    out[13] = clamp7(i64::from(f.commander_damage) * 6);
    out[14] = on(f.designations != 0);
    out[15] = clamp7(i64::from(attackers) * 32);
    out[16] = clamp7(i64::from(targeted) * 32);
    out[17] = on(v.active() == rel);
    out[18] = on(v.priority() == rel);
    out[19] = clamp7((i64::from(f.rad) + i64::from(f.energy)) * 8);
}

#[inline]
fn write_live_slot_v3(
    v: &SeatView<'_>,
    meta: (u16, Place, &Slot, bool, u8, u16, bool),
    ch: (u16, u64, u8, u8, i16, i16),
    counts: (u8, u8),
    ff: Option<&FaceFacts>,
    o: &mut [u8],
) {
    let (at, place, s, known, controller, status, has_attached) = meta;
    let (types, keywords, colours, mana_value, power, tough) = ch;
    let (blockers, targeted) = counts;
    let place_i = place as i32;
    o[0] = on(place_i == 1);
    o[1] = on(place_i == 2);
    o[2] = on(place_i == 3);
    o[3] = on(place_i == 4);
    o[4] = on(place_i == 5);
    o[5] = on(place_i == 6);
    o[6] = on(known);
    o[7] = on(controller == 0);
    o[8] = on(known && s.cmdr & 3 != 0);
    o[9] = on(has_attached);
    let t = i32::from(types);
    o[10] = on(t & (1 << 3) != 0);
    o[11] = on(t & (1 << 8) != 0);
    o[12] = on(t & 1 != 0);
    o[13] = on(t & (1 << 5) != 0);
    o[14] = on(t & (1 << 11) != 0);
    o[15] = on(t & ((1 << 6) | (1 << 13)) != 0);
    let st = i32::from(status);
    o[16] = on(st & 1 != 0);
    o[17] = on(st & (1 << 6) != 0);
    o[18] = on(st & (1 << 8) != 0);
    o[19] = on(st & (1 << 9) != 0);
    o[20] = on(st & (3 << 4) != 0);
    o[21] = clamp7(i64::from(power) * 8);
    o[22] = clamp7(i64::from(tough) * 8);
    o[23] = clamp7(i64::from(s.damage) * 8);
    o[24] = clamp7(i64::from(mana_value) * 12);
    let has_counters = (s.counters_0 | s.counters_1 | s.counters_2) >> 8 != 0;
    let counters = if has_counters {
        let mut c = [(0u8, 0u32); 3];
        if s.counters_0 >> 8 != 0 {
            c[0] = ((s.counters_0 & 0xff) as u8, s.counters_0 >> 8);
        }
        if s.counters_1 >> 8 != 0 {
            c[1] = ((s.counters_1 & 0xff) as u8, s.counters_1 >> 8);
        }
        if s.counters_2 >> 8 != 0 {
            c[2] = ((s.counters_2 & 0xff) as u8, s.counters_2 >> 8);
        }
        o[25] = clamp7(
            (i64::from(c[0].1 as i32) + i64::from(c[1].1 as i32) + i64::from(c[2].1 as i32)) * 8,
        );
        c
    } else {
        o[25] = 0;
        [(0u8, 0u32); 3]
    };
    o[26] = on(s.spill != gx_state::zone::END);
    o[27] = on(colours & 1 != 0);
    o[28] = on(colours & (1 << 1) != 0);
    o[29] = on(colours & (1 << 2) != 0);
    o[30] = on(colours & (1 << 3) != 0);
    o[31] = on(colours & (1 << 4) != 0);
    let kw_lo = keywords as u32;
    if kw_lo == 0 {
        o[32..44].fill(0);
    } else {
        for b in 0..12 {
            o[32 + b] = on(kw_lo & (1 << b) != 0);
        }
    }
    o[44] = clamp7(i64::from(blockers) * 32);
    o[45] = clamp7(i64::from(targeted) * 32);
    o[46] = if place_i == 2 {
        match v.stack_index(at) {
            Some(p) if p <= 7 => (127 - 16 * p) as u8,
            _ => 0,
        }
    } else {
        0
    };
    o[ATTACHMENTS3] = 0;
    write_object_ext(o, ff, counters, keywords);
}

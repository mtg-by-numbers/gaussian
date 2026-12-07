//! Fused live [`SeatView`] -> `rows/3` `u7` feature encoder (zero heap allocation).

use gx_view::chars::kw;

use super::{
    ATTACHMENTS3, EncodedV3, GAME3_DIM, NO_OBJ, NO_SEAT, OBJ3_DIM, OPT3_DIM, OptCtx, OutV3,
    SEAT3_DIM, SEATS3, SeatSummary, check_out_v3, clamp7, on, pool_group_3, write_object_ext,
    write_option_v3, write_seat_ext,
};
use crate::encoder::EncodeError;
use crate::facts::{CardFacts, FaceFacts};
use crate::rows::{MAX_OBJECTS, OBJECT, ROWS_2, SEAT};
use crate::view::{Act, Named, Object, Options, Pending, Place, SeatFacts, SeatView};

/// Stack-resident per-object metadata needed for option encoding.
struct LiveObjCache {
    card: [u16; MAX_OBJECTS as usize],
    known: [bool; MAX_OBJECTS as usize],
    ctrl: [u8; MAX_OBJECTS as usize],
    power: [i16; MAX_OBJECTS as usize],
    tough: [i16; MAX_OBJECTS as usize],
    dt: [bool; MAX_OBJECTS as usize],
    attached: [u16; MAX_OBJECTS as usize],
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
            attached: [NO_OBJ; MAX_OBJECTS as usize],
        }
    }
}

/// Stack-resident combat and stack-target counts collected from a live [`SeatView`].
struct LiveCounts {
    seat_attackers: [u16; SEATS3],
    seat_targeted: [u16; SEATS3],
    obj_blockers: [u8; MAX_OBJECTS as usize],
    obj_targeted: [u8; MAX_OBJECTS as usize],
}

impl LiveCounts {
    fn collect(v: &SeatView<'_>, seats: usize, objs: usize) -> Self {
        let mut c = LiveCounts {
            seat_attackers: [0; SEATS3],
            seat_targeted: [0; SEATS3],
            obj_blockers: [0; MAX_OBJECTS as usize],
            obj_targeted: [0; MAX_OBJECTS as usize],
        };
        for a in v.attacks() {
            if let Named::Seat(r) = a.target
                && usize::from(r) < seats
            {
                c.seat_attackers[usize::from(r)] =
                    c.seat_attackers[usize::from(r)].saturating_add(1);
            }
        }
        for b in v.blocks() {
            let i = usize::from(b.attacker);
            if i < objs {
                c.obj_blockers[i] = c.obj_blockers[i].saturating_add(1);
            }
        }
        for t in v.stack_targets() {
            match t.target {
                Named::Object(i) if usize::from(i) < objs => {
                    c.obj_targeted[usize::from(i)] =
                        c.obj_targeted[usize::from(i)].saturating_add(1);
                }
                Named::Seat(r) if usize::from(r) < seats => {
                    c.seat_targeted[usize::from(r)] =
                        c.seat_targeted[usize::from(r)].saturating_add(1);
                }
                _ => {}
            }
        }
        c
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
    let facts = facts
        .or_else(|| v.facts())
        .or_else(|| p.and_then(|p| p.facts));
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

    write_live_game(v, seats, objs, out.game);

    let mut seat_f = [SeatFacts::default(); SEATS3];
    let mut summary = SeatSummary::default();
    for (r, sf) in seat_f.iter_mut().enumerate().take(seats) {
        let f = v.seat_facts(r as u8);
        *sf = f;
        summary.life[r] = f.life;
        summary.left[r] = f.left;
        summary.mana_pool[r] = f
            .mana
            .iter()
            .fold(f.mana_other, |a, &b| a.saturating_add(b));
    }

    let counts = LiveCounts::collect(v, seats, objs);
    let mut cache = LiveObjCache::new();
    write_live_objects(v, objs, facts, &counts, &mut summary, &mut cache, out);
    summary.compute_ranks(seats);

    for (r, f) in seat_f.iter().enumerate().take(seats) {
        let dst = &mut out.seats[r * SEAT3_DIM..(r + 1) * SEAT3_DIM];
        write_live_seat_head(v, f, counts.seat_attackers[r], counts.seat_targeted[r], dst);
        write_seat_ext(dst, r, f.commander_casts, &summary);
    }

    if let (Some(p), Some(opts)) = (p, opts_iter) {
        write_live_options(p, &opts, (seats, objs), (&cache, &summary), facts, out);
    }

    Ok(EncodedV3 {
        seats,
        objects: objs,
        options: n_opts,
    })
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

fn write_live_objects(
    v: &SeatView<'_>,
    objs: usize,
    facts: Option<&CardFacts>,
    counts: &LiveCounts,
    summary: &mut SeatSummary,
    cache: &mut LiveObjCache,
    out: &mut OutV3<'_>,
) {
    for (i, obj) in v.objects().enumerate().take(objs) {
        cache.card[i] = obj.card;
        cache.known[i] = obj.known;
        cache.ctrl[i] = obj.controller;
        cache.dt[i] = obj.keywords & kw::DEATHTOUCH != 0;
        if let Some(h) = obj.attached {
            cache.attached[i] = h;
        }
        let ff = if obj.known && obj.card != 0 {
            facts.and_then(|f| f.get(obj.card, 0))
        } else {
            None
        };
        let (power, tough) = if obj.place == Place::Battlefield {
            (obj.power, obj.toughness)
        } else if let Some(f) = ff {
            (f.power, f.toughness)
        } else {
            (obj.power, obj.toughness)
        };
        cache.power[i] = power;
        cache.tough[i] = tough;

        if obj.place == Place::Battlefield {
            summary.note_bf_object(
                usize::from(obj.controller),
                obj.types,
                obj.status & 1 != 0,
                power,
                tough,
                ff,
            );
        }

        let o = &mut out.objects[i * OBJ3_DIM..(i + 1) * OBJ3_DIM];
        write_live_object_head(
            v,
            &obj,
            (power, tough),
            (counts.obj_blockers[i], counts.obj_targeted[i]),
            o,
        );
        write_object_ext(o, ff, obj.counters, obj.keywords);
        out.groups[i] = pool_group_3(i32::from(obj.controller), obj.place as i32);
    }

    for &h in &cache.attached[..objs] {
        let hi = usize::from(h);
        if hi < objs {
            let a = &mut out.objects[hi * OBJ3_DIM + ATTACHMENTS3];
            *a = a.saturating_add(32).min(127);
        }
    }
}

fn write_live_options(
    p: &Pending<'_>,
    opts: &Options<'_, '_>,
    counts: (usize, usize),
    state: (&LiveObjCache, &SeatSummary),
    facts: Option<&CardFacts>,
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
    out[5] = on(f.left);
    out[6] = clamp7(i64::from(f.life) * 2);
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
fn write_live_object_head(
    v: &SeatView<'_>,
    obj: &Object,
    pt: (i16, i16),
    counts: (u8, u8),
    o: &mut [u8],
) {
    let (power, tough) = pt;
    let (blockers, targeted) = counts;
    let place = obj.place as i32;
    o[0] = on(place == 1);
    o[1] = on(place == 2);
    o[2] = on(place == 3);
    o[3] = on(place == 4);
    o[4] = on(place == 5);
    o[5] = on(place == 6);
    o[6] = on(obj.known);
    o[7] = on(obj.controller == 0);
    o[8] = on(obj.commander);
    o[9] = on(obj.attached.is_some());
    let t = i32::from(obj.types);
    o[10] = on(t & (1 << 3) != 0);
    o[11] = on(t & (1 << 8) != 0);
    o[12] = on(t & 1 != 0);
    o[13] = on(t & (1 << 5) != 0);
    o[14] = on(t & (1 << 11) != 0);
    o[15] = on(t & ((1 << 6) | (1 << 13)) != 0);
    let st = i32::from(obj.status);
    o[16] = on(st & 1 != 0);
    o[17] = on(st & (1 << 6) != 0);
    o[18] = on(st & (1 << 8) != 0);
    o[19] = on(st & (1 << 9) != 0);
    o[20] = on(st & (3 << 4) != 0);
    o[21] = clamp7(i64::from(power) * 8);
    o[22] = clamp7(i64::from(tough) * 8);
    o[23] = clamp7(i64::from(obj.damage) * 8);
    o[24] = clamp7(i64::from(obj.mana_value) * 12);
    let c = obj.counters;
    o[25] = clamp7(
        (i64::from(c[0].1 as i32) + i64::from(c[1].1 as i32) + i64::from(c[2].1 as i32)) * 8,
    );
    o[26] = on(obj.more_counters);
    let col = obj.colours;
    o[27] = on(col & 1 != 0);
    o[28] = on(col & (1 << 1) != 0);
    o[29] = on(col & (1 << 2) != 0);
    o[30] = on(col & (1 << 3) != 0);
    o[31] = on(col & (1 << 4) != 0);
    let kw_lo = obj.keywords as u32;
    for b in 0..12 {
        o[32 + b] = on(kw_lo & (1 << b) != 0);
    }
    o[44] = clamp7(i64::from(blockers) * 32);
    o[45] = clamp7(i64::from(targeted) * 32);
    o[46] = if place == 2 {
        match v.stack_index(obj.at) {
            Some(p) if p <= 7 => (127 - 16 * p) as u8,
            _ => 0,
        }
    } else {
        0
    };
    o[ATTACHMENTS3] = 0;
}

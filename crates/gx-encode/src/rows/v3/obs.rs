//! `rows/3` `u7` feature encoding from a `rows/2` observation buffer
//! (`.gxtrain` `Record`s and `gx-infer::model::Obs`).

use gx_view::chars::kw;

use super::{
    ATTACHMENTS3, EdgesV3, EncodedV3, GAME3_DIM, NO_OBJ, NO_SEAT, OBJ3_DIM, OPT3_DIM, OptCtx,
    OutV3, SEAT3_DIM, SEAT3_LEFT, SEAT3_LIFE, SEATS3, SeatSummary, check_edges_v3, check_out_v3,
    clamp7, on, pool_group_3, write_object_ext, write_option_v3, write_seat_ext,
};
use crate::encoder::EncodeError;
use crate::facts::{CardFacts, FaceFacts};
use crate::rows::{
    GAME_W, MAX_OBJECTS, MAX_TARGETS, OBJECT, OBJECT2_W, OPTION2_W, ROWS_2, SEAT, SEAT2_W, TARGET_W,
};

/// Encodes a `rows/2` observation buffer (`cells` laid out at `ROWS_2` offsets,
/// `rows` block counts, `options` option rows, `n_opts` count) into `rows/3`
/// `u7` features, joining `o.card`, `a.face`, and `a.ability` against `facts`.
///
/// Works directly on `.gxtrain` `Record`s and `gx-infer::model::Obs` buffers
/// with zero heap allocation.
pub fn encode_obs_v3(
    cells: &[i32],
    rows: &[u16],
    options: &[i32],
    n_opts: u16,
    facts: Option<&CardFacts>,
    out: &mut OutV3<'_>,
) -> Result<EncodedV3, EncodeError> {
    encode_obs_v3_edges(cells, rows, options, n_opts, facts, out, None)
}

/// Like [`encode_obs_v3`], also populating caller-owned relation edge buffers
/// when `edges` is `Some`. Zero heap allocation.
pub fn encode_obs_v3_edges(
    cells: &[i32],
    rows: &[u16],
    options: &[i32],
    n_opts: u16,
    facts: Option<&CardFacts>,
    out: &mut OutV3<'_>,
    edges: Option<&mut EdgesV3<'_>>,
) -> Result<EncodedV3, EncodeError> {
    encode_obs_v3_edges_mode(cells, rows, options, n_opts, (facts, false), out, edges)
}

/// Like [`encode_obs_v3_edges`], for a `rows/4` observation whose object
/// column 2 carries a 31-bit [`crate::facts::card_key`]: resolves [`FaceFacts`]
/// through [`CardFacts::get_by_key`] in `O(log N)` time with zero allocation.
pub fn encode_obs_v3_edges_keyed(
    cells: &[i32],
    rows: &[u16],
    options: &[i32],
    n_opts: u16,
    facts: Option<&CardFacts>,
    out: &mut OutV3<'_>,
    edges: Option<&mut EdgesV3<'_>>,
) -> Result<EncodedV3, EncodeError> {
    encode_obs_v3_edges_mode(cells, rows, options, n_opts, (facts, true), out, edges)
}

fn encode_obs_v3_edges_mode(
    cells: &[i32],
    rows: &[u16],
    options: &[i32],
    n_opts: u16,
    (facts, by_key): (Option<&CardFacts>, bool),
    out: &mut OutV3<'_>,
    mut edges: Option<&mut EdgesV3<'_>>,
) -> Result<EncodedV3, EncodeError> {
    if rows.len() < ROWS_2.blocks.len() {
        return Err(EncodeError::RowsTooSmall {
            need: ROWS_2.blocks.len(),
            have: rows.len(),
        });
    }
    if cells.len() < ROWS_2.cells() {
        return Err(EncodeError::CellsTooSmall {
            need: ROWS_2.cells(),
            have: cells.len(),
        });
    }
    let seats = usize::from(rows[1]).min(SEATS3);
    let objs = usize::from(rows[2]);
    if objs > usize::from(MAX_OBJECTS) {
        return Err(EncodeError::Capacity { block: 2 });
    }
    let opts = usize::from(n_opts);
    let opt_w = usize::from(OPTION2_W);
    if options.len() < opts * opt_w {
        return Err(EncodeError::CellsTooSmall {
            need: opts * opt_w,
            have: options.len(),
        });
    }
    check_out_v3(seats, objs, opts, out)?;
    if let Some(e) = edges.as_deref() {
        check_edges_v3(objs, e)?;
    }

    let g = &cells[..usize::from(GAME_W)];
    write_obs_game(g, out.game);

    let mut summary = SeatSummary::default();
    let seat_ids = seed_obs_seats(cells, seats, &mut summary);
    let (obj_edge, atk_edge) = write_obs_objects(
        cells,
        objs,
        facts,
        by_key,
        &mut summary,
        out,
        edges.as_deref_mut(),
    );
    let (n_targets, n_target_seats) = match edges {
        Some(e) => write_obs_target_edges(cells, rows, objs, e),
        None => (0, 0),
    };
    summary.compute_ranks(seats);
    write_obs_seats(cells, g, seats, &summary, out.seats);
    write_obs_options(
        cells,
        options,
        (seats, objs, opts),
        (&seat_ids, &summary),
        (facts, by_key),
        out,
    );

    Ok(EncodedV3 {
        seats,
        objects: objs,
        options: opts,
        posing_obj: NO_OBJ,
        seat_ids,
        n_targets,
        n_target_seats,
        has_obj_edges: obj_edge || n_targets > 0,
        has_attack_edges: atk_edge,
    })
}

/// Expands `objs` encoded `rows/3` object rows in-place from stride [`OBJ3_DIM`] (72)
/// to [`super::OBJ3_CARDLIB_DIM`] (136), appending each known object's frozen 64D
/// card-library vector from `facts` (or zeros when unknown / absent). Zero allocation.
pub fn expand_objs_cardlib_obs(
    cells: &[i32],
    objs: usize,
    facts: Option<&CardFacts>,
    objs_buf: &mut [u8],
) {
    let objs_off = ROWS_2.offset(2);
    let ow = usize::from(OBJECT2_W);
    let dim_in = OBJ3_DIM;
    let dim_out = super::OBJ3_CARDLIB_DIM;
    for i in (0..objs).rev() {
        let r = &cells[objs_off + i * ow..objs_off + (i + 1) * ow];
        let card = u16::try_from(r[2]).unwrap_or(0);
        let known = r[3] & 1 != 0;
        let src0 = i * dim_in;
        let dst0 = i * dim_out;
        objs_buf.copy_within(src0..src0 + dim_in, dst0);
        let tail = &mut objs_buf[dst0 + dim_in..dst0 + dim_out];
        if known
            && card != 0
            && let Some(vec) = facts.and_then(|f| f.card_vec(card))
        {
            tail.copy_from_slice(vec);
        } else {
            tail.fill(0);
        }
    }
}

#[inline]
fn lookup_face(facts: Option<&CardFacts>, raw: i32, face: u8, by_key: bool) -> Option<&FaceFacts> {
    let f = facts?;
    if by_key {
        (raw > 0).then(|| f.get_by_key(raw, face)).flatten()
    } else {
        let card = u16::try_from(raw).ok().filter(|&c| c != 0)?;
        f.get(card, face)
    }
}

fn write_obs_game(g: &[i32], out: &mut [u8; GAME3_DIM]) {
    out[0] = clamp7(i64::from(g[0]) * 4);
    out[1] = clamp7(i64::from(g[1]) * 8);
    out[2] = clamp7(i64::from(g[5]) * 16);
    out[3] = clamp7(i64::from(g[6]) >> 2);
    out[4] = clamp7(i64::from(g[4]) * 16);
    out[5] = on(g[2] == 0);
    out[6] = on(g[3] == 0);
    out[7] = 0;
}

fn seed_obs_seats(cells: &[i32], seats: usize, summary: &mut SeatSummary) -> [u8; SEATS3] {
    let seats_off = ROWS_2.offset(1);
    let sw = usize::from(SEAT2_W);
    let mut seat_ids = [NO_SEAT; SEATS3];
    for (r, id_slot) in seat_ids.iter_mut().enumerate().take(seats) {
        let s = &cells[seats_off + r * sw..seats_off + (r + 1) * sw];
        if let Ok(sid) = usize::try_from(s[0])
            && sid < SEATS3
        {
            *id_slot = sid as u8;
            summary.life[sid] = s[2];
            summary.left[sid] = s[1] & 1 != 0;
            let pool: i64 = (11..=17).map(|k| i64::from(s[k])).sum();
            summary.mana_pool[sid] = pool.clamp(0, i64::from(u16::MAX)) as u16;
        }
    }
    seat_ids
}

fn write_obs_object_head(r: &[i32], power: i16, tough: i16, o: &mut [u8]) {
    let place = r[0];
    let known = r[3] & 1 != 0;
    let ctrl = r[5];
    let st = r[6];
    let t = r[8];
    o[0] = on(place == 1);
    o[1] = on(place == 2);
    o[2] = on(place == 3);
    o[3] = on(place == 4);
    o[4] = on(place == 5);
    o[5] = on(place == 6);
    o[6] = on(known);
    o[7] = on(ctrl == 0);
    o[8] = on(r[12] & 1 != 0);
    o[9] = on(r[20] >= 0);
    o[10] = on(t & (1 << 3) != 0);
    o[11] = on(t & (1 << 8) != 0);
    o[12] = on(t & 1 != 0);
    o[13] = on(t & (1 << 5) != 0);
    o[14] = on(t & (1 << 11) != 0);
    o[15] = on(t & ((1 << 6) | (1 << 13)) != 0);
    o[16] = on(st & 1 != 0);
    o[17] = on(st & (1 << 6) != 0);
    o[18] = on(st & (1 << 8) != 0);
    o[19] = on(st & (1 << 9) != 0);
    o[20] = on(st & (3 << 4) != 0);
    o[21] = clamp7(i64::from(power) * 8);
    o[22] = clamp7(i64::from(tough) * 8);
    o[23] = clamp7(i64::from(r[7]) * 8);
    o[24] = clamp7(i64::from(r[11]) * 12);
    o[25] = clamp7((i64::from(r[14]) + i64::from(r[16]) + i64::from(r[18])) * 8);
    o[26] = on(r[19] >= 1);
    let col = r[21];
    o[27] = on(col & 1 != 0);
    o[28] = on(col & (1 << 1) != 0);
    o[29] = on(col & (1 << 2) != 0);
    o[30] = on(col & (1 << 3) != 0);
    o[31] = on(col & (1 << 4) != 0);
    let kw_lo = r[22];
    for b in 0..12 {
        o[32 + b] = on(kw_lo & (1 << b) != 0);
    }
    o[44] = clamp7(i64::from(r[27]) * 32);
    o[45] = clamp7(i64::from(r[29]) * 32);
    o[46] = match r[28] {
        p @ 0..=7 => (127 - 16 * p) as u8,
        _ => 0,
    };
    o[ATTACHMENTS3] = 0;
}

fn write_obs_obj_edges(r: &[i32], i: usize, objs: usize, e: &mut EdgesV3<'_>) -> (bool, bool) {
    let att = usize::try_from(r[20])
        .ok()
        .filter(|&h| h < objs)
        .map_or(NO_OBJ, |h| h as u16);
    let blk = usize::try_from(r[26])
        .ok()
        .filter(|&a| a < objs)
        .map_or(NO_OBJ, |a| a as u16);
    let atk = if r[24] == SEAT {
        usize::try_from(r[25])
            .ok()
            .filter(|&s| s < SEATS3)
            .map_or(NO_SEAT, |s| s as u8)
    } else {
        NO_SEAT
    };
    e.obj_attached[i] = att;
    e.obj_blocking[i] = blk;
    e.obj_attack_seat[i] = atk;
    (att != NO_OBJ || blk != NO_OBJ, atk != NO_SEAT)
}

fn write_obs_objects(
    cells: &[i32],
    objs: usize,
    facts: Option<&CardFacts>,
    by_key: bool,
    summary: &mut SeatSummary,
    out: &mut OutV3<'_>,
    mut edges: Option<&mut EdgesV3<'_>>,
) -> (bool, bool) {
    let objs_off = ROWS_2.offset(2);
    let ow = usize::from(OBJECT2_W);
    let (mut obj_edge, mut atk_edge) = (false, false);
    for i in 0..objs {
        let r = &cells[objs_off + i * ow..objs_off + (i + 1) * ow];
        let o = &mut out.objects[i * OBJ3_DIM..(i + 1) * OBJ3_DIM];
        let place = r[0];
        let known = r[3] & 1 != 0;
        let ctrl = r[5];
        let ff = if known {
            lookup_face(facts, r[2], 0, by_key)
        } else {
            None
        };
        let (power, tough) = if place == 1 {
            (r[9] as i16, r[10] as i16)
        } else if let Some(f) = ff {
            (f.power, f.toughness)
        } else {
            (r[9] as i16, r[10] as i16)
        };
        if place == 1
            && let Ok(cu) = usize::try_from(ctrl)
        {
            summary.note_bf_object(cu, r[8] as u16, r[6] & 1 != 0, power, tough, ff);
        }
        write_obs_object_head(r, power, tough, o);
        let counters = [
            (r[13] as u8, r[14].max(0) as u32),
            (r[15] as u8, r[16].max(0) as u32),
            (r[17] as u8, r[18].max(0) as u32),
        ];
        let keywords = u64::from(r[22] as u32) | (u64::from(r[23] as u32) << 32);
        write_object_ext(o, ff, counters, keywords);
        out.groups[i] = pool_group_3(ctrl, place);
        if let Some(e) = edges.as_deref_mut() {
            let (oe, ae) = write_obs_obj_edges(r, i, objs, e);
            obj_edge |= oe;
            atk_edge |= ae;
        }
    }
    for i in 0..objs {
        let host = cells[objs_off + i * ow + 20];
        if let Ok(h) = usize::try_from(host)
            && h < objs
        {
            let a = &mut out.objects[h * OBJ3_DIM + ATTACHMENTS3];
            *a = a.saturating_add(32).min(127);
        }
    }
    (obj_edge, atk_edge)
}

fn write_obs_target_edges(
    cells: &[i32],
    rows: &[u16],
    objs: usize,
    edges: &mut EdgesV3<'_>,
) -> (usize, usize) {
    let n_rows = usize::from(rows[3]).min(usize::from(MAX_TARGETS));
    let tgts_off = ROWS_2.offset(3);
    let tw = usize::from(TARGET_W);
    let (mut n_targets, mut n_target_seats) = (0usize, 0usize);
    for k in 0..n_rows {
        let tr = &cells[tgts_off + k * tw..tgts_off + (k + 1) * tw];
        let Ok(src) = usize::try_from(tr[0]) else {
            continue;
        };
        if src >= objs {
            continue;
        }
        if tr[2] == OBJECT {
            if let Ok(dst) = usize::try_from(tr[3])
                && dst < objs
                && n_targets < edges.targets.len()
            {
                edges.targets[n_targets] = (src as u16, dst as u16);
                n_targets += 1;
            }
        } else if tr[2] == SEAT
            && let Ok(seat) = usize::try_from(tr[3])
            && seat < SEATS3
            && n_target_seats < edges.target_seats.len()
        {
            edges.target_seats[n_target_seats] = (src as u16, seat as u8);
            n_target_seats += 1;
        }
    }
    (n_targets, n_target_seats)
}

fn write_obs_seats(
    cells: &[i32],
    g: &[i32],
    seats: usize,
    summary: &SeatSummary,
    out_seats: &mut [u8],
) {
    let seats_off = ROWS_2.offset(1);
    let sw = usize::from(SEAT2_W);
    for r in 0..seats {
        let s = &cells[seats_off + r * sw..seats_off + (r + 1) * sw];
        let dst = &mut out_seats[r * SEAT3_DIM..(r + 1) * SEAT3_DIM];
        let s0 = s[0];
        dst[0] = on(s0 == 0);
        dst[1] = on(s0 == 1);
        dst[2] = on(s0 == 2);
        dst[3] = on(s0 == 3);
        dst[4] = on((4..=7).contains(&s0));
        dst[SEAT3_LEFT] = on(s[1] & 1 != 0);
        dst[SEAT3_LIFE] = clamp7(i64::from(s[2]) * 2);
        dst[7] = clamp7(i64::from(s[3]) * 12);
        dst[8] = clamp7(i64::from(s[8]) * 12);
        dst[9] = clamp7(i64::from(s[9]));
        dst[10] = clamp7(i64::from(s[10]) * 4);
        dst[11] = clamp7(i64::from(s[7]) * 64);
        let mana: i64 = (11..=17).map(|k| i64::from(s[k])).sum();
        dst[12] = clamp7(mana * 16);
        dst[13] = clamp7(i64::from(s[18]) * 6);
        dst[14] = on(s[6] & 0xff != 0);
        dst[15] = clamp7(i64::from(s[19]) * 32);
        dst[16] = clamp7(i64::from(s[20]) * 32);
        dst[17] = on(g[2] == s0);
        dst[18] = on(g[3] == s0);
        dst[19] = clamp7((i64::from(s[4]) + i64::from(s[5])) * 8);
        let sid = usize::try_from(s0).unwrap_or(SEATS3);
        write_seat_ext(dst, sid, 0, summary);
    }
}

fn write_obs_options(
    cells: &[i32],
    options: &[i32],
    counts: (usize, usize, usize),
    state: (&[u8; SEATS3], &SeatSummary),
    (facts, by_key): (Option<&CardFacts>, bool),
    out: &mut OutV3<'_>,
) {
    let (seats, objs, opts) = counts;
    let (seat_ids, summary) = state;
    let objs_off = ROWS_2.offset(2);
    let ow = usize::from(OBJECT2_W);
    let opt_w = usize::from(OPTION2_W);
    let seat_row_of = |id: i32| -> u8 {
        (0..seats)
            .find(|&r| i32::from(seat_ids[r]) == id)
            .map_or(NO_SEAT, |r| r as u8)
    };
    let viewer_row = seat_row_of(0);
    let viewer_mana = i64::from(summary.untapped_mana[0]) + i64::from(summary.mana_pool[0]);

    for j in 0..opts {
        let r = &options[j * opt_w..(j + 1) * opt_w];
        let subj = (r[1] == OBJECT)
            .then(|| usize::try_from(r[2]).ok().filter(|&i| i < objs))
            .flatten();
        let tgt = (r[3] == OBJECT)
            .then(|| usize::try_from(r[4]).ok().filter(|&i| i < objs))
            .flatten();
        let att = usize::try_from(r[11]).ok().filter(|&i| i < objs);
        let named_seat = if r[1] == SEAT {
            Some(r[2])
        } else if r[3] == SEAT {
            Some(r[4])
        } else {
            None
        };
        out.opt_refs[j] = [
            subj.map_or(NO_OBJ, |v| v as u16),
            tgt.map_or(NO_OBJ, |v| v as u16),
            att.map_or(NO_OBJ, |v| v as u16),
        ];
        out.opt_seats[j] = [named_seat.map_or(NO_SEAT, seat_row_of), viewer_row];

        let face = u8::try_from(r[6]).unwrap_or(0);
        let ff = subj.and_then(|si| {
            let orow = &cells[objs_off + si * ow..objs_off + (si + 1) * ow];
            let known = orow[3] & 1 != 0;
            if known {
                lookup_face(facts, orow[2], face, by_key)
                    .or_else(|| lookup_face(facts, orow[2], 0, by_key))
            } else {
                None
            }
        });
        let target_seat = if r[3] == SEAT {
            u8::try_from(r[4]).ok()
        } else if let Some(ti) = tgt {
            let trow = &cells[objs_off + ti * ow..objs_off + (ti + 1) * ow];
            u8::try_from(trow[5]).ok()
        } else {
            None
        };
        let block_kills = match (subj, att) {
            (Some(si), Some(ai)) => {
                let srow = &cells[objs_off + si * ow..objs_off + (si + 1) * ow];
                let arow = &cells[objs_off + ai * ow..objs_off + (ai + 1) * ow];
                let dt = (srow[22] as u32) & (kw::DEATHTOUCH as u32) != 0;
                srow[9] >= arow[10] || (dt && srow[9] > 0)
            }
            _ => false,
        };
        let ctx = OptCtx {
            class: r[0] as u8,
            subject_kind: r[1],
            target_kind: r[3],
            ability: u8::try_from(r[5]).unwrap_or(0),
            face,
            mode: u8::try_from(r[7]).unwrap_or(0),
            value: r[8],
            topic: r[9],
            decision_kind: r[10],
            ff,
            target_seat,
            block_kills,
            viewer_mana,
            leader_opp: summary.leader_opp,
        };
        write_option_v3(&ctx, &mut out.options[j * OPT3_DIM..(j + 1) * OPT3_DIM]);
    }
}

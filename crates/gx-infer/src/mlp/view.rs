//! Fused direct `SeatView -> Mlp` evaluation, bypassing intermediate `i32`
//! `Obs` materialisation during live search while producing bit-for-bit
//! identical outputs to the net's encoder (`rows/2`, or `rows/4` with the
//! view's card keys) + `Mlp::eval`.

use crate::fixed::softmax_q16;
use crate::mlp::dims::{MAX_EMB, MAX_HID, option_row};
use crate::mlp::front::{self, ATTACHMENTS, GROUPS, PLACES};
use crate::mlp::model::{Mlp, OBJECTS, OPTIONS, SEATS, Work, k, rescale_policy_logits};
use crate::mlp::{OBJ, OWN, embed, total_groups};
use crate::model::{EvalError, Heads, Out, Scratch, equal_shares};
use gx_encode::SeatView;
use gx_encode::facts::CardFacts;
use gx_encode::rows::{MAX_TARGETS, ROWS_2};
use gx_encode::view::{Act, Named, NetObj, Pending, SeatFacts};
use gx_simd::{narrow, pool_sum};

#[inline(always)]
fn on(b: bool) -> u8 {
    if b { 127 } else { 0 }
}

#[inline(always)]
fn clamp7(v: i64) -> u8 {
    v.clamp(0, 127) as u8
}

#[inline(always)]
fn clamp7_u32(v: u32) -> u8 {
    v.min(127) as u8
}

#[inline(always)]
fn write_game_view(v: &SeatView<'_>, seats: usize, objects: usize, out: &mut [u8; 8]) {
    out[0] = clamp7(i64::from(v.turn() as i32) * 4);
    out[1] = clamp7_u32(u32::from(v.step()) * 8);
    out[2] = clamp7(i64::from(v.stack_len() as i32) * 16);
    out[3] = clamp7_u32((objects as u32) >> 2);
    out[4] = clamp7_u32((seats as u32) * 16);
    out[5] = on(v.active() == 0);
    out[6] = on(v.priority() == 0);
    out[7] = 0;
}

#[inline(always)]
fn write_seat_view(
    active: u8,
    priority: u8,
    f: &SeatFacts,
    attackers: u16,
    targeted: u16,
    out: &mut [u8; 20],
) {
    let rel = f.rel;
    out[0] = on(rel == 0);
    out[1] = on(rel == 1);
    out[2] = on(rel == 2);
    out[3] = on(rel == 3);
    out[4] = on((4..=7).contains(&rel));
    out[5] = on(f.left);
    out[6] = clamp7(i64::from(f.life) * 2);
    out[7] = clamp7_u32(u32::from(f.poison) * 12);
    out[8] = clamp7_u32(u32::from(f.hand) * 12);
    out[9] = clamp7_u32(u32::from(f.library));
    out[10] = clamp7_u32(u32::from(f.graveyard) * 4);
    out[11] = clamp7_u32(u32::from(f.lands_played) * 64);
    let mana = u32::from(f.mana[0])
        + u32::from(f.mana[1])
        + u32::from(f.mana[2])
        + u32::from(f.mana[3])
        + u32::from(f.mana[4])
        + u32::from(f.mana[5])
        + u32::from(f.mana_other);
    out[12] = clamp7_u32(mana.saturating_mul(16));
    out[13] = clamp7_u32(u32::from(f.commander_damage) * 6);
    out[14] = on(f.designations != 0);
    out[15] = clamp7_u32(u32::from(attackers) * 32);
    out[16] = clamp7_u32(u32::from(targeted) * 32);
    out[17] = on(active == rel);
    out[18] = on(priority == rel);
    out[19] = clamp7_u32((u32::from(f.rad) + u32::from(f.energy)).saturating_mul(8));
}

#[inline(always)]
fn write_object_view(obj: &NetObj, o: &mut [u8; OBJ]) -> u8 {
    let place = obj.place as usize;
    o[0] = 0;
    o[1] = 0;
    o[2] = 0;
    o[3] = 0;
    o[4] = 0;
    o[5] = 0;
    if (1..=6).contains(&place) {
        o[place - 1] = 127;
    }
    o[6] = on(obj.known);
    o[7] = on(obj.controller == 0);
    o[8] = on(obj.commander);
    o[9] = on(obj.attached.is_some());
    let ty = obj.types;
    o[10] = on(ty & (1 << 3) != 0);
    o[11] = on(ty & (1 << 8) != 0);
    o[12] = on(ty & 1 != 0);
    o[13] = on(ty & (1 << 5) != 0);
    o[14] = on(ty & (1 << 11) != 0);
    o[15] = on(ty & ((1 << 6) | (1 << 13)) != 0);
    let st = obj.status;
    o[16] = on(st & 1 != 0);
    o[17] = on(st & (1 << 6) != 0);
    o[18] = on(st & (1 << 8) != 0);
    o[19] = on(st & (1 << 9) != 0);
    o[20] = on(st & (3 << 4) != 0);
    o[21] = clamp7(i64::from(obj.power) * 8);
    o[22] = clamp7(i64::from(obj.toughness) * 8);
    o[23] = clamp7_u32(u32::from(obj.damage) * 8);
    o[24] = clamp7_u32(u32::from(obj.mana_value) * 12);
    o[25] = clamp7(obj.counters_sum * 8);
    o[26] = on(obj.more_counters);
    let col = obj.colours;
    if col == 0 {
        o[27..32].fill(0);
    } else {
        o[27] = on(col & 1 != 0);
        o[28] = on(col & (1 << 1) != 0);
        o[29] = on(col & (1 << 2) != 0);
        o[30] = on(col & (1 << 3) != 0);
        o[31] = on(col & (1 << 4) != 0);
    }
    let kw = obj.keywords_lo & 0x0FFF;
    if kw == 0 {
        o[32..44].fill(0);
    } else {
        o[32] = on(kw & 1 != 0);
        o[33] = on(kw & (1 << 1) != 0);
        o[34] = on(kw & (1 << 2) != 0);
        o[35] = on(kw & (1 << 3) != 0);
        o[36] = on(kw & (1 << 4) != 0);
        o[37] = on(kw & (1 << 5) != 0);
        o[38] = on(kw & (1 << 6) != 0);
        o[39] = on(kw & (1 << 7) != 0);
        o[40] = on(kw & (1 << 8) != 0);
        o[41] = on(kw & (1 << 9) != 0);
        o[42] = on(kw & (1 << 10) != 0);
        o[43] = on(kw & (1 << 11) != 0);
    }
    o[44] = 0;
    o[45] = 0;
    o[46] = if obj.stack_pos <= 7 {
        (127 - 16 * obj.stack_pos) as u8
    } else {
        0
    };
    o[47] = 0;

    let ctrl = usize::from(obj.controller);
    let ctrl = if ctrl < SEATS { ctrl } else { SEATS };
    let place_g = match place {
        1 => 0,
        6 => 1,
        _ => 2,
    };
    (ctrl * PLACES + place_g) as u8
}

#[inline(always)]
fn write_option_view(a: &Act, p: &Pending<'_>, out: &mut [u8; 16]) {
    let c = a.class;
    out[0] = on(c <= 0x0f);
    out[1] = on((0x10..=0x1f).contains(&c));
    out[2] = on((0x20..=0x2f).contains(&c));
    out[3] = on((0x30..=0x3f).contains(&c));
    out[4] = on((0x40..=0x4f).contains(&c));
    out[5] = on((0x50..=0x5f).contains(&c));
    out[6] = on((0x60..=0x6f).contains(&c));
    out[7] = on((0x70..=0x7f).contains(&c));
    out[8] = on((0x80..=0x8f).contains(&c));
    out[9] = on(c >= 0xf0);
    out[10] = on(matches!(a.subject, Named::Object(_)));
    out[11] = on(matches!(a.subject, Named::Seat(_)));
    out[12] = on(matches!(a.target, Named::Object(_)));
    out[13] = on(matches!(a.target, Named::Seat(_)));
    out[14] = clamp7(i64::from(a.value) * 8);
    out[15] = clamp7_u32(u32::from(p.kind as u8) * 16);
}

#[inline]
fn encode_objects(
    v: &SeatView<'_>,
    facts: Option<&CardFacts>,
    n_obj: usize,
    (feats, groups, keys): (&mut [u8], &mut [u8], &mut [i32]),
) {
    let mut att_buf = [0u16; 64];
    let mut att_n = 0usize;
    let mut att_overflow = false;
    let mut i = 0usize;
    let feat_rows = feats.as_chunks_mut::<OBJ>().0;
    v.for_each_net_obj(|obj| {
        if i >= n_obj {
            return;
        }
        groups[i] = write_object_view(&obj, &mut feat_rows[i]);
        keys[i] = facts.map_or(0, |t| t.key(obj.card));
        if let Some(a) = obj.attached
            && usize::from(a) < n_obj
        {
            if att_n < att_buf.len() {
                att_buf[att_n] = a;
                att_n += 1;
            } else {
                att_overflow = true;
            }
        }
        i += 1;
    });
    if !att_overflow {
        for &a in &att_buf[..att_n] {
            let c = &mut feats[usize::from(a) * OBJ + ATTACHMENTS];
            *c = c.saturating_add(32).min(127);
        }
    } else {
        v.for_each_net_obj(|obj| {
            if let Some(a) = obj.attached
                && usize::from(a) < n_obj
            {
                let c = &mut feats[usize::from(a) * OBJ + ATTACHMENTS];
                *c = c.saturating_add(32).min(127);
            }
        });
    }
}

#[inline]
fn encode_combat_and_targets(
    v: &SeatView<'_>,
    seats: usize,
    n_obj: usize,
    feats: &mut [u8],
) -> Result<([u16; SEATS], [u16; SEATS]), EvalError> {
    let mut seat_att = [0u16; SEATS];
    let mut seat_tgt = [0u16; SEATS];
    for a in v.attacks() {
        if let Named::Seat(r) = a.target
            && usize::from(r) < seats
        {
            seat_att[usize::from(r)] = seat_att[usize::from(r)].saturating_add(1);
        }
    }
    for b in v.blocks() {
        let a = usize::from(b.attacker);
        if a < n_obj {
            let c = &mut feats[a * OBJ + 44];
            *c = c.saturating_add(32).min(127);
        }
    }
    let mut tgt_n = 0usize;
    for t in v.stack_targets() {
        tgt_n += 1;
        if tgt_n > usize::from(MAX_TARGETS) {
            return Err(EvalError::Obs);
        }
        match t.target {
            Named::Object(i) if usize::from(i) < n_obj => {
                let c = &mut feats[usize::from(i) * OBJ + 45];
                *c = c.saturating_add(32).min(127);
            }
            Named::Seat(r) if usize::from(r) < seats => {
                seat_tgt[usize::from(r)] = seat_tgt[usize::from(r)].saturating_add(1);
            }
            _ => {}
        }
    }
    Ok((seat_att, seat_tgt))
}

/// The key of the card an option's subject is: an object's from `keys`, or a
/// library card the seat sees.
fn subject_key(subject: Named, keys: &[i32], facts: Option<&CardFacts>) -> i32 {
    match subject {
        Named::Object(i) => keys.get(usize::from(i)).copied().unwrap_or(0),
        Named::Card { card, .. } => facts.map_or(0, |t| t.key(card)),
        _ => 0,
    }
}

/// The option rows a decision names ([`Pending::wanted`]) when that is fewer
/// than all `n_opts` of them (`Some(None)`: all); `None` when one is past the
/// options, which no logit answers.
fn wanted_rows<'a>(p: &Pending<'a>, n_opts: usize) -> Option<Option<&'a [u16]>> {
    let rows = p.wanted.filter(|w| w.len() < n_opts);
    let past = rows.is_some_and(|r| r.iter().any(|&i| usize::from(i) >= n_opts));
    (!past).then_some(rows)
}

#[inline(always)]
fn fill_opt_row(
    a: &Act,
    p: &Pending<'_>,
    (n_obj, m, emb, hid): (usize, usize, usize, usize),
    (w_emb, w_t): (&[u8], &[u8]),
    row: &mut [u8],
) {
    let (f, rest) = row.split_at_mut(front::OPTION.len());
    if let Some(fa) = f.first_chunk_mut::<16>() {
        write_option_view(a, p, fa);
    }
    let (embs, seat_out) = rest.split_at_mut(3 * emb);
    let obj_ref = |nm: Named| match nm {
        Named::Object(i) if usize::from(i) < n_obj => Some(usize::from(i)),
        _ => None,
    };
    let parts = [obj_ref(a.subject), obj_ref(a.target), obj_ref(a.attacker)];
    for (dst, r) in embs.chunks_exact_mut(emb).zip(parts) {
        if let Some(r) = r {
            dst.copy_from_slice(&w_emb[r * emb..][..emb]);
        } else {
            dst.fill(0);
        }
    }
    let seat_ref = match a.subject {
        Named::Seat(sr) => Some(usize::from(sr)),
        _ => match a.target {
            Named::Seat(sr) => Some(usize::from(sr)),
            _ => None,
        },
    };
    for (dst, id) in seat_out.chunks_exact_mut(hid).zip([seat_ref, Some(0)]) {
        if let Some(r) = id.filter(|&r| r < m) {
            dst.copy_from_slice(&w_t[r * hid..][..hid]);
        } else {
            dst.fill(0);
        }
    }
}

impl Mlp {
    #[inline]
    fn eval_policy_view(
        &self,
        v: &SeatView<'_>,
        p: &Pending<'_>,
        (n_obj, m): (usize, usize),
        w: &mut Work<'_>,
        want: Heads,
        out: &mut Out<'_>,
    ) -> Result<usize, EvalError> {
        let opts = v.options(p).map_err(|_| EvalError::Obs)?;
        let n_opts = opts.len();
        if n_opts > OPTIONS || n_opts > ROWS_2.options.rows.max() {
            return Err(EvalError::Obs);
        }
        let Some(pol) = self.policy.filter(|&pol| want.has(pol)) else {
            return Ok(n_opts);
        };
        let d = self.l.dims;
        let (emb, hid) = (d.emb, d.hid);
        let at = self.info.offset(pol);
        // Each option's row is its own: only the rows the caller reads are
        // evaluated, packed, and their logits put back by index.
        let Some(wanted) = wanted_rows(p, n_opts) else {
            return Ok(n_opts);
        };
        let n_rows = wanted.map_or(n_opts, <[u16]>::len);
        let code = |j: usize| wanted.map_or(j, |w| w.get(j).map_or(n_opts, |&i| usize::from(i)));
        let (rows, facts) = (self.l.opts.rows(), v.facts().or(p.facts));
        let keys = core::mem::take(&mut w.keys);
        let mut opt_rows_buf = [u32::MAX; 32];
        let cache_rows = rows > 0 && n_rows <= opt_rows_buf.len();
        let acts = (0..n_rows).filter_map(|j| opts.get(code(j)));
        for (j, (a, row)) in acts.zip(w.opt_in.chunks_exact_mut(d.opt_in())).enumerate() {
            fill_opt_row(&a, p, (n_obj, m, emb, hid), (w.emb, w.t), row);
            if cache_rows {
                let key = subject_key(a.subject, &keys[..n_obj], facts);
                opt_rows_buf[j] = option_row(key, (a.class, a.ability, a.face, a.mode), rows)
                    .map_or(u32::MAX, |r| r as u32);
            }
        }
        if cache_rows {
            let row = |j: usize| {
                let r = opt_rows_buf[j];
                (r != u32::MAX).then_some(r as usize)
            };
            k(self.option_layer(n_rows, row, w))?;
        } else {
            let row = |j: usize| {
                let a = opts.get(code(j))?;
                let key = subject_key(a.subject, &keys[..n_obj], facts);
                option_row(key, (a.class, a.ability, a.face, a.mode), rows)
            };
            k(self.option_layer(n_rows, row, w))?;
        }
        let out_pol = &mut out.cells[at..at + n_opts];
        self.put_logits(&w.opt_h[..n_rows * hid], wanted, (&mut w.acc, out_pol))?;
        Ok(n_opts)
    }

    /// The policy head over `h` (one row per option read, `rows` naming the
    /// options in order, or all of them when `None`), the logits into
    /// `out_pol` by option index; `acc` holds the sums of a named subset.
    fn put_logits(
        &self,
        h: &[u8],
        rows: Option<&[u16]>,
        (acc, out_pol): (&mut [i32], &mut [i32]),
    ) -> Result<(), EvalError> {
        let Some(rows) = rows else {
            k(self.l.policy.acc(self.level, h, out_pol.len(), out_pol))?;
            rescale_policy_logits(out_pol, self.l.policy.shift);
            return Ok(());
        };
        let logits = &mut acc[..rows.len()];
        k(self.l.policy.acc(self.level, h, rows.len(), logits))?;
        rescale_policy_logits(logits, self.l.policy.shift);
        for (&i, &z) in rows.iter().zip(logits.iter()) {
            out_pol[usize::from(i)] = z;
        }
        Ok(())
    }

    /// Fused direct evaluation from `v` (and optional `p`), matching
    /// `Rows2::encode` + `Mlp::eval` bit for bit.
    pub(super) fn eval_view_impl(
        &self,
        v: &SeatView<'_>,
        p: Option<&Pending<'_>>,
        want: Heads,
        s: &mut Scratch,
        out: &mut Out<'_>,
    ) -> Result<usize, EvalError> {
        self.info.check_call(want, s, out)?;
        let n_obj = v.object_count();
        if n_obj > OBJECTS {
            return Err(EvalError::Obs);
        }
        let seats = v.seats().min(SEATS);
        let m = seats.min(self.seats());

        let d = self.l.dims;
        let (emb_w, hid, seat_in, trunk_in) = (d.emb, d.hid, d.seat_in(), d.trunk_in());
        let (game_at, board) = (d.game_at(), d.board());
        let mut w = Work::new(s, &d);
        let (feats, groups) = (&mut w.feats[..n_obj * OBJ], &mut w.groups[..n_obj]);
        let keys = &mut w.keys[..n_obj];
        let facts = d.keyed().then(|| v.facts()).flatten();
        encode_objects(v, facts, n_obj, (feats, groups, keys));
        let (seat_att, seat_tgt) = encode_combat_and_targets(v, seats, n_obj, feats)?;

        let (lv, l) = (self.level, &self.l);
        let emb = &mut w.emb[..n_obj * emb_w];
        let acc = &mut w.acc[..n_obj * emb_w];
        let net = (&l.obj, &l.cards);
        k(embed(lv, net, (feats, n_obj), |i| keys[i], acc, emb))?;
        k(pool_sum(
            lv,
            emb,
            emb_w,
            groups,
            &mut w.pools[..GROUPS * emb_w],
        ))?;
        let width = PLACES * emb_w;
        total_groups(w.pools, width, seats, w.total);

        let mut game_u7 = [0u8; 8];
        write_game_view(v, seats, n_obj, &mut game_u7);
        let mut board_u7 = [0u8; PLACES * MAX_EMB];
        let board_u7 = &mut board_u7[..width];
        if m > 0 {
            k(narrow(lv, w.total, l.pool, board_u7))?;
        }
        let (active, priority) = (v.active(), v.priority());
        for (r, row) in w.seat_in.chunks_exact_mut(seat_in).take(m).enumerate() {
            let sf = v.seat_facts(r as u8);
            if let Some(sa) = row.first_chunk_mut::<20>() {
                write_seat_view(active, priority, &sf, seat_att[r], seat_tgt[r], sa);
            }
            row[front::SEAT.len()..OWN].fill(0);
            let own = &w.pools[r * width..(r + 1) * width];
            k(narrow(lv, own, l.pool, &mut row[OWN..game_at]))?;
            row[game_at..board].copy_from_slice(&game_u7);
            row[board..].copy_from_slice(board_u7);
        }

        k(l.seat.act(
            lv,
            &w.seat_in[..m * seat_in],
            m,
            &mut w.acc[..m * hid],
            &mut w.h[..m * hid],
        ))?;
        w.ctx.fill(0);
        for hr in w.h[..m * hid].chunks_exact(hid) {
            w.ctx
                .iter_mut()
                .zip(hr)
                .for_each(|(c, &val)| *c += i32::from(val));
        }
        let mut ctx_u7 = [0u8; MAX_HID];
        let ctx_u7 = &mut ctx_u7[..hid];
        if m > 0 {
            k(narrow(lv, w.ctx, l.ctx, ctx_u7))?;
        }
        for r in 0..m {
            let row = &mut w.trunk_in[r * trunk_in..(r + 1) * trunk_in];
            row[..hid].copy_from_slice(&w.h[r * hid..(r + 1) * hid]);
            row[hid..].copy_from_slice(ctx_u7);
        }
        k(l.trunk.act(
            lv,
            &w.trunk_in[..m * trunk_in],
            m,
            &mut w.acc[..m * hid],
            &mut w.t[..m * hid],
        ))?;

        if want.has(self.value) {
            let (at, len) = (self.info.offset(self.value), self.seats());
            k(l.value.acc(lv, &w.t[..m * hid], m, &mut w.logits[..m]))?;
            let dst = &mut out.cells[at..at + len];
            dst.fill(0);
            if m == 0 {
                equal_shares(dst);
            } else {
                k(softmax_q16(&w.logits[..m], l.value.shift, &mut dst[..m]))?;
            }
        }

        match p {
            Some(p) => self.eval_policy_view(v, p, (n_obj, m), &mut w, want, out),
            None => Ok(0),
        }
    }
}

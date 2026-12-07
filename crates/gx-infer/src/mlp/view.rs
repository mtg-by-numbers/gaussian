//! Fused direct `SeatView -> Mlp` evaluation, bypassing intermediate `i32`
//! `Obs` materialisation during live search while producing bit-for-bit
//! identical outputs to `Rows2::encode` + `Mlp::eval`.

use crate::fixed::softmax_q16;
use crate::mlp::front::{self, ATTACHMENTS, GROUPS, PLACES};
use crate::mlp::model::{HID, Mlp, OBJECTS, OPT_IN, OPTIONS, SEATS, TRUNK_IN, Work, k};
use crate::mlp::{BOARD, EMB, GAME_AT, OBJ, OWN, SEAT_IN};
use crate::model::{EvalError, Heads, LOGIT_SHIFT, Out, Scratch, equal_shares};
use gx_encode::SeatView;
use gx_encode::rows::{MAX_TARGETS, ROWS_2};
use gx_encode::view::{Act, Named, Object, Pending, SeatFacts};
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
fn write_game_view(v: &SeatView<'_>, seats: usize, objects: usize, out: &mut [u8; 8]) {
    out[0] = clamp7(i64::from(v.turn() as i32) * 4);
    out[1] = clamp7(i64::from(v.step()) * 8);
    out[2] = clamp7(i64::from(v.stack_len() as i32) * 16);
    out[3] = clamp7(i64::from(objects as i32) >> 2);
    out[4] = clamp7(i64::from(seats as i32) * 16);
    out[5] = on(v.active() == 0);
    out[6] = on(v.priority() == 0);
    out[7] = 0;
}

#[inline(always)]
fn write_seat_view(v: &SeatView<'_>, f: &SeatFacts, attackers: u16, targeted: u16, out: &mut [u8]) {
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

#[inline(always)]
fn write_object_view(v: &SeatView<'_>, obj: &Object, o: &mut [u8]) -> u8 {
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
    let ty = i32::from(obj.types);
    o[10] = on(ty & (1 << 3) != 0);
    o[11] = on(ty & (1 << 8) != 0);
    o[12] = on(ty & 1 != 0);
    o[13] = on(ty & (1 << 5) != 0);
    o[14] = on(ty & (1 << 11) != 0);
    o[15] = on(ty & ((1 << 6) | (1 << 13)) != 0);
    let st = i32::from(obj.status);
    o[16] = on(st & 1 != 0);
    o[17] = on(st & (1 << 6) != 0);
    o[18] = on(st & (1 << 8) != 0);
    o[19] = on(st & (1 << 9) != 0);
    o[20] = on(st & (3 << 4) != 0);
    o[21] = clamp7(i64::from(obj.power) * 8);
    o[22] = clamp7(i64::from(obj.toughness) * 8);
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
    let kw = obj.keywords as u32;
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
    o[44] = 0;
    o[45] = 0;
    o[46] = if place == 2 {
        match v.stack_index(obj.at) {
            Some(p) if p <= 7 => (127 - 16 * p) as u8,
            _ => 0,
        }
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
fn write_option_view(a: &Act, p: &Pending<'_>, out: &mut [u8]) {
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
    out[15] = clamp7(i64::from(p.kind as i32) * 16);
}

impl Mlp {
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

        let w = Work::new(s);
        let (feats, groups) = (&mut w.feats[..n_obj * OBJ], &mut w.groups[..n_obj]);

        let mut att_buf = [0u16; 64];
        let mut att_n = 0usize;
        let mut att_overflow = false;
        for ((obj, f), gr) in v
            .objects()
            .zip(feats.as_chunks_mut::<OBJ>().0.iter_mut())
            .zip(groups.iter_mut())
        {
            *gr = write_object_view(v, &obj, f);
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
        }
        if !att_overflow {
            for &a in &att_buf[..att_n] {
                let c = &mut feats[usize::from(a) * OBJ + ATTACHMENTS];
                *c = c.saturating_add(32).min(127);
            }
        } else {
            for obj in v.objects() {
                if let Some(a) = obj.attached {
                    let a = usize::from(a);
                    if a < n_obj {
                        let c = &mut feats[a * OBJ + ATTACHMENTS];
                        *c = c.saturating_add(32).min(127);
                    }
                }
            }
        }

        let mut seat_att = [0u16; SEATS];
        let mut seat_tgt = [0u16; SEATS];
        for a in v.attacks() {
            if let Named::Seat(r) = a.target {
                let r = usize::from(r);
                if r < seats {
                    seat_att[r] = seat_att[r].saturating_add(1);
                }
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
                Named::Object(i) => {
                    let i = usize::from(i);
                    if i < n_obj {
                        let c = &mut feats[i * OBJ + 45];
                        *c = c.saturating_add(32).min(127);
                    }
                }
                Named::Seat(r) => {
                    let r = usize::from(r);
                    if r < seats {
                        seat_tgt[r] = seat_tgt[r].saturating_add(1);
                    }
                }
                _ => {}
            }
        }

        let (lv, l) = (self.level, &self.l);
        let emb = &mut w.emb[..n_obj * EMB];
        k(l.obj.act(lv, feats, n_obj, &mut w.acc[..n_obj * EMB], emb))?;
        k(pool_sum(lv, emb, EMB, groups, &mut w.pools[..GROUPS * EMB]))?;
        let width = PLACES * EMB;
        w.total.fill(0);
        for pool in w.pools.as_chunks::<{ PLACES * EMB }>().0 {
            w.total.iter_mut().zip(pool).for_each(|(t, p)| *t += p);
        }

        let mut game_u7 = [0u8; 8];
        write_game_view(v, seats, n_obj, &mut game_u7);
        let mut board_u7 = [0u8; PLACES * EMB];
        if m > 0 {
            k(narrow(lv, w.total, l.pool, &mut board_u7))?;
        }
        for (r, row) in w
            .seat_in
            .as_chunks_mut::<SEAT_IN>()
            .0
            .iter_mut()
            .take(m)
            .enumerate()
        {
            row.fill(0);
            let sf = v.seat_facts(r as u8);
            write_seat_view(
                v,
                &sf,
                seat_att[r],
                seat_tgt[r],
                &mut row[..front::SEAT.len()],
            );
            let own = &w.pools[r * width..(r + 1) * width];
            k(narrow(lv, own, l.pool, &mut row[OWN..GAME_AT]))?;
            row[GAME_AT..BOARD].copy_from_slice(&game_u7);
            row[BOARD..].copy_from_slice(&board_u7);
        }

        k(l.seat.act(
            lv,
            &w.seat_in[..m * SEAT_IN],
            m,
            &mut w.acc[..m * HID],
            &mut w.h[..m * HID],
        ))?;
        w.ctx.fill(0);
        for hr in w.h[..m * HID].as_chunks::<HID>().0 {
            w.ctx
                .iter_mut()
                .zip(hr)
                .for_each(|(c, &val)| *c += i32::from(val));
        }
        let mut ctx_u7 = [0u8; HID];
        if m > 0 {
            k(narrow(lv, w.ctx, l.ctx, &mut ctx_u7))?;
        }
        for r in 0..m {
            let row = &mut w.trunk_in[r * TRUNK_IN..(r + 1) * TRUNK_IN];
            row[..HID].copy_from_slice(&w.h[r * HID..(r + 1) * HID]);
            row[HID..].copy_from_slice(&ctx_u7);
        }
        k(l.trunk.act(
            lv,
            &w.trunk_in[..m * TRUNK_IN],
            m,
            &mut w.acc[..m * HID],
            &mut w.t[..m * HID],
        ))?;

        if want.has(self.value) {
            let (at, len) = (self.info.offset(self.value), self.seats());
            k(l.value.acc(lv, &w.t[..m * HID], m, &mut w.logits[..m]))?;
            let dst = &mut out.cells[at..at + len];
            dst.fill(0);
            if m == 0 {
                equal_shares(dst);
            } else {
                k(softmax_q16(&w.logits[..m], l.value.shift, &mut dst[..m]))?;
            }
        }

        let mut n_opts = 0usize;
        if let Some(p) = p {
            let opts = v.options(p).map_err(|_| EvalError::Obs)?;
            n_opts = opts.len();
            if n_opts > OPTIONS || n_opts > ROWS_2.options.rows.max() {
                return Err(EvalError::Obs);
            }
            if let Some(pol) = self.policy.filter(|&pol| want.has(pol)) {
                let at = self.info.offset(pol);
                let out_pol = &mut out.cells[at..at + n_opts];
                for (a, row) in opts
                    .iter()
                    .zip(w.opt_in.as_chunks_mut::<OPT_IN>().0.iter_mut())
                {
                    row.fill(0);
                    let (f, rest) = row.split_at_mut(front::OPTION.len());
                    write_option_view(&a, p, f);
                    let (embs, seat_out) = rest.split_at_mut(3 * EMB);
                    let obj_ref = |nm: Named| match nm {
                        Named::Object(i) if usize::from(i) < n_obj => Some(usize::from(i)),
                        _ => None,
                    };
                    let parts = [obj_ref(a.subject), obj_ref(a.target), obj_ref(a.attacker)];
                    for (dst, r) in embs.as_chunks_mut::<EMB>().0.iter_mut().zip(parts) {
                        if let Some(r) = r {
                            dst.copy_from_slice(&w.emb[r * EMB..][..EMB]);
                        }
                    }
                    let seat_ref = match a.subject {
                        Named::Seat(sr) => Some(usize::from(sr)),
                        _ => match a.target {
                            Named::Seat(sr) => Some(usize::from(sr)),
                            _ => None,
                        },
                    };
                    for (dst, id) in seat_out
                        .as_chunks_mut::<HID>()
                        .0
                        .iter_mut()
                        .zip([seat_ref, Some(0)])
                    {
                        if let Some(r) = id.filter(|&r| r < m) {
                            dst.copy_from_slice(&w.t[r * HID..][..HID]);
                        }
                    }
                }
                k(l.option.act(
                    lv,
                    &w.opt_in[..n_opts * OPT_IN],
                    n_opts,
                    &mut w.acc[..n_opts * HID],
                    &mut w.opt_h[..n_opts * HID],
                ))?;
                k(l.policy.acc(lv, &w.opt_h[..n_opts * HID], n_opts, out_pol))?;
                let shift = l.policy.shift;
                if shift != 0 && shift != LOGIT_SHIFT {
                    if shift < LOGIT_SHIFT {
                        let up = LOGIT_SHIFT - shift;
                        for z in out_pol.iter_mut() {
                            *z = (i64::from(*z) << up)
                                .clamp(i64::from(i32::MIN), i64::from(i32::MAX))
                                as i32;
                        }
                    } else {
                        let down = shift - LOGIT_SHIFT;
                        for z in out_pol.iter_mut() {
                            *z >>= down;
                        }
                    }
                }
            }
        }
        Ok(n_opts)
    }
}

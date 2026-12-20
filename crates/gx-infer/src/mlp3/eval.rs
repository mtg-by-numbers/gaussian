//! `mlp/3`'s exact-integer forward pass, [`Mlp3`], and [`Mlp3Arch`].

use std::sync::Arc;

use gx_encode::rows::v3::{
    EncodedV3, GAME3_DIM, GROUPS3, KeysV3, NO_OBJ, OPT3_DIM, OutV3, PLACES3, SEAT3_DIM, SEATS3,
    encode_obs_v3_edges, encode_obs_v3_edges_keyed, encode_view_v3_with_edges_keys,
    expand_objs_cardlib_obs, expand_objs_cardlib_obs_keyed, expand_objs_cardlib_view_fallback,
};
use gx_encode::view::Pending;
use gx_encode::{Schema, SeatView, facts::CardFacts, rows::ROWS_2};
use gx_simd::{Level, ShapeError, narrow, pool_max, pool_sum, requant};

use crate::file::{Arch, LoadError, Loaded, NetFile};
use crate::fixed::softmax_q16;
use crate::mlp::dims::{object_key, option_key, option_row};
use crate::mlp::{front::At, model::rescale_policy_logits};
use crate::mlp3::{
    Cfg, FRONT, FRONT_CARDLIB, FRONT_KEYED_CARDLIB, Layers, MAJOR, NAME, PolicyHead, read_layers,
    route_policy_head, scratch_bytes_for, scratch_cells,
};
use crate::model::{EvalError, Heads, Model, ModelInfo, Obs, Out, Scratch, equal_shares};
use crate::scratch::EdgeScratch;

const MAX_OBJS: usize = ROWS_2.blocks[2].rows.max();
const MAX_OPTS: usize = ROWS_2.options.rows.max();
type Res<T = ()> = Result<T, EvalError>;

/// `mlp/3`, its models run at `level`.
pub struct Mlp3Arch {
    /// The kernels' SIMD level.
    pub level: Level,
}

impl Arch for Mlp3Arch {
    fn name(&self) -> &'static str {
        NAME
    }
    fn major(&self) -> u16 {
        MAJOR
    }
    fn build(&self, net: NetFile<'_>, s: &Schema) -> Result<Loaded, LoadError> {
        let (l, val, pol) = read_layers(&net, s)?;
        Ok(Box::new(Mlp3::new(net.info, l, val, pol, self.level)))
    }
}

/// An `mlp/3` 4-seat Commander-native model.
pub struct Mlp3 {
    info: ModelInfo,
    level: Level,
    l: Layers,
    value: usize,
    policy: Option<usize>,
    facts: Option<Arc<CardFacts>>,
}

#[inline]
fn take<'a, T>(rest: &mut &'a mut [T], n: usize) -> &'a mut [T] {
    let (a, b) = core::mem::take(rest).split_at_mut(n);
    *rest = b;
    a
}
#[inline]
fn ke<T>(r: Result<T, ShapeError>) -> Res<T> {
    r.map_err(|_| EvalError::Obs)
}
#[inline]
fn add_u8(dst: &mut [i32], src: &[u8]) {
    for (a, &v) in dst.iter_mut().zip(src) {
        *a += i32::from(v);
    }
}
#[inline]
fn copy_or_zero(dst: &mut [u8], src: &[u8], idx: Option<usize>, w: usize) {
    match idx {
        Some(i) => dst.copy_from_slice(&src[i * w..(i + 1) * w]),
        None => dst.fill(0),
    }
}

struct Work<'s> {
    seats: &'s mut [u8],
    objs: &'s mut [u8],
    groups: &'s mut [u8],
    opts: &'s mut [u8],
    raw: &'s mut [u8],
    emb: &'s mut [u8],
    sinc: &'s mut [u8],
    trunk: &'s mut [u8],
    tb: &'s mut [u8],
    acc: &'s mut [i32],
    pools: &'s mut [i32],
    total: &'s mut [i32],
    keys: &'s mut [i32],
    tc: &'s mut [i32],
    refs: &'s mut [[u16; 3]],
    oseats: &'s mut [[u8; 2]],
    edges: &'s mut EdgeScratch,
}

impl<'s> Work<'s> {
    fn new(s: &'s mut Scratch, c: &Cfg, obj_w: usize) -> Res<Self> {
        let (mut i, mut b, refs, oseats, edges) = s.parts_with_edges();
        let edges = edges.ok_or(EvalError::Scratch)?;
        if refs.len() < MAX_OPTS || oseats.len() < MAX_OPTS {
            return Err(EvalError::Scratch);
        }
        let (d, h, p, q) = (c.d_obj, c.d_hid, c.d_opt, c.d_pol);
        let st = SEATS3 * (c.seat_in() + h + c.trunk_in()) + h;
        let pt = MAX_OPTS * (c.opt_in() + p + 1 + c.pol1_in() + q) + 2 * p;
        let an = (MAX_OBJS * d).max(SEATS3 * h).max(MAX_OPTS * p.max(q));
        let tn = (PLACES3 * d).max(SEATS3 * d).max(2 * h + SEATS3);
        Ok(Self {
            seats: take(&mut b, SEATS3 * SEAT3_DIM),
            objs: take(&mut b, MAX_OBJS * obj_w),
            groups: take(&mut b, MAX_OBJS),
            opts: take(&mut b, MAX_OPTS * OPT3_DIM),
            raw: take(&mut b, MAX_OBJS * d),
            emb: take(&mut b, MAX_OBJS * d),
            sinc: take(&mut b, SEATS3 * d),
            trunk: take(&mut b, SEATS3 * h),
            tb: take(&mut b, st.max(pt)),
            acc: take(&mut i, an),
            pools: take(&mut i, GROUPS3 * d),
            total: take(&mut i, PLACES3 * d),
            keys: take(&mut i, MAX_OBJS),
            tc: take(&mut i, tn.max(p)),
            refs,
            oseats,
            edges,
        })
    }
}

#[inline]
fn resolve_wanted(wanted: Option<&[u16]>, n: usize, uniq: &mut [u16; 32]) -> Option<usize> {
    let rows = wanted?;
    if rows.is_empty() {
        return Some(0);
    }
    if rows.len() > uniq.len() || rows.iter().any(|&i| usize::from(i) >= n) {
        return None;
    }
    let mut k = 0usize;
    for &r in rows {
        if !uniq[..k].contains(&r) {
            uniq[k] = r;
            k += 1;
        }
    }
    (k < n).then_some(k)
}

#[inline]
fn fill_pol1_row(
    j: usize,
    (dopt, dh, m): (usize, usize, usize),
    (opt_h, opt_mean, opt_max): (&[u8], &[u8], &[u8]),
    (oseats, trunk): (&[[u8; 2]], &[u8]),
    dst: &mut [u8],
) {
    dst[..dopt].copy_from_slice(&opt_h[j * dopt..(j + 1) * dopt]);
    dst[dopt..2 * dopt].copy_from_slice(opt_mean);
    dst[2 * dopt..3 * dopt].copy_from_slice(opt_max);
    for (slot, ri) in oseats[j].into_iter().enumerate() {
        let sl = &mut dst[3 * dopt + slot * dh..3 * dopt + (slot + 1) * dh];
        let sr = usize::from(ri);
        copy_or_zero(sl, trunk, (sr < m).then_some(sr), dh);
    }
}

fn accum_edges(e: &mut EdgeScratch, raw: &[u8], sum: &mut [i32], a: (usize, usize, usize, bool)) {
    let (n, w, nt, cnt) = a;
    let deg = &mut e.edge_deg[..n];
    if cnt {
        deg.fill(0);
    }
    let mut add = |s: usize, d: usize| {
        add_u8(&mut sum[d * w..(d + 1) * w], &raw[s * w..(s + 1) * w]);
        deg[d] = deg[d].saturating_add(u16::from(cnt));
    };
    for i in 0..n {
        for dst in [e.obj_attached[i], e.obj_blocking[i]] {
            if dst != NO_OBJ && usize::from(dst) < n {
                add(i, usize::from(dst));
            }
        }
    }
    for &(sp, tg) in &e.targets[..nt] {
        let (si, ti) = (usize::from(sp), usize::from(tg));
        if si < n && ti < n {
            add(si, ti);
            add(ti, si);
        }
    }
}

impl Mlp3 {
    /// Builds an `mlp/3` model from `info` and `l`, running kernels at `level`.
    pub fn new(
        mut info: ModelInfo,
        l: Layers,
        value: usize,
        policy: Option<usize>,
        level: Level,
    ) -> Self {
        info.scratch = scratch_cells(&l.cfg) as u32;
        info.scratch_bytes = scratch_bytes_for(&l.cfg, l.obj_in.k) as u32;
        Self {
            info,
            level,
            l,
            value,
            policy,
            facts: None,
        }
    }
    /// Attaches fallback [`CardFacts`] used by `eval` (and by `eval_view` when
    /// `SeatView` carries none) on `FRONT` (`3`), `FRONT_CARDLIB` (`6`), and
    /// `FRONT_KEYED_CARDLIB` (`7`).
    #[must_use]
    pub fn with_facts(mut self, facts: Arc<CardFacts>) -> Self {
        self.facts = Some(facts);
        self
    }
    #[inline]
    fn uses_cardlib(&self) -> bool {
        matches!(self.info.front, FRONT_CARDLIB | FRONT_KEYED_CARDLIB)
    }
    #[inline]
    fn reads_facts(&self) -> bool {
        matches!(self.info.front, FRONT | FRONT_CARDLIB | FRONT_KEYED_CARDLIB)
    }
    /// The model's configuration.
    pub fn cfg(&self) -> Cfg {
        self.l.cfg
    }
    /// The model's layers.
    pub fn layers(&self) -> &Layers {
        &self.l
    }

    fn pool_edges(&self, enc: EncodedV3, w: &mut Work<'_>) -> Res {
        let (c, n, d) = (self.l.cfg, enc.objects, self.l.cfg.d_obj);
        let (sum, raw, emb) = (&mut w.acc[..n * d], &w.raw[..n * d], &mut w.emb[..n * d]);
        if c.edge_shift == 0 {
            sum.fill(0);
            accum_edges(w.edges, raw, sum, (n, d, enc.n_targets, true));
            for (i, &deg_i) in w.edges.edge_deg[..n].iter().enumerate() {
                let (deg, b) = (i32::from(deg_i), i * d);
                let (dst, own) = (&mut emb[b..b + d], &raw[b..b + d]);
                if deg == 0 {
                    dst.copy_from_slice(own);
                } else {
                    let half = deg / 2;
                    for ((o, &e), &s) in dst.iter_mut().zip(own).zip(&sum[b..b + d]) {
                        *o = ((i32::from(e) + (s + half) / deg + 1) >> 1) as u8;
                    }
                }
            }
        } else {
            for (s, &v) in sum.iter_mut().zip(raw) {
                *s = i32::from(v);
            }
            if enc.has_obj_edges {
                accum_edges(w.edges, raw, sum, (n, d, enc.n_targets, false));
            }
            ke(narrow(self.level, sum, c.edge_shift, emb))?;
        }
        Ok(())
    }

    fn encode_board(&self, enc: EncodedV3, w: &mut Work<'_>) -> Res {
        let (lv, l, c) = (self.level, &self.l, self.l.cfg);
        let (d, n, pw) = (c.d_obj, enc.objects, PLACES3 * c.d_obj);
        if n == 0 {
            w.pools[..GROUPS3 * d].fill(0);
            w.total[..pw].fill(0);
            w.sinc[..SEATS3 * d].fill(0);
            return Ok(());
        }
        let run_edges = c.edges_enabled() && (c.edge_shift != 0 || enc.has_obj_edges);
        let dst = if run_edges {
            &mut w.raw[..n * d]
        } else {
            &mut w.emb[..n * d]
        };
        let row_w = l.obj_in.k;
        let (keys, feats, acc) = (&w.keys[..n], &w.objs[..n * row_w], &mut w.acc[..n * d]);
        let pair = (&l.obj_in, &l.card_table);
        ke(w.edges
            .cache
            .embed_cached(lv, self.info.digest, pair, (feats, keys, n, d), acc, dst))?;
        if run_edges {
            self.pool_edges(enc, w)?;
        }
        if c.edges_enabled() && enc.has_attack_edges {
            let inc = &mut w.tc[..SEATS3 * d];
            inc.fill(0);
            let emb = &w.emb[..n * d];
            for (i, &seat) in w.edges.obj_attack_seat[..n].iter().enumerate() {
                let s = usize::from(seat);
                if s < SEATS3 {
                    add_u8(&mut inc[s * d..(s + 1) * d], &emb[i * d..(i + 1) * d]);
                }
            }
            ke(narrow(lv, inc, c.pool_shift, &mut w.sinc[..SEATS3 * d]))?;
        } else {
            w.sinc[..SEATS3 * d].fill(0);
        }
        let (emb, grps, pools) = (&w.emb[..n * d], &w.groups[..n], &mut w.pools[..GROUPS3 * d]);
        ke(pool_sum(lv, emb, d, grps, pools))?;
        w.total[..pw].fill(0);
        for ctrl in 0..=SEATS3 {
            let p = &w.pools[ctrl * pw..];
            w.total[..pw].iter_mut().zip(p).for_each(|(t, &v)| *t += v);
        }
        Ok(())
    }
    fn fill_seats(&self, c: (&[u8], EncodedV3, usize), dst: &mut [u8], w: &mut Work<'_>) -> Res {
        let (g, enc, m) = c;
        let (lv, cfg) = (self.level, self.l.cfg);
        let (d, pw, sin) = (cfg.d_obj, PLACES3 * cfg.d_obj, cfg.seat_in());
        let o0 = GAME3_DIM + SEAT3_DIM;
        let (o1, o2) = (o0 + pw, o0 + 2 * pw);
        for r in 0..m {
            let row = &mut dst[r * sin..(r + 1) * sin];
            row[..GAME3_DIM].copy_from_slice(g);
            row[GAME3_DIM..o0].copy_from_slice(&w.seats[r * SEAT3_DIM..(r + 1) * SEAT3_DIM]);
            let s = usize::from(enc.seat_ids[r]);
            if s < SEATS3 {
                let own = &w.pools[s * pw..(s + 1) * pw];
                ke(narrow(lv, own, cfg.pool_shift, &mut row[o0..o1]))?;
                let oth = &mut w.tc[..pw];
                for ((o, &t), &ow) in oth.iter_mut().zip(&w.total[..pw]).zip(own) {
                    *o = t - ow;
                }
                ke(narrow(lv, oth, cfg.pool_shift, &mut row[o1..o2]))?;
                row[o2..].copy_from_slice(&w.sinc[s * d..(s + 1) * d]);
            } else {
                row[o0..o1].fill(0);
                ke(narrow(lv, &w.total[..pw], cfg.pool_shift, &mut row[o1..o2]))?;
                row[o2..].fill(0);
            }
        }
        Ok(())
    }
    fn trunk(&self, c: (&[u8], EncodedV3, Heads), w: &mut Work<'_>, o: &mut Out<'_>) -> Res<usize> {
        let (g, enc, want) = c;
        let (lv, l, cfg) = (self.level, &self.l, self.l.cfg);
        let (dh, sin, tin) = (cfg.d_hid, cfg.seat_in(), cfg.trunk_in());
        let seats = usize::from(self.info.heads[self.value].len);
        let m = enc.seats.min(seats);
        if m > 0 {
            let tmp = core::mem::take(&mut w.tb);
            let mut b = &mut *tmp;
            let (seat_in, seat_h) = (take(&mut b, m * sin), take(&mut b, m * dh));
            let (ctx, tr_in) = (take(&mut b, dh), take(&mut b, m * tin));
            self.fill_seats((g, enc, m), seat_in, w)?;
            ke(l.seat_enc.act(lv, seat_in, m, &mut w.acc[..m * dh], seat_h))?;
            let ctx_acc = &mut w.tc[..dh];
            ctx_acc.fill(0);
            seat_h.chunks_exact(dh).for_each(|hr| add_u8(ctx_acc, hr));
            ke(narrow(lv, ctx_acc, cfg.ctx_shift, ctx))?;
            for r in 0..m {
                let dst = &mut tr_in[r * tin..(r + 1) * tin];
                dst[..dh].copy_from_slice(&seat_h[r * dh..(r + 1) * dh]);
                dst[dh..].copy_from_slice(ctx);
            }
            let tout = &mut w.trunk[..m * dh];
            ke(l.trunk.act(lv, tr_in, m, &mut w.acc[..m * dh], tout))?;
            for row in tout.chunks_exact_mut(dh) {
                ke(l.ln_trunk.apply_u7_in_place(lv, row))?;
            }
            w.tb = tmp;
        }
        if want.has(self.value) {
            let dst = &mut o.cells[self.info.offset(self.value)..][..seats];
            dst.fill(0);
            if m == 0 {
                equal_shares(dst);
            } else {
                let logits = &mut w.tc[..m];
                ke(l.val_head.acc(lv, &w.trunk[..m * dh], m, logits))?;
                ke(softmax_q16(logits, l.val_head.shift, &mut dst[..m]))?;
            }
        }
        Ok(m)
    }

    fn pol(
        &self,
        c: (EncodedV3, usize, Heads, Option<&[u16]>),
        add_opt: impl FnOnce(&[(i32, [u8; 4])], &mut [i32]) -> Res,
        w: &mut Work<'_>,
        o: &mut Out<'_>,
    ) -> Res {
        let (enc, m, want, wanted) = c;
        let Some(pol) = self.policy.filter(|&p| want.has(p) && enc.options > 0) else {
            return Ok(());
        };
        let (lv, l, cfg, n) = (self.level, &self.l, self.l.cfg, enc.options);
        let mut uniq = [0u16; 32];
        let sub = resolve_wanted(wanted, n, &mut uniq);
        if sub == Some(0) {
            return Ok(());
        }
        let k = sub.unwrap_or(n);
        let (d, dh, dopt, dpol) = (cfg.d_obj, cfg.d_hid, cfg.d_opt, cfg.d_pol);
        let (win, pin) = (cfg.opt_in(), cfg.pol1_in());
        let tmp = core::mem::take(&mut w.tb);
        let mut b = &mut *tmp;
        let (opt_in, opt_h) = (take(&mut b, n * win), take(&mut b, n * dopt));
        let (opt_g, opt_max, opt_mean) = (take(&mut b, n), take(&mut b, dopt), take(&mut b, dopt));
        let (pol1_in, pol1_h) = (take(&mut b, k * pin), take(&mut b, k * dpol));
        let ok =
            |oi: u16| (oi != NO_OBJ && usize::from(oi) < enc.objects).then_some(usize::from(oi));
        let pos = ok(enc.posing_obj);
        for j in 0..n {
            let dst = &mut opt_in[j * win..(j + 1) * win];
            dst[..OPT3_DIM].copy_from_slice(&w.opts[j * OPT3_DIM..(j + 1) * OPT3_DIM]);
            let slots = [ok(w.refs[j][0]), ok(w.refs[j][1]), ok(w.refs[j][2]), pos];
            for (s, oi) in slots.into_iter().enumerate() {
                let sl = &mut dst[OPT3_DIM + s * d..OPT3_DIM + (s + 1) * d];
                copy_or_zero(sl, w.emb, oi, d);
            }
        }
        let acc = &mut w.acc[..n * dopt];
        ke(l.opt_enc.acc(lv, opt_in, n, acc))?;
        add_opt(&w.edges.opt_keys[..n], acc)?;
        ke(requant(lv, acc, l.opt_enc.mult, l.opt_enc.shift, opt_h))?;
        opt_g.fill(0);
        let osum = &mut w.tc[..dopt];
        ke(pool_sum(lv, opt_h, dopt, opt_g, osum))?;
        ke(pool_max(lv, opt_h, dopt, opt_g, opt_max))?;
        if cfg.opt_shift == 0 {
            let (ni, half) = (n as i32, (n as i32) / 2);
            for (dst_m, &s) in opt_mean.iter_mut().zip(osum.iter()) {
                *dst_m = ((s + half) / ni).clamp(0, 127) as u8;
            }
        } else {
            ke(narrow(lv, osum, cfg.opt_shift, opt_mean))?;
        }
        for r in 0..k {
            let j = sub.map_or(r, |_| usize::from(uniq[r]));
            fill_pol1_row(
                j,
                (dopt, dh, m),
                (opt_h, opt_mean, opt_max),
                (w.oseats, w.trunk),
                &mut pol1_in[r * pin..(r + 1) * pin],
            );
        }
        ke(l.pol1.act(lv, pol1_in, k, &mut w.acc[..k * dpol], pol1_h))?;
        let head = match route_policy_head(&w.opts[..OPT3_DIM]) {
            PolicyHead::Priority => &l.pol_priority,
            PolicyHead::Target => &l.pol_target,
            PolicyHead::Binary => &l.pol_binary,
        };
        let out_pol = &mut o.cells[self.info.offset(pol)..][..n];
        if let Some(k) = sub {
            let logits = &mut w.acc[..k];
            ke(head.acc(lv, pol1_h, k, logits))?;
            rescale_policy_logits(logits, head.shift);
            for (&u, &z) in uniq[..k].iter().zip(logits.iter()) {
                out_pol[usize::from(u)] = z;
            }
        } else {
            ke(head.acc(lv, pol1_h, n, out_pol))?;
            rescale_policy_logits(out_pol, head.shift);
        }
        w.tb = tmp;
        Ok(())
    }

    fn add_opt_keys(&self, opt_keys: &[(i32, [u8; 4])], acc: &mut [i32]) -> Res {
        let rows = self.l.opt_table.rows();
        if rows == 0 {
            return Ok(());
        }
        for (&(key, [c, a, f, m]), acc_row) in
            opt_keys.iter().zip(acc.chunks_exact_mut(self.l.cfg.d_opt))
        {
            ke(self
                .l
                .opt_table
                .add(self.level, option_row(key, (c, a, f, m), rows), acc_row))?;
        }
        Ok(())
    }

    /// Evaluates `x` with an explicit `posing_obj` index (`NO_OBJ` for standard `Obs`).
    pub fn eval_obs(
        &self,
        x: &Obs<'_>,
        posing_obj: u16,
        want: Heads,
        s: &mut Scratch,
        out: &mut Out<'_>,
    ) -> Res {
        self.eval_obs_mode(
            x,
            posing_obj,
            self.info.front == FRONT_KEYED_CARDLIB,
            want,
            s,
            out,
        )
    }

    /// Evaluates a `rows/4` keyed observation `x`, resolving `FaceFacts` and
    /// `CardLib` vectors by 31-bit `OBJ_CARD_KEY` even on unkeyed (`front = 3`
    /// or `front = 6`) nets.
    pub fn eval_obs_keyed(
        &self,
        x: &Obs<'_>,
        posing_obj: u16,
        want: Heads,
        s: &mut Scratch,
        out: &mut Out<'_>,
    ) -> Res {
        self.eval_obs_mode(x, posing_obj, true, want, s, out)
    }

    fn eval_obs_mode(
        &self,
        x: &Obs<'_>,
        posing_obj: u16,
        keyed_obs: bool,
        want: Heads,
        s: &mut Scratch,
        out: &mut Out<'_>,
    ) -> Res {
        self.info.check_call(want, s, out)?;
        x.check(self.l.cfg.schema()).map_err(|_| EvalError::Obs)?;
        let mut w = Work::new(s, &self.l.cfg, self.l.obj_in.k)?;
        let mut game = [0u8; GAME3_DIM];
        let facts = self
            .reads_facts()
            .then_some(self.facts.as_deref())
            .flatten();
        let mut enc = {
            let mut out_v3 = OutV3 {
                game: &mut game,
                seats: w.seats,
                objects: w.objs,
                groups: w.groups,
                options: w.opts,
                opt_refs: w.refs,
                opt_seats: w.oseats,
            };
            let mut e3 = w.edges.as_v3();
            let e = self.l.cfg.edges_enabled().then_some(&mut e3);
            let r = if keyed_obs {
                encode_obs_v3_edges_keyed(x.cells, x.rows, x.options, x.n, facts, &mut out_v3, e)
            } else {
                encode_obs_v3_edges(x.cells, x.rows, x.options, x.n, facts, &mut out_v3, e)
            };
            r.map_err(|_| EvalError::Obs)?
        };
        if self.uses_cardlib() {
            if keyed_obs {
                expand_objs_cardlib_obs_keyed(x.cells, enc.objects, facts, w.objs);
            } else {
                expand_objs_cardlib_obs(x.cells, enc.objects, facts, w.objs);
            }
        }
        enc.posing_obj = posing_obj;
        if self.l.card_table.rows() > 0 {
            let at = At::default();
            (0..enc.objects).for_each(|i| w.keys[i] = object_key(&at, x, i));
        }
        self.encode_board(enc, &mut w)?;
        let m = self.trunk((&game, enc, want), &mut w, out)?;
        let rows = self.l.opt_table.rows();
        let add_opt = |_: &[(i32, [u8; 4])], acc: &mut [i32]| -> Res {
            if rows > 0 {
                let at = At::default();
                for (j, a) in acc.chunks_exact_mut(self.l.cfg.d_opt).enumerate() {
                    let (k, v) = option_key(&at, x, j, enc.objects);
                    ke(self.l.opt_table.add(self.level, option_row(k, v, rows), a))?;
                }
            }
            Ok(())
        };
        self.pol((enc, m, want, None), add_opt, &mut w, out)
    }

    fn eval_view_impl(
        &self,
        v: &SeatView<'_>,
        p: Option<&Pending<'_>>,
        want: Heads,
        s: &mut Scratch,
        out: &mut Out<'_>,
    ) -> Res<usize> {
        self.info.check_call(want, s, out)?;
        let mut w = Work::new(s, &self.l.cfg, self.l.obj_in.k)?;
        let mut game = [0u8; GAME3_DIM];
        let facts = self
            .reads_facts()
            .then(|| {
                v.facts()
                    .or_else(|| p.and_then(|p| p.facts))
                    .or(self.facts.as_deref())
            })
            .flatten();
        let enc = {
            let mut out_v3 = OutV3 {
                game: &mut game,
                seats: w.seats,
                objects: w.objs,
                groups: w.groups,
                options: w.opts,
                opt_refs: w.refs,
                opt_seats: w.oseats,
            };
            let need_opt = self.l.opt_table.rows() > 0
                && p.is_some()
                && self.policy.is_some_and(|pol| want.has(pol));
            let (mut e3, opt_keys) = w.edges.as_v3_with_opt_keys();
            let e = self.l.cfg.edges_enabled().then_some(&mut e3);
            let mut k3 = KeysV3 {
                obj_keys: w.keys,
                opt_keys: if need_opt { opt_keys } else { &mut [] },
            };
            let k = self.l.cfg.keyed().then_some(&mut k3);
            encode_view_v3_with_edges_keys(v, p, facts, &mut out_v3, e, k)
                .map_err(|_| EvalError::Obs)?
        };
        if self.uses_cardlib() {
            let fb = self.facts.as_deref().filter(|f| f.cardlib_hash() != 0);
            expand_objs_cardlib_view_fallback(v, enc.objects, facts, fb, w.objs);
        }
        self.encode_board(enc, &mut w)?;
        let m = self.trunk((&game, enc, want), &mut w, out)?;
        let wanted = p.and_then(|p| p.wanted);
        self.pol(
            (enc, m, want, wanted),
            |opt_keys, acc| self.add_opt_keys(opt_keys, acc),
            &mut w,
            out,
        )?;
        Ok(enc.options)
    }
}

impl Model for Mlp3 {
    fn info(&self) -> &ModelInfo {
        &self.info
    }
    fn eval(&self, x: &Obs<'_>, want: Heads, s: &mut Scratch, out: &mut Out<'_>) -> Res {
        self.eval_obs(x, NO_OBJ, want, s, out)
    }
    fn eval_keyed_obs(&self, x: &Obs<'_>, want: Heads, s: &mut Scratch, out: &mut Out<'_>) -> Res {
        self.eval_obs_keyed(x, NO_OBJ, want, s, out)
    }
    fn eval_view(
        &self,
        v: &SeatView<'_>,
        p: Option<&Pending<'_>>,
        want: Heads,
        s: &mut Scratch,
        out: &mut Out<'_>,
    ) -> Option<Res<usize>> {
        Some(self.eval_view_impl(v, p, want, s, out))
    }
}

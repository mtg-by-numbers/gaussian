//! `rows/3` input encoding and `M4` targets for `attn/1` training.

use crate::Error;
use gx_encode::facts::CardFacts;
use gx_encode::rows::ROWS_2;
use gx_encode::rows::v3::{
    GAME3_DIM, NO_OBJ, NO_SEAT, OBJ3_DIM, OPT3_DIM, OutV3, SEAT3_DIM, encode_obs_v3,
};
use gx_infer::mlp::front::At;
use gx_infer::model::Obs;

/// One observation encoded via `rows/3` (`encode_obs_v3`), stored compactly as `u7` bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputV3 {
    /// Game features (`u7`).
    pub game: [u8; GAME3_DIM],
    /// Seat row count (`<= max_seats`).
    pub seats: usize,
    /// Each seat row's relative seat id (`0..8`) when present.
    pub seat_ids: Vec<Option<usize>>,
    /// Seat features (`seats * SEAT3_DIM` `u7`).
    pub seat: Vec<u8>,
    /// Object row count.
    pub objs: usize,
    /// Object features (`objs * OBJ3_DIM` `u7`).
    pub feats: Vec<u8>,
    /// Option row count.
    pub opts: usize,
    /// Option features (`opts * OPT3_DIM` `u7`).
    pub opt: Vec<u8>,
    /// Each option's `[subject, target, attacker]` object row indices (`NO_OBJ` if none).
    pub refs: Vec<[u16; 3]>,
    /// Each option's `[named_seat_row, viewer_seat_row]` (`NO_SEAT` if none).
    pub opt_seats: Vec<[u8; 2]>,
}

impl Default for InputV3 {
    fn default() -> Self {
        InputV3 {
            game: [0u8; GAME3_DIM],
            seats: 0,
            seat_ids: Vec::new(),
            seat: Vec::new(),
            objs: 0,
            feats: Vec::new(),
            opts: 0,
            opt: Vec::new(),
            refs: Vec::new(),
            opt_seats: Vec::new(),
        }
    }
}

/// Reusable per-thread scratch buffers for zero-allocation on-the-fly `rows/3` encoding.
#[derive(Clone, Debug)]
pub struct InputScratch {
    /// Decoded packed `cells` buffer (block-packed, before scatter into `ROWS_2` offsets).
    pub packed_cells: Vec<i32>,
    /// Unpacked `ROWS_2.cells()` buffer.
    pub cells: Vec<i32>,
    /// Decoded `options` buffer.
    pub options: Vec<i32>,
    /// Temporary `groups` buffer required by `OutV3`.
    pub groups: Vec<u8>,
    /// Reusable `InputV3` output buffer.
    pub input: InputV3,
}

impl Default for InputScratch {
    fn default() -> Self {
        InputScratch {
            packed_cells: Vec::new(),
            cells: vec![0; ROWS_2.cells()],
            options: Vec::new(),
            groups: Vec::new(),
            input: InputV3::default(),
        }
    }
}

impl InputV3 {
    /// Encodes `rows/2` observation `x` into `self` reusing internal buffers
    /// and `groups` scratch (zero per-sample allocations after warm-up).
    pub fn encode_into(
        &mut self,
        x: &Obs<'_>,
        max_seats: usize,
        facts: Option<&CardFacts>,
        groups: &mut Vec<u8>,
    ) -> Result<(), Error> {
        x.check(&ROWS_2)
            .map_err(|_| Error::Input("an observation outside rows/2"))?;
        let n_seats_obs = usize::from(x.rows[1]);
        let n_objs = usize::from(x.rows[2]);
        let n_opts = usize::from(x.n);

        self.game = [0u8; GAME3_DIM];
        self.seat.resize(n_seats_obs * SEAT3_DIM, 0);
        self.seat.fill(0);
        self.feats.resize(n_objs * OBJ3_DIM, 0);
        self.feats.fill(0);
        groups.resize(n_objs, 0);
        groups.fill(0);
        self.opt.resize(n_opts * OPT3_DIM, 0);
        self.opt.fill(0);
        self.refs.resize(n_opts, [NO_OBJ; 3]);
        self.refs.fill([NO_OBJ; 3]);
        self.opt_seats.resize(n_opts, [NO_SEAT; 2]);
        self.opt_seats.fill([NO_SEAT; 2]);

        let mut out = OutV3 {
            game: &mut self.game,
            seats: &mut self.seat,
            objects: &mut self.feats,
            groups,
            options: &mut self.opt,
            opt_refs: &mut self.refs,
            opt_seats: &mut self.opt_seats,
        };
        let enc = encode_obs_v3(x.cells, x.rows, x.options, x.n, facts, &mut out)
            .map_err(|_| Error::Input("rows/3 encode refused observation"))?;

        let m = enc.seats.min(max_seats);
        self.seats = m;
        self.objs = enc.objects;
        self.opts = enc.options;
        self.seat.truncate(m * SEAT3_DIM);
        self.feats.truncate(enc.objects * OBJ3_DIM);
        self.opt.truncate(enc.options * OPT3_DIM);
        self.refs.truncate(enc.options);
        self.opt_seats.truncate(enc.options);

        let at = At::default();
        self.seat_ids.clear();
        self.seat_ids.extend((0..m).map(|r| at.id(x, r)));
        Ok(())
    }

    /// Encodes `rows/2` observation `x` into `rows/3` `u7` features, optionally
    /// enriched with `CardFacts`, clamping the value head to `max_seats`.
    pub fn new(x: &Obs<'_>, max_seats: usize, facts: Option<&CardFacts>) -> Result<InputV3, Error> {
        let mut input = InputV3::default();
        let mut groups = Vec::new();
        input.encode_into(x, max_seats, facts, &mut groups)?;
        Ok(input)
    }

    /// Viewer's seat row index if present and `< self.seats`.
    #[inline]
    pub fn viewer_row(&self) -> Option<usize> {
        let vr = self.opt_seats.first().map_or(NO_SEAT, |s| s[1]);
        if vr != NO_SEAT && usize::from(vr) < self.seats {
            Some(usize::from(vr))
        } else {
            None
        }
    }
}

/// Targets for one `attn/1` sample (main value/policy + 4 `M4` auxiliary heads).
#[derive(Clone, Copy, Debug, Default)]
pub struct AttnTarget<'a> {
    /// Main value target per seat row (blended outcome + root; empty = skip value loss).
    pub value: &'a [f32],
    /// Policy visit distribution per option row (empty = skip policy loss).
    pub policy: &'a [f32],
    /// Option rows the policy softmax runs over (the search's root candidates);
    /// empty uses every row.
    pub policy_mask: &'a [bool],
    /// `aux_place2` soft distribution per seat row (empty = skip).
    pub place2: &'a [f32],
    /// `aux_surv` normalized survival fraction `[0, 1]` per seat row (empty = skip).
    pub surv: &'a [f32],
    /// `aux_lead4` `+4T` life+board lead delta per seat row (empty = skip).
    pub lead4: &'a [f32],
    /// `aux_opt_q` per-option search Q in pot units (empty = skip).
    pub opt_q: &'a [f32],
    /// Mask indicating which options in `opt_q` were visited (`true` = include in MSE).
    pub opt_q_mask: &'a [bool],
    /// Deterministic dropout seed for this sample (`None` = eval mode, no dropout).
    pub drop_seed: Option<u64>,
}

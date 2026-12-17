//! `rows/3` + 1-hop `EdgesV3` + optional `rows/4` key input encoding for `mlp/3`.

use gx_encode::facts::CardFacts;
use gx_encode::rows::v3::{
    EdgesV3, GAME3_DIM, NO_OBJ, NO_SEAT, OBJ3_DIM, OPT3_DIM, OutV3, SEAT3_DIM, SEATS3,
    encode_obs_v3_edges,
};
use gx_encode::rows::{MAX_TARGETS, ROWS_2, ROWS_4};
use gx_infer::mlp::dims::{Verb, object_key, option_key};
use gx_infer::mlp::front::At;
use gx_infer::model::Obs;

use crate::Error;
use crate::attn::data::AttnData;

/// One observation encoded for `mlp/3`: `rows/3` compact `u7` features, 1-hop
/// `EdgesV3` adjacency, `posing_obj`, and optional `rows/4` card/option keys.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mlp3Input {
    pub game: [u8; GAME3_DIM],
    pub seats: usize,
    pub seat_ids: [u8; SEATS3],
    pub seat: Vec<u8>,
    pub objs: usize,
    pub feats: Vec<u8>,
    pub groups: Vec<u8>,
    pub obj_attached: Vec<u16>,
    pub obj_blocking: Vec<u16>,
    pub obj_attack_seat: Vec<u8>,
    pub targets: Vec<(u16, u16)>,
    pub posing_obj: u16,
    pub opts: usize,
    pub opt: Vec<u8>,
    pub refs: Vec<[u16; 3]>,
    pub opt_seats: Vec<[u8; 2]>,
    /// Per-object `rows/4` card keys (empty when unkeyed).
    pub keys: Vec<i32>,
    /// Per-option `rows/4` `(card_key, verb)` pairs (empty when unkeyed).
    pub opt_keys: Vec<(i32, Verb)>,
}

impl Default for Mlp3Input {
    fn default() -> Self {
        Mlp3Input {
            game: [0u8; GAME3_DIM],
            seats: 0,
            seat_ids: [NO_SEAT; SEATS3],
            seat: Vec::new(),
            objs: 0,
            feats: Vec::new(),
            groups: Vec::new(),
            obj_attached: Vec::new(),
            obj_blocking: Vec::new(),
            obj_attack_seat: Vec::new(),
            targets: Vec::new(),
            posing_obj: NO_OBJ,
            opts: 0,
            opt: Vec::new(),
            refs: Vec::new(),
            opt_seats: Vec::new(),
            keys: Vec::new(),
            opt_keys: Vec::new(),
        }
    }
}

fn reset<T: Copy>(v: &mut Vec<T>, n: usize, val: T) {
    v.resize(n, val);
    v.fill(val);
}

impl Mlp3Input {
    /// Encodes observation `x` (`ROWS_4` when `keyed`, else `ROWS_2`) into
    /// `self`, reusing internal allocations. When `keyed`, `facts` are ignored
    /// (matching `gx_infer::mlp3`'s `FRONT_KEYED` contract).
    pub fn encode_into(
        &mut self,
        x: &Obs<'_>,
        max_seats: usize,
        facts: Option<&CardFacts>,
        keyed: bool,
        target_seats: &mut Vec<(u16, u8)>,
    ) -> Result<(), Error> {
        let schema = if keyed { &ROWS_4 } else { &ROWS_2 };
        x.check(schema)
            .map_err(|_| Error::Input("an observation outside mlp/3 schema"))?;
        let (ns, no, nop, mt) = (
            usize::from(x.rows[1]),
            usize::from(x.rows[2]),
            usize::from(x.n),
            usize::from(MAX_TARGETS),
        );
        self.game = [0u8; GAME3_DIM];
        reset(&mut self.seat, ns * SEAT3_DIM, 0);
        reset(&mut self.feats, no * OBJ3_DIM, 0);
        reset(&mut self.groups, no, 0);
        reset(&mut self.obj_attached, no, NO_OBJ);
        reset(&mut self.obj_blocking, no, NO_OBJ);
        reset(&mut self.obj_attack_seat, no, NO_SEAT);
        reset(&mut self.targets, mt, (0, 0));
        reset(target_seats, mt, (0, 0));
        reset(&mut self.opt, nop * OPT3_DIM, 0);
        reset(&mut self.refs, nop, [NO_OBJ; 3]);
        reset(&mut self.opt_seats, nop, [NO_SEAT; 2]);
        let enc_facts = if keyed { None } else { facts };
        let enc = {
            let mut out = OutV3 {
                game: &mut self.game,
                seats: &mut self.seat,
                objects: &mut self.feats,
                groups: &mut self.groups,
                options: &mut self.opt,
                opt_refs: &mut self.refs,
                opt_seats: &mut self.opt_seats,
            };
            let mut edges = EdgesV3 {
                obj_attached: &mut self.obj_attached,
                obj_blocking: &mut self.obj_blocking,
                obj_attack_seat: &mut self.obj_attack_seat,
                targets: &mut self.targets,
                target_seats,
            };
            encode_obs_v3_edges(
                x.cells,
                x.rows,
                x.options,
                x.n,
                enc_facts,
                &mut out,
                Some(&mut edges),
            )
            .map_err(|_| Error::Input("rows/3 edge encode refused observation"))?
        };
        let m = enc.seats.min(max_seats);
        (
            self.seats,
            self.seat_ids,
            self.objs,
            self.opts,
            self.posing_obj,
        ) = (m, enc.seat_ids, enc.objects, enc.options, enc.posing_obj);
        self.seat.truncate(m * SEAT3_DIM);
        self.feats.truncate(enc.objects * OBJ3_DIM);
        self.groups.truncate(enc.objects);
        self.obj_attached.truncate(enc.objects);
        self.obj_blocking.truncate(enc.objects);
        self.obj_attack_seat.truncate(enc.objects);
        self.targets.truncate(enc.n_targets);
        self.opt.truncate(enc.options * OPT3_DIM);
        self.refs.truncate(enc.options);
        self.opt_seats.truncate(enc.options);
        self.keys.clear();
        self.opt_keys.clear();
        if keyed {
            let at = At::default();
            self.keys
                .extend((0..enc.objects).map(|i| object_key(&at, x, i)));
            self.opt_keys
                .extend((0..enc.options).map(|j| option_key(&at, x, j, enc.objects)));
        }
        Ok(())
    }

    /// Encodes observation `x` into a fresh [`Mlp3Input`].
    pub fn new(
        x: &Obs<'_>,
        max_seats: usize,
        facts: Option<&CardFacts>,
        keyed: bool,
    ) -> Result<Self, Error> {
        let (mut input, mut ts) = (Mlp3Input::default(), Vec::new());
        input.encode_into(x, max_seats, facts, keyed, &mut ts)?;
        Ok(input)
    }
}

/// Reusable per-thread scratch buffers for zero-allocation on-the-fly `mlp/3`
/// encoding from [`AttnData`].
#[derive(Clone, Debug)]
pub struct Mlp3InputScratch {
    pub packed_cells: Vec<i32>,
    pub cells: Vec<i32>,
    pub options: Vec<i32>,
    pub target_seats: Vec<(u16, u8)>,
    pub input: Mlp3Input,
}

impl Default for Mlp3InputScratch {
    fn default() -> Self {
        Mlp3InputScratch {
            packed_cells: Vec::new(),
            cells: vec![0; ROWS_2.cells()],
            options: Vec::new(),
            target_seats: vec![(0, 0); usize::from(MAX_TARGETS)],
            input: Mlp3Input::default(),
        }
    }
}

/// Decodes sample `idx` from [`AttnData`] into `sc.input` (zero allocs after warm-up).
#[inline]
pub fn encode_data_sample(
    d: &AttnData,
    idx: usize,
    keyed: bool,
    sc: &mut Mlp3InputScratch,
) -> Result<(), Error> {
    let (rows, n_opts) =
        d.obs
            .decode_into(idx, &mut sc.packed_cells, &mut sc.cells, &mut sc.options)?;
    let obs = Obs {
        cells: &sc.cells,
        rows: &rows,
        options: &sc.options,
        n: n_opts,
    };
    sc.input.encode_into(
        &obs,
        usize::from(d.seats),
        d.facts.as_ref(),
        keyed,
        &mut sc.target_seats,
    )
}

/// Targets for one `mlp/3` training sample.
#[derive(Clone, Copy, Debug, Default)]
pub struct Mlp3Target<'a> {
    pub value: &'a [f32],
    pub policy: &'a [f32],
    pub policy_mask: &'a [bool],
}

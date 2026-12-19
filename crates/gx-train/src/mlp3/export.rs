//! `gxnet/2` export (with `GOLD` digests) and loading for `mlp/3`.

use gx_encode::Registry;
use gx_encode::rows::v3::{OBJ3_CARDLIB_DIM, OBJ3_DIM};
use gx_infer::Loaded;
use gx_infer::file::Archs;
use gx_infer::mlp3::{
    Cfg, FRONT, FRONT_CARDLIB, FRONT_KEYED, FRONT_KEYED_CARDLIB, FRONT_NO_FACTS, MAJOR, NAME,
    write_net,
};
use gx_infer::model::{ModelInfo, Uniform};
use gx_simd::Level;

use crate::Error;
use crate::mlp3::param::Mlp3Params;
use crate::mlp3::quant::Mlp3Quant;

/// Selects the `mlp/3` `front` version for `cfg`, `without_facts`, and `obj_dim`:
/// - `FRONT_KEYED_CARDLIB` (`7`) for keyed + `136`-wide `CardLib`,
/// - `FRONT_CARDLIB` (`6`) for unkeyed + `136`-wide `CardLib`,
/// - `FRONT_KEYED` (`4`) for keyed `72`-wide,
/// - `FRONT_NO_FACTS` (`5`) for unkeyed `72`-wide without `CardFacts`,
/// - `FRONT` (`3`) otherwise.
pub const fn front_for_obj_dim(cfg: &Cfg, without_facts: bool, obj_dim: usize) -> u32 {
    let cardlib = obj_dim == OBJ3_CARDLIB_DIM;
    match (cfg.keyed(), cardlib, without_facts) {
        (true, true, _) => FRONT_KEYED_CARDLIB,
        (true, false, _) => FRONT_KEYED,
        (false, true, _) => FRONT_CARDLIB,
        (false, false, true) => FRONT_NO_FACTS,
        (false, false, false) => FRONT,
    }
}

/// Selects the `mlp/3` `front` version for `cfg` and `without_facts` (default `72`-wide `obj_in`).
pub const fn front_for(cfg: &Cfg, without_facts: bool) -> u32 {
    front_for_obj_dim(cfg, without_facts, OBJ3_DIM)
}

fn build_file(q: &Mlp3Quant, name: &str, seats: u8, front: u32, gold: Option<[u64; 2]>) -> Vec<u8> {
    let schema = q.cfg.schema();
    let info = ModelInfo {
        name: name.to_owned(),
        arch: NAME.to_owned(),
        major: MAJOR,
        front,
        digest: 0,
        encoder: schema.name.to_owned(),
        encoder_hash: schema.hash(),
        vocab: None,
        heads: Uniform::heads(seats, schema),
        exact: true,
        scratch: 0,
        scratch_bytes: 0,
        gold,
    };
    write_net(&info, &q.cfg, &q.payloads())
}

/// Loads an exported `mlp/3` `gxnet/2` file at SIMD level `level`.
pub fn load(b: &[u8], level: Level) -> Result<Loaded, Error> {
    let archs = Archs::for_level(level);
    gx_infer::load(b, &Registry::builtin(), &archs)
        .map_err(|_| Error::Input("the exported mlp/3 net does not load"))
}

/// Quantises `p`, computes its `GOLD` digests through `gx_infer::kit::gold`
/// against `cfg.schema()` (`ROWS_4` when keyed, else `ROWS_2`), and returns
/// the final `gxnet/2` bytes.
pub fn export_gxnet2(
    p: &Mlp3Params,
    name: &str,
    seats: u8,
    without_facts: bool,
) -> Result<Vec<u8>, Error> {
    if !(1..=8).contains(&seats) {
        return Err(Error::Input("a value head of 1 to 8 seats"));
    }
    let q = Mlp3Quant::new(p)?;
    let front = front_for_obj_dim(&q.cfg, without_facts, p.obj_dim());
    let raw = build_file(&q, name, seats, front, None);
    let m = load(&raw, Level::SCALAR)?;
    let gold = gx_infer::kit::gold(m.as_ref(), q.cfg.schema())
        .map_err(|_| Error::Input("the integer mlp/3 net failed a fixed observation"))?;
    Ok(build_file(&q, name, seats, front, Some(gold)))
}

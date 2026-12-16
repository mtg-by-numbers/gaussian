//! `gxnet/2` export (with `GOLD` digests) and loading for `mlp/3`.

use gx_encode::Registry;
use gx_infer::Loaded;
use gx_infer::file::Archs;
use gx_infer::mlp3::{Cfg, FRONT, FRONT_KEYED, FRONT_NO_FACTS, MAJOR, NAME, write_net};
use gx_infer::model::{ModelInfo, Uniform};
use gx_simd::Level;

use crate::Error;
use crate::mlp3::param::Mlp3Params;
use crate::mlp3::quant::Mlp3Quant;

/// Selects the `mlp/3` `front` version for `cfg` and `without_facts`:
/// `FRONT_KEYED` (`4`) for `rows/4` tables, `FRONT_NO_FACTS` (`5`) for
/// unkeyed nets without `CardFacts`, else `FRONT` (`3`).
pub const fn front_for(cfg: &Cfg, without_facts: bool) -> u32 {
    if cfg.keyed() {
        FRONT_KEYED
    } else if without_facts {
        FRONT_NO_FACTS
    } else {
        FRONT
    }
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
    let front = front_for(&q.cfg, without_facts);
    let raw = build_file(&q, name, seats, front, None);
    let m = load(&raw, Level::SCALAR)?;
    let gold = gx_infer::kit::gold(m.as_ref(), q.cfg.schema())
        .map_err(|_| Error::Input("the integer mlp/3 net failed a fixed observation"))?;
    Ok(build_file(&q, name, seats, front, Some(gold)))
}

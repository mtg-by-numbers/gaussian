//! `gx-infer::tool`: the `gxnet` command, what a person or a trainer outside
//! the tree runs over a net file: `inspect`, `kit` and `uniform`.
//!
//! Design: [22-encoders.md](../../../docs/hld/22-encoders.md) ("Net tools");
//! module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! `cargo run -p gx-infer --example gxnet -- inspect FILE` prints the fixed
//! part, the section table, the header and whether [`load`] builds it;
//! `kit FILE` runs [`kit::check`] and prints the two fixed observations'
//! digests; `uniform SEATS FILE [ENCODER]` writes a [`Uniform`] net with its
//! `GOLD` section, the sample another language's reader starts from. A
//! refusal prints the Rust error's name ([`LoadError`], [`kit::Check`]).
//! [`run`] takes the registries, so a crate with its own encoders or
//! architectures wraps the same command.

use gx_encode::{Registry, Schema};

use crate::file::{Archs, LoadError, Spec, fnv, load, read, table, write};
use crate::kit;
use crate::model::{Model, Uniform};

const USAGE: &str = "usage: gxnet inspect FILE | kit FILE | uniform SEATS FILE [ENCODER]";

fn refused(e: &LoadError) -> String {
    format!("refused: {e:?}")
}

fn tag(t: [u8; 4]) -> String {
    t.iter().map(|&c| char::from(c)).collect()
}

/// The report of `inspect` over the bytes `b`, or the refusal that stopped
/// it, by name.
pub fn inspect(b: &[u8], reg: &Registry, archs: &Archs) -> Result<String, String> {
    let (minor, exact, sections) = table(b).map_err(|e| refused(&e))?;
    let digest = u64::from_le_bytes(b[16..24].try_into().unwrap_or_default());
    let class = if exact { "exact" } else { "float" };
    let mut out = format!(
        "gxnet/2 minor {minor}, {class}, {} bytes, digest {digest:#018x} checked\n",
        b.len()
    );
    for s in &sections {
        let crit = if s.flags & 1 != 0 { ", critical" } else { "" };
        out += &format!("section {} {} bytes{crit}\n", tag(s.tag), s.len);
    }
    let (net, _) = read(b, reg).map_err(|e| out.clone() + &refused(&e))?;
    let i = &net.info;
    let vocab = i
        .vocab
        .as_ref()
        .map_or("none".into(), |(n, h)| format!("{n} {h:#018x}"));
    out += &format!(
        "name {}, arch {}/{} front {}, encoder {} {:#018x}, vocab {vocab}\n",
        i.name, i.arch, i.major, i.front, i.encoder, i.encoder_hash
    );
    for h in &i.heads {
        out += &format!(
            "head {}: {:?} {} cells, {:?}, {:?}\n",
            h.name, h.shape, h.len, h.unit, h.norm
        );
    }
    for l in &net.layers {
        out += &format!(
            "layer kind {} k {} n {} at {} {} bytes\n",
            l.kind, l.k, l.n, l.at, l.len
        );
    }
    out += &match i.gold {
        Some([a, c]) => format!("gold {a:#018x} {c:#018x}\n"),
        None => "gold absent\n".into(),
    };
    match load(b, reg, archs) {
        Ok(m) => Ok(out + &format!("load: ok, {} output cells", m.info().out_cells())),
        Err(e) => Err(out + "load: " + &refused(&e)),
    }
}

/// FNV-1a 64 over the little-endian bytes of `cells`.
fn digest(cells: &[i32]) -> u64 {
    let b: Vec<u8> = cells.iter().flat_map(|c| c.to_le_bytes()).collect();
    fnv(&b)
}

/// The two fixed observations of `s`, one line each: row counts, option
/// count, the digests of the state and option cells, and the outputs'.
fn fixed(m: &dyn Model, s: &Schema) -> Result<String, String> {
    let g = kit::gold(m, s).map_err(|f| format!("kit: failed {:?}: {}", f.check, f.what))?;
    let mut out = String::new();
    for (k, g) in g.iter().enumerate() {
        let x = kit::fixed(s, k as u8);
        out += &format!(
            "fixed {k}: rows {:?}, n {}, cells {:#018x}, options {:#018x}, outputs {g:#018x}\n",
            x.rows,
            x.n,
            digest(&x.cells),
            digest(&x.options)
        );
    }
    Ok(out)
}

/// The model kit over the net `b` ([`kit::check`]), and the fixed
/// observations' digests; a failed check by its [`kit::Check`] name.
pub fn kit(b: &[u8], reg: &Registry, archs: &Archs) -> Result<String, String> {
    let (_, schema) = read(b, reg).map_err(|e| refused(&e))?;
    let m = load(b, reg, archs).map_err(|e| refused(&e))?;
    let r = kit::check(&*m, schema, &[]).map_err(|f| {
        format!(
            "kit: failed {:?} at observation {}: {}",
            f.check, f.obs, f.what
        )
    })?;
    let gold = if r.gold { "matched" } else { "absent" };
    Ok(format!(
        "kit: passed, {} observations, {} evals, {} batches, {} rotations, gold {gold}\n{}",
        r.observations,
        r.evals,
        r.batches,
        r.rotations,
        fixed(&*m, schema)?
    ))
}

/// A [`Uniform`] net for `seats` seats over seat encoder `encoder`, with
/// its `GOLD` section.
pub fn uniform(seats: u8, encoder: &str, reg: &Registry) -> Result<Vec<u8>, String> {
    let hash = reg.lookup(encoder).map_or(0, |e| e.schema().hash());
    let e = reg
        .resolve_seat(encoder, hash)
        .map_err(|e| format!("refused: Encoder({e:?})"))?;
    let s = e.schema();
    let u = Uniform::new(seats, s);
    let mut info = u.info().clone();
    info.gold = Some(kit::gold(&u, s).map_err(|f| format!("kit: failed {:?}", f.check))?);
    Ok(write(&Spec {
        info: &info,
        layers: &[],
        extra: &[],
    }))
}

/// The `gxnet` command over `argv` (without the program name): the report,
/// or the refusal or usage error.
pub fn run(argv: &[String], reg: &Registry, archs: &Archs) -> Result<String, String> {
    let arg = |i: usize| argv.get(i).map(String::as_str).ok_or(USAGE);
    let readf = |p: &str| std::fs::read(p).map_err(|e| format!("{p}: {e}"));
    match arg(0)? {
        "inspect" => inspect(&readf(arg(1)?)?, reg, archs),
        "kit" => kit(&readf(arg(1)?)?, reg, archs),
        "uniform" => {
            let seats: u8 = arg(1)?.parse().map_err(|_| USAGE)?;
            let path = arg(2)?;
            let b = uniform(seats, argv.get(3).map_or("rows/1", String::as_str), reg)?;
            std::fs::write(path, &b).map_err(|e| format!("{path}: {e}"))?;
            Ok(format!("wrote {path}, {} bytes", b.len()))
        }
        _ => Err(USAGE.into()),
    }
}

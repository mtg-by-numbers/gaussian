//! `gx-train gxnet eval-corpus`: exact CPU ground-truth evaluator over a
//! `gxtrain/1` corpus for bit-exact CPU-vs-GPU parity verification.
//!
//! Loads any registered `gxnet/2` net (`mlp/1`, `mlp/2`, `attn/1`, ...), runs
//! exact integer `Model::eval` on up to `limit` samples from a `.gxtrain`
//! corpus, optionally cross-checks against `Level::SCALAR`, and writes raw
//! little-endian `<i4` records:
//! `[n_seats(i32), shares[..n_seats](i32), n_opts(i32), logits[..n_opts](i32)]`.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gx_encode::facts::CardFacts;
use gx_encode::rows::{ROWS_2, ROWS_4};
use gx_infer::model::{Heads, Model, Obs, Out, Scratch};
use gx_simd::Level;

use crate::corpus::{self, Record};
use crate::mlp3::cli::{load_facts_and_cardlib, load_model_with_facts};

/// Summary returned by [`eval_corpus`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    /// Model architecture name and major version (`"mlp"`, `2`).
    pub arch: String,
    pub major: u16,
    /// SIMD level used for the primary evaluation.
    pub level: &'static str,
    /// Whether `Level::SCALAR` bit-exactness was cross-checked.
    pub checked_scalar: bool,
    /// Number of samples evaluated and written.
    pub samples: usize,
    /// Total bytes written to `out_path`.
    pub bytes: usize,
}

struct HeadsLayout {
    val_head: usize,
    pol_head: usize,
    val_off: usize,
    pol_off: usize,
    n_seats: usize,
}

fn heads_layout(m: &dyn Model) -> Result<HeadsLayout, String> {
    let info = m.info();
    let val_head = info
        .head("value")
        .ok_or_else(|| format!("net {}: missing `value` head", info.name))?;
    let pol_head = info
        .head("policy")
        .ok_or_else(|| format!("net {}: missing `policy` head", info.name))?;
    Ok(HeadsLayout {
        val_head,
        pol_head,
        val_off: info.offset(val_head),
        pol_off: info.offset(pol_head),
        n_seats: usize::from(info.heads[val_head].len),
    })
}

fn write_i32<W: Write>(w: &mut W, v: i32) -> Result<usize, String> {
    w.write_all(&v.to_le_bytes())
        .map_err(|e| format!("write failed: {e}"))?;
    Ok(4)
}

fn eval_one(
    rec: &Record,
    idx: usize,
    cells_buf: &mut [i32],
    layout: &HeadsLayout,
    primary: (&dyn Model, &mut Scratch, &mut [i32]),
    mut scalar: Option<(&dyn Model, &mut Scratch, &mut [i32])>,
) -> Result<(usize, usize), String> {
    rec.write_cells(cells_buf);
    let obs = Obs {
        cells: cells_buf,
        rows: &rec.rows,
        options: &rec.options,
        n: rec.n,
    };
    let n_opts = usize::from(rec.n);
    let want = if n_opts == 0 {
        Heads::one(layout.val_head)
    } else {
        Heads(Heads::one(layout.val_head).0 | Heads::one(layout.pol_head).0)
    };
    if primary.0.info().encoder == ROWS_4.name && !rec.keyed {
        return Err(format!(
            "sample {idx}: net requires rows/4 keyed corpus, got unkeyed rows/2"
        ));
    }
    let pres = if rec.keyed {
        primary
            .0
            .eval_keyed_obs(&obs, want, primary.1, &mut Out { cells: primary.2 })
    } else {
        primary
            .0
            .eval(&obs, want, primary.1, &mut Out { cells: primary.2 })
    };
    pres.map_err(|e| format!("sample {idx}: primary eval failed: {e:?}"))?;
    if let Some((sm, ss, so)) = scalar.as_mut() {
        let sres = if rec.keyed {
            sm.eval_keyed_obs(&obs, want, ss, &mut Out { cells: so })
        } else {
            sm.eval(&obs, want, ss, &mut Out { cells: so })
        };
        sres.map_err(|e| format!("sample {idx}: scalar eval failed: {e:?}"))?;
        let pv = &primary.2[layout.val_off..layout.val_off + layout.n_seats];
        let sv = &so[layout.val_off..layout.val_off + layout.n_seats];
        if pv != sv {
            return Err(format!(
                "sample {idx}: value head mismatch between detected level and scalar: {pv:?} vs {sv:?}"
            ));
        }
        let pp = &primary.2[layout.pol_off..layout.pol_off + n_opts];
        let sp = &so[layout.pol_off..layout.pol_off + n_opts];
        if pp != sp {
            return Err(format!(
                "sample {idx}: policy head mismatch between detected level and scalar: {pp:?} vs {sp:?}"
            ));
        }
    }
    Ok((layout.n_seats, n_opts))
}

fn write_record<W: Write>(
    writer: &mut W,
    out_buf: &[i32],
    layout: &HeadsLayout,
    n_seats: usize,
    n_opts: usize,
) -> Result<usize, String> {
    let mut bytes = write_i32(writer, n_seats as i32)?;
    for &v in &out_buf[layout.val_off..layout.val_off + n_seats] {
        bytes += write_i32(writer, v)?;
    }
    bytes += write_i32(writer, n_opts as i32)?;
    for &l in &out_buf[layout.pol_off..layout.pol_off + n_opts] {
        bytes += write_i32(writer, l)?;
    }
    Ok(bytes)
}

struct EvalBufs {
    scratch: Scratch,
    out: Vec<i32>,
    scalar: Option<(gx_infer::Loaded, Scratch, Vec<i32>)>,
    cells: Vec<i32>,
}

impl EvalBufs {
    fn new(model: &dyn Model, scalar_model: Option<gx_infer::Loaded>) -> Self {
        let info = model.info();
        let scalar = scalar_model.map(|m| {
            let s = Scratch::new(m.info());
            let o = vec![0i32; m.info().out_cells()];
            (m, s, o)
        });
        Self {
            scratch: Scratch::new(info),
            out: vec![0i32; info.out_cells()],
            scalar,
            cells: vec![0i32; ROWS_2.cells()],
        }
    }
}

/// Evaluates up to `limit` samples from `corpus_path` using `net_path` at
/// `level` (cross-checking against `Level::SCALAR` when `check_scalar` is
/// `true`) and writes raw `<i4` binary outputs to `out_path`.
pub fn eval_corpus(
    net_path: &Path,
    corpus_path: &Path,
    limit: usize,
    out_path: &Path,
    level: Level,
    check_scalar: bool,
) -> Result<Summary, String> {
    eval_corpus_with_facts(
        net_path,
        corpus_path,
        limit,
        out_path,
        level,
        check_scalar,
        None,
    )
}

/// Like [`eval_corpus`], attaching optional `facts` (compiled `CardFacts` +
/// `CardLib`) to `mlp/3` models before evaluation.
pub fn eval_corpus_with_facts(
    net_path: &Path,
    corpus_path: &Path,
    limit: usize,
    out_path: &Path,
    level: Level,
    check_scalar: bool,
    facts: Option<Arc<CardFacts>>,
) -> Result<Summary, String> {
    let net_bytes = std::fs::read(net_path).map_err(|e| format!("{}: {e}", net_path.display()))?;
    let model = load_model_with_facts(&net_bytes, level, facts.clone())
        .map_err(|e| format!("{}: {e}", net_path.display()))?;
    let scalar_model = check_scalar
        .then(|| {
            load_model_with_facts(&net_bytes, Level::SCALAR, facts)
                .map_err(|e| format!("{}: scalar {e}", net_path.display()))
        })
        .transpose()?;

    let info = model.info();
    let layout = heads_layout(model.as_ref())?;
    let (arch, major) = (info.arch.clone(), info.major);
    let mut bufs = EvalBufs::new(model.as_ref(), scalar_model);

    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let file = File::create(out_path).map_err(|e| format!("{}: {e}", out_path.display()))?;
    let mut writer = BufWriter::new(file);
    let (mut samples, mut bytes) = (0usize, 0usize);

    enum Stop {
        Limit,
        Err(String),
    }

    if limit > 0 {
        let paths: [PathBuf; 1] = [corpus_path.to_path_buf()];
        let stream_res = corpus::stream_games(&paths, |_seats, _one, recs| {
            for rec in recs {
                if samples >= limit {
                    return Err(Stop::Limit);
                }
                let sp = bufs
                    .scalar
                    .as_mut()
                    .map(|(m, s, o)| (&**m as &dyn Model, s, o.as_mut_slice()));
                let (n_seats, n_opts) = eval_one(
                    rec,
                    samples,
                    &mut bufs.cells,
                    &layout,
                    (model.as_ref(), &mut bufs.scratch, &mut bufs.out),
                    sp,
                )
                .map_err(Stop::Err)?;
                bytes += write_record(&mut writer, &bufs.out, &layout, n_seats, n_opts)
                    .map_err(Stop::Err)?;
                samples += 1;
            }
            Ok(())
        });
        match stream_res {
            Ok(_) | Err(Err(Stop::Limit)) => {}
            Err(Err(Stop::Err(e))) => return Err(e),
            Err(Ok(refusal)) => return Err(format!("{refusal}")),
        }
    }

    writer
        .flush()
        .map_err(|e| format!("{}: {e}", out_path.display()))?;
    Ok(Summary {
        arch,
        major,
        level: level.name(),
        checked_scalar: check_scalar,
        samples,
        bytes,
    })
}

/// CLI entrypoint for `gx-train gxnet eval-corpus NET CORPUS LIMIT OUT [--check-scalar] [--cards-dir DIR] [--cardlib PATH]`.
pub fn run_cli(args: &[String]) -> Result<(), String> {
    let mut check_scalar = false;
    let mut cards_dir: Option<PathBuf> = None;
    let mut cardlib: Option<PathBuf> = None;
    let mut pos: Vec<&str> = Vec::with_capacity(4);
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg == "--check-scalar" {
            check_scalar = true;
        } else if arg == "--cards-dir" {
            let v = it.next().ok_or("--cards-dir: needs a value")?;
            cards_dir = Some(PathBuf::from(v));
        } else if arg == "--cardlib" {
            let v = it.next().ok_or("--cardlib: needs a value")?;
            cardlib = Some(PathBuf::from(v));
        } else if arg.starts_with("--") {
            return Err(format!("gxnet eval-corpus: unknown flag {arg}"));
        } else {
            pos.push(arg.as_str());
        }
    }
    if pos.len() != 4 {
        return Err(
            "usage: gx-train gxnet eval-corpus NET CORPUS LIMIT OUT [--check-scalar] [--cards-dir DIR] [--cardlib PATH]"
                .to_owned(),
        );
    }
    let limit: usize = pos[2]
        .parse()
        .map_err(|_| format!("gxnet eval-corpus: invalid limit {:?}", pos[2]))?;
    let lv = Level::from_env().map_err(|e| format!("GX_SIMD: {e:?}"))?;
    let facts =
        load_facts_and_cardlib(false, cards_dir.as_deref(), cardlib.as_deref())?.map(Arc::new);
    let sum = eval_corpus_with_facts(
        Path::new(pos[0]),
        Path::new(pos[1]),
        limit,
        Path::new(pos[3]),
        lv,
        check_scalar,
        facts,
    )?;
    let check_note = if sum.checked_scalar {
        ", scalar=exact"
    } else {
        ""
    };
    println!(
        "gxnet eval-corpus: {} samples ({}/{}, level {}{check_note}) -> {} ({} bytes)",
        sum.samples, sum.arch, sum.major, sum.level, pos[3], sum.bytes
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_encode::Registry;
    use gx_infer::POT;
    use gx_infer::file::Archs;
    use gx_log::game::End;
    use gx_log::train::{Cand, Decision, Ending, Header, Shape, Writer};

    fn make_corpus_bytes() -> Vec<u8> {
        let shape = |b: &gx_encode::schema::Block| Shape {
            name: b.name.to_owned(),
            width: b.width() as u16,
            max: b.rows.max() as u16,
        };
        let h = Header {
            commit: "test".to_owned(),
            cards: "test".to_owned(),
            label: "test".to_owned(),
            record: 0,
            encoder: ROWS_2.name.to_owned(),
            hash: ROWS_2.hash(),
            seats: 4,
            one: POT as u64,
            blocks: ROWS_2.blocks.iter().map(shape).collect(),
            options: shape(&ROWS_2.options),
        };
        let mut out = Vec::new();
        gx_log::train::header(&h, &mut out);
        let mut w = Writer::default();
        for k in 0..2u8 {
            let x = gx_infer::kit::fixed(&ROWS_2, k);
            let n = usize::from(x.n);
            let cands = vec![Cand {
                option: 0,
                visits: 4,
                prior: (POT / 2) as u32,
                q: POT as i64 / 4,
            }];
            let d = Decision {
                at: u64::from(k),
                turn: u32::from(k) + 1,
                seat: 0,
                choice: 0,
                rows: &x.rows,
                cells: &x.cells,
                options: &x.options[..ROWS_2.option_cells(n)],
                cands: &cands,
                value: &[16_384; 4],
            };
            w.sample(&h, &d).expect("valid sample");
        }
        let end = Ending {
            seed: 1,
            rotation: 0,
            end: End::Over,
            turn: 5,
            place2: vec![2, 4, 6, 8],
            shares: vec![POT as u64, 0, 0, 0],
            left: vec![0, 5, 4, 3],
        };
        w.finish(&h, &end, &mut out).expect("valid frame");
        out
    }

    fn read_records(bytes: &[u8]) -> Vec<(Vec<i32>, Vec<i32>)> {
        let mut out = Vec::new();
        let mut i = 0;
        let next_i32 = |i: &mut usize| -> i32 {
            let v = i32::from_le_bytes(bytes[*i..*i + 4].try_into().unwrap());
            *i += 4;
            v
        };
        while i < bytes.len() {
            let n_seats = next_i32(&mut i) as usize;
            let shares: Vec<i32> = (0..n_seats).map(|_| next_i32(&mut i)).collect();
            let n_opts = next_i32(&mut i) as usize;
            let logits: Vec<i32> = (0..n_opts).map(|_| next_i32(&mut i)).collect();
            out.push((shares, logits));
        }
        assert_eq!(i, bytes.len());
        out
    }

    #[test]
    fn eval_corpus_matches_direct_eval_for_mlp1_and_attn1_with_scalar_check() {
        let dir = Path::new("target/gx-train-tests/eval-corpus");
        std::fs::create_dir_all(dir).expect("create test dir");
        let corpus_path = dir.join("sample.gxtrain");
        std::fs::write(&corpus_path, make_corpus_bytes()).expect("write corpus");

        let nets: [(&str, Vec<u8>); 2] = [
            ("mlp1", gx_infer::mlp::test_net(1, 4, None)),
            ("attn1", gx_infer::attn::test_net(1, 4, None)),
        ];
        let reg = Registry::builtin();
        let lv = Level::detect();

        for (tag, net_bytes) in nets {
            let net_path = dir.join(format!("{tag}.gxnet"));
            let out_path = dir.join(format!("{tag}.bin"));
            std::fs::write(&net_path, &net_bytes).expect("write net");

            let sum = eval_corpus(&net_path, &corpus_path, 10, &out_path, lv, true)
                .expect("eval_corpus succeeds");
            assert_eq!(sum.samples, 2, "{tag}");
            assert!(sum.checked_scalar);

            let raw = std::fs::read(&out_path).expect("read out.bin");
            assert_eq!(raw.len(), sum.bytes);
            let recs = read_records(&raw);
            assert_eq!(recs.len(), 2);

            // Compare bit-for-bit against direct Model::eval on the two fixed obs.
            let m = gx_infer::load(&net_bytes, &reg, &Archs::for_level(Level::SCALAR))
                .expect("load scalar");
            let layout = heads_layout(m.as_ref()).unwrap();
            let mut scratch = Scratch::new(m.info());
            let mut obuf = vec![0i32; m.info().out_cells()];
            let want = Heads(Heads::one(layout.val_head).0 | Heads::one(layout.pol_head).0);
            for (k, (shares, logits)) in recs.iter().enumerate() {
                let x = gx_infer::kit::fixed(&ROWS_2, k as u8);
                let obs = x.obs();
                m.eval(&obs, want, &mut scratch, &mut Out { cells: &mut obuf })
                    .unwrap();
                let exp_v = &obuf[layout.val_off..layout.val_off + layout.n_seats];
                let exp_p = &obuf[layout.pol_off..layout.pol_off + usize::from(x.n)];
                assert_eq!(shares.as_slice(), exp_v, "{tag} sample {k} shares");
                assert_eq!(logits.as_slice(), exp_p, "{tag} sample {k} logits");
                assert_eq!(shares.iter().sum::<i32>(), POT, "{tag} sample {k} pot");
            }

            // Limit=1 writes exactly one sample.
            let out1 = dir.join(format!("{tag}-1.bin"));
            let sum1 = eval_corpus(&net_path, &corpus_path, 1, &out1, lv, true)
                .expect("eval_corpus limit=1 succeeds");
            assert_eq!(sum1.samples, 1);
            let recs1 = read_records(&std::fs::read(&out1).unwrap());
            assert_eq!(recs1.len(), 1);
            assert_eq!(recs1[0], recs[0]);

            let _ = std::fs::remove_file(&net_path);
            let _ = std::fs::remove_file(&out_path);
            let _ = std::fs::remove_file(&out1);
        }
        let _ = std::fs::remove_file(&corpus_path);
    }
}

//! `gx-train score`: what nets and the search's own root value said about
//! recorded positions, beside how each game ended, one line a sample.
//!
//! Design: [search-bot](../../../docs/search-bot.md#nets-the-model-contract);
//! module map row `gx-train` in
//! [00-overview](../../../docs/hld/00-overview.md#module-map).
//!
//! A fit's held-out loss is against the target it trained toward, so losses of
//! two value targets do not compare. Every net scored here is read against the
//! same thing, the game's result, on the same samples, and the line carries the
//! game's seed, so a reader can average by game before it puts an interval on
//! anything (samples of one game share one result).
//!
//! A line holds the deciding seat's own share, in 0..=1, at each column: the
//! result, the search's root value (`-` at a sample no search scored) and
//! each net. Nets are read as a search reads them: the exported integer file.

use std::path::PathBuf;
use std::sync::Arc;

use gx_encode::facts::CardFacts;
use gx_encode::rows::{ROWS_2, ROWS_4};
use gx_infer::model::{Heads, Obs, POT};
use gx_infer::{Loaded, Out, Scratch};
use gx_log::game::End;
use gx_simd::Level;

use crate::corpus::{self, Record};
use crate::mlp3::cli::{load_facts_and_cardlib, load_model_with_facts};

/// The arguments of `gx-train score`.
pub const USAGE: &str = "\
usage: gx-train score --out TSV --net NET.gxn [--net NET.gxn]... [--cards-dir DIR] [--cardlib PATH] [--corpus DIR]... [FILE.gxtrain[.zst]...]";

/// One net, its value head and its buffers.
struct Scorer {
    net: Loaded,
    want: Heads,
    at: usize,
    sc: Scratch,
    cells: Vec<i32>,
}

impl Scorer {
    fn new(b: &[u8], level: Level, facts: Option<Arc<CardFacts>>) -> Result<Scorer, String> {
        let net = load_model_with_facts(b, level, facts)?;
        let info = net.info();
        let h = info.head("value").ok_or("no value head")?;
        let (want, at) = (Heads::one(h), info.offset(h));
        let (sc, cells) = (Scratch::new(info), vec![0; info.out_cells()]);
        Ok(Scorer {
            net,
            want,
            at,
            sc,
            cells,
        })
    }

    /// The share of the pot the net gives the seat whose view `x` is.
    fn own(&mut self, x: &Obs<'_>, keyed: bool) -> Result<f64, String> {
        let mut out = Out {
            cells: &mut self.cells,
        };
        let res = if keyed {
            self.net
                .eval_keyed_obs(x, self.want, &mut self.sc, &mut out)
        } else {
            self.net.eval(x, self.want, &mut self.sc, &mut out)
        };
        res.map_err(|e| format!("the net refused a record: {e:?}"))?;
        Ok(f64::from(self.cells[self.at]) / f64::from(POT))
    }
}

/// `r`'s own share of `v` (absolute seats), or none when nobody has any.
fn own_share(v: impl Iterator<Item = f64> + Clone, r: &Record) -> Option<f64> {
    let sum: f64 = v.clone().sum();
    let own = v.clone().nth(usize::from(r.seat))?;
    (sum > 0.0).then(|| own / sum)
}

/// Scores every sample of `files` with `nets` (name, file bytes): the table.
pub fn table(
    files: &[PathBuf],
    nets: &[(String, Vec<u8>)],
    level: Level,
) -> Result<String, String> {
    table_with_facts(files, nets, level, None)
}

/// Like [`table`], attaching optional `facts` (`CardFacts` + `CardLib`) to `mlp/3` nets.
pub fn table_with_facts(
    files: &[PathBuf],
    nets: &[(String, Vec<u8>)],
    level: Level,
    facts: Option<Arc<CardFacts>>,
) -> Result<String, String> {
    let mut scorers = Vec::with_capacity(nets.len());
    let mut out = String::from("seed\trotation\tseat\tturn\tend_turn\tend\tresult\troot");
    for (name, b) in nets {
        scorers.push(Scorer::new(b, level, facts.clone()).map_err(|e| format!("{name}: {e}"))?);
        out.push('\t');
        out.push_str(name);
    }
    out.push('\n');
    let mut cells = vec![0i32; ROWS_2.cells()];
    corpus::stream(files, |_, _, r| -> Result<(), String> {
        r.write_cells(&mut cells);
        let cell = |v: Option<f64>| v.map_or_else(|| "-".to_owned(), |v| format!("{v:.5}"));
        let end = match r.end {
            End::Over => "over",
            End::Capped => "capped",
            End::Stalled => "stalled",
        };
        let result = own_share(r.shares.iter().map(|&v| v as f64), &r);
        let root = own_share(r.root.iter().map(|&v| v.max(0) as f64), &r);
        out.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{end}\t{}\t{}",
            r.seed,
            r.rotation,
            r.seat,
            r.turn,
            r.end_turn,
            cell(result),
            cell(root)
        ));
        // No options: the value head alone is read.
        let x = Obs {
            cells: &cells,
            rows: &r.rows,
            options: &[],
            n: 0,
        };
        for s in &mut scorers {
            if s.net.info().encoder == ROWS_4.name && !r.keyed {
                return Err("a net that reads card keys needs a rows/4 corpus".to_owned());
            }
            out.push_str(&format!("\t{:.5}", s.own(&x, r.keyed)?));
        }
        out.push('\n');
        Ok(())
    })
    .map_err(|e| match e {
        Ok(refusal) => refusal.to_string(),
        Err(why) => why,
    })?;
    Ok(out)
}

/// Runs `gx-train score` over `args`: one line of what it wrote.
pub fn run(args: &[String], level: Level) -> Result<String, String> {
    let (mut out, mut nets, mut files) = (None, Vec::new(), Vec::new());
    let (mut cards_dir, mut cardlib) = (None, None);
    let mut it = args.iter();
    while let Some(f) = it.next() {
        if !f.starts_with("--") {
            files.push(PathBuf::from(f));
            continue;
        }
        let v = it.next().ok_or_else(|| format!("{f}: needs a value"))?;
        match f.as_str() {
            "--out" => out = Some(PathBuf::from(v)),
            "--net" => nets.push((
                v.clone(),
                std::fs::read(v).map_err(|e| format!("--net {v}: {e}"))?,
            )),
            "--cards-dir" => cards_dir = Some(PathBuf::from(v)),
            "--cardlib" => cardlib = Some(PathBuf::from(v)),
            "--corpus" => files
                .extend(corpus::files_in(v.as_ref()).map_err(|e| format!("--corpus {v}: {e}"))?),
            _ => return Err(format!("unknown flag {f}\n{USAGE}")),
        }
    }
    let out = out.ok_or(USAGE)?;
    if files.is_empty() {
        return Err(USAGE.to_owned());
    }
    let facts =
        load_facts_and_cardlib(false, cards_dir.as_deref(), cardlib.as_deref())?.map(Arc::new);
    let t = table_with_facts(&files, &nets, level, facts)?;
    std::fs::write(&out, &t).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(format!(
        "gx-train score: {} files, {} nets, {} samples, {}",
        files.len(),
        nets.len(),
        t.lines().count() - 1,
        out.display()
    ))
}

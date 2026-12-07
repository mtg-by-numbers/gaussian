//! `gx-train fit [settings] --out NET FILE...`: fits `mlp/1` to the
//! `gxtrain/1` files given (and those under each `--corpus DIR`, by name),
//! from `Params::init(seed)` or a warm start (`--init`: a `gxtw/1` float
//! checkpoint or a `gxnet/2` file, `gx_train::init`), exports it as a
//! `gxnet/2` file with its float checkpoint `<stem>.gxtw` beside it, and
//! prints the
//! run header (the corpus, its key and digests, the settings, the level and
//! threads), each epoch's training and held-out losses, the weight digest
//! and the file's FNV-1a 64, and the held-out agreement report
//! (`gx_train::fit`). `gx-train gxnet kit NET` is the `gxnet` command with
//! `mlp/1` registered: it loads a fitted net and checks its `GOLD`. The
//! level is `GX_SIMD`'s (`Level::from_env`); neither it nor `--threads`
//! changes a weight.

gx_alloc::install!();

use gx_encode::Registry;
use gx_infer::file::Archs;
use gx_infer::mlp::MlpArch;
use gx_simd::Level;
use gx_train::corpus;
use gx_train::fit::{self, CLAMPED_NAMES, Data, LrDecay, Settings, Value};
use gx_train::init;
use gx_train::param::{Layer, Params};
use gx_train::quant::Quant;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
usage: gx-train fit --out NET [settings] [--corpus DIR]... [FILE.gxtrain...]
       gx-train gxnet inspect|kit NET   (the gxnet command, mlp/1 registered)
  --out NET          the gxnet/2 file written, and its float checkpoint NET's stem .gxtw
  --corpus DIR       every *.gxtrain in DIR, by name; repeat for a window of runs
  --init FILE        start from a gxtw/1 checkpoint or a gxnet/2 file (fresh weights)
  --name NAME        the net's name (the file's stem)
  --cache DIR        the dense corpus cache (target/gx-train/cache)
  --no-cache         read cold, write no cache
  --seed N           initial weights and shuffle (1)
  --epochs N         passes over the training samples (8)
  --float-epochs N   the first N train the float pass, the rest the integer net (4)
  --batch N          samples a step (256)
  --lr X             Adam's learning rate (0.001)
  --lr-decay M       none | cosine, learning-rate schedule (none)
  --value-weight F   weight of the value loss (1.0)
  --policy-weight F  weight of the policy loss (1.0)
  --grad-clip F      global-norm gradient clip, 0 disables (0.0)
  --weight-decay F   decoupled AdamW weight decay, 0 disables (0.0)
  --holdout F        the fraction of games held out (0.1)
  --value T          outcome | root | mix:W, the value target (outcome)
  --agree N          held-out samples the report reads (1000)
  --threads N        threads a step runs on (the machine's, at most 16)";

/// A run's arguments.
struct Args {
    s: Settings,
    out: PathBuf,
    name: Option<String>,
    cache: Option<PathBuf>,
    files: Vec<PathBuf>,
    init: Option<PathBuf>,
}

fn num<T: core::str::FromStr>(flag: &str, v: &str) -> Result<T, String> {
    v.parse().map_err(|_| format!("{flag}: not a number: {v}"))
}

fn parse(args: &[String]) -> Result<Args, String> {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(16));
    let mut a = Args {
        s: Settings {
            threads,
            ..Settings::default()
        },
        out: PathBuf::new(),
        name: None,
        cache: Some(PathBuf::from("target/gx-train/cache")),
        files: Vec::new(),
        init: None,
    };
    let mut it = args.iter();
    while let Some(f) = it.next() {
        if !f.starts_with("--") {
            a.files.push(PathBuf::from(f));
            continue;
        }
        if f == "--no-cache" {
            a.cache = None;
            continue;
        }
        let v = it.next().ok_or_else(|| format!("{f}: needs a value"))?;
        let s = &mut a.s;
        match f.as_str() {
            "--out" => a.out = PathBuf::from(v),
            "--name" => a.name = Some(v.clone()),
            "--cache" => a.cache = Some(PathBuf::from(v)),
            "--corpus" => a
                .files
                .extend(corpus::files_in(Path::new(v)).map_err(|e| format!("--corpus {v}: {e}"))?),
            "--init" => a.init = Some(PathBuf::from(v)),
            "--seed" => s.seed = num(f, v)?,
            "--epochs" => s.epochs = num(f, v)?,
            "--float-epochs" => s.float_epochs = num(f, v)?,
            "--batch" => s.batch = num(f, v)?,
            "--lr" => s.lr = num(f, v)?,
            "--lr-decay" => {
                s.lr_decay = LrDecay::parse(v).ok_or_else(|| format!("--lr-decay: {v}"))?;
            }
            "--value-weight" => s.net.value = num(f, v)?,
            "--policy-weight" => s.net.policy = num(f, v)?,
            "--grad-clip" => s.grad_clip = num(f, v)?,
            "--weight-decay" => s.weight_decay = num(f, v)?,
            "--holdout" => s.holdout = num(f, v)?,
            "--agree" => s.agree = num(f, v)?,
            "--threads" => s.threads = num(f, v)?,
            "--value" => s.value = Value::parse(v).ok_or(format!("--value: {v}"))?,
            _ => return Err(format!("unknown flag {f}")),
        }
    }
    if a.out.as_os_str().is_empty() || a.files.is_empty() {
        return Err("--out NET and at least one corpus file".to_owned());
    }
    Ok(a)
}

fn print_layer_scales(p: &Params) -> Result<(), String> {
    let q = Quant::new(p).map_err(|e| e.to_string())?;
    println!("layer scales (float amax -> quant mult/shift):");
    for (lname, l) in [
        ("obj", Layer::Obj),
        ("seat", Layer::Seat),
        ("trunk", Layer::Trunk),
        ("value", Layer::Value),
        ("option", Layer::Option),
        ("policy", Layer::Policy),
    ] {
        let (lw, _) = p.layer(l);
        let amax = lw.iter().fold(0.0f32, |acc, &v| acc.max(v.abs()));
        let ql = q.layer(l);
        println!(
            "  {lname:<6} amax {amax:.5} -> mult {:>5} shift {:>2} (scale {:.3e})",
            ql.mult, ql.shift, ql.scale
        );
    }
    Ok(())
}

fn load_init(
    path: Option<&PathBuf>,
    seats: u8,
    s: &Settings,
) -> Result<(Params, Option<String>), String> {
    let Some(path) = path else {
        return Ok((Params::init(s.seed), None));
    };
    let b = std::fs::read(path).map_err(|e| format!("--init {}: {e}", path.display()))?;
    let p = init::load(&b, seats, &s.net).map_err(|e| format!("--init {}: {e}", path.display()))?;
    let msg = format!(
        "  warm start {} {:#018x}: weights {:#018x}",
        path.display(),
        gx_infer::file::fnv(&b),
        p.digest()
    );
    Ok((p, Some(msg)))
}

fn print_epoch(e: &fit::Epoch) {
    let pct = if e.held_top1.1 > 0 {
        100.0 * f64::from(e.held_top1.0) / f64::from(e.held_top1.1)
    } else {
        0.0
    };
    let sat = CLAMPED_NAMES
        .iter()
        .zip(&e.sat)
        .map(|(n, st)| format!("{n} {:.1}%/{:.1}%", st.zero_pct(), st.top_pct()))
        .collect::<Vec<_>>()
        .join(" ");
    println!(
        "epoch {:>3} {} lr {:.2e}: train value {:.4} policy {:.4} | held value {:.4} policy {:.4} top1 {}/{} ({:.1}%) | sat 0/top: {}",
        e.epoch,
        if e.quant { "quant" } else { "float" },
        e.lr,
        e.train.value,
        e.train.policy,
        e.held.value,
        e.held.policy,
        e.held_top1.0,
        e.held_top1.1,
        pct,
        sat
    );
}

fn run(a: &Args) -> Result<(), String> {
    let lv = Level::from_env().map_err(|e| format!("GX_SIMD: {e:?}"))?;
    let s = &a.s;
    let (key, cached, total, seats, digests, d) = if let Some(cache) = a.cache.as_deref() {
        let c = corpus::load(&a.files, Some(cache)).map_err(|e| e.to_string())?;
        let (key, cached, total, seats, digests) =
            (c.key, c.cached, c.records.len(), c.seats, c.digests.clone());
        let d = Data::from_corpus(c, s).map_err(|e| format!("a record: {e}"))?;
        (key, cached, total, seats, digests, d)
    } else {
        let (meta, d) = Data::load_stream(&a.files, s)?;
        (meta.key, false, meta.records, meta.seats, meta.digests, d)
    };
    println!(
        "gx-train fit: {} files, corpus key {:#018x} ({}), {} samples: train {}, held out {}; seats {}",
        a.files.len(),
        key,
        if cached { "cached" } else { "cold" },
        total,
        d.train.len(),
        d.held.len(),
        seats
    );
    for (p, dg) in a.files.iter().zip(&digests) {
        println!("  corpus {} {dg:#018x}", p.display());
    }
    let (p0, warm_msg) = load_init(a.init.as_ref(), seats, s)?;
    println!(
        "  seed {}, epochs {} ({} float), batch {}, lr {} ({}), wd {}, weights v={} p={}, grad-clip {}, holdout {}, value {}, agree {}; level {}, threads {}; init {:#018x}",
        s.seed,
        s.epochs,
        s.float_epochs.min(s.epochs),
        s.batch,
        s.lr,
        s.lr_decay,
        s.weight_decay,
        s.net.value,
        s.net.policy,
        s.grad_clip,
        s.holdout,
        s.value,
        s.agree,
        lv.name(),
        s.threads,
        p0.digest()
    );
    if let Some(msg) = warm_msg {
        println!("{msg}");
    }
    let base = fit::uniform_baseline(&s.net, &d, &d.held);
    println!(
        "  held out uniform baseline: value {:.4} policy {:.4}",
        base.value, base.policy
    );
    let mut each = print_epoch;
    let p = fit::fit_from(lv, s, &d, p0, &mut each).map_err(|e| e.to_string())?;
    let name = a.name.clone().unwrap_or_else(|| {
        let stem = a.out.file_stem().map(|s| s.to_string_lossy());
        stem.map_or_else(|| "net".to_owned(), |s| s.into_owned())
    });
    let r = fit::report_data(lv, s, &d, &p, &name).map_err(|e| e.to_string())?;
    std::fs::write(&a.out, &r.file).map_err(|e| format!("{}: {e}", a.out.display()))?;
    let ck = a.out.with_extension("gxtw");
    let w = init::write(&p, &s.net, seats);
    std::fs::write(&ck, &w).map_err(|e| format!("{}: {e}", ck.display()))?;
    println!(
        "weights {:#018x}, file {} {:#018x} ({} bytes), checkpoint {} {:#018x}",
        p.digest(),
        a.out.display(),
        gx_infer::file::fnv(&r.file),
        r.file.len(),
        ck.display(),
        gx_infer::file::fnv(&w)
    );
    print_layer_scales(&p)?;
    println!(
        "held out uniform baseline: value {:.4} policy {:.4}",
        base.value, base.policy
    );
    println!("held out, integer pass: {}", r.integer);
    println!("held out, float pass:   {}", r.float);
    println!(
        "held out, net policy argmax is the search's most visited: {}/{}",
        r.top1.0, r.top1.1
    );
    Ok(())
}

/// The `gxnet` command (`gx_infer::tool`) with `mlp/1` registered at the
/// level: its `kit` loads a fitted net and checks it against its `GOLD`.
fn gxnet(argv: &[String]) -> Result<(), String> {
    let lv = Level::from_env().map_err(|e| format!("GX_SIMD: {e:?}"))?;
    let mut archs = Archs::builtin();
    archs
        .register(Box::new(MlpArch { level: lv }))
        .map_err(|_| "mlp/1 registered twice".to_owned())?;
    let out = gx_infer::tool::run(argv, &Registry::builtin(), &archs)?;
    println!("{}", out.trim_end());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.split_first() {
        Some((cmd, rest)) if cmd == "fit" => parse(rest).and_then(|a| run(&a)),
        Some((cmd, rest)) if cmd == "gxnet" => gxnet(rest),
        _ => Err(USAGE.to_owned()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("gx-train: {e}");
            ExitCode::FAILURE
        }
    }
}

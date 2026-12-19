//! `gx-train fit [settings] --out NET FILE...`: fits `mlp/1` (`mlp/2` with
//! `--width` or `--card-rows`) to the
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

gx_alloc::install!(root);

use gx_encode::Registry;
use gx_infer::file::Archs;
use gx_infer::mlp::Dims;
use gx_simd::Level;
use gx_train::attn::{self, AttnData, AttnEpoch, AttnSettings, AttnTrainCfg};
use gx_train::corpus;
use gx_train::fit::{self, CLAMPED_NAMES, Data, LrDecay, Policy, Settings, Value};
use gx_train::init;
use gx_train::mlp3::{self, cli::Mlp3FlagSet};
use gx_train::param::{Params, set_dims};
use gx_train::quant::Quant;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
usage: gx-train fit --out NET [settings] [--corpus DIR]... [FILE.gxtrain...]
       gx-train score --out TSV --net NET... [--corpus DIR]... [FILE.gxtrain...]
       gx-train gxnet inspect|kit NET   (the gxnet command: mlp/1, mlp/2, mlp/3, attn/1)
       gx-train gxnet eval-corpus NET CORPUS LIMIT OUT [--check-scalar]
  --arch A           mlp | mlp3 | attn (mlp)
  --out NET          the gxnet/2 file written, plus float checkpoint (.gxtw for mlp, .gxm3 for mlp3)
  --corpus DIR       every *.gxtrain[.zst] in DIR, by name; repeat for a window of runs
  --eval-corpus DIR  explicit OOS eval *.gxtrain[.zst] dir (attn/mlp3: bypasses --holdout; mlp: with it)
  --eval FILE        explicit OOS eval .gxtrain[.zst] file (as --eval-corpus)
  --cards fixed      populate rows/3 CardFacts from fixed Commander decks (uses GX_ORACLE_DIR)
  --cards-dir DIR    compile every deck (.json/.txt/.dek) in DIR into keyed CardFacts (uses GX_ORACLE_DIR)
  --cardlib PATH     attach a frozen 64D GXCL v1 CardLib table (mlp3 front=6/7, obj_dim=136)
  --cardlib-drop F   modality dropout probability on the 64D CardLib lanes during training (0.0)
  --init FILE        warm start: gxtw/1 or gxnet/2 (mlp), or .gxm3 checkpoint (mlp3)
  --width EMB,HID    object and hidden widths (32,64 for mlp; 64,128 for mlp3)
  --card-rows N[,M]  card tables: N object rows, M option rows (N/4); needs rows/4 (0, mlp/mlp3)
  --edge-shift N     mlp3 1-hop edge shift: 0=mean, 1..=24=narrow, 255|off=disabled (0)
  --opt-shift N      mlp3 option-set mean shift: 0=exact mean, 1..=24=narrow (0)
  --name NAME        the net's name (the file's stem)
  --cache DIR        opt in to the dense corpus cache (off by default; streaming is faster)
  --no-cache         read cold, write no cache (default)
  --seed N           initial weights and shuffle (1)
  --epochs N         passes over the training samples (8 for mlp, 4 for attn)
  --float-epochs N   the first N train the float pass, the rest the integer net (4, mlp)
  --batch N          samples a step (256)
  --lr X             Adam's learning rate (0.001)
  --lr-decay M       none | cosine, learning-rate schedule (none for mlp, cosine for attn)
  --value-weight F   weight of the value loss (1.0 for mlp, 0.15 for attn)
  --policy-weight F  weight of the policy loss (1.0)
  --grad-clip F      global-norm gradient clip, 0 disables (0.0 for mlp, 1.0 for attn)
  --weight-decay F   decoupled AdamW weight decay, 0 disables (0.0 for mlp, 0.02 for attn)
  --holdout F        the fraction of games held out (0.1)
  --stride N         subsample every Nth training sample per game (1, attn)
  --best-epoch / --no-best-epoch  export best OOS epoch instead of final (enabled, attn)
  --value T          outcome | root | mix:W | td[:L[:K]], value target (outcome; td defaults 0.7:8)
  --root-leaf-weight W  undo the net leaf's softmax at weight W in root values, 0 off (0, mlp)
  --policy T         visits | completed-q[:[V:]S] | none, policy target (visits)
  --policy-cands / --no-policy-cands  policy softmax over root candidates only (enabled, mlp)
  --val-drop F       attn M4 value trunk dropout (0.35)
  --val-smooth F     attn M4 value label smoothing (0.15)
  --val-mix F        attn M4 root-value blend weight (0.25)
  --aux / --no-aux   enable/disable attn M4 auxiliary heads (enabled)
  --aux-place2 F     attn M4 aux_place2 weight (0.5)
  --aux-surv F       attn M4 aux_surv weight (0.25)
  --aux-lead4 F      attn M4 aux_lead4 weight (0.3)
  --aux-opt-q F      attn M4 aux_opt_q weight (0.25)
  --agree N          held-out samples the report reads (1000)
  --checks N         held-out checks a pass; export the best, not the last step (0, mlp)
  --threads N        threads a step runs on (the machine's, at most 16)";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Arch {
    #[default]
    Mlp,
    Mlp3,
    Attn,
}

/// A run's arguments.
#[derive(Default)]
struct Args {
    arch: Arch,
    s: Settings,
    attn_cfg: AttnTrainCfg,
    flags: Mlp3FlagSet,
    out: PathBuf,
    name: Option<String>,
    cache: Option<PathBuf>,
    files: Vec<PathBuf>,
    eval_files: Vec<PathBuf>,
    cards_fixed: bool,
    cards_dir: Option<PathBuf>,
    cardlib: Option<PathBuf>,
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
        flags: Mlp3FlagSet {
            stride: 1,
            best_epoch: true,
            ..Mlp3FlagSet::default()
        },
        ..Args::default()
    };
    let mut it = args.iter();
    while let Some(f) = it.next() {
        if !f.starts_with("--") {
            a.files.push(PathBuf::from(f));
            continue;
        }
        if switch(&mut a, f) {
            continue;
        }
        let v = it.next().ok_or_else(|| format!("{f}: needs a value"))?;
        if !(set_path_flag(&mut a, f, v)?
            || set_train_flag(&mut a, f, v)?
            || set_attn_flag(&mut a, f, v)?)
        {
            return Err(format!("unknown flag {f}"));
        }
    }
    if a.out.as_os_str().is_empty() || a.files.is_empty() {
        return Err("--out NET and at least one corpus file".to_owned());
    }
    Ok(a)
}

/// Applies a flag that takes no value; `false` when `f` is not one.
fn switch(a: &mut Args, f: &str) -> bool {
    match f {
        "--no-cache" => a.cache = None,
        "--aux" => a.attn_cfg.aux = true,
        "--no-aux" => a.attn_cfg.aux = false,
        "--best-epoch" => a.flags.best_epoch = true,
        "--no-best-epoch" => a.flags.best_epoch = false,
        "--policy-cands" => a.s.cand_mask = true,
        "--no-policy-cands" => a.s.cand_mask = false,
        _ => return false,
    }
    true
}

/// Applies an architecture, output, corpus, cards or init flag; `false`
/// when `f` is not one.
fn set_path_flag(a: &mut Args, f: &str, v: &str) -> Result<bool, String> {
    match f {
        "--arch" => {
            a.arch = match v {
                "mlp" => Arch::Mlp,
                "mlp3" => Arch::Mlp3,
                "attn" => Arch::Attn,
                _ => return Err(format!("--arch: expected mlp, mlp3 or attn, got {v}")),
            };
        }
        "--out" => a.out = PathBuf::from(v),
        "--name" => a.name = Some(v.to_owned()),
        "--cache" => a.cache = Some(PathBuf::from(v)),
        "--corpus" => a
            .files
            .extend(corpus::files_in(Path::new(v)).map_err(|e| format!("--corpus {v}: {e}"))?),
        "--eval-corpus" => a
            .eval_files
            .extend(corpus::files_in(Path::new(v)).map_err(|e| format!("--eval-corpus {v}: {e}"))?),
        "--eval" => a.eval_files.push(PathBuf::from(v)),
        "--cards" => {
            if v == "fixed" {
                a.cards_fixed = true;
            } else {
                return Err(format!("--cards: expected fixed, got {v}"));
            }
        }
        "--cards-dir" => a.cards_dir = Some(PathBuf::from(v)),
        "--cardlib" => (a.cardlib, a.flags.cardlib) = (Some(PathBuf::from(v)), true),
        "--cardlib-drop" => a.flags.cardlib_drop = Some(num(f, v)?),
        "--init" => a.init = Some(PathBuf::from(v)),
        _ => return Ok(false),
    }
    Ok(true)
}

/// Applies a training-run flag (seed, schedule, weights, split, threads,
/// value target); `false` when `f` is not one.
fn set_train_flag(a: &mut Args, f: &str, v: &str) -> Result<bool, String> {
    let s = &mut a.s;
    match f {
        "--seed" => s.seed = num(f, v)?,
        "--epochs" => (s.epochs, a.flags.epochs) = (num(f, v)?, true),
        "--float-epochs" => (s.float_epochs, a.flags.float_epochs) = (num(f, v)?, true),
        "--batch" => s.batch = num(f, v)?,
        "--lr" => s.lr = num(f, v)?,
        "--lr-decay" => {
            s.lr_decay = LrDecay::parse(v).ok_or_else(|| format!("--lr-decay: {v}"))?;
            a.flags.lr_decay = true;
        }
        "--value-weight" => {
            let w = num(f, v)?;
            (s.net.value, a.attn_cfg.val_w, a.flags.val_w) = (w, w, true);
        }
        "--policy-weight" => {
            let w = num(f, v)?;
            (s.net.policy, a.attn_cfg.pol_w) = (w, w);
        }
        "--grad-clip" => (s.grad_clip, a.flags.grad_clip) = (num(f, v)?, true),
        "--weight-decay" => (s.weight_decay, a.flags.wd) = (num(f, v)?, true),
        "--width" | "--card-rows" => {
            set_dims(&mut s.dims, f, v)?;
            a.flags.width |= f == "--width";
        }
        "--holdout" => s.holdout = num(f, v)?,
        "--stride" => {
            let n: usize = num(f, v)?;
            if n == 0 {
                return Err("--stride: must be >= 1".to_owned());
            }
            a.flags.stride = n;
        }
        "--agree" => s.agree = num(f, v)?,
        "--checks" => s.checks = num(f, v)?,
        "--threads" => s.threads = num(f, v)?,
        "--value" => {
            s.value = Value::parse(v).ok_or(format!("--value: {v}"))?;
            a.flags.value = true;
        }
        "--root-leaf-weight" => s.root_leaf_weight = num(f, v)?,
        "--policy" => s.policy = Policy::parse(v).ok_or(format!("--policy: {v}"))?,
        _ => return Ok(false),
    }
    Ok(true)
}

/// Applies an `attn/1` value-regularisation or aux-weight flag; `false`
/// when `f` is not one.
fn set_attn_flag(a: &mut Args, f: &str, v: &str) -> Result<bool, String> {
    let c = &mut a.attn_cfg;
    match f {
        "--val-drop" => c.val_drop = num(f, v)?,
        "--val-smooth" => (c.val_smooth, a.flags.val_smooth) = (num(f, v)?, true),
        "--val-mix" => (c.val_mix, a.flags.val_mix) = (num(f, v)?, true),
        "--aux-place2" => c.aux_place2_w = num(f, v)?,
        "--aux-surv" => c.aux_surv_w = num(f, v)?,
        "--aux-lead4" => c.aux_lead4_w = num(f, v)?,
        "--aux-opt-q" => c.aux_opt_q_w = num(f, v)?,
        "--edge-shift" => a.flags.edge_shift = Some(mlp3::cli::parse_edge_shift(v)?),
        "--opt-shift" => a.flags.opt_shift = Some(num(f, v)?),
        _ => return Ok(false),
    }
    Ok(true)
}

fn load_init(
    path: Option<&PathBuf>,
    seats: u8,
    s: &Settings,
) -> Result<(Params, Option<String>), String> {
    if s.dims != Dims::V1 {
        println!("  mlp/2 {:?}: {} parameters", s.dims, s.dims.params());
    }
    let Some(path) = path else {
        return Ok((Params::init_of(s.dims, s.seed), None));
    };
    let b = std::fs::read(path).map_err(|e| format!("--init {}: {e}", path.display()))?;
    let p = init::load(&b, seats, s.dims, &s.net)
        .map_err(|e| format!("--init {}: {e}", path.display()))?;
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
    let mode = if e.quant { "quant" } else { "float" };
    println!(
        "epoch {:>3} {mode} lr {:.2e}: train value {:.4} policy {:.4} | held value {:.4} policy {:.4} top1 {}/{} ({pct:.1}%) | sat 0/top: {sat}",
        e.epoch,
        e.lr,
        e.train.value,
        e.train.policy,
        e.held.value,
        e.held.policy,
        e.held_top1.0,
        e.held_top1.1,
    );
    if let Some((loss, step)) = e.best {
        println!("  best check so far: held {loss:.4} at step {step}");
    }
}

fn print_attn_epoch(e: &AttnEpoch) {
    let ev = &e.eval;
    let q = if ev.q_samples > 0 {
        format!(" q_regret {:.3}pp", ev.q_regret_pp)
    } else {
        String::new()
    };
    let best = if e.best { " [best]" } else { "" };
    println!(
        "epoch {:>3} attn/1 lr {:.2e}: train val {:.4} pol {:.4} | eval brier_all {:.4} brier_t1_12 {:.4} pol_xe {:.4} pol_top1 {:.1}%{q}{best}",
        e.epoch,
        e.lr,
        e.train_val,
        e.train_pol,
        ev.brier_all,
        ev.brier_t1_12,
        ev.pol_xe,
        ev.pol_top1,
    );
}

fn attn_settings(a: &Args) -> Result<AttnSettings, String> {
    let f = &a.flags;
    if f.value && f.val_mix {
        return Err("--value and --val-mix cannot both be set".to_owned());
    }
    let mut cfg = a.attn_cfg;
    if !f.val_w {
        cfg.val_w = AttnTrainCfg::default().val_w;
    }
    let def = AttnSettings::default();
    fn pick<T>(set: bool, a: T, b: T) -> T {
        if set { a } else { b }
    }
    Ok(AttnSettings {
        seed: a.s.seed,
        epochs: pick(f.epochs, a.s.epochs, def.epochs),
        batch: a.s.batch,
        lr: a.s.lr,
        lr_decay: pick(f.lr_decay, a.s.lr_decay, def.lr_decay),
        grad_clip: pick(f.grad_clip, a.s.grad_clip, def.grad_clip),
        weight_decay: pick(f.wd, a.s.weight_decay, def.weight_decay),
        holdout: a.s.holdout,
        stride: f.stride,
        best_epoch: f.best_epoch,
        threads: a.s.threads,
        agree: a.s.agree,
        value: f.value.then_some(a.s.value),
        policy: a.s.policy,
        cand_mask: a.s.cand_mask,
        cfg,
    })
}

fn run_attn(a: &Args) -> Result<(), String> {
    let lv = Level::from_env().map_err(|e| format!("GX_SIMD: {e:?}"))?;
    let s = attn_settings(a)?;
    let facts = mlp3::cli::load_facts_and_cardlib(a.cards_fixed, None, None)?;
    let has_facts = facts.is_some();
    let d = if !a.eval_files.is_empty() {
        let (_, _, d) = AttnData::load_split_stream(&a.files, &a.eval_files, &s, facts)?;
        d
    } else {
        let (_, d) = AttnData::load_stream(&a.files, &s, facts)?;
        d
    };
    let mem_mb = d.mem_bytes() as f64 / (1024.0 * 1024.0);
    println!(
        "gx-train fit --arch attn: {} train files, {} eval files, train {}, held out {}, no-winner {} ({:.1}%); seats {}; facts {}; mem {:.1} MiB",
        a.files.len(),
        a.eval_files.len(),
        d.train.len(),
        d.held.len(),
        d.no_winner,
        100.0 * d.no_winner_share(),
        d.seats,
        if has_facts { "fixed" } else { "none" },
        mem_mb,
    );
    println!(
        "  seed {}, epochs {}, batch {}, stride {}, best-epoch {}, lr {} ({}), wd {}, grad-clip {}, val_w {}, pol_w {}, value {}, policy {}, val_drop {}, val_smooth {}, aux {}; level {}, threads {}",
        s.seed,
        s.epochs,
        s.batch,
        s.stride,
        s.best_epoch,
        s.lr,
        s.lr_decay,
        s.weight_decay,
        s.grad_clip,
        s.cfg.val_w,
        s.cfg.pol_w,
        s.resolved_value(),
        s.policy,
        s.cfg.val_drop,
        s.cfg.val_smooth,
        s.cfg.aux,
        lv.name(),
        s.threads,
    );
    let p = attn::fit(lv, &s, &d, print_attn_epoch).map_err(|e| e.to_string())?;
    let name = a.name.clone().unwrap_or_else(|| {
        let stem = a.out.file_stem().map(|s| s.to_string_lossy());
        stem.map_or_else(|| "attn".to_owned(), |s| s.into_owned())
    });
    let r = attn::report_parallel(lv, &d, &p, &name, s.threads).map_err(|e| e.to_string())?;
    std::fs::write(&a.out, &r.file).map_err(|e| format!("{}: {e}", a.out.display()))?;
    println!(
        "weights {:#018x}, file {} {:#018x} ({} bytes)",
        p.digest(),
        a.out.display(),
        gx_infer::file::fnv(&r.file),
        r.file.len(),
    );
    println!("held out, float vs i8 agreement: {}", r.agree);
    Ok(())
}

fn run_mlp3(a: &Args) -> Result<(), String> {
    let settings = mlp3::cli::build_settings(&a.s, &a.attn_cfg, &a.flags)?;
    let facts = mlp3::cli::load_facts_and_cardlib(
        a.cards_fixed,
        a.cards_dir.as_deref(),
        a.cardlib.as_deref(),
    )?;
    mlp3::cli::run_cli(mlp3::cli::Mlp3Cli {
        files: &a.files,
        eval_files: &a.eval_files,
        out: &a.out,
        name: a.name.as_deref(),
        init: a.init.as_deref(),
        facts,
        settings,
    })
}

fn run(a: &Args) -> Result<(), String> {
    match a.arch {
        Arch::Attn => return run_attn(a),
        Arch::Mlp3 => return run_mlp3(a),
        Arch::Mlp => {}
    }
    let lv = Level::from_env().map_err(|e| format!("GX_SIMD: {e:?}"))?;
    let s = &a.s;
    let (key, cached, total, seats, digests, mut d) = if let Some(cache) = a.cache.as_deref() {
        let c = corpus::load(&a.files, Some(cache)).map_err(|e| e.to_string())?;
        let (key, cached, total, seats, digests) =
            (c.key, c.cached, c.records.len(), c.seats, c.digests.clone());
        let d = Data::from_corpus(c, s).map_err(|e| format!("a record: {e}"))?;
        (key, cached, total, seats, digests, d)
    } else {
        let (meta, d) = Data::load_stream(&a.files, s)?;
        (meta.key, false, meta.records, meta.seats, meta.digests, d)
    };
    if !a.eval_files.is_empty() {
        let all = Settings { holdout: 1.0, ..*s };
        let (_, eval) = Data::load_stream(&a.eval_files, &all)?;
        d.hold(eval).map_err(|e| format!("--eval-corpus: {e}"))?;
    }
    println!(
        "gx-train fit: {} files, corpus key {:#018x} ({}), {} samples: train {}, held out {}, no-winner {} ({:.1}%); seats {}",
        a.files.len(),
        key,
        if cached { "cached" } else { "cold" },
        total,
        d.train.len(),
        d.held.len(),
        d.no_winner,
        100.0 * d.no_winner_share(),
        seats
    );
    for (p, dg) in a.files.iter().zip(&digests) {
        println!("  corpus {} {dg:#018x}", p.display());
    }
    let (p0, warm_msg) = load_init(a.init.as_ref(), seats, s)?;
    println!(
        "  seed {}, epochs {} ({} float), batch {}, lr {} ({}), wd {}, weights v={} p={}, grad-clip {}, holdout {}, value {}, root-leaf-weight {}, policy {}, policy-cands {}, agree {}; level {}, threads {}; init {:#018x}",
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
        s.root_leaf_weight,
        s.policy,
        s.cand_mask,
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
    print!("{}", Quant::new(&p).map_err(|e| e.to_string())?.scales(&p));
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

/// The `gxnet` command (`gx_infer::tool`) with `mlp/1`, `mlp/2`, `mlp/3` and
/// `attn/1` registered at the level: its `kit` loads a fitted net and checks it
/// against its `GOLD`, and `eval-corpus` dumps exact CPU outputs on a `.gxtrain` file.
fn gxnet(argv: &[String]) -> Result<(), String> {
    if let Some((sub, rest)) = argv.split_first()
        && sub == "eval-corpus"
    {
        return gx_train::eval_corpus::run_cli(rest);
    }
    let lv = Level::from_env().map_err(|e| format!("GX_SIMD: {e:?}"))?;
    let archs = Archs::for_level(lv);
    let out = gx_infer::tool::run(argv, &Registry::builtin(), &archs)?;
    println!("{}", out.trim_end());
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let done = match args.split_first() {
        Some((cmd, rest)) if cmd == "fit" => parse(rest).and_then(|a| run(&a)),
        Some((cmd, rest)) if cmd == "gxnet" => gxnet(rest),
        Some((cmd, rest)) if cmd == "score" => Level::from_env()
            .map_err(|e| format!("GX_SIMD: {e:?}"))
            .and_then(|lv| gx_train::score::run(rest, lv))
            .map(|line| println!("{line}")),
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

#[cfg(test)]
mod tests {
    use super::*;
    use gx_encode::rows::{ROWS_2, SEAT2_W};
    use gx_infer::kit::fixed;
    use gx_infer::mlp::ENCODER;
    use gx_log::game::End;
    use gx_log::train::{self as rec, Cand, Decision, Ending, Header, Shape, Writer};

    fn write_corpus(path: &Path) {
        const POT: u64 = 65_536;
        let shape = |b: &gx_encode::schema::Block| Shape {
            name: b.name.to_owned(),
            width: b.width() as u16,
            max: b.rows.max() as u16,
        };
        let h = Header {
            commit: "test".to_owned(),
            cards: "none".to_owned(),
            label: "fixture".to_owned(),
            record: 0,
            encoder: ENCODER.to_owned(),
            hash: ROWS_2.hash(),
            seats: 4,
            one: POT,
            blocks: ROWS_2.blocks.iter().map(shape).collect(),
            options: shape(&ROWS_2.options),
        };
        let (mut out, mut w) = (Vec::new(), Writer::default());
        rec::header(&h, &mut out);
        let mut x = fixed(&ROWS_2, 0);
        for s in 0..usize::from(x.rows[1]) {
            x.cells[ROWS_2.offset(1) + s * usize::from(SEAT2_W)] = s as i32;
        }
        let cands = [Cand {
            option: 0,
            visits: 4,
            prior: (POT / 2) as u32,
            q: 1_000,
        }];
        let value = [POT as i64 / 4; 4];
        for g in 1..=8u64 {
            let d = Decision {
                at: 0,
                turn: 1,
                seat: 0,
                choice: 0,
                rows: &x.rows,
                cells: &x.cells,
                options: &x.options,
                cands: &cands,
                value: &value,
            };
            w.sample(&h, &d).expect("sample");
            let end = Ending {
                seed: g,
                rotation: 0,
                end: End::Over,
                turn: 2,
                place2: vec![2, 5, 5, 5],
                shares: vec![POT, 0, 0, 0],
                left: vec![0; 4],
            };
            w.finish(&h, &end, &mut out).expect("game");
        }
        std::fs::write(path, out).expect("write corpus");
    }

    #[test]
    fn binary_installs_checking_allocator_for_kit_gold() {
        let bytes = gx_infer::Uniform::file(4, &ROWS_2);
        let m = gx_infer::load(
            &bytes,
            &Registry::builtin(),
            &Archs::for_level(Level::SCALAR),
        )
        .expect("uniform net loads");
        gx_infer::kit::gold(m.as_ref(), &ROWS_2)
            .expect("gx-train binary must install checking allocator for kit::gold");
    }

    #[test]
    fn fit_exports_a_net_that_passes_the_kit() {
        let base = std::env::var_os("TEST_TMPDIR")
            .or_else(|| option_env!("CARGO_TARGET_TMPDIR").map(Into::into))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("gx-train-bin-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let corpus = dir.join("run0.gxtrain");
        write_corpus(&corpus);
        let argv = |s: &str, out: &Path, c: &Path| -> Vec<String> {
            let mut v: Vec<String> = s.split_whitespace().map(str::to_owned).collect();
            v.extend([
                "--out".to_owned(),
                out.to_str().expect("utf-8").to_owned(),
                c.to_str().expect("utf-8").to_owned(),
            ]);
            v
        };
        let out = dir.join("net.gxn");
        let args = argv(
            "--no-cache --epochs 1 --float-epochs 0 --batch 4 --holdout 0.3 --value outcome --threads 1",
            &out,
            &corpus,
        );
        let parsed = parse(&args).expect("parse");
        assert!(parsed.s.cand_mask, "--policy-cands defaults on");
        let mut off = args.clone();
        off.extend(["--no-policy-cands", "--value", "td:0.7:8"].map(str::to_owned));
        let p_td = parse(&off).expect("parse td");
        assert!(!p_td.s.cand_mask && p_td.s.value == Value::td());
        run(&parsed).expect("fit exports a net");
        assert!(out.is_file() && out.with_extension("gxtw").is_file());
        gxnet(&["kit".to_owned(), out.to_str().expect("utf-8").to_owned()])
            .expect("gxnet kit accepts exported net");

        // End-to-end --arch mlp3 fit -> .gxn + .gxm3 -> warm-start -> gxnet kit.
        let m3 = dir.join("m3.gxn");
        let m3_args = argv(
            "--arch mlp3 --width 16,32 --edge-shift off --opt-shift 0 --epochs 2 --float-epochs 1 --batch 4 --holdout 0.3 --value td:0.7:8 --threads 1",
            &m3,
            &corpus,
        );
        run(&parse(&m3_args).expect("parse mlp3")).expect("fit mlp3");
        let ck = m3.with_extension("gxm3");
        assert!(
            m3.is_file() && ck.is_file(),
            "mlp3 net or checkpoint missing"
        );
        gxnet(&["kit".to_owned(), m3.to_str().expect("utf-8").to_owned()])
            .expect("gxnet kit accepts exported mlp/3 net");
        let mut warm = m3_args;
        warm.extend(["--init".to_owned(), ck.to_str().expect("utf-8").to_owned()]);
        run(&parse(&warm).expect("parse mlp3 warm")).expect("warm fit mlp3");
        let cf = parse(&argv(
            "--arch mlp3 --cards-dir d --cardlib l.bin --cardlib-drop 0.25",
            &m3,
            &corpus,
        ))
        .expect("parse cardlib flags");
        assert!(cf.cards_dir.is_some() && cf.cardlib.is_some() && cf.flags.cardlib);
        assert_eq!(cf.flags.cardlib_drop, Some(0.25));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

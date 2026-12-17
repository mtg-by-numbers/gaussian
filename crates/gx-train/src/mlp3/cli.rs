//! CLI driver (`gx-train fit --arch mlp3`) and `.gxm3` warm-start loader.

use std::path::{Path, PathBuf};

use gx_encode::facts::CardFacts;
use gx_infer::mlp::Dims;
use gx_infer::mlp3::{Cfg, EDGE_DISABLED};
use gx_simd::Level;

use crate::attn::AttnTrainCfg;
use crate::attn::data::AttnData;
use crate::fit::Settings;
use crate::mlp3::Mlp3TrainCfg;
use crate::mlp3::fit::{Mlp3Epoch, Mlp3Settings, fit_from, report};
use crate::mlp3::param::Mlp3Params;

/// Inputs for one `gx-train fit --arch mlp3` invocation.
pub struct Mlp3Cli<'a> {
    pub files: &'a [PathBuf],
    pub eval_files: &'a [PathBuf],
    pub out: &'a Path,
    pub name: Option<&'a str>,
    pub init: Option<&'a Path>,
    pub facts: Option<CardFacts>,
    pub settings: Mlp3Settings,
}

/// Optional CLI overrides parsed by `gx-train fit` that differ in default from `mlp/1`.
#[derive(Clone, Copy, Default)]
pub struct Mlp3FlagSet {
    pub epochs: bool,
    pub float_epochs: bool,
    pub lr_decay: bool,
    pub val_w: bool,
    pub val_smooth: bool,
    pub value: bool,
    pub val_mix: bool,
    pub grad_clip: bool,
    pub wd: bool,
    pub width: bool,
    pub edge_shift: Option<u8>,
    pub opt_shift: Option<u8>,
    pub stride: usize,
    pub best_epoch: bool,
}

/// Builds [`Mlp3Settings`] from shared `gx-train fit` flags and `mlp/3` overrides.
pub fn build_settings(
    s: &Settings,
    attn_cfg: &AttnTrainCfg,
    f: &Mlp3FlagSet,
) -> Result<Mlp3Settings, String> {
    if f.value && f.val_mix {
        return Err("--value and --val-mix cannot both be set".to_owned());
    }
    let def = Mlp3Settings::default();
    let mut cfg = Mlp3TrainCfg {
        val_w: if f.val_w {
            attn_cfg.val_w
        } else {
            def.cfg.val_w
        },
        pol_w: attn_cfg.pol_w,
        val_smooth: if f.val_smooth {
            attn_cfg.val_smooth
        } else {
            def.cfg.val_smooth
        },
        val_mix: attn_cfg.val_mix,
        ..def.cfg
    };
    let Dims {
        emb,
        hid,
        cards,
        opts,
    } = s.dims;
    if f.width {
        (
            cfg.model.d_obj,
            cfg.model.d_hid,
            cfg.model.d_opt,
            cfg.model.d_pol,
        ) = (emb, hid, emb, emb);
    }
    cfg.model.cards = u32::try_from(cards).map_err(|_| "--card-rows: cards exceeds u32")?;
    cfg.model.opts = u32::try_from(opts).map_err(|_| "--card-rows: opts exceeds u32")?;
    if let Some(sh) = f.edge_shift {
        cfg.model.edge_shift = sh;
    }
    if let Some(sh) = f.opt_shift {
        cfg.model.opt_shift = sh;
    }
    fn pick<T>(set: bool, a: T, b: T) -> T {
        if set { a } else { b }
    }
    Ok(Mlp3Settings {
        seed: s.seed,
        epochs: pick(f.epochs, s.epochs, def.epochs),
        float_epochs: pick(f.float_epochs, s.float_epochs, def.float_epochs),
        batch: s.batch,
        lr: s.lr,
        lr_decay: pick(f.lr_decay, s.lr_decay, def.lr_decay),
        grad_clip: pick(f.grad_clip, s.grad_clip, def.grad_clip),
        weight_decay: pick(f.wd, s.weight_decay, def.weight_decay),
        holdout: s.holdout,
        stride: f.stride.max(1),
        best_epoch: f.best_epoch,
        threads: s.threads,
        agree: s.agree,
        value: f.value.then_some(s.value),
        policy: s.policy,
        cand_mask: s.cand_mask,
        cfg,
    })
}

/// Parses `--edge-shift` (`0..=24`, `255`, or `off`).
pub fn parse_edge_shift(v: &str) -> Result<u8, String> {
    if v == "off" {
        return Ok(EDGE_DISABLED);
    }
    let n: u8 = v
        .parse()
        .map_err(|_| format!("--edge-shift: not a shift or 'off': {v}"))?;
    if n <= 24 || n == EDGE_DISABLED {
        Ok(n)
    } else {
        Err(format!(
            "--edge-shift: expected 0..=24, 255 or off, got {n}"
        ))
    }
}

/// Loads a `.gxm3` checkpoint if `init` is set, else initializes from `seed`.
pub fn load_init(
    init: Option<&Path>,
    cfg: Cfg,
    seed: u64,
) -> Result<(Mlp3Params, Option<String>), String> {
    let Some(path) = init else {
        let p = Mlp3Params::init(cfg, seed).map_err(|e| e.to_string())?;
        return Ok((p, None));
    };
    let bytes = std::fs::read(path).map_err(|e| format!("--init {}: {e}", path.display()))?;
    let p = Mlp3Params::load_checkpoint(&bytes)
        .map_err(|e| format!("--init {}: {e}", path.display()))?;
    if p.layout.cfg != cfg {
        return Err(format!(
            "--init {}: checkpoint cfg {:?} does not match requested {:?}",
            path.display(),
            p.layout.cfg,
            cfg
        ));
    }
    let msg = format!(
        "  warm start {} {:#018x}: weights {:#018x}",
        path.display(),
        gx_infer::file::fnv(&bytes),
        p.digest(),
    );
    Ok((p, Some(msg)))
}

fn print_epoch(e: &Mlp3Epoch) {
    let ev = &e.eval;
    let mode = if e.quant { "quant" } else { "float" };
    let q_str = if ev.q_samples > 0 {
        format!(" q_regret {:.3}pp", ev.q_regret_pp)
    } else {
        String::new()
    };
    let best = if e.best { " [best]" } else { "" };
    println!(
        "epoch {:>3} mlp/3 {mode} lr {:.2e}: train val {:.4} pol {:.4} | eval brier_all {:.4} brier_t1_12 {:.4} pol_xe {:.4} pol_top1 {:.1}%{q_str}{best}",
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

fn print_header(
    (n_train, n_eval): (usize, usize),
    s: &Mlp3Settings,
    d: &AttnData,
    p0: &Mlp3Params,
    (lv, has_facts, warm): (Level, bool, Option<&str>),
) {
    let mem_mb = d.mem_bytes() as f64 / (1024.0 * 1024.0);
    println!(
        "gx-train fit --arch mlp3: {n_train} train files, {n_eval} eval files, train {}, held out {}, no-winner {} ({:.1}%); seats {}; facts {}; mem {:.1} MiB",
        d.train.len(),
        d.held.len(),
        d.no_winner,
        100.0 * d.no_winner_share(),
        d.seats,
        if has_facts { "fixed" } else { "none" },
        mem_mb,
    );
    let m = s.cfg.model;
    println!(
        "  mlp/3 {}/{}/{}/{} shifts({},{},{},{}) tables({},{}) ({} params); seed {}, epochs {} ({} float), batch {}, stride {}, best-epoch {}, lr {} ({}), wd {}, grad-clip {}, val_w {}, pol_w {}, val_smooth {}, value {}, policy {}; level {}, threads {}; init {:#018x}",
        m.d_obj,
        m.d_hid,
        m.d_opt,
        m.d_pol,
        m.pool_shift,
        m.edge_shift,
        m.ctx_shift,
        m.opt_shift,
        m.cards,
        m.opts,
        p0.data.len(),
        s.seed,
        s.epochs,
        s.float_epochs.min(s.epochs),
        s.batch,
        s.stride,
        s.best_epoch,
        s.lr,
        s.lr_decay,
        s.weight_decay,
        s.grad_clip,
        s.cfg.val_w,
        s.cfg.pol_w,
        s.cfg.val_smooth,
        s.resolved_value(),
        s.policy,
        lv.name(),
        s.threads,
        p0.digest(),
    );
    if let Some(msg) = warm {
        println!("{msg}");
    }
}

/// Runs `gx-train fit --arch mlp3`, writing `<out>` (`gxnet/2`) and `<out>.gxm3`.
pub fn run_cli(c: Mlp3Cli<'_>) -> Result<(), String> {
    let lv = Level::from_env().map_err(|e| format!("GX_SIMD: {e:?}"))?;
    let mut s = c.settings;
    s.cfg.model.validate().map_err(str::to_owned)?;
    let has_facts = c.facts.is_some();
    s.cfg.without_facts = s.cfg.model.keyed() || !has_facts;
    let attn_s = s.to_attn_settings();
    let d = if !c.eval_files.is_empty() {
        AttnData::load_split_stream(c.files, c.eval_files, &attn_s, c.facts)?.2
    } else {
        AttnData::load_stream(c.files, &attn_s, c.facts)?.1
    };
    let (p0, warm) = load_init(c.init, s.cfg.model, s.seed)?;
    print_header(
        (c.files.len(), c.eval_files.len()),
        &s,
        &d,
        &p0,
        (lv, has_facts, warm.as_deref()),
    );
    let p = fit_from(lv, &s, &d, p0, print_epoch).map_err(|e| e.to_string())?;
    let name = c.name.map(str::to_owned).unwrap_or_else(|| {
        c.out
            .file_stem()
            .map_or_else(|| "mlp3".to_owned(), |s| s.to_string_lossy().into_owned())
    });
    let r = report(lv, &d, &p, s.cfg.without_facts, &name, s.threads).map_err(|e| e.to_string())?;
    std::fs::write(c.out, &r.file).map_err(|e| format!("{}: {e}", c.out.display()))?;
    let ck = c.out.with_extension("gxm3");
    let ck_bytes = p.save_checkpoint();
    std::fs::write(&ck, &ck_bytes).map_err(|e| format!("{}: {e}", ck.display()))?;
    println!(
        "weights {:#018x}, file {} {:#018x} ({} bytes), checkpoint {} {:#018x}",
        p.digest(),
        c.out.display(),
        gx_infer::file::fnv(&r.file),
        r.file.len(),
        ck.display(),
        gx_infer::file::fnv(&ck_bytes),
    );
    println!("held out, float vs i8 agreement: {}", r.agree);
    Ok(())
}

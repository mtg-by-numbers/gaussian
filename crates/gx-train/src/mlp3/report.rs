//! Float-vs-integer agreement checks and full export reports for `mlp/3`.

use gx_encode::rows::v3::OBJ3_CARDLIB_DIM;
use gx_infer::kit::Owned;
use gx_infer::model::{Model, Obs, Out, POT, Scratch};
use gx_simd::Level;

use crate::Error;
use crate::attn::data::AttnData;
use crate::export::Agreement;
use crate::finite;
use crate::mlp3::Mlp3TrainCfg;
use crate::mlp3::export::export_gxnet2;
use crate::mlp3::fit::{Mlp3Report, evaluate_parallel_with, first_max};
use crate::mlp3::fwd::{Mlp3Work, forward};
use crate::mlp3::input::{EncodeOpts, Mlp3Input, Mlp3Target};
use crate::mlp3::param::Mlp3Params;
use crate::mlp3::quant::Mlp3Quant;

/// Float-vs-integer agreement over `xs` (`facts = None`).
pub fn agreement(
    lv: Level,
    p: &Mlp3Params,
    m: &dyn Model,
    xs: &[Obs<'_>],
) -> Result<Agreement, Error> {
    agreement_with(lv, p, m, xs, None, p.layout.cfg.keyed(), false)
}

/// Float-vs-integer agreement over `xs` with explicit `facts`, `obs_keyed`, and
/// `without_facts`, exercising `FaceFacts` and `CardLib` lanes and routing
/// `rows/4` observations through [`Model::eval_keyed_obs`].
pub fn agreement_with(
    lv: Level,
    p: &Mlp3Params,
    m: &dyn Model,
    xs: &[Obs<'_>],
    facts: Option<&gx_encode::facts::CardFacts>,
    obs_keyed: bool,
    without_facts: bool,
) -> Result<Agreement, Error> {
    let info = m.info();
    let (seats, pol, keyed) = (info.heads[0].len, info.offset(1), p.layout.cfg.keyed());
    let cardlib = p.obj_dim() == OBJ3_CARDLIB_DIM;
    let (mut sc, mut cells, mut w) = (
        Scratch::new(info),
        vec![0i32; info.out_cells()],
        Mlp3Work::default(),
    );
    let c = Mlp3TrainCfg {
        model: p.layout.cfg,
        val_smooth: 0.0,
        cardlib,
        without_facts,
        ..Mlp3TrainCfg::default()
    };
    let opts = EncodeOpts {
        table_keyed: keyed,
        cardlib,
        obs_keyed,
        use_facts: !without_facts && (cardlib || !keyed),
    };
    let (mut a, mut sum) = (Agreement::default(), 0.0f64);
    for x in xs {
        let inp = Mlp3Input::new_opts(x, usize::from(seats), facts, opts)?;
        forward(lv, &c, (p, None), (&inp, &Mlp3Target::default()), &mut w)?;
        finite("shares", &w.val_probs)?;
        let res = if obs_keyed {
            m.eval_keyed_obs(x, info.all(), &mut sc, &mut Out { cells: &mut cells })
        } else {
            m.eval(x, info.all(), &mut sc, &mut Out { cells: &mut cells })
        };
        res.map_err(|_| Error::Input("the integer mlp/3 net refused an observation"))?;
        for (&f, &v) in w.val_probs.iter().zip(&cells) {
            let diff = (f64::from(f) * f64::from(POT) - f64::from(v)).abs();
            a.share_max = a.share_max.max(diff);
            sum += diff;
            a.shares += 1;
        }
        let n = usize::from(x.n);
        if n > 0 {
            a.decisions += 1;
            let same = first_max(&w.pol_logits[..n], &[]) == first_max(&cells[pol..pol + n], &[]);
            a.argmax_same += u32::from(same);
        }
        a.observations += 1;
    }
    a.share_mean = sum / f64::from(a.shares.max(1));
    Ok(a)
}

/// Exports `p` to `gxnet/2`, computes held-out metrics, and checks float-vs-i8 agreement.
pub fn report(
    lv: Level,
    d: &AttnData,
    p: &Mlp3Params,
    without_facts: bool,
    name: &str,
    threads: usize,
) -> Result<Mlp3Report, Error> {
    let file = export_gxnet2(p, name, d.seats, without_facts)?;
    let reg = gx_encode::Registry::builtin();
    let (net, schema) = gx_infer::file::read(&file, &reg)
        .map_err(|_| Error::Input("exported mlp/3 net could not be read"))?;
    let (l, val, pol) = gx_infer::mlp3::read_layers(&net, schema)
        .map_err(|_| Error::Input("exported mlp/3 layers invalid"))?;
    let mut loaded = gx_infer::mlp3::Mlp3::new(net.info, l, val, pol, lv);
    if let Some(f) = d.facts.clone() {
        loaded = loaded.with_facts(std::sync::Arc::new(f));
    }
    let obs: Vec<_> = d.agree_obs.iter().map(Owned::obs).collect();
    let agree = agreement_with(
        lv,
        p,
        &loaded,
        &obs,
        d.facts.as_ref(),
        d.keyed,
        without_facts,
    )?;
    let q = Mlp3Quant::new(p)?;
    let eval = evaluate_parallel_with(lv, (p, Some(&q)), (d, &d.held), without_facts, threads)?;
    Ok(Mlp3Report { file, agree, eval })
}

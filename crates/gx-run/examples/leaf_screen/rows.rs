//! The per-point rows of the leaf screen: one sibling point, and the scoring of a
//! finished game (a driver helper; no design page).

use super::*;

/// One sibling point: each search arm's choice, every edge's truth, and the
/// per-arm predictions, written as one row when the point is usable.
#[allow(clippy::too_many_arguments)]
pub(super) fn sibling_point(
    a: &Args,
    t: &Tables,
    seed: u64,
    live: &mut Live,
    last: Option<&Decision>,
    codes: &[u32],
    cands: &[u16],
    seat: usize,
    arms: &mut [search::Searcher<'_>],
    text: &mut String,
    sib: &mut [Vec<(Vec<f64>, Vec<f64>)>],
    picks: &mut [Vec<Pick>],
) {
    let choices: Vec<u16> = arms
        .iter_mut()
        .map(|s| s.choose(t, seed, live, last, codes))
        .collect();
    let (at, extra) = search::place(cands, &choices);
    let edges: Vec<u16> = cands.iter().chain(&extra).copied().collect();
    let all = truths(a, t, seed, live, &edges);
    let truths: Vec<f64> = all[..cands.len()]
        .iter()
        .copied()
        .collect::<Option<_>>()
        .unwrap_or_default();
    let mut preds: Vec<Vec<f64>> = vec![Vec::new(); a.arms.len()];
    let mut stacked = 0u32;
    for &i in cands {
        let mut edge = live.fork();
        if truths.is_empty() || edge.apply(t, i).is_err() {
            break;
        }
        if !edge.over && !edge.g.zone_slots(zone::stack(N)).is_empty() {
            stacked += 1;
        }
        for (k, spec) in a.arms.iter().enumerate() {
            preds[k].push(shares(a, t, seed, &edge, spec)[seat]);
        }
    }
    if truths.len() >= 2 && preds.iter().all(|p| p.len() == truths.len()) {
        let _ = write!(
            text,
            "{{\"t\":\"s\",\"seed\":{seed},\"k\":{},\"seat\":{seat},\"stacked\":{stacked},\"truth\":{}",
            live.decisions,
            list(&truths)
        );
        for (k, spec) in a.arms.iter().enumerate() {
            let _ = write!(text, ",\"{}\":{}", spec.name, list(&preds[k]));
            sib[k].push((preds[k].clone(), truths.clone()));
        }
        for (k, s) in arms.iter().enumerate() {
            let v = all[at[k]];
            let shown = v.map_or_else(|| "null".to_owned(), |x| format!("{x:.6}"));
            let _ = write!(
                text,
                ",\"{}\":{{\"i\":{},\"v\":{shown}}}",
                s.spec.name, at[k]
            );
            picks[k].push((truths.clone(), v, at[k] >= cands.len()));
        }
        text.push_str("}\n");
    }
}

#[allow(clippy::too_many_arguments)]
/// Score the calibration and sibling rows against the game's outcome.
pub(super) fn settle(
    a: &Args,
    seed: u64,
    live: &Live,
    cal: &[(u64, Vec<[f64; N]>)],
    sib: &[Vec<(Vec<f64>, Vec<f64>)>],
    picks: &[Vec<Pick>],
    sums: &mut [Sums],
    arms: &mut [search::Searcher<'_>],
    text: &mut String,
) {
    let y = stats::shares(&live.played());
    let _ = writeln!(
        text,
        "{{\"t\":\"y\",\"seed\":{seed},\"decisions\":{},\"over\":{},\"y\":{}}}",
        live.decisions,
        live.over,
        list(&y)
    );
    for (k_dec, per_arm) in cal {
        for (k, spec) in a.arms.iter().enumerate() {
            sums[k].brier.add(metrics::brier(&per_arm[k], &y));
            sums[k].log_loss.add(metrics::log_loss(&per_arm[k], &y));
            let _ = writeln!(
                text,
                "{{\"t\":\"c\",\"seed\":{seed},\"k\":{k_dec},\"arm\":\"{}\",\"p\":{}}}",
                spec.name,
                list(&per_arm[k])
            );
        }
    }
    for (k, rows_k) in sib.iter().enumerate() {
        for (pred, truth) in rows_k {
            if let Some(b) = metrics::top1(pred, truth) {
                sums[k].top1.add(if b { 1.0 } else { 0.0 });
            }
            if let Some(r) = metrics::regret(pred, truth) {
                sums[k].regret.add(r);
            }
            if let Some(x) = metrics::tau(pred, truth) {
                sums[k].tau.add(x);
            }
            let (lo, hi) = pred
                .iter()
                .fold((f64::MAX, f64::MIN), |(lo, hi), &x| (lo.min(x), hi.max(x)));
            sums[k].spread.add(hi - lo);
        }
    }
    for (s, p) in arms.iter_mut().zip(picks) {
        for (truth, v, outside) in p {
            s.sums.add(truth, *v, *outside);
        }
    }
}

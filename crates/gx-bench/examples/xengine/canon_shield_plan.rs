//! What the shields and the other preventions of one batch of damage do to
//! each source's damage (CR 615.7, 616.1), asked in the contract's order
//! (`canon.rs` "Replacement order"): first how the shields' amount is shared
//! among the sources, then, source by source, which effect applies next.

/// The damage one source deals the shielded player or permanent.
pub(super) struct Hit {
    /// Its canonical ref: the split is asked in ascending ref.
    pub(super) at: u16,
    pub(super) dealt: u32,
    /// Whether the shields apply to it.
    pub(super) shielded: bool,
    /// The other effects that apply to it, each preventing all of it.
    pub(super) others: Vec<usize>,
}

/// One shield with an amount: what is left of it, and its kind. Of two of one
/// kind with the same left it makes no difference which is used (CR 615.7).
#[derive(Clone, Copy)]
pub(super) struct Pool {
    pub(super) left: u32,
    pub(super) kind: usize,
}

/// An effect applied to one source's damage.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Op {
    /// Shield `.0` prevents `.1` of it.
    Shield(usize, u32),
    /// Another effect, by its number, prevents what is left of it.
    Other(usize),
}

/// A question to the affected player.
pub(super) enum Ask<'a> {
    /// How much of hit `.0` the shields prevent: a number of this range.
    Share(usize, std::ops::RangeInclusive<u32>),
    /// Which of these effects applies next (`Op::Shield` with no amount yet).
    Next(&'a [Op]),
}

/// What the shields may prevent of one source dealing `dealt`, `need` (at most
/// all the damage) left to prevent and `later` dealt by the sources after it.
fn split_range(need: u32, later: u32, dealt: u32) -> std::ops::RangeInclusive<u32> {
    need.saturating_sub(later)..=dealt.min(need)
}

/// Whether the shields can't prevent all the damage of `open` (hits of two
/// sources or more), so that they are shared out.
pub(super) fn contested(hits: &[Hit], open: &[usize], pools: &[Pool]) -> bool {
    let left: u32 = pools.iter().map(|p| p.left).sum();
    let meets = open.iter().filter(|&&i| hits[i].shielded);
    let total: u32 = meets.clone().map(|&i| hits[i].dealt).sum();
    left > 0 && left < total && meets.count() > 1
}

/// Asks how the shields are shared among `open`, and returns the hits with a
/// share and how much: those prevented whole first, then by ref.
fn share(
    hits: &[Hit],
    open: &[usize],
    pools: &[Pool],
    ask: &mut dyn FnMut(Ask<'_>) -> Option<u32>,
) -> Option<Vec<(usize, u32)>> {
    let mut by_ref: Vec<usize> = open.iter().copied().filter(|&i| hits[i].shielded).collect();
    by_ref.sort_unstable_by_key(|&i| hits[i].at);
    let mut need: u32 = pools.iter().map(|p| p.left).sum();
    let mut picks = Vec::new();
    for (n, &i) in by_ref.iter().enumerate() {
        let later = by_ref[n + 1..].iter().map(|&j| hits[j].dealt).sum();
        let x = ask(Ask::Share(i, split_range(need, later, hits[i].dealt)))?;
        need -= x;
        if x > 0 {
            picks.push((i, x));
        }
    }
    picks.sort_by_key(|&(i, x)| x < hits[i].dealt);
    Some(picks)
}

/// Applies effects to hit `i` until nothing of it or no effect is left; the
/// shields prevent at most `cap`.
fn settle(
    hit: &Hit,
    cap: u32,
    pools: &mut [Pool],
    ask: &mut dyn FnMut(Ask<'_>) -> Option<u32>,
) -> Option<Vec<Op>> {
    let (mut here, mut cap, mut ops) = (hit.dealt, cap, Vec::new());
    while here > 0 {
        let mut next: Vec<Op> = Vec::new();
        for (k, p) in pools.iter().enumerate() {
            let twin = pools[..k]
                .iter()
                .any(|q| q.kind == p.kind && q.left == p.left);
            if hit.shielded && cap > 0 && p.left > 0 && !twin {
                next.push(Op::Shield(k, 0));
            }
        }
        // Effects that each prevent all of it and do nothing else are not
        // ordered among themselves.
        if next.is_empty() {
            ops.extend(hit.others.first().map(|&o| Op::Other(o)));
            break;
        }
        next.extend(hit.others.iter().map(|&o| Op::Other(o)));
        let at = if next.len() > 1 {
            ask(Ask::Next(&next))? as usize
        } else {
            0
        };
        let Op::Shield(k, _) = next[at] else {
            ops.push(next[at]);
            break;
        };
        let x = pools[k].left.min(here).min(cap);
        ops.push(Op::Shield(k, x));
        pools[k].left -= x;
        (here, cap) = (here - x, cap - x);
    }
    Some(ops)
}

/// The effects applied to each of `hits`, given in the order they are dealt.
/// Shields another effect left unused are shared out again among the sources
/// still open (CR 616.1f). `None` once `ask` gives no answer.
pub(super) fn plan(
    hits: &[Hit],
    pools: &mut [Pool],
    ask: &mut dyn FnMut(Ask<'_>) -> Option<u32>,
) -> Option<Vec<Vec<Op>>> {
    let mut open: Vec<usize> = (0..hits.len()).collect();
    let mut out = vec![Vec::new(); hits.len()];
    while !open.is_empty() {
        let picks = if contested(hits, &open, pools) {
            share(hits, &open, pools, ask)?
        } else {
            open.iter().map(|&i| (i, hits[i].dealt)).collect()
        };
        for &(i, cap) in &picks {
            out[i] = settle(&hits[i], cap, pools, ask)?;
        }
        open.retain(|i| picks.iter().all(|p| p.0 != *i));
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::{Ask, Hit, Op, Pool, plan, split_range};

    /// CR 615.7: shield 3, sources dealing 2 and 2: the first may take 1 or
    /// 2 and the second then the rest; a shield that covers all asks nothing.
    #[test]
    fn split_range_spends_the_whole_shield() {
        assert_eq!(split_range(3, 2, 2), 1..=2);
        assert_eq!(split_range(1, 2, 2), 0..=1);
        assert_eq!(
            split_range(2, 0, 4),
            2..=2,
            "the last source takes the rest"
        );
        assert_eq!(split_range(4, 2, 2), 2..=2, "covered: one value, elided");
    }

    fn hit(at: u16, dealt: u32, others: &[usize]) -> Hit {
        Hit {
            at,
            dealt,
            shielded: true,
            others: others.to_vec(),
        }
    }

    /// Plans `hits` under shields of the amounts and kinds `pools`, each
    /// question answered from `say`, and returns the questions as text.
    fn run(hits: &[Hit], pools: &[(u32, usize)], say: &[u32]) -> (Vec<String>, Vec<Vec<Op>>) {
        let mut pools: Vec<Pool> = pools
            .iter()
            .map(|&(left, kind)| Pool { left, kind })
            .collect();
        let (mut asked, mut say) = (Vec::new(), say.iter());
        let out = plan(hits, &mut pools, &mut |a| {
            match a {
                Ask::Share(_, r) if r.start() == r.end() => return Some(*r.start()),
                Ask::Share(i, r) => asked.push(format!("{i} of {r:?}")),
                Ask::Next(ops) => asked.push(format!("{ops:?}")),
            }
            say.next().copied()
        });
        assert!(
            say.next().is_none(),
            "an answer nobody asked for: {asked:?}"
        );
        (asked, out.expect("answered"))
    }

    /// Two equal shields of one source are shared like one of their sum, and
    /// which of them is used is not asked (CR 615.7).
    #[test]
    fn equal_shields_ask_only_the_split() {
        let hits = [hit(9, 3, &[]), hit(5, 1, &[])];
        let (asked, ops) = run(&hits, &[(1, 0), (1, 0)], &[1]);
        assert_eq!(asked, ["1 of 0..=1"], "ascending ref, the last one elided");
        assert_eq!(ops, [vec![Op::Shield(1, 1)], vec![Op::Shield(0, 1)]]);
    }

    /// Shields of two sources: the split first, then the order where both
    /// apply to one source's damage (CR 615.7, 616.1).
    #[test]
    fn shields_of_two_sources_ask_the_split_then_the_order() {
        let hits = [hit(1, 4, &[]), hit(2, 2, &[])];
        let both = "[Shield(0, 0), Shield(1, 0)]";
        let (asked, ops) = run(&hits, &[(1, 0), (1, 1)], &[2, 1]);
        assert_eq!(asked, ["0 of 0..=2", both]);
        assert_eq!(ops[0], [Op::Shield(1, 1), Op::Shield(0, 1)]);
        assert_eq!(ops[1], []);
        let (_, ops) = run(&hits, &[(1, 0), (1, 1)], &[1, 0]);
        assert_eq!(
            ops,
            [vec![Op::Shield(0, 1)], vec![Op::Shield(1, 1)]],
            "one of each source's damage is a split too"
        );
    }

    /// Another effect that prevents everything leaves the shield whole when it
    /// comes first: it is shared again among the sources still open.
    #[test]
    fn a_shield_not_used_is_shared_again() {
        let hits = [hit(1, 9, &[7]), hit(2, 3, &[7]), hit(3, 4, &[7])];
        let order = "[Shield(0, 0), Other(7)]";
        let (asked, ops) = run(&hits, &[(1, 0)], &[0, 1, 1, 0, 0]);
        assert_eq!(
            asked,
            ["0 of 0..=1", "1 of 0..=1", order, "0 of 0..=1", order]
        );
        assert_eq!(ops[1], [Op::Other(7)]);
        assert_eq!(ops[2], [Op::Shield(0, 1), Op::Other(7)]);
        assert_eq!(ops[0], [Op::Other(7)], "no shield is left for it");
    }

    /// One source is left once the shield was not used: only the order is asked.
    #[test]
    fn the_last_source_asks_only_the_order() {
        let hits = [hit(1, 2, &[7]), hit(2, 3, &[7])];
        let (asked, ops) = run(&hits, &[(1, 0)], &[1, 1, 1]);
        assert_eq!(asked.len(), 3);
        assert_eq!(ops, [vec![Op::Other(7)], vec![Op::Other(7)]]);
    }

    /// Shields that cover all the damage are not shared out.
    #[test]
    fn enough_shields_are_not_contested() {
        let (asked, ops) = run(&[hit(1, 2, &[]), hit(2, 3, &[])], &[(5, 0)], &[]);
        assert!(asked.is_empty(), "{asked:?}");
        assert_eq!(ops, [vec![Op::Shield(0, 2)], vec![Op::Shield(0, 3)]]);
    }
}

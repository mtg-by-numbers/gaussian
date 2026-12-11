//! `gx-scenario::vizier::turns`: the fixture's `upcoming` turn order as
//! queued extra turns (CR 500.1, 500.7).

/// The seats of the extra turns that give `upcoming` after the turn of
/// `active` among `n` seats, in the order they are taken. The turns after
/// the extra ones follow seat order (CR 500.1), so the extra turns are the
/// shortest head of `upcoming` whose tail is the normal sequence.
pub(super) fn extra_turns(n: usize, active: usize, upcoming: &[usize]) -> Vec<usize> {
    let normal = |i: usize| (active + 1 + i) % n.max(1);
    let k = (0..=upcoming.len())
        .find(|&k| {
            upcoming[k..]
                .iter()
                .enumerate()
                .all(|(i, &s)| s == normal(i))
        })
        .unwrap_or(upcoming.len());
    upcoming[..k].to_vec()
}

#[cfg(test)]
mod tests {
    use super::extra_turns;

    #[test]
    fn upcoming_in_seat_order_queues_nothing() {
        assert!(extra_turns(2, 0, &[1, 0]).is_empty());
        assert!(extra_turns(3, 1, &[2, 0]).is_empty());
        assert!(extra_turns(2, 0, &[]).is_empty());
    }

    #[test]
    fn a_seat_out_of_order_is_an_extra_turn() {
        assert_eq!(extra_turns(2, 0, &[0, 1]), [0]);
        assert_eq!(extra_turns(3, 0, &[1, 1]), [1]);
        assert_eq!(extra_turns(3, 1, &[0, 2, 1]), [0, 2, 1]);
    }
}

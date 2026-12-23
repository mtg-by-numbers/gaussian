//! `gx-scenario::vizier::ending`: the suite's word for how a match ended
//! ([docs/compliance.md](../../../../docs/compliance.md#observations)).

use crate::run::engine::SeatRead;

/// The protocol `result.reason` word for an ended match when every departed seat
/// left for the same unambiguous cause: `concession`, `empty_library`,
/// `life_total` (CR 104.3a, 704.5a, 704.5b), or `rule`, the one word left for
/// every other loss (ten poison counters, commander damage, an effect; CR
/// 104.3d, 104.3e, 704.6c). `None` when the causes are mixed.
pub(super) fn match_end_reason(seats: &[SeatRead], conceded: &[bool]) -> Option<&'static str> {
    let mut reason: Option<&'static str> = None;
    for (i, s) in seats.iter().enumerate().filter(|(_, s)| s.left) {
        let one = if conceded.get(i).copied().unwrap_or(false) {
            "concession"
        } else if usize::from(s.poison >= gx_view::sba_cand::POISON_LOSS)
            + usize::from(s.drew_empty)
            + usize::from(s.life <= 0)
            > 1
        {
            return None;
        } else if s.drew_empty {
            "empty_library"
        } else if s.life <= 0 {
            "life_total"
        } else {
            "rule"
        };
        if let Some(prev) = reason
            && prev != one
        {
            return None;
        }
        reason = Some(one);
    }
    reason
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_end_reason_classifies_exact_causes_and_refuses_ambiguous() {
        let alive = SeatRead {
            life: 20,
            ..SeatRead::default()
        };
        let conceded = SeatRead {
            life: 19,
            left: true,
            ..SeatRead::default()
        };
        assert_eq!(
            match_end_reason(&[alive, conceded], &[false, true]),
            Some("concession")
        );
        let empty = SeatRead {
            life: 20,
            left: true,
            drew_empty: true,
            ..SeatRead::default()
        };
        assert_eq!(
            match_end_reason(&[empty, alive], &[false, false]),
            Some("empty_library")
        );
        let zero = SeatRead {
            life: 0,
            left: true,
            ..SeatRead::default()
        };
        assert_eq!(
            match_end_reason(&[alive, zero], &[false, false]),
            Some("life_total")
        );
        let poison = SeatRead {
            life: 20,
            left: true,
            poison: 10,
            ..SeatRead::default()
        };
        assert_eq!(
            match_end_reason(&[alive, poison], &[false, false]),
            Some("rule")
        );
        // Lost for different reasons: the suite has one word for the match.
        assert_eq!(match_end_reason(&[alive, poison, zero], &[false; 3]), None);
        let both = SeatRead {
            life: 0,
            left: true,
            drew_empty: true,
            ..SeatRead::default()
        };
        assert_eq!(match_end_reason(&[alive, both], &[false, false]), None);
        let effect_loss = SeatRead {
            life: 20,
            left: true,
            ..SeatRead::default()
        };
        assert_eq!(
            match_end_reason(&[alive, effect_loss], &[false, false]),
            Some("rule")
        );
        assert_eq!(match_end_reason(&[alive, alive], &[false, false]), None);
    }
}

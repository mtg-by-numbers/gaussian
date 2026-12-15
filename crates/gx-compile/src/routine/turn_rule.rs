//! `gx-compile::routine::turn_rule`: a player rule for the turn (CR 611.2a,
//! 305.2, 702.11c).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `TurnRule(Rule::ExtraLands(n))` | `GRANT_RULE #EXTRA_LANDS, #n` | 305.2 |
//! | `TurnRule(Rule::Hexproof)` | `GRANT_RULE #HEXPROOF, #0` | 702.11c |
//!
//! The one instruction records the rule for the ability's controller until the
//! turn ends (`gx-core`'s `marks::link::TURN_RULE`); the readers of the rule
//! (`control::land::limit`) add it to the rules of the permanents the seat
//! controls. Any other rule refuses as `engine:turn rule`, as does the same rule
//! given twice by one resolution (it has one row).

use super::Text;
use crate::filter::Refusal;
use gx_ir::rule::Rule;
use gx_prog::player_rule::kind;

/// Compiles the rule `r` for the turn into `t`.
pub(super) fn line(r: &Rule, t: &mut Text<'_>) -> Result<(), Refusal> {
    match r {
        // Zero more lands is no rule (`player_rule::one` refuses it too).
        Rule::ExtraLands(n) if *n > 0 => {
            let line = format!("GRANT_RULE #{}, #{n}", kind::EXTRA_LANDS);
            // One resolution owns one row of a kind: a second grant of it
            // would be a row of the same owner and value, so it is refused.
            let same = format!("GRANT_RULE #{},", kind::EXTRA_LANDS);
            if t.lines.iter().any(|l| l.starts_with(&same)) {
                return Err("engine:turn rule given twice".to_owned());
            }
            t.lines.push(line);
            Ok(())
        }
        Rule::Hexproof => {
            let same = format!("GRANT_RULE #{},", kind::HEXPROOF);
            if t.lines.iter().any(|l| l.starts_with(&same)) {
                return Err("engine:turn rule given twice".to_owned());
            }
            t.lines.push(format!("GRANT_RULE #{}, #0", kind::HEXPROOF));
            Ok(())
        }
        _ => Err("engine:turn rule".to_owned()),
    }
}

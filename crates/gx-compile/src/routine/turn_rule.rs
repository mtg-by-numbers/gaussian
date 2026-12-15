//! `gx-compile::routine::turn_rule`: a player rule for the turn (CR 611.2a,
//! 305.2, 702.11c).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `TurnRule(Rule::ExtraLands(n))` | `GRANT_RULE #EXTRA_LANDS, #n` | 305.2 |
//! | `TurnRule(Rule::Hexproof)` | `GRANT_RULE #HEXPROOF, #0` | 702.11c |
//! | `TurnRuleUntilYourNextTurn(Rule::Hexproof)` | `GRANT_RULE #(HEXPROOF \| UNTIL_NEXT_TURN), #0` | 611.2a, 500.1 |
//!
//! The one instruction records the rule for the ability's controller until the
//! turn ends (`gx-core`'s `marks::link::TURN_RULE`); the readers of the rule
//! (`control::land::limit`) add it to the rules of the permanents the seat
//! controls. Any other rule refuses as `engine:turn rule`, as does the same rule
//! given twice by one resolution (it has one row).

use super::Text;
use crate::filter::Refusal;
use gx_ir::rule::Rule;
use gx_prog::player_rule::{UNTIL_NEXT_TURN, kind};

/// Compiles the rule `r` into `t`: for the turn, or (`until`) until its
/// controller's next turn begins (CR 611.2a, 500.1).
pub(super) fn line(r: &Rule, until: bool, t: &mut Text<'_>) -> Result<(), Refusal> {
    match r {
        // Only the rule the readers can see past the turn's end is lowered.
        _ if until && !matches!(r, Rule::Hexproof) => Err("engine:turn rule".to_owned()),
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
            let code = u16::from(kind::HEXPROOF) | if until { UNTIL_NEXT_TURN } else { 0 };
            let same = format!("GRANT_RULE #{code},");
            if t.lines.iter().any(|l| l.starts_with(&same)) {
                return Err("engine:turn rule given twice".to_owned());
            }
            t.lines.push(format!("GRANT_RULE #{code}, #0"));
            Ok(())
        }
        _ => Err("engine:turn rule".to_owned()),
    }
}

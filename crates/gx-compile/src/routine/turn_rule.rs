//! `gx-compile::routine::turn_rule`: a player rule for the turn (CR 611.2a,
//! 305.2, 702.11c).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `TurnRule(Rule::ExtraLands(n))` | `GRANT_RULE #EXTRA_LANDS, #n` | 305.2 |
//!
//! The one instruction records the rule for the ability's controller until the
//! turn ends (`gx-core`'s `marks::link::TURN_RULE`); the readers of the rule
//! (`control::land::limit`) add it to the rules of the permanents the seat
//! controls. Any other rule refuses as `engine:turn rule`.

use super::Text;
use crate::filter::Refusal;
use gx_ir::rule::Rule;
use gx_prog::player_rule::kind;

/// Compiles the rule `r` for the turn into `t`.
pub(super) fn line(r: &Rule, t: &mut Text<'_>) -> Result<(), Refusal> {
    match r {
        // Zero more lands is no rule (`player_rule::one` refuses it too).
        Rule::ExtraLands(n) if *n > 0 => {
            t.lines
                .push(format!("GRANT_RULE #{}, #{n}", kind::EXTRA_LANDS));
            Ok(())
        }
        _ => Err("engine:turn rule".to_owned()),
    }
}

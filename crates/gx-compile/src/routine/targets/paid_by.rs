//! `gx-compile::routine::targets::paid_by`: the reads of a payment by another
//! player (`Effect::PayBy`, CR 118.12a): its payer, then its cost.

use super::leaf::cost;
use super::{Seen, player_ref};
use gx_ir::pay::PayBy;

/// Notes the payer's reads (a target player, the controller of a target)
/// and the cost's.
pub(super) fn reads(p: &PayBy, seen: &mut Seen) {
    player_ref(p.payer, seen);
    cost(&p.pay.cost, seen);
}

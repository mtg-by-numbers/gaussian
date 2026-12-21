//! Selective-deepening tactical trigger classifier for [`crate::pvs`].
//!
//! Design: [14-speed-alloc.md](../../../../docs/hld/14-speed-alloc.md); module
//! map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_core::control::step::id as step_id;
use gx_core::control::{Decision, DecisionKind};
use gx_prog::subtype_kinds::ty;
use gx_state::zone;
use gx_view::chars;

use crate::determinise::{Dv, St};
use crate::sim::{SEATS, leaf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TriggerConfig {
    pub low_life: i32,
    pub split_margin_q16: u32,
    pub pivot_lo_q16: i64,
    pub pivot_hi_q16: i64,
}

impl Default for TriggerConfig {
    fn default() -> Self {
        Self::DEFAULT
    }
}
impl TriggerConfig {
    pub const DEFAULT: Self = Self {
        low_life: 6,
        split_margin_q16: 9_830,
        pivot_lo_q16: 16_384,
        pivot_hi_q16: 49_152,
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TriggerReason {
    pub combat: bool,
    pub stack_contested: bool,
    pub lethal_race: bool,
    pub split_prior: bool,
    pub live_pivot: bool,
}

impl TriggerReason {
    pub const fn should_deepen(self) -> bool {
        self.combat
            || self.stack_contested
            || self.lethal_race
            || (self.split_prior && self.live_pivot)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TacticalTrigger {
    pub cfg: TriggerConfig,
}

impl TacticalTrigger {
    pub const fn new(cfg: TriggerConfig) -> Self {
        Self { cfg }
    }
    pub fn classify(
        &self,
        g: &St,
        d: Option<&Dv>,
        dec: &Decision,
        priors: Option<&[u32]>,
        val: Option<i64>,
    ) -> TriggerReason {
        let c = self.cfg;
        TriggerReason {
            combat: is_combat_decision(g, dec),
            stack_contested: dec.count >= 2 && !g.zone_slots(zone::stack(SEATS)).is_empty(),
            lethal_race: is_lethal_race(g, d, c.low_life),
            split_prior: priors.is_some_and(|p| is_split_prior(p, c.split_margin_q16)),
            live_pivot: val.is_some_and(|v| v >= c.pivot_lo_q16 && v <= c.pivot_hi_q16),
        }
    }
}

pub fn should_deepen(
    g: &St,
    d: Option<&Dv>,
    dec: &Decision,
    priors: Option<&[u32]>,
    val: Option<i64>,
    cfg: &TriggerConfig,
) -> bool {
    TacticalTrigger::new(*cfg)
        .classify(g, d, dec, priors, val)
        .should_deepen()
}

pub fn is_combat_decision(g: &St, dec: &Decision) -> bool {
    matches!(
        dec.kind,
        DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers
    ) || matches!(
        g.turn_plan.cursor,
        step_id::BEGIN_COMBAT..=step_id::END_COMBAT
    )
}

fn is_split_prior(priors: &[u32], margin: u32) -> bool {
    let (mut t1, mut t2) = (0u32, 0u32);
    for &p in priors {
        if p >= t1 {
            (t2, t1) = (t1, p);
        } else if p > t2 {
            t2 = p;
        }
    }
    priors.len() >= 2 && t1.saturating_sub(t2) < margin
}

fn is_lethal_race(g: &St, d: Option<&Dv>, low_life: i32) -> bool {
    let live = leaf::live(g);
    let min_l = (0..SEATS)
        .filter(|&s| live & (1 << s) != 0)
        .map(|s| g.seats[s].life)
        .min()
        .unwrap_or(i32::MAX);
    if min_l <= low_life {
        return true;
    }
    let Some(view) = d.map(gx_view::derive::Buffer::view) else {
        return false;
    };
    let mut pow = [0i32; SEATS];
    for &slot in g.zone_slots(zone::battlefield(SEATS)) {
        if let Some(e) = chars::get(&view, usize::from(slot))
            && usize::from(e.controller()) < SEATS
            && chars::types(&e) & ty::CREATURE != 0
            && e.power > 0
        {
            pow[usize::from(e.controller())] =
                pow[usize::from(e.controller())].saturating_add(i32::from(e.power));
        }
    }
    (0..SEATS).any(|s| live & (1 << s) != 0 && pow[s] >= min_l)
}

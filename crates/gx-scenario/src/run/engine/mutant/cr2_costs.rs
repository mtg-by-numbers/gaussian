//! `gx-scenario::run::engine::mutant::cr2_costs`: the wrong engines of the
//! wave-2 `costs` lane. Seams stub: no variants yet; the lane adds its
//! variants to `group!`, rows to `ALL` and overrides of the
//! [`Hooks`](super::hooks::Hooks) it needs. Only this group's hooks run
//! while one of its mutations is active.

group! {
    Cr2Costs;
    /// A {0} cost reads as {1}: the zero cost is not payable with nothing (CR 107.4d, 118.5, 202.1b).
    ZeroCostCharged,
    /// A card's {X} counts as 2 off the stack (CR 107.3g, 202.3).
    XCountsOffStack,
    /// An activated ability's life part is dropped from the cost (CR 118.1).
    CostPartDropped,
    /// An object with no mana cost has mana value 1 (CR 202.3a).
    NoCostValueOne,
    /// Every mana value reads 0 (CR 202.3).
    ManaValueZero,
    /// No cost reduction or increase applies to a spell (CR 118.7).
    ModsDropped,
    /// A reduction by generic mana takes a coloured pip first (CR 118.7a).
    GenericReducesColour,
    /// A coloured reduction applies only where the cost has that colour (CR 118.7b).
    ColouredReductionLost,
    /// A coloured reduction takes one pip of its colour at most and its surplus is lost (CR 118.7c).
    ColouredSurplusLost,
    /// A colourless reduction takes one {C} pip at most and its surplus is lost (CR 118.7d).
    ColourlessSurplusLost,
    /// A snow reduction reduces nothing (CR 118.7g).
    SnowReductionLost,
    /// An additional cost is not paid (CR 118.8).
    AdditionalDropped,
    /// An additional cost counts in the spell's mana value (CR 118.8d, 202.4).
    AdditionalInManaValue,
    /// An alternative cost is paid on top of the mana cost (CR 118.9).
    AltCostAdded,
    /// An alternative cost replaces the mana cost in every zone (CR 118.9b).
    AltCostCompulsory,
    /// An alternative cost is the spell's mana value (CR 118.9c).
    AltCostIsManaValue,
    /// A card with no mana cost reads as {0} and is castable (CR 118.6, 202.1b).
    NoCostCastable,
    /// An additional cost makes a card with no mana cost castable (CR 118.6a).
    NoCostIncreaseCastable,
    /// An alternative cost on a card with no mana cost stays unpayable (CR 118.6a).
    NoCostBlocksAlt,
    /// Optional kicker and multikicker costs charge zero mana (CR 702.33a-c, 118.8b).
    KickerCostFree,
    /// Kicked status flags are cleared from spells before resolution (CR 702.33d-f).
    KickerFlagLost,
    /// Source LKI captured onto a pending trigger before `TriggerPut` is dropped
    /// once the triggered ability reaches the stack (CR 702.33d, 608.2h).
    PendingLkiDropped,
    /// A spell's announced X is cleared on the stack (CR 202.3e).
    StackXForgotten,
    /// A spell cast with flashback goes to the graveyard, not exile, when it leaves the stack (CR 702.34a).
    FlashbackStaysInGraveyard,
    /// A graveyard cast permission ignores the subtype its condition names:
    /// a permanent of any subtype its controller controls satisfies it (CR 601.3).
    YardCastIgnoresCondition,
    /// Affinity for a card type reduces the spell's cost by nothing (CR 702.41a).
    AffinityCountsNothing,
    /// A spell's own total-power cost reduction reduces the cost by nothing (CR 601.2f).
    PowerReductionCountsNothing,
    /// An "if it was kicked" intervening trigger condition is ignored (CR 702.33d, 603.4).
    KickedCondIgnored,
    /// "Activate only if you control ..." is dropped from an activated
    /// ability: it is offered whatever its controller controls (CR 602.1b, 602.5).
    RequiresControlIgnored,
    /// An "if it was kicked with its Nth kicker" intervening trigger condition
    /// holds for any kick (CR 702.33f, 603.4).
    KickedWithAnyKick,
    /// A modal spell's routine stops after the first chosen mode: the later
    /// chosen modes do nothing (CR 700.2a).
    ModesRunFirstOnly,
    /// A mode chosen past the first costs nothing more: escalate's
    /// surcharge is dropped from the total (CR 702.120a).
    SurchargeFree,
    /// Convoke and improvise tap-pay records are dropped from card tables
    /// (CR 702.51a, 702.126a).
    ConvokeIgnored,
    /// A life payment for the commanders' colour identity pays 1 whatever
    /// the identity (CR 903.4f broken).
    IdentityLifeIsFixed,
    /// The power of a permanent a cost sacrifices is never recorded, so the
    /// ability's X stays 0 (CR 400.7j broken).
    PaidPowerIgnored,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (
        M::ZeroCostCharged,
        &["107.4d", "118.5", "118.5a", "118.3c", "202.1b"],
    ),
    (M::XCountsOffStack, &["107.3g"]),
    (M::CostPartDropped, &["118.1"]),
    (M::NoCostValueOne, &["202.3a"]),
    (M::ManaValueZero, &["202.3"]),
    (M::ModsDropped, &["118.7", "118.9d"]),
    (M::ColouredReductionLost, &["118.7b"]),
    (M::ColouredSurplusLost, &["118.7c"]),
    (M::ColourlessSurplusLost, &["118.7d"]),
    (M::SnowReductionLost, &["118.7g"]),
    (M::AdditionalDropped, &["118.8", "118.9d"]),
    (M::AdditionalInManaValue, &["118.8d", "202.4"]),
    (M::AltCostAdded, &["118.9", "118.9a"]),
    (M::AltCostCompulsory, &["118.9b"]),
    (M::AltCostIsManaValue, &["118.9c"]),
    (M::NoCostCastable, &["118.6", "202.1b"]),
    (M::NoCostIncreaseCastable, &["118.6a"]),
    (M::NoCostBlocksAlt, &["118.6a"]),
    (M::KickerCostFree, &["702.33a", "702.33b", "702.33c", "118.8b"]),
    (M::KickerFlagLost, &["702.33d", "702.33e", "702.33f"]),
    (M::StackXForgotten, &["202.3e"]),
    (M::FlashbackStaysInGraveyard, &["702.34a"]),
    (M::AffinityCountsNothing, &["702.41a"]),
    (M::ModesRunFirstOnly, &["700.2a"]),
    (M::SurchargeFree, &["702.120a"]),
    (M::ConvokeIgnored, &["702.51a", "702.126a"]),
    (M::IdentityLifeIsFixed, &["903.4f"]),
];

/// Claim-scoped wrong engines of this group, each with its CR ids and the
/// scenario stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::GenericReducesColour,
        &["118.7a"],
        &["a-generic-reduction-leaves-coloured-pips"],
    ),
    (
        M::PendingLkiDropped,
        &["702.33d", "608.2h"],
        &["a-kicked-enters-trigger-reads-kicks-after-sba-death"],
    ),
    (
        M::PowerReductionCountsNothing,
        &["601.2f"],
        &["reduce-by-total-power-of-your-creatures"],
    ),
    (
        M::KickedCondIgnored,
        &["702.33d", "603.4"],
        &["an-enters-trigger-if-kicked"],
    ),
    (
        M::RequiresControlIgnored,
        &["602.1b", "602.5"],
        &[
            "a-restricted-mana-ability-pays-while-its-condition-holds",
            "an-ability-activated-only-if-you-control-a-big-creature",
            "an-ability-activated-only-if-you-control-five-gates",
        ],
    ),
    (
        M::KickedWithAnyKick,
        &["702.33f", "603.4"],
        &["kicked-with-the-second-kicker-only-reads-the-second"],
    ),
    (
        M::YardCastIgnoresCondition,
        &["601.3"],
        &["a-creature-cast-from-the-graveyard-while-you-control-a-subtype"],
    ),
    (
        M::PaidPowerIgnored,
        &["400.7j"],
        &["x-is-the-sacrificed-creatures-power"],
    ),
];

impl super::hooks::Hooks for M {
    fn text(self, t: &str) -> Option<String> {
        if self == M::AltCostAdded {
            return super::cr2_objects::clear_cast_free(t);
        }
        (self == M::ModesRunFirstOnly && t.trim_start().starts_with("MODE "))
            .then(|| first_mode_only(t))
    }

    fn after<G: crate::run::engine::Layout>(
        self,
        g: &mut crate::run::engine::Game<G>,
        b: &super::Before,
        _saved: Option<&dyn std::any::Any>,
    ) -> Result<(), crate::run::Refusal> {
        match self {
            M::KickerFlagLost => {
                for s in g.g.regions().slots.iter_mut() {
                    if s.stack_source == 0 {
                        s.cast_flags &= !gx_prog::casting::kick::MASK;
                    }
                }
            }
            M::PendingLkiDropped => {
                let stack = gx_state::zone::stack(g.n());
                let len = g.g.regions().slots.len();
                for si in 0..len {
                    let s = g.g.regions().slots[si];
                    let src_gone = s.stack_source != 0
                        && gx_state::store::resolve(
                            g.g.regions().slots,
                            gx_state::store::ObjRef::from_u32(s.stack_source),
                        )
                        .is_none();
                    if s.zone == stack
                        && src_gone
                        && s.cast_flags & gx_state::event::push_ability::ACTIVATED == 0
                        && s.cast_flags & gx_state::event::push_ability::LKI_MASK != 0
                    {
                        g.write_slot(si, |sl| {
                            sl.cast_flags &= !gx_state::event::push_ability::LKI_MASK;
                        });
                    }
                }
            }
            M::StackXForgotten => {
                let stack = gx_state::zone::stack(g.n());
                let len = g.g.regions().slots.len();
                for si in 0..len {
                    let s = g.g.regions().slots[si];
                    if s.zone == stack && s.stack_source == 0 && s.cast_x != 0 {
                        g.write_slot(si, |s| s.cast_x = 0);
                    }
                }
            }
            M::FlashbackStaysInGraveyard => {
                let n = g.n();
                let stack = gx_state::zone::stack(n);
                let exile = gx_state::zone::exile(n);
                for (i, old) in b.slots.iter().enumerate() {
                    let Some(now) = g.g.regions().slots.get(i).copied() else {
                        continue;
                    };
                    if old.zone == stack && now.zone == exile && old.cast_as == 8 {
                        let to = gx_state::zone::graveyard(usize::from(now.owner()));
                        g.move_slot_dirty(i, now.zone, to, gx_state::zone::Pos::Top)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// A modal routine as a compiler that ends after the first chosen mode
/// writes it (CR 700.2a broken): a `RET` after each mode's effects, before
/// the op its mode test (`NE`, then `JUMP_IF_NOT`) skips to, and every jump
/// target moved past the inserted ops.
fn first_mode_only(t: &str) -> String {
    let ops: Vec<&str> = t.split(';').map(str::trim).collect();
    let target = |op: &str| -> Option<usize> { op.rsplit_once('#')?.1.trim().parse().ok() };
    let mut at: Vec<usize> = ops
        .windows(2)
        .filter(|w| w[0].starts_with("NE ") && w[1].starts_with("JUMP_IF_NOT "))
        .filter_map(|w| target(w[1]))
        .collect();
    at.sort_unstable();
    let moved = |p: usize| p + at.iter().filter(|&&q| q <= p).count();
    let mut out = Vec::new();
    for (i, op) in ops.iter().enumerate() {
        out.extend(at.iter().filter(|&&q| q == i).map(|_| "RET".to_string()));
        match (op.starts_with("JUMP"), target(op), op.rsplit_once('#')) {
            (true, Some(p), Some((head, _))) => out.push(format!("{head}#{}", moved(p))),
            _ => out.push((*op).to_string()),
        }
    }
    out.join("; ")
}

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
    /// Only the first instance of affinity reduces the cost (CR 702.41b).
    AffinityFirstOnly,
    /// A spell's own total-power cost reduction reduces the cost by nothing (CR 601.2f).
    PowerReductionCountsNothing,
    /// A spell's own count reduction for each permanent on the battlefield
    /// counts only its caster's permanents (CR 601.2f, 118.7a broken).
    CountReductionOwnOnly,
    /// A spell's own count reduction for each card in its caster's graveyard
    /// counts cards of every type (CR 601.2f, 118.7a broken).
    YardCountIgnoresType,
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
    /// A spell's mode budget is never checked: modes past it are offered
    /// (CR 107.18, 700.2i).
    ModeBudgetIgnored,
    /// A mode written again as a repeat is never offered: the mode is
    /// chosen once (CR 700.2d).
    RepeatedModeRunsOnce,
    /// The first chosen mode's own cost is not paid (CR 700.2h, 702.172a).
    SpreeFirstModeFree,
    /// Convoke and improvise tap-pay records are dropped from card tables
    /// (CR 702.51a, 702.126a).
    ConvokeIgnored,
    /// Delve records are dropped from card tables (CR 702.66, 702.66a).
    DelveIgnored,
    /// Delve is read as a cost reduction applied while the total cost is
    /// determined, not a payment after it (CR 702.66b).
    DelveAsReduction,
    /// A life payment for the commanders' colour identity pays 1 whatever
    /// the identity (CR 903.4f broken).
    IdentityLifeIsFixed,
    /// The power of a permanent a cost sacrifices is never recorded, so the
    /// ability's X stays 0 (CR 400.7j broken).
    PaidPowerIgnored,
    /// A mana ability's cost that sacrifices another permanent for its power
    /// records nothing: the ability never becomes a stack object, so nothing
    /// carries the value and its X stays 0 (CR 400.7j, 605.3b broken).
    ManaPaidPowerIgnored,
    /// A tap paid as a cost is accepted and then does not land: the permanent
    /// is tapped and put back untapped (CR 602.2b broken).
    TapLegSkipsTap,
    /// A crew leg stops after one creature whatever the total power (CR
    /// 702.122a broken): it needs 1 power, so `DONE` comes at once.
    CrewCountsOne,
    /// Affinity for a subtype counts every permanent its caster controls
    /// regardless of subtype (CR 702.41a, 205.3 broken).
    AffinitySubtypeCountsAll,
    /// A per-counter spell cost reduction applies once instead of once per
    /// counter on its source permanent (CR 601.2f broken).
    PerCounterOnce,
    /// A cost modifier whose filter reads its source's chosen type never
    /// applies: the choice is not read at that site (CR 601.2f, 607.2 broken).
    ChosenCostModUnfilled,
    /// The gift answer writes no `Designate`: the promise is never recorded
    /// (CR 702.174a, 702.174j, 702.174k broken).
    GiftNeverPromised,
    /// A gift-only target is chosen whether or not the gift was promised
    /// (CR 702.174m, 601.2c).
    GiftOnlyAlwaysChosen,
    /// Convoke and improvise are read as a cost reduction applied while the
    /// total cost is determined, not a payment after it (CR 702.51b, 702.126b).
    ConvokeAsReduction,
    /// The `HIDEAWAY` op is never run: nothing is exiled face down or linked
    /// (CR 702.75).
    HideawayIgnored,
    /// The gift-promised condition reads only a live source: a departed
    /// source's kept word is forgotten (CR 702.174b broken).
    GiftForgottenOnLeaving,
    /// A sacrifice that records the sacrificed object's toughness or mana
    /// value records its power instead (CR 400.7j, 208.1 broken).
    SacrificeRecordsPower,
    /// A recording sacrifice that may take the source never offers it
    /// (CR 400.7j, 701.21a broken).
    SacrificeAsXNeverSelf,
}

/// This group's wrong engines, each with the CR ids whose scenarios must
/// fail on it.
pub const ALL: &[(M, &[&str])] = &[
    (M::KickerFlagLost, &["702.33e"]),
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
    (M::FlashbackStaysInGraveyard, &["702.34", "702.34a"]),
    (M::AffinityCountsNothing, &["702.41", "702.41a"]),
    (M::AffinityFirstOnly, &["702.41b"]),
    (M::SurchargeFree, &["702.120", "702.120a"]),
    (M::ModeBudgetIgnored, &["700.2i"]),
    (M::RepeatedModeRunsOnce, &["107.18"]),
    (M::SpreeFirstModeFree, &["700.2h", "702.172a"]),
    (M::ConvokeIgnored, &["702.51a", "702.126", "702.126a"]),
    (M::ConvokeAsReduction, &["702.51b", "702.126b"]),
    (M::DelveAsReduction, &["702.66b"]),
    (M::GiftOnlyAlwaysChosen, &["702.174m"]),
    (M::IdentityLifeIsFixed, &["903.4f"]),
    (M::CrewCountsOne, &["702.122a"]),
    (
        M::GiftNeverPromised,
        &["702.174", "702.174a", "702.174j", "702.174k"],
    ),
    (
        M::GiftNeverPromised,
        &["702.174j"],
    ),
    (M::GiftForgottenOnLeaving, &["702.174b"]),
];

/// Claim-scoped wrong engines of this group, each with its CR ids and the
/// scenario stems it must kill on an `[expect]` fact.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (
        M::DelveIgnored,
        &["702.66", "702.66a"],
        &["delve-exiles-graveyard-cards-to-pay"],
    ),
    (
        M::HideawayIgnored,
        &["702.75"],
        &["hideaway-plays-the-hidden-card"],
    ),
    (
        M::ModesRunFirstOnly,
        &["700.2a"],
        &["choose-two-modes"],
    ),
    (
        M::SacrificeRecordsPower,
        &["400.7j"],
        &["x-is-the-sacrificed-objects-toughness-or-mana-value"],
    ),
    (
        M::SacrificeAsXNeverSelf,
        &["400.7j"],
        &["x-is-the-sacrificed-objects-toughness-or-mana-value"],
    ),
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
        M::CountReductionOwnOnly,
        &["601.2f"],
        &["costs-one-less-for-each-object-counted"],
    ),
    (
        M::YardCountIgnoresType,
        &["601.2f"],
        &["costs-one-less-for-each-object-counted"],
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
            "an-ability-activated-only-if-you-control-a-gate-or-a-big-creature",
            "an-ability-activated-only-if-you-control-a-red-or-green-creature",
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
    (
        M::ManaPaidPowerIgnored,
        &["400.7j"],
        &["a-mana-abilitys-x-is-the-sacrificed-power"],
    ),
    (
        M::TapLegSkipsTap,
        &["602.2b"],
        &["tap-three-untapped-permanents-as-a-cost"],
    ),
    (
        M::AffinitySubtypeCountsAll,
        &["702.41a"],
        &["affinity-for-a-land-type"],
    ),
    (
        M::PerCounterOnce,
        &["601.2f"],
        &["reduction-per-counter-on-the-source"],
    ),
    (
        M::ChosenCostModUnfilled,
        &["601.2f"],
        &["a-cost-reduction-reads-the-type-its-source-chose"],
    ),
];

/// The module the rule-map `Home` column names for this group's ids
/// (`corpus/cite_homes.rs`).
pub const HOMES: &[(M, &str)] = &[];

/// The engine point a variant also turns on: X counted off the stack in a
/// real card's mana cost paid as an activation cost (`act_sets::source_cost`).
pub const POINTS: &[(M, &str)] = &[(M::XCountsOffStack, "source-cost-x-counts-two")];

impl super::hooks::Hooks for M {
    fn text(self, t: &str) -> Option<String> {
        if self == M::HideawayIgnored && t.contains("HIDEAWAY ") {
            return Some(
                t.split(';')
                    .map(|op| {
                        if op.trim_start().starts_with("HIDEAWAY ") {
                            " LOAD r7, #0"
                        } else {
                            op
                        }
                    })
                    .collect::<Vec<_>>()
                    .join(";"),
            );
        }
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
            // CR 602.2b broken: the tap a cost paid is taken back, so the
            // permanents the activation tapped are untapped again.
            M::TapLegSkipsTap => {
                for (si, old) in b.slots.iter().enumerate() {
                    let Some(now) = g.g.regions().slots.get(si).copied() else {
                        continue;
                    };
                    let tapped = gx_state::zone::status::TAPPED;
                    if old.status & tapped == 0 && now.status & tapped != 0 {
                        g.write_slot(si, |s| s.status &= !tapped);
                    }
                }
            }
            // CR 702.174a, 702.174j broken: the promise is not recorded.
            M::GiftNeverPromised => gift_never_promised(g),
            // CR 702.174b broken: a departed source's kept facts word loses
            // its gift bit in every LKI row and source snapshot.
            M::GiftForgottenOnLeaving => gift_forgotten_on_leaving(g),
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


/// CR 702.174a, 702.174j broken: every stack object's promise is cleared, so
/// the spell and the permanent it becomes have no gift fact.
fn gift_never_promised<G: crate::run::engine::Layout>(g: &mut crate::run::engine::Game<G>) {
    let stack = gx_state::zone::stack(g.n());
    let slots: Vec<usize> = g
        .g
        .regions()
        .slots
        .iter()
        .enumerate()
        .filter(|(_, s)| s.zone == stack)
        .map(|(i, _)| i)
        .collect();
    for si in slots {
        if let Some(w) = g.g.regions().facts.get_mut(si) {
            let nw = gx_state::facts::put(*w, gx_state::facts::GIFT, 0);
            *w = gx_state::facts::put(nw, gx_state::facts::REF_SEAT, 0);
        }
    }
}

/// CR 702.174b broken: a departed source's kept facts word loses its gift bit
/// in every LKI spill entry (a stack ability's row names one, D-ARCH1).
fn gift_forgotten_on_leaving<G: crate::run::engine::Layout>(g: &mut crate::run::engine::Game<G>) {
    for e in g.g.regions().lki_spill.iter_mut() {
        if e.kind == gx_state::facts::lki_spill_kind::FACTS
            && usize::from(e.count) == gx_state::facts::WORDS
            && let Some(w) = gx_state::facts::from_words(&e.items)
        {
            let nw = gx_state::facts::put(w, gx_state::facts::GIFT, 0);
            let words = gx_state::facts::to_words(nw);
            e.items[..gx_state::facts::WORDS].copy_from_slice(&words);
        }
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

impl super::Mutation {
    /// The recording sacrifice leg kind `k` as this engine reads it.
    pub(in crate::run::engine) fn recording_leg(self, k: u8) -> u8 {
        use gx_prog::spell::leg;
        match (self, k) {
            (Self::SacrificeRecordsPower, gx_prog::spell_legs::SACRIFICE_TOUGHNESS | gx_prog::spell_legs::SACRIFICE_MANA_VALUE) => {
                gx_prog::spell_legs::SACRIFICE_POWER
            }
            (
                Self::SacrificeRecordsPower,
                gx_prog::spell_legs::SACRIFICE_OTHER_TOUGHNESS
                | gx_prog::spell_legs::SACRIFICE_OTHER_MANA_VALUE,
            ) => leg::SACRIFICE_OTHER_POWER,
            (Self::SacrificeAsXNeverSelf, gx_prog::spell_legs::SACRIFICE_POWER) => leg::SACRIFICE_OTHER_POWER,
            (Self::SacrificeAsXNeverSelf, gx_prog::spell_legs::SACRIFICE_TOUGHNESS) => {
                gx_prog::spell_legs::SACRIFICE_OTHER_TOUGHNESS
            }
            (Self::SacrificeAsXNeverSelf, gx_prog::spell_legs::SACRIFICE_MANA_VALUE) => {
                gx_prog::spell_legs::SACRIFICE_OTHER_MANA_VALUE
            }
            _ => k,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::run::engine::Mutation;
    use crate::{ledger, run};

    /// The scenario a wrong engine of this group must kill, and the `[expect]`
    /// line it dies on.
    fn killed(name: &str, file: &str) -> (String, u32) {
        let root = ledger::root().expect("repo root");
        let pin = ledger::inputs(&root).expect("ledger inputs").pin;
        let path = root.join("scenarios").join(file);
        let good = run::run_file(&root, &path, &pin, &mut run::CoreEngine::new());
        assert_eq!(good.outcome, run::Outcome::Pass, "{file}: {good:?}");
        let m = Mutation::by_name(name).unwrap_or_else(|| panic!("{name} not registered"));
        let (bad, why) = run::run_file_traced(&root, &path, &pin, &mut run::CoreEngine::mutant(m));
        assert_eq!(why, Some(run::Failure::Expectation), "{name}: {bad:?}");
        let run::Outcome::Fail(ps) = &bad.outcome else {
            panic!("{name}: expected Fail, got {:?}", bad.outcome);
        };
        (ps[0].msg.clone(), ps[0].line)
    }

    /// CR 602.2b: the tap a cost pays lands, so the permanents stay tapped.
    #[test]
    fn a_tap_cost_that_does_not_land_fails_the_activation() {
        let (msg, line) = killed("TapLegSkipsTap", "602/tap-three-untapped-permanents-as-a-cost.scn");
        assert_eq!(line, 64, "{msg}");
        assert_eq!(msg, "expected Tapped(\"tapper\"), engine has tapped false");
    }

    /// CR 702.174a, 702.174j, 702.174k: an unrecorded promise leaves the
    /// first expectation with no gift fact.
    #[test]
    fn a_gift_that_is_never_recorded_fails_the_first_expect() {
        let (msg, line) = killed(
            "GiftNeverPromised",
            "702/a-promised-gift-is-given-first.scn",
        );
        assert_eq!(line, 28, "{msg}");
        assert_eq!(
            msg,
            "expected Ext(ExtFact { group: \"cr2_costs\", word: \"gift-promised\", args: [Handle(\"offer\")] }), engine has gift promised false"
        );
    }

    /// CR 702.174b: a promise forgotten when the source leaves kills the
    /// departed-source case's draw.
    #[test]
    fn a_gift_forgotten_on_leaving_fails_the_departed_draw() {
        let (msg, line) = killed(
            "GiftForgottenOnLeaving",
            "702/a-gift-creature-gives-its-gift-when-it-enters.scn",
        );
        assert_eq!(line, 89, "{msg}");
        assert_eq!(msg, "expected Count(Seat(1), Hand, 2), engine has count 1");
    }

    /// CR 113.7a: an activated ability that loses its source's row reads a
    /// hexproof check against a source that is gone, so the target it should
    /// still be stopped by survives.
    #[test]
    fn an_activated_ability_that_loses_its_row_fails_the_hexproof_check() {
        let (msg, line) = killed(
            "AbilitySourceLkiDropped",
            "702/hexproof-from-reads-a-sacrificed-source.scn",
        );
        assert_eq!(line, 31, "{msg}");
        assert_eq!(msg, "expected Zone(\"sentinel\", Battlefield), engine has zone Some(Graveyard)");
    }

    /// CR 702.122a: a crew leg needs the total power, not one creature.
    #[test]
    fn a_crew_leg_that_stops_at_one_fails_the_listing() {
        let (msg, line) = killed(
            "CrewCountsOne",
            "702/crew-taps-creatures-with-enough-total-power.scn",
        );
        assert_eq!(line, 34, "{msg}");
        assert_eq!(
            msg,
            "expected Offered(false, Activate, [Handle(\"hull\"), Int(0)]), engine has offered true"
        );
    }

    /// CR 702.122a: the activator's subset and its signed running total are
    /// the rule too, so a crew leg that stops at one creature fails both.
    #[test]
    fn a_crew_leg_that_stops_at_one_fails_the_subset_and_the_signed_total() {
        for (file, at) in [
            ("702/crew-taps-a-subset-of-positive-power.scn", 48),
            ("702/crew-runs-a-signed-power-total.scn", 54),
        ] {
            let (msg, line) = killed("CrewCountsOne", file);
            assert_eq!(line, at, "{file}: {msg}");
            assert_eq!(
                msg, "expected Offered(false, Choose, [Word(\"done\")]), engine has offered true",
                "{file}"
            );
        }
    }

    /// CR 702.122a, 601.2h: a crew leg that stops at one creature offers `done`
    /// after the first pick, where the pick list wants the whole power.
    #[test]
    fn a_crew_leg_that_stops_at_one_fails_the_pick_list() {
        let (msg, line) = killed("CrewCountsOne", "702/crew-picks-tap-nothing-until-done.scn");
        assert_eq!(line, 36, "{msg}");
        assert_eq!(
            msg, "expected Offered(false, Choose, [Word(\"done\")]), engine has offered true"
        );
    }

    /// CR 601.2h: a crew list that taps at each pick fails the scenario that
    /// checks the creature is still untapped after its pick.
    #[test]
    fn a_crew_list_that_taps_at_each_pick_fails_the_untapped_check() {
        let (msg, line) = killed("CrewTapsAtPick", "702/crew-picks-tap-nothing-until-done.scn");
        assert_eq!(line, 33, "{msg}");
        assert_eq!(msg, "expected Untapped(\"ox1\"), engine has tapped true");
    }
}

//! `gx-front::lower::kinds`: the kinds the lowering has a case for, the
//! prefixes that are always table entries, and `lowered`, the test the pool
//! census applies to each kind name.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{effects, families, mech, statics, tokens};

/// The kinds the lowering has a case for (a case may still refuse the
/// node's arrangement by shape).
pub const LOWERED: &[&str] = &[
    // chop: kinds whose lane file held a list and no reader. The reader is `lower::statics`
    // (`scope`'s `Players` subject, `change`'s `PlayerRule::Prohibit`; CR 101.2, 104.2b, 104.3a).
    "PlayerRule::Prohibit",
    "PlayerAction::LoseGame",
    "PlayerAction::WinGame",
    // chop: suspect and its end (CR 701.60), read by `lower::keyword_act::suspect`.
    "ObjectKeywordAction::Suspect",
    "ObjectKeywordAction::Unsuspect",
    // The other rows of `lower::keyword_act::each`, and the end of a turn or a combat phase.
    "KeywordAction::BecomeBlocked",
    "ObjectKeywordAction::BecomeBlocked",
    "KeywordAction::TurnFaceUp",
    "ObjectKeywordAction::TurnFaceUp",
    "KeywordAction::Unattach",
    "ObjectKeywordAction::Unattach",
    "ObjectKeywordAction::Transform",
    "ObjectKeywordAction::Convert",
    "KeywordAction::EndTheTurn",
    "KeywordAction::EndCombat",
    // Combat rules over a group, read by `lower::rule` (CR 508.1c, 509.1b).
    "RuleChange::CombatGroup",
    "CombatRole::BlockedAttacker",
    // chop: kinds that eleven lanes each let through for their own shape only (an `exempt`
    // hook each: shown sets, piles, drawn cards, library tops, resolution choices, coin flips,
    // once each turn, two keyword-cost and colour options). Listed once, here; a use no
    // reader takes is for that reader to refuse by name.
    "CardOrder::Chosen",
    "CardOrder::Random",
    "CoinOutcome::Heads",
    "CoinOutcome::Lost",
    "CoinOutcome::Won",
    "CoinProtocol::Called",
    "CoinProtocol::Uncalled",
    "Condition::CoinFlip",
    "CostedKeyword::Boast",
    "KeywordCostChange::Reduce",
    "ObjectSet::LibraryTops",
    "ObjectSet::Observed",
    "Operand::Integer",
    "Operand::List",
    "Operand::Term[ChoosableColor/Other]",
    "Operand::Term[CostReductionSymbol/CostReduceGeneric]",
    "Operand::Vocabulary[CardType/Artifact]",
    "Operand::Vocabulary[CardType/Creature]",
    "Operand::Vocabulary[CardType/Land]",
    "Operand::Vocabulary[Color/Black]",
    "Operand::Vocabulary[Color/Blue]",
    "Operand::Vocabulary[Color/Green]",
    "Operand::Vocabulary[Color/Red]",
    "Operand::Vocabulary[Color/White]",
    "Operation::BatchOptionalPayments",
    "Operation::DiscardObjects",
    "Operation::FlipCoin",
    "Operation::PlayersDo",
    "Operation::ReorderLibrary",
    "Operation::Repeat",
    "Operation::Reveal",
    "Operation::RevealFromHand",
    "Operation::RevealUntil",
    "Operation::SeparatePiles",
    "PlayerRef::OneOf",
    "PlayerRule::KeywordCost",
    "SelectionConstraint::OneForEach",
    "SequenceEnd::Bottom",
    "ValueKind::CardType",
    // chop: the same for eleven more lanes (durations of the source, exert, attack and block
    // batches, delayed starts, tokens entering attacking or blocking, two linked statics).
    "AttackDefenders::Objects",
    "BatchPer::Defender",
    "BattlefieldState::Attacking",
    "BattlefieldState::Blocking",
    "Change::CreatureTypesOf",
    "Condition::PlayerState",
    "DelayedStart::NextTurn",
    "Duration::DuringNextTurn",
    "Duration::UntilEvent",
    "Duration::WhileControlled",
    "Duration::WhileMatches",
    "Duration::WhileOnBattlefield",
    "ObjectRef::LastLinkedExile",
    "Operand::Ability",
    "PlayerRule::MustAttack",
    "PlayerState::Monarch",
    "Recipients::AttackedBy",
    "RuleChange::MayExert",
    // chop: the same for four more lanes (a spell that targets, activation windows, commander
    // casts, what a player did this turn or this combat).
    "Condition::PlayerDid",
    "Condition::WasCastFrom",
    "EventSpec::SpellTargeting",
    "HistoryWindow::ThisGame",
    "ObjectWindow::ThisCombat",
    "PlayerHistory::ActivatedGraveyardAbility",
    "PlayerHistory::AttackedWithTotalPower",
    "PlayerState::InTheirUpkeep",
    // The times `lower::period` reads.
    "Condition::Window",
    "TurnWindow::AfterUpkeep",
    "TurnWindow::BeforeBlockersDeclared",
    "TurnWindow::BeforeEndOfCombatStep",
    "TurnWindow::BeforeEndStep",
    "TurnWindow::DeclareAttackers",
    "TurnWindow::DeclareBlockers",
    "TurnWindow::DrawStep",
    "TurnWindow::EndOfCombatStep",
    "TurnWindow::EndStep",
    "TurnWindow::FirstCombat",
    "TurnWindow::MainPhase",
    "TurnWindow::Upkeep",
    "TurnWindow::AfterBlockersDeclared",
    "TurnWindow::BeforeAttackersDeclared",
    "TurnWindow::BeforeCombatDamage",
    "TurnWindow::Combat",
    // chop: a look (CR 701.20e). Seven lanes each let it through for their own shape; the readers
    // decide now, and a look none of them reads refuses as `Operation::LookAt` in `ability::effect`.
    "Operation::LookAt",
    // Abilities and presentation (CR 113, 207.2c).
    "Ability::Keyword",
    "Ability::Spell",
    "Ability::Activated",
    "Ability::WithPresentation",
    "Ability::Triggered",
    "Ability::Class",
    "Ability::Saga",
    "Ability::Mystery",
    "Ability::Prototype",
    // What a player may do with a card in their opening hand (CR 103.6), `lower::opening`.
    "Ability::OpeningHand",
    "Operation::BeginOnBattlefield",
    "Operand::Term[EnterFlag/EntersNormally]",
    // Backup N (CR 702.165a), `lower::backup`.
    "Ability::Backup",
    "Ability::Spree",
    // Trigger events (CR 603.1, 603.6, 500.1).
    "EventSpec::ZoneChange",
    "EventSpec::Turn",
    "EventSpec::Object",
    // A block pair (CR 509.3a, 509.3d), `TriggerEvent::{Blocks, BecomesBlockedBy}`.
    "EventSpec::Pair",
    "PairEvent::Blocks",
    "PairEvent::BecomesBlockedBy",
    // "Whenever this creature exploits a creature" (CR 702.110b), `TriggerEvent::Exploits`.
    "PairEvent::Exploits",
    "EventSpec::Player",
    "EventSpec::Spell",
    "EventSpec::Batch",
    "EventSpec::FirstEachTurn",
    "EventSpec::NthEachTurn",
    "EventSpec::FirstForObjectEachTurn",
    "NthCount::PerPlayer",
    "EventSpec::ClassLevel",
    "EventSpec::SagaChapter",
    // Lore counters (CR 122.1, 715.3), beside the lane's stun and page.
    "CounterName::LoreCounter",
    "BatchPer::Whole",
    "TurnPoint::UpkeepBegins",
    "TurnPoint::DrawStepBegins",
    "TurnPoint::FirstMainPhaseBegins",
    "TurnPoint::CombatBegins",
    "TurnPoint::SecondMainPhaseBegins",
    "TurnPoint::PostcombatMainPhaseBegins",
    // "Each of your main phases" (CR 505.1), `anyof`: both main phases.
    "TurnPoint::MainPhaseBegins",
    "TurnPoint::EndStepBegins",
    // "At end of combat" (CR 511.1), `Step::EndCombat`.
    "TurnPoint::CombatEnds",
    "ObjectEvent::Attacks",
    "ObjectEvent::Blocks",
    // "Becomes blocked" (CR 509.3c), `TriggerEvent::BecomesBlocked`.
    "ObjectEvent::BecomesBlocked",
    // "Attacks and isn't blocked" (CR 508.3f), `TriggerEvent::AttacksUnblocked`.
    "ObjectEvent::AttacksAndIsNotBlocked",
    // "Attacks alone" (CR 506.5), `TriggerEvent::AttacksAlone`.
    "ObjectEvent::AttacksAlone",
    "ObjectEvent::BecomesTapped",
    "ObjectEvent::BecomesUntapped",
    "ObjectEvent::LeavesBattlefield",
    "ObjectEvent::LeavesWithoutDying",
    // "Whenever a card leaves your graveyard" (CR 603.10a), `TriggerEvent::LeavesGraveyard`.
    "ObjectEvent::LeavesGraveyard",
    // A state trigger (CR 603.8), `TriggerEvent::State`.
    "EventSpec::State",
    // "Becomes the target of a spell or ability" (CR 115.1, 603.2), `TriggerEvent::BecomesTarget`.
    "EventSpec::BecomesTarget",
    "TargetingKind::SpellOrAbility",
    "TargetingKind::Spell",
    "TargetingKind::Ability",
    "ObjectRef::EventStackObject",
    "Operand::Term[SpellsAndAbilities/AnySpellOrAbility]",
    "Operand::Term[SpellsAndAbilities/ControlledByAPlayer]",
    // A filter as the operand: "of a spell of that kind" (`TriggerEvent::BecomesTarget::of`).
    "Operand::Filter",
    // "Is tapped for mana" (CR 106.12a), `TriggerEvent::TappedForMana`.
    "EventSpec::TappedForManaOf",
    "ObjectEvent::TappedForMana",
    "Operand::Term[ManaProduce/ManaProduceC]",
    // "When this phases out" (CR 603.10b), `TriggerEvent::PhasesOut`.
    "ObjectEvent::PhasesOut",
    // "When this phases in" (CR 702.26a, 702.26c, 603.10), `TriggerEvent::PhasesIn`.
    "ObjectEvent::PhasesIn",
    // "When this creature becomes monstrous" (CR 701.37a), `TriggerEvent::BecomesMonstrous`.
    "ObjectEvent::BecomesMonstrous",
    // "Whenever a creature connives" (CR 701.50f), `TriggerEvent::Connives`.
    "ObjectEvent::Connives",
    // "Whenever a creature you control explores" (CR 701.44b), `TriggerEvent::Explores`.
    "ObjectEvent::Explores",
    // "Whenever a creature fights" (CR 701.14a), `TriggerEvent::Fights`.
    "ObjectEvent::Fights",
    // "Whenever this Vehicle becomes crewed" (CR 702.122e), `TriggerEvent::Crewed`.
    "ObjectEvent::Crewed",
    // Transform and convert (CR 701.27a, 701.28a, 712.6, 712.11a), `lower::transform`, `lower::library`.
    "ObjectEvent::Transforms",
    "ObjectState::Transformed",
    // Face-down object state (CR 708.2, 406.3), `lower::transform::state`.
    "ObjectState::FaceDown",
    "BattlefieldState::Transformed",
    // Attachment state (CR 301.5, 303.4, 700.9), `lower::transform::state`.
    "ObjectState::Equipped",
    "ObjectState::Enchanted",
    // "Unblocked attacking creature" (CR 509.1h), `lower::transform::state`.
    "ObjectState::Unblocked",
    // "Had to attack this combat" (CR 506.7), `lower::transform::state`.
    "ObjectState::HadToAttack",
    // "Was activated this turn" (CR 700.10), `lower::transform::history`;
    // "that convoked it / this spell" (CR 702.51c), `Filter::ConvokedSource`.
    "ObjectFilter::History",
    "ObjectHistory::AbilityActivated",
    "ObjectHistory::Convoked",
    "ObjectWindow::ThisTurn",
    "ObjectWindow::ThisGame",
    "KeywordAction::Transform",
    "KeywordAction::Convert",
    "PlayerEvent::GainsLife",
    "PlayerEvent::LosesLife",
    // "Whenever a player loses the game" (CR 603.9), `TriggerEvent::PlayerLoses`.
    "PlayerEvent::LosesGame",
    // A trigger on losing control of an object, or on an opponent gaining control of one from you (CR 603.10d).
    "PlayerEvent::LosesControl",
    "EventSpec::ControlChanges",
    // "Whenever you sacrifice a permanent" (CR 701.21a), `TriggerEvent::Sacrifices`.
    "PlayerEvent::Sacrifices",
    // "Whenever you create a token" (CR 111.2, 603.2), `TriggerEvent::CreatesToken`.
    "PlayerEvent::CreatesToken",
    // "Whenever you tap a land for mana" (CR 106.12a), `TriggerEvent::TappedForMana`.
    "PlayerEvent::TapsForMana",
    // "Whenever you commit a crime" (CR 700.13), `TriggerEvent::CommitsCrime`.
    "PlayerEvent::CommitsCrime",
    // "Whenever you expend N" (CR 700.14), `TriggerEvent::Expends`.
    "PlayerEvent::Expends",
    // "Whenever you face a dilemma" (CR 700.17), `TriggerEvent::FacesDilemma`.
    "PlayerEvent::FacesDilemma",
    // "Whenever you scry" and "whenever you surveil" (CR 701.22d, 701.25d),
    // `TriggerEvent::Scries` and `TriggerEvent::Surveils`.
    "PlayerEvent::Scries",
    "PlayerEvent::Surveils",
    // "Whenever you get {E}" (CR 107.14), `TriggerEvent::GetsEnergy`.
    "PlayerEvent::GetsEnergy",
    "PlayerEvent::Draws",
    // "When you unlock this door" (CR 709.5h), `TriggerEvent::UnlocksThisDoor`.
    "PlayerEvent::UnlocksDoor",
    // "Whenever you fully unlock a Room" (CR 709.5i), `TriggerEvent::FullyUnlocks`.
    "PlayerEvent::FullyUnlocksRoom",
    "PlayerEvent::EntersUnderControl",
    "SpellEvent::Cast",
    // "Whenever you copy a spell" (CR 707.10), `TriggerEvent::Copies`.
    "SpellEvent::Copy",
    "Keyword::WithReminder",
    "Keyword::Flying",
    "Keyword::Reach",
    "Keyword::FirstStrike",
    "Keyword::DoubleStrike",
    "Keyword::Deathtouch",
    "Keyword::Lifelink",
    "Keyword::Trample",
    "Keyword::TrampleOverPlaneswalkers",
    "Keyword::Vigilance",
    "Keyword::Haste",
    "Keyword::Menace",
    "Keyword::Defender",
    "Keyword::Indestructible",
    "Keyword::Infect",
    "Keyword::Wither",
    "Keyword::Fear",
    "Keyword::Intimidate",
    "Keyword::Shadow",
    "Keyword::Horsemanship",
    "Keyword::Skulk",
    "Keyword::Flash",
    "Keyword::Hexproof",
    "Keyword::Shroud",
    "Keyword::Ward",
    "Keyword::Exalted",
    "Keyword::Flanking",
    "ActivationOrigin::Ordinary",
    // Crew is an activated ability like any other (CR 702.122a).
    "ActivationOrigin::Crew",
    "Instruction::Effect",
    // Costs (CR 118, 602.1a).
    "CostPart::TapSymbol",
    // One reader, `ability::costs::cost_part`: it refuses an action it does not
    // know by name, so no lane lets this kind through on its own.
    "CostPart::PlayerAction",
    "CostPart::Mana",
    "CostPart::ChangeTapState",
    "CostPart::Sacrifice",
    "CostPart::Discard",
    "CostPart::DiscardHand",
    "CostPart::Life",
    "CostPart::Energy",
    "CostPart::Exert",
    "CostPart::TapHost",
    // The source's own mana cost (CR 118.6); another object's refuses by kind.
    "CostPart::ManaCostOf",
    // A tap of other permanents (CR 602.2b) and crew's total-power tap
    // (CR 702.122a); the constraint is crew's own.
    "CostPart::Constrained",
    "SelectionConstraint::TotalProperty",
    "ManaSymbol::Generic",
    "ManaSymbol::Color",
    "ManaSymbol::Snow",
    "ManaSymbol::X",
    "ManaSymbol::Hybrid",
    "ManaSymbol::MonocoloredHybrid",
    "ManaSymbol::Phyrexian",
    // Numbers (CR 107).
    "Expr::Constant",
    "Expr::AnnouncedX",
    "Expr::CountObjects",
    "Count::Exactly",
    "NumberTest::Compare",
    // References and sets (CR 109, 113.7, 113.8, 115).
    "PlayerRef::AbilityController",
    "PlayerRef::Target",
    "PlayerRef::ControllerOf",
    "PlayerRef::OwnerOf",
    "PlayerRef::AsOf",
    "Moment::ThisSpellCast",
    "PlayerRef::GiftedPlayer",
    // `players::who`.
    "Condition::ExistsPlayer",
    "PlayerSet::Matching",
    "ObjectFilter::Extreme",
    "PlayerRef::ActivePlayer",
    "PlayerRef::DefendingPlayerOf",
    "PlayerSet::One",
    "PlayerSet::All",
    "PlayerSet::OpponentsOf",
    "PlayerSet::Targets",
    "ObjectRef::Source",
    "ObjectRef::GrantingObject",
    "ObjectRef::Target",
    "ObjectRef::AttachedTo",
    // "Enchanted creature" read when the ability resolves: the source's host,
    // or, once the source left, the host it last had (CR 608.2h, 303.4).
    "ObjectRef::AttachedToCurrentOrLastKnown",
    // Lowered only as a set (`ObjectSet::One(EventSubject)` is the one-member
    // event group); `obj_ref` still refuses the bare reference (CR 603.2).
    "ObjectRef::EventSubject",
    // Lowered only inside the query "the card the source became": the self
    // zone-change trigger's target filter reads them as its source-card atom
    // (CR 400.7e, 603.6), and any other arrangement keeps its own refusal.
    "ObjectRef::Query",
    "ObjectRef::EventDestination",
    // Lowered only as a pump amount: "power and toughness each become twice
    // their current value" reads the object this effect affects (CR 613.4c,
    // 701.10a; `effects::pump_of_affected`), and `obj_ref` still refuses the
    // bare reference, as it does for `EventSubject`.
    "ObjectRef::Affected",
    "ObjectSet::InZone",
    // A cast of copies: `play::of_copies` (CR 707.12).
    "ObjectSet::Copies",
    "Operation::CopyCards",
    "ObjectSet::One",
    "ObjectSet::Targets",
    "ObjectSet::Zone",
    // Read only as the sources one is chosen from (`replace_made::pair`; CR 609.7a).
    "ObjectSet::DamageSources",
    "ObjectSet::Union",
    "ObjectSet::EventGroup",
    "ZoneScope::Shared",
    "ZoneScope::Players",
    "ObjectKind::Any",
    "ObjectKind::Permanent",
    "ObjectKind::Card",
    "TargetKind::Player",
    "TargetKind::DamageRecipient",
    "TargetKind::Object",
    "Recipients::Targets",
    "Recipients::Target",
    "Recipients::Objects",
    "Recipients::Players",
    "Recipients::Union",
    // Filters (CR 109.2, 109.5, 115.1).
    "ObjectFilter::Any",
    "ObjectFilter::AllOf",
    "ObjectFilter::AnyOf",
    "ObjectFilter::Not",
    "ObjectFilter::CardType",
    "ObjectFilter::Supertype",
    "ObjectFilter::Subtype",
    "ObjectFilter::Color",
    "ObjectFilter::Colorless",
    "ObjectFilter::Name",
    "Operation::Meld",
    "ObjectFilter::HasKeyword",
    // CR 702.51a, 702.147, 702.164: the families a filter reads, `lower::filter`.
    "ObjectFilter::HasKeywordFamily",
    "KeywordFamily::Convoke",
    "KeywordFamily::Decayed",
    "KeywordFamily::Flashback",
    "KeywordFamily::Morph",
    "KeywordFamily::Suspend",
    "KeywordFamily::Kicker",
    "KeywordFamily::Unearth",
    "KeywordFamily::Toxic",
    "ObjectFilter::ControlledBy",
    "ObjectFilter::OwnedBy",
    "ObjectFilter::SameObject",
    "ObjectFilter::AttachedTo",
    "ObjectFilter::BlockedByObject",
    "ObjectFilter::BlockingObject",
    "ObjectFilter::SharesNameWith",
    "ObjectFilter::Shares",
    "ObjectFilter::SharesMostCommonColor",
    "ObjectFilter::SharesColorWithAny",
    "ObjectFilter::Property",
    "ObjectFilter::Token",
    "ObjectFilter::Tapped",
    "ObjectFilter::DamagedBy",
    // CR 400.7, 404.1: put into a graveyard this turn, `lower::filter`.
    "ObjectFilter::ArrivedThisTurn",
    // CR 700.9, `Filter::Modified`.
    "ObjectFilter::Modified",
    "ObjectFilter::Attacking",
    "ObjectFilter::Blocking",
    "ObjectFilter::IsCard",
    "ObjectFilter::HasBasicLandType",
    "ObjectFilter::InZone",
    // Effects (CR 701, 119, 120, 121, 122).
    "Operation::DealDamage",
    "DamageRider::ExcessTo",
    "Operation::Destroy",
    "Operation::SetTapped",
    "Operation::Move",
    "Operation::PutCounters",
    "Operation::Draw",
    "Operation::DrawUpTo",
    "Operation::GainLife",
    "Operation::LoseLife",
    "Operation::SetLifeTotal",
    "Operation::Mill",
    "Operation::CreateRegenerationShields",
    "Operation::AddMana",
    "Operation::PlayCards",
    "PlayCost::Free",
    "Operation::Keyword",
    "KeywordAction::Investigate",
    "KeywordAction::GainEnergy",
    "KeywordAction::Incubate",
    "KeywordAction::BecomeMonarch",
    // Day and night (CR 732.1), `TriggerEvent::DayNightChanges`, `Cond::DayNight`.
    "KeywordAction::BecomeDay",
    "KeywordAction::BecomeNight",
    "PlayerEvent::DayNightChanges",
    "KeywordAction::Venture",
    "KeywordAction::TakeInitiative",
    "KeywordAction::Explore",
    "KeywordAction::Connive",
    "KeywordAction::TakeExtraTurn",
    "KeywordAction::TimeTravel",
    // One-shot skips of a turn, untap step, draw step or combat phase (CR 500.11, 614.10).
    "KeywordAction::Skip",
    "SkippedPart::Turn",
    "SkippedPart::UntapStep",
    "SkippedPart::DrawStep",
    "SkippedPart::CombatPhase",
    "KeywordAction::Monstrosity",
    "KeywordAction::PhaseOut",
    "ObjectKeywordAction::PhaseOut",
    "ObjectKeywordAction::Airbend",
    "ObjectKeywordAction::Detain",
    "Operation::KeywordEach",
    "KeywordAction::Amass",
    "KeywordAction::TapOrUntap",
    "Operation::Manifest",
    "ManifestSource::TopOfLibrary",
    "KeywordAction::ManifestDread",
    "KeywordAction::RingTempts",
    "KeywordAction::Learn",
    "KeywordAction::Earthbend",
    "KeywordAction::Awaken",
    "KeywordAction::Recruit",
    "KeywordAction::Endure",
    "KeywordAction::EmpowerJace",
    "KeywordAction::Adapt",
    "KeywordAction::Ascend",
    "KeywordAction::Bolster",
    "KeywordAction::Forage",
    "KeywordAction::Blight",
    "KeywordAction::Airbend",
    "KeywordAction::Detain",
    "KeywordAction::CollectEvidence",
    // "Clash with an opponent" (CR 701.30), `lower::clash`.
    "Operation::Clash",
    "CostPart::Keyword",
    "CostKeyword::Blight",
    "CostKeyword::Forage",
    "ActivatedKeyword::Exhaust",
    "ActivatedKeyword::Boast",
    "ManaProduction::Amount",
    "ManaProduction::All",
    "ManaProduction::ChooseOne",
    "CounterKind::PowerToughness",
    "MovementDestination::OwnersHand",
    "MovementDestination::OwnersGraveyard",
    "MovementDestination::Exile",
    "MovementDestination::Library",
    "LibraryChooser::Owners",
    // An activated ability's limits and the change of its cost (CR 602.5, 601.2f): `activators`,
    // which refuses every other keyword and modifier by shape.
    "ActivationRule::Cost",
    "ActivationRule::MaxPerTurn",
    "Change::ActivationRule",
    "ActivatedKeyword::Forecast",
    // fam-state-condition: `lower::transform::state`.
    "ObjectState::Monstrous",
    "ObjectState::Renowned",
    "ObjectState::Suspected",
    "ObjectState::Prepared",
    "ObjectState::Blocked",
    "ObjectState::Goaded",
    "ObjectState::PowerBelowToughness",
    "ObjectState::PowerEqualsToughness",
    "ObjectState::HasX",
    "ObjectState::HasAdventure",
    "ObjectState::Suspended",
    // `flow::condition` reads a player's state and refuses any other by name.
    "Condition::PlayerState",
    "PlayerState::Monarch",
    "PlayerState::Poisoned",
    "PlayerState::InTheirMainPhase",
    "PlayerState::InTheirUpkeep",
    "PlayerState::MaxSpeed",
    "PlayerState::CitysBlessing",
    "PlayerState::EnduringStory",
    "PlayerState::CommittedCrime",
    "PlayerState::Descended",
    "PlayerState::CompletedDungeon",
    "PlayerState::FullParty",
    "PlayerState::BeingAttacked",
    "NumberTest::AnyOf",
    // `filter::your_team` reads it; anywhere else it is no condition of `flow::condition`.
    "Condition::SameTeam",
    // `library::bf_state` reads how a card enters and refuses the rest `shape:arrival`.
    "BattlefieldState::AttachedTo",
    "BattlefieldState::Attacking",
    // The put that takes the pick reads what it says of the destination.
    "SelectionConstraint::CanMoveTo",
    // fam-objects
    "ObjectSet::Take",
    "SequenceEnd::Top",
    "ObjectFilter::HasAttached",
    "ObjectSet::Difference",
    // Abilities and spells on the stack (CR 113.1, 115.9, 405.1), `filter::on_stack`.
    "ObjectFilter::OnStack",
    "ObjectFilter::AbilityOf",
    "ObjectFilter::TargetsAny",
    "ObjectKind::Ability",
    "StackTrait::Activated",
    "StackTrait::Triggered",
    "StackTrait::Spell",
    "StackTrait::SingleTarget",
    // The cards exiled with this (CR 607.2a), only as a set: `filter::linked_set`.
    "ObjectFilter::ExiledWith",
    "CardPlayAction::Either",
    // Cards looked at, revealed or exiled until one fits, and what is done with them (CR 701.20,
    // 406.1): `library::look`, `lanes::m1p_look` and `lanes::m1p_reveal`.
    "Operation::MoveTopCard",
    "Operation::ExileLibraryUntil",
    "ExileLibraryStop::Matching",
    "ExileLibraryStop::CumulativeAtLeast",
    "ObjectSet::ExileUntilMatches",
    "SelectionConstraint::CanMoveTo",
    // Said of a permanent as it is put onto the battlefield (CR 303.4f, 611.2c):
    // `lanes::m1_t15` and `lanes::arrive_changes`.
    "BattlefieldState::AttachedTo",
    "BattlefieldState::Changes",
    // "You may draw a card. If you do" (CR 118.12): `lanes::pay_by_doing`.
    "CostPart::Draw",
    // A set noted once and named by what follows (CR 608.2c): `lanes::note_objects`.
    "Operation::NoteObjects",
    // What a permission to play gives the spell (CR 611.2c): `player_rule::permit`.
    "Operand::Duration",
    "Operand::Term[SpellEffect/AddAbilityUntil]",
    // Counters on an object (CR 122.1), `counter::filter`; who blocks together, `rule`.
    "ObjectFilter::Counters",
    "RuleChange::CombatGroup",
    "CombatRole::BlockedAttacker",
    // fam-numbers: `lower::arith`, `lower::dice`.
    "KeywordAction::RollDie",
    "Expr::DieResult",
    "Expr::Maximum",
    "Expr::Minimum",
    "Expr::Conditional",
    // fam-players: what each player does and which players (CR 101.4, 102.1, 608.2c),
    // `players`; the players who did (or did not do) what an earlier instruction says,
    // `lanes::m1_earlier` and `players::took`.
    "Instruction::ForEachPlayer",
    "PlayerRef::Bound",
    "PlayerRef::EventOtherPlayer",
    "PlayerRef::EventSubject",
    "PlayerRef::EnchantedBy",
    "PlayerRef::Active",
    "PlayerRef::Acting",
    "PlayerNumber::Permanents",
    "PlayerNumber::CardsInHand",
    "PlayerRef::PlayerOrControllerOf",
    "PlayerSet::OthersThan",
    "PlayerSet::Union",
    "PlayerSet::Intersection",
    "PlayerSet::Matching",
    "Condition::PlayerAttacks",
    // Which players are attacked (CR 508.1b, 508.3a), `atkdef`.
    "EventSpec::Attack",
    "EventSpec::AttackUnblocked",
    "Condition::PlayerTook",
    // Votes for words (CR 701.38), `players::vote`.
    "Operation::Vote",
    "Ballot::Words",
    "VoteOption::Word",
    "Expr::Votes",
    "Condition::Voted",
    "Condition::MostVotes",
    // A count of this turn's events (CR 608.2i), `players::dealt` and `history`.
    "Expr::EventHistory",
    "HistoryMeasure::Occurrences",
    "HistoryMeasure::TotalAmount",
    "HistoryWindow::ThisTurn",
    "HistoryWindow::LastTurn",
    // A trigger too: `TriggerEvent::PlaysLand` (CR 305.1).
    "PlayerEvent::PlaysLand",
    // CR 701.26a: `TriggerEvent::Taps`.
    "PlayerEvent::TapsPermanent",
    // CR 708.7: `TriggerEvent::TurnsFaceUp`.
    "PlayerEvent::TurnsFaceUp",
    // CR 702.170a: `TriggerEvent::BecomesPlotted`.
    "ObjectEvent::Plotted",
    "Condition::PlayerIsActive",
    // `lower::effect_on`.
    "Operation::EffectOn",
    "EffectSubject::Objects",
    "Operand::Term[ExiledCardEffect/AddAbility]",
    "Operand::Term[ExiledCardEffect/AddAbilityIfItDoesntHaveIt]",
    "Operand::Term[ExiledCardEffect/IsPlotted]",
    // `lower::result_set`.
    "ObjectSet::Affected",
    "ObjectFilter::InSet",
    "ObjectRef::Discarded",
    // fam-records: `history::nth_cast`, `filter`.
    "CastScope::Turn",
    "ObjectFilter::NthCast",
    "ObjectState::Warped",
    // fam-chosen: `players::chosen`; `filter::player_ref` refuses them anywhere else.
    "ValueKind::Player",
    "Operation::ChooseAtRandom",
    "Operand::Players",
    "PlayerRef::Chosen",
    // fam-replace: `lower::replace_made`, and every battlefield replacement (CR 614.1): one no
    // reader takes is refused where it is lowered, by its own name.
    "Operation::CreateReplacement",
    "Operation::ModifyEvent",
    "ReplacementActive::Battlefield",
    "ReplacementEvent::Damage",
    "ReplacementLimit::UntilExpired",
    "ReplacementLimit::TotalDamage",
    "ReplacementLimit::NextOccurrence",
    "ReplacementLimit::DamageToEach",
    "ReplacementEvent::Either",
    "ReplacementEvent::ZoneChange",
    "ReplacementEvent::Object",
    "ReplacedObjectEvent::LeavesBattlefield",
    "EventChange::SetDestination",
    "ObjectFilter::InSet",
    "ObjectFilter::AttackingDefender",
    "EventChange::PreventDamage",
    "EventChange::RedirectDamage",
    "EventChange::SetAmount",
    "DamageRedirectAmount::All",
    "DamageRecipients::Target",
    "DamageRecipients::Targets",
    "DamageRecipients::Objects",
    "DamageRecipients::Players",
    "DamageRecipients::ObjectsAndPlayers",
    // A rule for a player (CR 402.2, 305.2, 601.3e, 702.11c, 500.5), `player_rule`.
    "Change::PlayerRule",
    "EffectSubjects::Players",
    "PlayerRule::HandSize",
    "HandSizeRule::Unlimited",
    "HandSizeRule::Adjust",
    "PlayerRule::AdditionalLandPlays",
    "PlayerRule::SpellTiming",
    "SpellTiming::Flash",
    "PlayerRule::GrantKeyword",
    "PlayerKeyword::Hexproof",
    "PlayerRule::RetainMana",
    // A permission to play cards from a zone (CR 601.3, 401.5, 609.4b), `player_rule::permit`.
    "CardPlayAction::PlayLand",
    "PlayerRule::Visibility",
    "PlayerRule::SpendManaAs",
    "VisibilityAudience::AffectedPlayer",
    "VisibilityAudience::Everyone",
    "PlayerRef::Affected",
    "PlayCost::Normal",
    "ManaPayment::Spells",
    "SpendAs::AnyColor",
    "SpendAs::AnyType",
    "PlayLimit::OnePerCardType",
    "PlayLimit::EachTurn",
    "TypeClass::Permanent",
    // What a player can't do, and a step they skip (CR 101.2, 119.7, 121.3, 601.3, 614.10).
    "PlayerRule::LimitPerTurn",
    "PlayerRule::Skip",
    "PlayerAction::CastSpell",
    "PlayerAction::CastOutside",
    "PlayerAction::PlayLand",
    "PlayerAction::GainLife",
    "PlayerAction::Draw",
    "ObjectAction::Cast",
    "SpellTiming::OwnTurnOnly",
    "TurnSection::Untap",
    "TurnSection::Upkeep",
    "TurnSection::Draw",
    // fam-keywords: tiered (CR 702.183a), `spree`.
    "Ability::Tiered",
    // fam-counters: the number is read by `lanes::m1_thisway` (CR 608.2c).
    "Expr::CountersRemoved",
    // fam-powerup: a power-up ability's limits (CR 702.193a), `ability::limits`.
    "ActivatedKeyword::PowerUp",
    // Said of a permanent as it enters by what puts it there (CR 614.12): `enter::when`.
    "BattlefieldState::When",
];

/// Prefixes of kinds that are always table entries (excluding `::Custom`
/// escape variants, which carry a structured payload and are refused).
pub(super) const LOWERED_PREFIX: [&str; 13] = [
    "ManaColor::",
    "CardType::",
    "SuperType::",
    "EventZone::",
    "Comparison::",
    "Property::",
    "LibraryPosition::",
    "MovementOrder::",
    "ExileVisibility::",
    "SubType::",
    "CreatureType::",
    "Supertype::",
    "Color::",
];

pub(super) fn lowered(kind: &str) -> bool {
    if kind.ends_with("::Custom") {
        return false;
    }
    LOWERED.contains(&kind)
        || statics::KINDS.contains(&kind)
        || tokens::KINDS.contains(&kind)
        || effects::KINDS.contains(&kind)
        || mech::LOWERED.contains(&kind)
        || families::lowered(kind)
        || LOWERED_PREFIX.iter().any(|p| kind.starts_with(p))
}

//! `gx-scenario::run::engine::mutant`: deliberately wrong engines for the
//! mutation check (AUDIT-w3 W3-7, REVIEW-219 F20, REVIEW-228 F4). A scenario
//! that passes must prove each rule it cites: each [`Mutation`] breaks what
//! its CR ids say, the corpus test asserts that every passing scenario citing
//! one of them fails on it, and the ledger counts a passing scenario toward
//! `follows` only for the ids a mutation it fails on names ([`super::super::prove`]).
//!
//! A mutation edits the action's operands or setup before `exec` or
//! `control` runs, or the store after it, outside `emit`: the wrong engine
//! is a test fixture, never a game. The rule-family mutations of `rules`
//! (603, 704, 601, the priority checks of 500 to 514) emulate a wrong
//! engine the same way: a fact hidden from one decision verb and restored
//! after it, a card table read wrongly, or the turn left in another step.

mod attach;
mod cast;
mod combat;
mod commander;
mod control;
mod fx8;
mod keyword;
mod leave;
mod moves;
mod owed;
mod replace;
mod rules;
mod statics;
mod trig_faces;
mod words;

pub(super) use rules::Hidden;
pub use statics::StaticWord;
pub use words::Word;

use super::verbs::Kind;
use super::{Game, Layout, refused};
use crate::dsl::Verb;
use crate::run::Refusal;
use gx_prog::op::Opcode;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, Pos, ZoneKind};
use gx_view::repl_index::stub;

/// One way to break `CoreEngine`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mutation {
    /// The real engine.
    #[default]
    None,
    /// A life gain or loss changes no life total; its event still happens (CR 119.3).
    LifeUnchanged,
    /// Setting a life total writes it, with no loss or gain event (CR 119.5).
    SetLifeSilent,
    /// A draw takes the bottom card of the library (CR 121.1).
    DrawFromBottom,
    /// A zone change keeps the old object: its incarnation and its tapped,
    /// damage and counter fields stay (CR 400.7).
    MoveKeepsObject,
    /// A card bound for a library, hand or graveyard goes to its last
    /// controller's, not its owner's (CR 400.3).
    MoveToController,
    /// The starting seat is the one after the seat the tape picks (CR 103.1).
    SeatingIgnored,
    /// The libraries are not shuffled at the start: no shuffle result is read (CR 103.3).
    ShuffleSkipped,
    /// Each opening hand is one card short (CR 103.5).
    DealShort,
    /// A pass changes nothing: priority stays, the step never ends (CR 117.3d, 117.4, 500.2).
    PassIgnored,
    /// The draw step draws nothing (CR 504.1).
    NoTurnDraw,
    /// The untap step untaps every seat's permanents (CR 502.3).
    UntapEverySeat,
    /// Cleanup discards nothing (CR 514.1).
    NoCleanupDiscard,
    /// Cleanup removes no damage (CR 514.2).
    DamageStays,
    /// No card is a replacement or prevention source (CR 614.1, 614.1a,
    /// 614.6, 614.17c, 615.1, 615.6).
    NoReplacements,
    /// Only the first replacement source is one: a modified event meets no
    /// new replacement (CR 616.2).
    OneReplacementOnly,
    /// A replacement choice takes another candidate than the one chosen (CR 616.1, 616.1e).
    ReplaceChoiceIgnored,
    /// A "one or more" trigger triggers once per object (CR 603.2c).
    BatchTriggerPerObject,
    /// An op over several objects emits one batch per object, so a leaving
    /// watcher no longer looks back at the others (CR 603.10a).
    BatchSplit,
    /// State-based actions never see a life total of 0 or less (CR 704.2, 704.5a).
    SbaSkipped,
    /// One state-based action per check, not all of them at once (CR 704.3).
    SbaOneAtATime,
    /// Lethal damage is ignored (CR 704.5g).
    LethalIgnored,
    /// Deathtouch damage is ignored (CR 704.5h).
    DeathtouchIgnored,
    /// A creature's toughness reads at least 1 (CR 704.5f).
    ToughnessFloor,
    /// No card is legendary: the legend rule is skipped (CR 704.5j).
    NoLegendRule,
    /// No card is a planeswalker: 0 loyalty is ignored (CR 704.5i).
    NoLoyaltyCheck,
    /// A token outside the battlefield stays (CR 704.5d).
    TokensStay,
    /// -1/-1 counters are a kind the checks do not read (CR 704.5q).
    CountersKept,
    /// A cast pays nothing: the pool is given back (CR 601.2h).
    FreeCast,
    /// The untap step gives priority (CR 502.4, 500.3).
    PriorityInUntap,
    /// The cleanup step gives priority (CR 514.3).
    PriorityInCleanup,
    /// The upkeep gives no priority: the turn goes on to the draw step (CR 503.1).
    UpkeepWithoutPriority,
    /// A concession changes nothing (CR 104.3a).
    ConcedeIgnored,
    /// A target choice takes another candidate than the one chosen (CR 601.2c).
    TargetIgnored,
    /// A target filter's context patch is dropped: "you control" holds for
    /// any controller (CR 109.5).
    FilterPatchIgnored,
    /// A target filter's residual atoms are dropped: "with power 2 or less"
    /// holds for any power (CR 115.1).
    FilterResidualIgnored,
    /// A compiled trigger's "this" test is dropped: "when this creature
    /// enters" triggers on any object's move (CR 603.6a).
    TriggerSourceIgnored,
    /// A resolved spell goes to exile, not its owner's graveyard (CR 608.2n).
    SpellExiled,
    /// No ability is a mana ability: the 605.1a bit reads clear, so none
    /// pays during a cast (CR 605.3a, 601.2g).
    ManaBitIgnored,
    /// Every ability is a mana ability: one that moves a library card
    /// resolves at once, with no stack (CR 605.1a, 602.2a).
    AbilityWithoutStack,
    /// A divided amount's list starts at 0: each share but the last reads
    /// one lower, the last takes the rest (CR 601.2d).
    ShareShifted,
    /// X is left out of the total cost: X units come back after the cast (CR 601.2f).
    XLeftOut,
    /// A mode or X announcement takes another value than the one chosen (CR 601.2b).
    AnnounceIgnored,
    /// After a cast the caster passes at once: priority goes to the next seat (CR 117.3c).
    CastPassesPriority,
    /// After a resolution the active seat passes at once (CR 117.3b).
    ResolvePassesPriority,
    /// A spell whose targets are all illegal resolves anyway: its effect
    /// runs on what it can (CR 608.2b).
    NoTargetRecheck,
    /// The waiting rows of a replacement choice lose their applied sets: a
    /// replacement applies again to an event it already modified (CR 614.5, 616.1f).
    AppliedSetsDropped,
    /// A resolving op that suspended at a replacement choice restarts at the
    /// next op: its remaining batches are lost (CR 608.2c).
    RestartSkipsOp,
    /// A concession in a multiplayer game ends it: every other seat but the
    /// active one leaves too (CR 800.4).
    LeaveEndsGame,
    /// A departed seat is still in the turn order: each decision verb sees
    /// it in the game, so it gets priority and its turn begins (CR 800.4k).
    LeftSeatTakesTurn,
    /// A step that gives priority gives it first to the seat after the
    /// active one: the active seat passes at once (CR 117.3a).
    StepPassesPriority,
    /// An attack declaration takes another creature of the seat than the
    /// one chosen (CR 508.1a).
    AttackerIgnored,
    /// An attack declaration takes the next opponent, not the one chosen (CR 508.1b).
    AttackTargetIgnored,
    /// Declaring attackers taps none of them (CR 508.1f).
    AttackersStayUntapped,
    /// A block declaration takes the next legal answer, not the one chosen (CR 509.1a).
    BlockChoiceIgnored,
    /// An attacker whose blockers all left the battlefield is unblocked again (CR 509.1h).
    BlockedFlagCleared,
    /// A permanent that leaves the battlefield keeps its combat role (CR 506.4).
    LeaverStaysInCombat,
    /// Combat damage to a seat changes no life total (CR 510.1a).
    UnblockedDealsNothing,
    /// A blocked attacker with no blocker left deals its damage to the seat
    /// it attacks (CR 510.1c).
    NoBlockerHitsPlayer,
    /// Blockers deal no combat damage to the attacker they block (CR 510.1d).
    BlockersDealNothing,
    /// Combat damage is dealt one creature at a time: a blocker dealt lethal
    /// damage is gone before it deals its own (CR 510.2).
    DamageOneAtATime,
    /// The end of combat removes nothing from combat (CR 511.3).
    CombatNeverEnds,
    /// A replacement that modifies how an event happens is no source; "instead"
    /// and the other kinds still are (CR 614.1).
    ModifyIgnored,
    /// An "instead" replacement is no source (CR 614.1a).
    InsteadIgnored,
    /// A "skip" replacement is no source, its "instead" form included (CR 614.10, 614.10b).
    SkipIgnored,
    /// A "can't" effect is no source (CR 614.17c).
    CantIgnored,
    /// A prevention effect is no source (CR 615.1).
    PreventionIgnored,
    /// A pass gives priority to the seat after the next: the next seat passes at once (CR 117.3d).
    PassSkipsSeat,
    /// The active seat's pass with an empty stack ends the step: the others pass at once (CR 500.2).
    OnePassEndsStep,
    /// A trigger matches the wrong event: a dies trigger reads as an
    /// enters trigger (CR 603.2).
    TriggerEventMisread,
    /// A leaves-the-battlefield trigger does not trigger; other triggers do (CR 603.6c).
    LeaveTriggersIgnored,
    /// State-based actions are checked only when the active seat would
    /// receive priority, not when any seat would (CR 704.2).
    SbaActiveSeatOnly,
    /// No permanent is ever summoning sick: the `sick` setup flag writes
    /// nothing and every action clears the bit (CR 302.6).
    SicknessIgnored,
    /// The card table drops haste (CR 702.10b).
    NoHaste,
    /// The card table drops defender (CR 702.3b).
    NoDefender,
    /// The card table drops vigilance (CR 702.20b).
    NoVigilance,
    /// The card table drops flying (CR 702.9b).
    NoFlying,
    /// The card table drops reach (CR 702.17b).
    NoReach,
    /// The card table drops menace (CR 702.111b).
    NoMenace,
    /// The card table drops first strike: no first-strike damage step (CR 702.7b, 510.4).
    NoFirstStrike,
    /// The card table drops double strike (CR 702.4b).
    NoDoubleStrike,
    /// The card table drops trample (CR 702.19b).
    NoTrample,
    /// The card table drops deathtouch (CR 702.2b, 702.2c).
    NoDeathtouch,
    /// The card table drops lifelink (CR 702.15b, 120.3f).
    NoLifelink,
    /// The card table drops infect (CR 702.90b, 702.90c, 120.3b).
    NoInfect,
    /// The card table drops wither (CR 702.80b, 120.3d).
    NoWither,
    /// The card table drops indestructible (CR 702.12b).
    NoIndestructible,
    /// A leaving seat's departure is one bare `SeatLeaves`: its objects stay (CR 800.4a).
    LeaverKeepsObjects,
    /// Objects a leaver controls but does not own stay on the battlefield (CR 800.4a).
    StolenStays,
    /// The last seat's departure writes no `GameOver` (CR 104.2a).
    NoGameOver,
    /// A game every seat left names the active seat its winner (CR 104.4a).
    DrawHasWinner,
    /// Combat damage is dealt to a seat that left the game (CR 800.4e).
    DamageToLeaver,
    /// The active seat's departure ends the turn: priority passes on to the
    /// next turn (CR 800.4j).
    ActiveLeaveEndsTurn,
    /// Every spell has instant timing: a sorcery is cast at any priority (CR 307.1).
    SorceryAnyTime,
    /// +1/+1 counters are a kind layer 7c does not read (CR 613.4c).
    PlusCountersUnread,
    /// Keyword counters are ordinary counter kinds: layer 6 grants nothing (CR 122.1b).
    KeywordCountersUnread,
    /// A token copy takes none of the copiable values: the card table's
    /// `CREATE_TOKEN_COPY` makes a blank token (CR 707.2).
    CopyValuesLost,
    /// A face-down permanent shows its printed face: the `face-down` setup
    /// flag writes nothing (CR 708.2, 708.2a).
    FaceDownShown,
    /// A cast from the command zone is never counted: no tax (CR 903.8).
    CommanderTaxIgnored,
    /// A commander put into a graveyard or exile is never offered the
    /// command zone: the pending-return bit is lost (CR 903.9a, 704.6d).
    CommanderReturnLost,
    /// The 903.9a offer is a pure zone test: a declined commander is
    /// offered again at every check (CR 903.9a).
    CommanderReturnRearmed,
    /// No 903.9b rules entry: a commander goes to a hand or a library (CR 903.9b).
    CommanderReplacementIgnored,
    /// Combat damage from a commander is not tallied (CR 903.10a, 704.6c).
    CommanderDamageIgnored,
    /// Commander damage is one total over every commander (CR 903.10a).
    CommanderDamageSummed,
    /// The game starts at 20 life (CR 903.7).
    CommanderLifeTwenty,
    /// Commanders start in their owners' libraries (CR 903.6).
    CommanderInLibrary,
    /// The card table's equip ability attaches nothing (CR 701.3a).
    AttachIgnored,
    /// The card table's equip ability has instant timing (CR 702.6a).
    EquipAnyTime,
    /// The card table's Auras are no Auras: an illegal one becomes
    /// unattached instead of going to the graveyard (CR 704.5m).
    AuraNotAura,
    /// The card table's Equipment are Auras: an illegal one goes to the
    /// graveyard instead of becoming unattached (CR 704.5n).
    EquipmentAsAura,
    /// An unattach by any action is undone: the old link is written back (CR 704.5p).
    UnattachUndone,
    /// The card table drops protection (CR 702.16b, 702.16c, 702.16e, 702.16f).
    NoProtection,
    /// The card table's Aura spells have no target (CR 303.4a).
    AuraUntargeted,
    /// An Aura spell that resolves onto the battlefield is unattached (CR 608.3c).
    AuraEntersUnattached,
    /// An Aura spell whose target is illegal goes to the battlefield, not
    /// its owner's graveyard (CR 608.3e).
    IllegalAuraEnters,
    // scen-owed (gx-5ce0): rules built before they had scenarios.
    /// A cast leaves the card where it was: it never moves to the stack (CR 601.2a).
    CastLeavesNoStack,
    /// A permanent spell that resolves goes to its owner's graveyard (CR 608.3).
    PermanentSpellLost,
    /// The combat damage step gives no priority: the turn goes on to end of combat (CR 510.3).
    DamageStepWithoutPriority,
    /// No attackers declared skips nothing: the turn goes on to the damage step (CR 508.8).
    NoAttackersNoSkip,
    /// State-based actions never see a seat that drew from an empty library (CR 704.5b).
    DrewEmptyIgnored,
    /// State-based actions never see ten or more poison counters (CR 704.5c).
    PoisonIgnored,
    /// The deck check reads any deck size as legal (CR 903.5a).
    DeckSizeIgnored,
    /// The deck check reads any number of copies as legal (CR 903.5b).
    DeckCopiesIgnored,
    /// The deck check reads no colour identity (CR 903.5c).
    DeckIdentityIgnored,
    /// Damage dealt by an op changes no life total, damage or counter (CR 120.3, 120.3a, 120.3c, 120.3e).
    DamageResultsDropped,
    /// Damage from a source that left its zone is not dealt (CR 608.2h).
    DepartedSourceHarmless,
    /// The card table's equip ability unattaches first: attaching to the same host attaches again (CR 701.3c).
    EquipReattaches,
    /// An unattached permanent leaves the battlefield for its owner's graveyard (CR 701.3d).
    UnattachedLeaves,
    /// The card table drops flash (CR 702.8a).
    NoFlash,
    /// The card table drops hexproof (CR 702.11b).
    NoHexproof,
    /// The card table drops shroud (CR 702.18a).
    NoShroud,
    /// The card table drops intimidate (CR 702.13b).
    NoIntimidate,
    /// The card table drops shadow (CR 702.28b).
    NoShadow,
    /// The card table drops horsemanship (CR 702.31b).
    NoHorsemanship,
    /// The card table drops fear (CR 702.36b).
    NoFear,
    /// The card table drops skulk (CR 702.118b).
    NoSkulk,
    /// The card table drops every evasion keyword (CR 509.1b).
    EvasionIgnored,
    /// The cleanup reads no state-based action as performed (its frame's
    /// `sba` byte ignored): no priority after one, no second cleanup (CR 514.3a).
    CleanupNoRecheck,
    /// A spell copy is never made: the card table's `COPY_STACK_OBJECT`
    /// does nothing (CR 707.10, 707.10c).
    SpellCopyLost,
    /// Cards have one face: every layout reads normal and no `back` or
    /// `half` face exists (CR 709.3, 709.3b, 712.6d, 716.3, 716.3d).
    FacesIgnored,
    // w5-attach3: control follows layer 2, permanent spells' controllers.
    /// The store controller does not follow layer 2: a permanent whose
    /// controller changed in place gets its old one back (CR 613.1b).
    ControlNotFollowed,
    /// A permanent spell enters under its owner's control, not its
    /// controller's (CR 110.2a).
    EntersUnderOwner,
    /// A permanent spell's target is not rechecked as it resolves: an Aura
    /// with an illegal target enters anyway (CR 608.3b).
    AuraTargetNotRechecked,
    /// The controller a stolen permanent returns to is lost: the store's
    /// `ctl_base` is cleared, so an ended control effect leaves it with
    /// the thief (CR 611.3a).
    ControlBaseLost,
    /// scen-words (gx-5ce1): one of [`Word`]'s wrong engines.
    Words(Word),
    /// A spell with no effect (no routine, or one of `RET` alone) never
    /// leaves the stack as it resolves: a permanent spell does not enter the
    /// battlefield (CR 608.3a).
    StubSpellStays,
    // fx5-trig (REVIEW-main-f7b03ba F2, F4): triggers and faces.
    /// A "whenever you cast" trigger reads as a draw trigger: it never
    /// triggers when a spell becomes cast (CR 601.2i).
    CastTriggerIgnored,
    /// w7-static: one of [`StaticWord`]'s wrong engines.
    Statics(StaticWord),
    /// A menace attacker may be blocked by one creature: the card table
    /// drops menace (CR 509.1c, 702.111b).
    MenaceLoneBlock,
}

impl Mutation {
    /// Every wrong engine, with the CR ids whose scenarios must fail on it.
    pub const ALL: &'static [(Mutation, &'static [&'static str])] = &[
        (Mutation::LifeUnchanged, &["119.3"]),
        (Mutation::SetLifeSilent, &["119.5"]),
        (Mutation::DrawFromBottom, &["121.1"]),
        (Mutation::MoveKeepsObject, &["400.7"]),
        (Mutation::MoveToController, &["400.3"]),
        (Mutation::SeatingIgnored, &["103.1"]),
        (Mutation::ShuffleSkipped, &["103.3"]),
        (Mutation::DealShort, &["103.5"]),
        (Mutation::PassIgnored, &["117.4"]),
        (Mutation::NoTurnDraw, &["504.1"]),
        (Mutation::UntapEverySeat, &["502.3"]),
        (Mutation::NoCleanupDiscard, &["514.1"]),
        (Mutation::DamageStays, &["514.2"]),
        (Mutation::NoReplacements, &["614.6", "615.6"]),
        (Mutation::OneReplacementOnly, &["616.2"]),
        (Mutation::ReplaceChoiceIgnored, &["616.1", "616.1e"]),
        (Mutation::BatchTriggerPerObject, &["603.2c"]),
        (Mutation::BatchSplit, &["603.10a"]),
        (Mutation::SbaSkipped, &["704.5a"]),
        (Mutation::SbaOneAtATime, &["704.3"]),
        (Mutation::LethalIgnored, &["704.5g"]),
        (Mutation::DeathtouchIgnored, &["704.5h"]),
        (Mutation::ToughnessFloor, &["704.5f"]),
        (Mutation::NoLegendRule, &["704.5j"]),
        (Mutation::NoLoyaltyCheck, &["704.5i"]),
        (Mutation::TokensStay, &["704.5d"]),
        (Mutation::CountersKept, &["704.5q"]),
        (Mutation::FreeCast, &["601.2h"]),
        (Mutation::PriorityInUntap, &["502.4", "500.3"]),
        (Mutation::PriorityInCleanup, &["514.3"]),
        (Mutation::UpkeepWithoutPriority, &["503.1"]),
        (Mutation::ConcedeIgnored, &["104.3a"]),
        (Mutation::TargetIgnored, &["601.2c"]),
        (Mutation::FilterPatchIgnored, &["109.5"]),
        (Mutation::FilterResidualIgnored, &["115.1"]),
        (Mutation::TriggerSourceIgnored, &["603.6a"]),
        (Mutation::SpellExiled, &["608.2n"]),
        (Mutation::ManaBitIgnored, &["605.3a", "601.2g"]),
        (Mutation::AbilityWithoutStack, &["605.1a", "602.2a"]),
        (Mutation::ShareShifted, &["601.2d"]),
        (Mutation::XLeftOut, &["601.2f"]),
        (Mutation::AnnounceIgnored, &["601.2b"]),
        (Mutation::CastPassesPriority, &["117.3c"]),
        (Mutation::ResolvePassesPriority, &["117.3b"]),
        (Mutation::NoTargetRecheck, &["608.2b"]),
        (Mutation::AppliedSetsDropped, &["614.5", "616.1f"]),
        (Mutation::RestartSkipsOp, &["608.2c"]),
        (Mutation::LeaveEndsGame, &["800.4"]),
        (Mutation::LeftSeatTakesTurn, &["800.4k"]),
        (Mutation::StepPassesPriority, &["117.3a"]),
        (Mutation::AttackerIgnored, &["508.1a"]),
        (Mutation::AttackTargetIgnored, &["508.1b"]),
        (Mutation::AttackersStayUntapped, &["508.1f"]),
        (Mutation::BlockChoiceIgnored, &["509.1a"]),
        (Mutation::BlockedFlagCleared, &["509.1h"]),
        (Mutation::LeaverStaysInCombat, &["506.4"]),
        (Mutation::UnblockedDealsNothing, &["510.1a"]),
        (Mutation::NoBlockerHitsPlayer, &["510.1c"]),
        (Mutation::BlockersDealNothing, &["510.1d"]),
        (Mutation::DamageOneAtATime, &["510.2"]),
        (Mutation::CombatNeverEnds, &["511.3"]),
        (Mutation::ModifyIgnored, &["614.1"]),
        (Mutation::InsteadIgnored, &["614.1a"]),
        (Mutation::SkipIgnored, &["614.10", "614.10b"]),
        (Mutation::CantIgnored, &["614.17c"]),
        (Mutation::PreventionIgnored, &["615.1"]),
        (Mutation::PassSkipsSeat, &["117.3d"]),
        (Mutation::OnePassEndsStep, &["500.2"]),
        (Mutation::TriggerEventMisread, &["603.2"]),
        (Mutation::LeaveTriggersIgnored, &["603.6c"]),
        (Mutation::SbaActiveSeatOnly, &["704.2"]),
        (Mutation::SicknessIgnored, &["302.6"]),
        (Mutation::NoHaste, &["702.10b"]),
        (Mutation::NoDefender, &["702.3b"]),
        (Mutation::NoVigilance, &["702.20b"]),
        (Mutation::NoFlying, &["702.9b"]),
        (Mutation::NoReach, &["702.17b"]),
        (Mutation::NoMenace, &["702.111b"]),
        (Mutation::NoFirstStrike, &["702.7b", "510.4"]),
        (Mutation::NoDoubleStrike, &["702.4b"]),
        (Mutation::NoTrample, &["702.19b"]),
        (Mutation::NoDeathtouch, &["702.2b", "702.2c"]),
        (Mutation::NoLifelink, &["702.15b", "120.3f"]),
        (Mutation::NoInfect, &["702.90b", "702.90c", "120.3b"]),
        (Mutation::NoWither, &["702.80b", "120.3d"]),
        (Mutation::NoIndestructible, &["702.12b"]),
        (Mutation::LeaverKeepsObjects, &["800.4a"]),
        (Mutation::StolenStays, &["800.4a"]),
        (Mutation::NoGameOver, &["104.2a"]),
        (Mutation::DrawHasWinner, &["104.4a"]),
        (Mutation::DamageToLeaver, &["800.4e"]),
        (Mutation::ActiveLeaveEndsTurn, &["800.4j"]),
        (Mutation::SorceryAnyTime, &["307.1"]),
        (Mutation::PlusCountersUnread, &["613.4c"]),
        (Mutation::KeywordCountersUnread, &["122.1b"]),
        (Mutation::CopyValuesLost, &["707.2"]),
        (Mutation::FaceDownShown, &["708.2", "708.2a"]),
        (Mutation::CommanderTaxIgnored, &["903.8"]),
        (Mutation::CommanderReturnLost, &["903.9a", "704.6d"]),
        (Mutation::CommanderReturnRearmed, &["903.9a"]),
        (Mutation::CommanderReplacementIgnored, &["903.9b"]),
        (Mutation::CommanderDamageIgnored, &["903.10a", "704.6c"]),
        (Mutation::CommanderDamageSummed, &["903.10a"]),
        (Mutation::CommanderLifeTwenty, &["903.7"]),
        (Mutation::CommanderInLibrary, &["903.6"]),
        (Mutation::AttachIgnored, &["701.3a"]),
        (Mutation::EquipAnyTime, &["702.6a"]),
        (Mutation::AuraNotAura, &["704.5m"]),
        (Mutation::EquipmentAsAura, &["704.5n"]),
        (Mutation::UnattachUndone, &["704.5p"]),
        (
            Mutation::NoProtection,
            &["702.16b", "702.16c", "702.16e", "702.16f"],
        ),
        (Mutation::AuraUntargeted, &["303.4a"]),
        (Mutation::AuraEntersUnattached, &["608.3c"]),
        (Mutation::IllegalAuraEnters, &["608.3e"]),
        // scen-owed (gx-5ce0)
        (Mutation::CastLeavesNoStack, &["601.2a"]),
        (Mutation::PermanentSpellLost, &["608.3"]),
        (Mutation::DamageStepWithoutPriority, &["510.3"]),
        (Mutation::NoAttackersNoSkip, &["508.8"]),
        (Mutation::DrewEmptyIgnored, &["704.5b"]),
        (Mutation::PoisonIgnored, &["704.5c"]),
        (Mutation::DeckSizeIgnored, &["903.5a"]),
        (Mutation::DeckCopiesIgnored, &["903.5b"]),
        (Mutation::DeckIdentityIgnored, &["903.5c"]),
        (Mutation::AnnounceIgnored, &["107.3a"]),
        (Mutation::AttackTargetIgnored, &["802.3"]),
        (
            Mutation::DamageResultsDropped,
            &["120.3", "120.3a", "120.3c", "120.3e"],
        ),
        (Mutation::DepartedSourceHarmless, &["608.2h"]),
        (Mutation::EquipReattaches, &["701.3c"]),
        (Mutation::UnattachedLeaves, &["701.3d"]),
        (Mutation::NoFlash, &["702.8a"]),
        (Mutation::NoHexproof, &["702.11b"]),
        (Mutation::NoShroud, &["702.18a"]),
        (Mutation::NoIntimidate, &["702.13b"]),
        (Mutation::NoShadow, &["702.28b"]),
        (Mutation::NoHorsemanship, &["702.31b"]),
        (Mutation::NoFear, &["702.36b"]),
        (Mutation::NoSkulk, &["702.118b"]),
        (Mutation::EvasionIgnored, &["509.1b"]),
        (Mutation::NoHaste, &["702.10c"]),
        (Mutation::CleanupNoRecheck, &["514.3a"]),
        (Mutation::SpellCopyLost, &["707.10", "707.10c"]),
        (
            Mutation::FacesIgnored,
            &["709.3", "709.3b", "712.6d", "716.3", "716.3d"],
        ),
        (Mutation::ControlNotFollowed, &["613.1b"]),
        (Mutation::EntersUnderOwner, &["110.2a"]),
        (Mutation::AuraTargetNotRechecked, &["608.3b"]),
        (Mutation::ControlBaseLost, &["611.3a"]),
        // scen-words (gx-5ce1)
        (Mutation::Words(Word::CostLegsDropped), &["602.2b"]),
        (Mutation::Words(Word::LifeFree), &["119.4"]),
        (
            Mutation::Words(Word::PaidToExile),
            &["701.21", "701.21a", "701.9", "701.9a"],
        ),
        (Mutation::Words(Word::CostChoiceIgnored), &["701.9b"]),
        (Mutation::Words(Word::ActivateAnyTime), &["602.5d"]),
        (Mutation::Words(Word::AbilityTargetsDropped), &["115.1c"]),
        (
            Mutation::Words(Word::TriggerTargetsDropped),
            &["115.1d", "603.3d"],
        ),
        (Mutation::Words(Word::FaceSubtypesDropped), &["205.3a"]),
        (Mutation::Words(Word::SubtypeEffectsDropped), &["613.1d"]),
        (Mutation::Words(Word::SourceNeverTarget), &["115.5"]),
        (Mutation::Words(Word::AnyTargetPlayersOnly), &["115.4"]),
        (
            Mutation::Words(Word::TargetZonesWidened),
            &["115.2", "109.2"],
        ),
        (Mutation::Words(Word::OpponentsAreEveryone), &["102.2"]),
        (Mutation::FilterPatchIgnored, &["108.3", "110.2"]),
        (Mutation::StubSpellStays, &["608.3a"]),
        (Mutation::CastTriggerIgnored, &["601.2i"]),
        (
            Mutation::Statics(StaticWord::StaticPumpIgnored),
            &["604.1", "604.2", "613.1f"],
        ),
        (
            Mutation::Statics(StaticWord::StaticHitsEveryone),
            &["604.2"],
        ),
        (
            Mutation::Statics(StaticWord::AttachedBonusOnSource),
            &["301.5c", "303.4e"],
        ),
        (Mutation::MenaceLoneBlock, &["509.1c", "702.111b"]),
    ];
}

/// What a mutation saw before an action ran.
pub(super) struct Before {
    slots: Vec<Slot>,
    lives: Vec<i32>,
    /// The drawing seat's library, top first.
    library: Vec<u16>,
    /// The action was a decision verb (`control`), not an `op`.
    decided: bool,
    /// Facts hidden from this verb, restored after it.
    hidden: Hidden,
    /// Turns begun before the action.
    turns: u32,
    /// The turn's step (`dsl::STEPS` index) before the action.
    cursor: u8,
    /// Commander markers hidden from the action (903.9b broken).
    cmdr_hid: Vec<(usize, u8)>,
    /// What the scen-owed mutations hid or saw.
    owed: owed::Owed,
}

impl<G: Layout> Game<G> {
    /// The stub id a card name keeps, as the mutation allows (07's stubs).
    pub(super) fn stub_id(&mut self, name: &str) -> Option<u16> {
        let id = self.trig_stub(stub::by_name(name)?)?;
        let family: &[&str] = match self.mutation {
            Mutation::ModifyIgnored => &["Stub Gain Plus One", "Stub Double Counters"],
            Mutation::InsteadIgnored => &[
                "Stub Draw Two",
                "Stub Draw To Life",
                "Stub May Draw Two",
                "Stub Die To Exile",
                "Stub Destroy To Exile",
                "Stub Destroy Self To Exile",
            ],
            Mutation::SkipIgnored => &["Stub Skip Step", "Stub Skip Step Gain"],
            Mutation::CantIgnored => &["Stub Opponents Cant Gain"],
            Mutation::PreventionIgnored => &[
                "Stub Prevent Self",
                "Stub Prevent From Opponents",
                "Stub Double Prevent One",
            ],
            _ => &[],
        };
        if family.contains(&name) {
            return None;
        }
        let first = match self.mutation {
            Mutation::NoReplacements => return None,
            Mutation::OneReplacementOnly => {
                let r = self.g.regions();
                !(0..r.slots.len()).any(|i| {
                    !zone::bit(r.free, i) && r.slots.get(i).is_some_and(|s| s.card >= stub::FIRST)
                })
            }
            _ => true,
        };
        first.then_some(id)
    }

    /// Breaks the deal after `control::game` dealt (CR 103.5).
    pub(super) fn mutate_deal(&mut self) -> Result<(), Refusal> {
        if self.mutation != Mutation::DealShort {
            return Ok(());
        }
        for s in 0..self.seats as usize {
            let mut r = self.g.regions();
            let Some(&slot) = zone::segment(r.order, r.zones, r.index, zone::hand(s)).first()
            else {
                continue;
            };
            r.parts()
                .move_slot(slot, zone::hand(s), zone::library(s), Pos::Top)
                .map_err(|e| refused(format!("{e:?}")))?;
        }
        Ok(())
    }

    /// Runs an `op` the mutation replaces: `Some` when it did, instead of `exec`.
    pub(super) fn mutate_op(&mut self, code: Opcode, regs: &[u32; 8]) -> Option<u32> {
        if self.mutation != Mutation::SetLifeSilent || code != Opcode::SetLife {
            return None;
        }
        let seat = usize::try_from(regs[0]).ok()?;
        let life = regs[1] as i32;
        self.set_life(seat, life);
        Some(1)
    }

    /// A decision verb the mutation answers itself: `Some` when it did.
    pub(super) fn mutate_decide(&self, verb: Verb) -> Option<u32> {
        let ignored = match self.mutation {
            Mutation::PassIgnored => verb == Verb::Pass,
            Mutation::ConcedeIgnored => verb == Verb::Concede,
            _ => false,
        };
        ignored.then_some(1)
    }

    /// The legal index answered for the chosen `index` of `count`: a
    /// replacement choice (CR 616.1, `replace`), a target, an announcement
    /// or a share, as the mutation misreads it.
    pub(super) fn mutate_choice(&self, index: u32, count: u32, replace: bool, kind: Kind) -> u32 {
        let m = match kind {
            _ if replace => Mutation::ReplaceChoiceIgnored,
            Kind::Target => Mutation::TargetIgnored,
            Kind::Announce => Mutation::AnnounceIgnored,
            Kind::Block => Mutation::BlockChoiceIgnored,
            Kind::Cost => Mutation::Words(Word::CostChoiceIgnored),
            Kind::Share if self.mutation == Mutation::ShareShifted => {
                return index.saturating_sub(1);
            }
            _ => return index,
        };
        if self.mutation == m && count > 1 {
            (index + 1) % count
        } else {
            index
        }
    }

    /// The store as the mutation needs it, before an action.
    pub(super) fn before(&mut self, code: Option<Opcode>, regs: &[u32; 8]) -> Option<Before> {
        if self.mutation == Mutation::None {
            return None;
        }
        let seat = regs[0] as usize;
        let library = if code == Some(Opcode::Draw) && seat < self.seats as usize {
            let zn = zone::library(seat);
            let r = self.g.regions();
            zone::segment(r.order, r.zones, r.index, zn).to_vec()
        } else {
            Vec::new()
        };
        let decided = code.is_none();
        if decided {
            // A refusal here shows as the verb's own refusal.
            self.skip_restart().ok()?;
        }
        let hidden = if decided {
            self.hide()
        } else {
            Hidden::default()
        };
        let turns = self.log.of(gx_state::event::EventKind::TurnBegin as u8);
        let cmdr_hid = self.commander_before();
        let owed = self.owed_before(code, regs);
        let r = self.g.regions();
        Some(Before {
            cmdr_hid,
            owed,
            slots: r.slots.to_vec(),
            lives: r.seats.iter().map(|s| s.life).collect(),
            library,
            decided,
            hidden,
            turns,
            cursor: self.g.regions().turn_plan.cursor,
        })
    }

    /// Breaks the store after an action.
    pub(super) fn after(&mut self, b: Option<Before>) -> Result<(), Refusal> {
        let Some(b) = b else { return Ok(()) };
        self.unhide(&b.hidden);
        self.turn_mutation(b.turns);
        self.combat_after(&b);
        self.keyword_after();
        self.leave_after(&b);
        self.commander_after(&b.cmdr_hid);
        self.attach_after(&b)?;
        self.owed_after(&b)?;
        self.control_after(&b);
        self.words_after(&b)?;
        match self.mutation {
            Mutation::LifeUnchanged if !b.decided => {
                for (s, l) in self.g.regions().seats.iter_mut().zip(&b.lives) {
                    s.life = *l;
                }
            }
            Mutation::MoveKeepsObject => self.keep_objects(&b),
            Mutation::DrawFromBottom => self.draw_from_bottom(&b),
            Mutation::MoveToController => self.move_to_controller(&b)?,
            Mutation::NoTurnDraw if b.decided => {
                self.undo_moves(&b, ZoneKind::Library, ZoneKind::Hand)?;
            }
            Mutation::NoCleanupDiscard if b.decided => {
                self.undo_moves(&b, ZoneKind::Hand, ZoneKind::Graveyard)?;
            }
            Mutation::DamageStays if b.decided => {
                for (s, old) in self.g.regions().slots.iter_mut().zip(&b.slots) {
                    if s.damage == 0 && s.zone == old.zone {
                        s.damage = old.damage;
                    }
                }
            }
            Mutation::UntapEverySeat if b.decided => self.untap_all(&b),
            Mutation::SpellExiled if b.decided => self.exile_resolved(&b)?,
            Mutation::AppliedSetsDropped if b.decided => self.drop_applied()?,
            _ => {}
        }
        Ok(())
    }
}

// group: EngDepartedAttacker + HOMES + SCOPED + POINTS
//! `gx-scenario::run::engine::mutant::eng_departed_attacker`: the engine points of what an
//! attacker that has left was attacking (CR 608.2h), each a one-line wrong branch behind
//! `gx_state::mutant::on` (docs/hld/16-scenarios.md, "Engine points").

group! {
    EngDepartedAttacker;
    /// An object that has left attacked nothing.
    DepartedAttackerAttacksNothing,
    /// One whose last known information does not say it attacked the player it was declared
    /// to attack: so does a creature that was removed from combat before it left.
    DepartedAttackReadAsDeclared,
    /// What it was declared to attack is kept, not what it was attacking as it left.
    DepartedAttackKeptAsDeclared,
    /// One given up for the cost of its own attack was attacking.
    DepartedAttackKeptBeforeItsCost,
    /// A trigger on its source's leaving does not know what the source was attacking.
    DiesAttackNotKept,
    /// What it was attacking takes an entry of the shared pool, which fills up.
    DepartedAttackTakesAnEntry,
    /// So does what any attacker with an ability that waits was attacking, read or not.
    DepartedAttackKeptUnread,
    /// A creature of a declaration that has left attacked nobody, for a trigger that counts them
    /// by whom they attack.
    DepartedMemberAttackedNobody,
    /// What the creature an attack trigger names was attacking is not kept as it leaves.
    SubjectAttackNotKept,
    /// Nor when the trigger asks whether that creature is attacking a certain player.
    AskedAttackNotKept,
}

/// The name each variant turns on.
pub const POINTS: &[(M, &str)] = &[
    (M::DepartedAttackerAttacksNothing, "departed-attacker-attacks-nothing"),
    (M::DepartedAttackReadAsDeclared, "departed-attack-read-as-declared"),
    (M::DepartedAttackKeptAsDeclared, "departed-attack-kept-as-declared"),
    (M::DepartedAttackKeptBeforeItsCost, "departed-attack-kept-before-its-cost"),
    (M::DiesAttackNotKept, "dies-attack-not-kept"),
    (M::DepartedAttackTakesAnEntry, "departed-attack-takes-an-entry"),
    (M::DepartedAttackKeptUnread, "departed-attack-kept-unread"),
    (M::DepartedMemberAttackedNobody, "departed-member-attacked-nobody"),
    (M::SubjectAttackNotKept, "subject-attack-not-kept"),
    (M::AskedAttackNotKept, "asked-attack-not-kept"),
];

/// No engine point is rule-wide: each is claim-scoped to its scenarios.
pub const ALL: &[(M, &[&str])] = &[];

const REAL: &str = "an-attacker-that-left-damages-the-player-it-was-attacking";
const EACH: &str = "attackers-that-left-damage-what-each-was-attacking-as-it-left";
const REGROWN: &str = "an-attacker-that-regenerated-and-then-left-damages-nobody";
const MOVED: &str = "an-attacker-that-left-damages-the-player-reselected-for-it";
const TOLL: &str = "an-attacker-given-up-for-its-own-attack-cost-damages-nobody";
const DIED: &str = "an-attacker-that-died-damages-what-it-was-attacking";
const MANY: &str = "twenty-attackers-that-left-each-damage-their-planeswalker";
const DEAF: &str = "an-attacker-that-left-after-nineteen-others-damages-its-planeswalker";
const BOTH: &str = "two-attackers-that-left-were-still-attacking-you";
const SEER: &str = "an-attacker-that-left-was-attacking-your-planeswalker-that-left-after-it";
const YOU: &str = "an-attacker-that-died-attacked-you-so-its-controller-draws-nothing";

const RAID: &str = "a-real-permanent-damages-what-each-small-attacker-attacks";
const ASKED: &str = "a-real-aura-asks-whom-its-destroyed-creature-was-attacking";
const BOUNCED: &str = "a-real-aura-asks-whom-its-returned-creature-was-attacking";
const GONE: &str = "a-real-aura-asks-whom-its-exiled-creature-was-attacking";
const SLAYER: &str = "a-real-equipped-attacker-that-left-damages-the-planeswalker-it-was-attacking";

/// Claim-scoped engine points: CR ids and the scenarios each must kill.
pub const SCOPED: &[(M, &[&str], &[&str])] = &[
    (M::DepartedAttackerAttacksNothing, &["608.2h"], &[REAL, EACH, MOVED, DIED, MANY]),
    (M::DepartedAttackReadAsDeclared, &["608.2h"], &[REGROWN, EACH]),
    (M::DepartedAttackKeptAsDeclared, &["608.2h"], &[MOVED]),
    (M::DepartedAttackKeptBeforeItsCost, &["608.2h"], &[TOLL]),
    (M::DiesAttackNotKept, &["608.2h"], &[DIED]),
    (M::DepartedAttackTakesAnEntry, &["608.2h"], &[MANY]),
    (M::DepartedAttackKeptUnread, &["608.2h"], &[DEAF]),
    (M::DepartedMemberAttackedNobody, &["608.2h"], &[BOTH, SEER, YOU, ASKED, BOUNCED, GONE]),
    (M::SubjectAttackNotKept, &["608.2h"], &[RAID, SLAYER]),
    (M::AskedAttackNotKept, &["608.2h"], &[ASKED, BOUNCED, GONE]),
];

/// The module each engine point breaks.
pub const HOMES: &[(M, &str)] = &[
    (M::DepartedAttackerAttacksNothing, "gx-core::exec::attacked_by"),
    (M::DepartedAttackReadAsDeclared, "gx-state::event::emit::triggers::spill::attacking"),
    (M::DepartedAttackKeptAsDeclared, "gx-state::event::emit::triggers::spill::attacking"),
    (M::DepartedAttackKeptBeforeItsCost, "gx-state::event::emit::triggers::spill::attacking"),
    (M::DiesAttackNotKept, "gx-core::trigger::image"),
    (M::DepartedAttackTakesAnEntry, "gx-state::event::emit::triggers::spill::attacking"),
    (M::DepartedAttackKeptUnread, "gx-state::event::emit::triggers::spill::attacking"),
    (M::DepartedMemberAttackedNobody, "gx-core::control::combat::defended"),
    (M::SubjectAttackNotKept, "gx-core::act::lki"),
    (M::AskedAttackNotKept, "gx-core::act::lki"),
];

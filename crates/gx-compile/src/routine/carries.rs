//! `gx-compile::routine::carries`: which trigger events carry an event group of objects.

use gx_prog::spell::On;

/// Whether a trigger on `on` carries an event group of objects, from a batch or
/// from a single-event trigger: mirrors `gx-core::trigger::subject_of`, which
/// returns an object only for `ZoneMove`, `Tap`, `Untap`, `DeclareAttacker`,
/// `DeclareBlocker`, `CastCommitted`, `SetFace` and `TurnFaceUp` rows, the
/// declaration-of-blockers `Act` (it names the attacker, CR 509.3c), the
/// becomes-a-target `Act` (it names the targeted permanent, CR 115.1), the activation of an ability (its source,
/// CR 602.2), the `Act` of a manifested dread (the card it put into the graveyard, CR 701.62a), and, for a
/// damage row, the source or the recipient object its entry tests
/// (`gx-core::trigger::dmgtrig::subject`; [`crate::dmgtrig::groups`] says which damage
/// rows qualify).
/// Limitation, not a rule: a trigger that reads the group on any other event is
/// refused, `engine:event group without a batch of objects`.
pub fn carries_group(on: &On) -> bool {
    match on {
        On::Enter | On::Die | On::Leave | On::LeaveAlive | On::ToExile(_) => true,
        On::LeaveToHand | On::LeaveToCommand | On::ToHand(_) | On::ToLibrary(_) => true,
        On::ToGraveyard | On::Attacks | On::EntersAttacking | On::Blocks => true,
        On::Tapped | On::Untapped => true,
        On::Cast | On::CopiesSpell | On::Discard | On::Mills | On::ManifestDread => true,
        On::Transforms | On::Mutates | On::TurnedFaceUp | On::Plotted | On::Countered => true,
        On::PhasesOut | On::PhasesIn | On::BecomesMonstrous | On::Connives => true,
        On::Explores | On::Exploits | On::Exerts | On::Fights | On::Crewed => true,
        On::Sacrifice | On::LeaveGraveyard | On::Damage | On::BecomesTarget => true,
        On::BlockersDeclared | On::Unblocked | On::Unattached | On::Attached => true,
        On::ObjectActs(_) | On::Activated(_) | On::Designated(_) | On::ControlChange => true,
        On::CreatesToken | On::PlaysLand | On::PlaysLandFrom(_) | On::Counter(_) => true,
        On::Step(_) | On::Draw | On::GainLife | On::LoseLife | On::RingTempts => false,
        On::CommitsCrime | On::Expend(_) | On::Dilemma | On::Scries | On::Surveils => false,
        On::Proliferates | On::Acts(_) | On::CompletesDungeon | On::Shuffles => false,
        On::WinsFlip | On::RollsDie | On::Amasses | On::GetsEnergy | On::Room => false,
        On::OpeningHand(_) | On::Unlock | On::FullyUnlock | On::ExertAttack => false,
        On::ClassLevel | On::DayNightChanges | On::PlayerLoses | On::DamagePrevented => false,
        On::PlayerBecomesTarget | On::State | On::Chapter => false,
    }
}

//! `gx-ir::continuous`: the typed IR: a continuous effect a spell or an
//! ability makes as it resolves (CR 611.2).
//!
//! Such an effect is made once, lasts until the end of the turn or has no end (CR
//! 611.2a, 514.2, 611.2b) and affects a fixed set of objects: one object, or the
//! objects of a set as it stood when the effect was made (CR 611.2c). Its
//! numbers, X among them, are fixed then too (CR 611.2d). The changes are
//! the [`Change`]s a static ability makes.
//!
//! [`Change`] derives no order or hash, so [`Continuous`] orders and
//! hashes by [`crate::statics::key`], as `StaticAbility` does.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md), [06-layers.md](../../../docs/hld/06-layers.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::change::Change;
use crate::effect::Recipient;
use crate::statics::key;

/// How long a continuous effect lasts (CR 611.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Duration {
    /// Until the cleanup step (CR 611.2a, 514.2).
    #[default]
    EndOfTurn,
    /// No stated end: as long as the game lasts, or as long as the one object
    /// it affects stays in its zone (CR 611.2a, 611.2b, 400.7).
    Indefinite,
    /// Until the next turn of the controller of the ability that made it
    /// begins, before its untap step (CR 611.2a, 500.1, 502.3), also when an
    /// extra turn of that player comes first; for a player who left the game,
    /// until that turn would have begun (CR 800.4m).
    UntilYourNextTurn,
    /// For as long as the source of the ability that made it stays on the
    /// battlefield: it ends when the source leaves, and is not made at all
    /// when the source has already left (CR 611.2b, 400.7).
    WhileSourceOnBattlefield,
    /// For as long as the controller of the ability that made it controls the
    /// source: it ends when the source leaves the battlefield or another
    /// player controls it, and is not made when the source has already left
    /// (CR 611.2b, 400.7, 800.4a).
    WhileYouControlSource,
    /// For as long as the source of the ability that made it remains tapped on
    /// the battlefield: it ends when the source untaps or leaves, and is not
    /// made when the source is already untapped or gone (CR 611.2b, 400.7).
    WhileSourceTapped,
    /// For as long as the one object it affects has a counter of the kind on
    /// it: it ends the moment the last such counter is removed or the object
    /// leaves the battlefield, and is not made when the object has none
    /// (CR 611.2b, 122.1, 400.7).
    WhileAffectedHasCounter(crate::effect::Counter),
    /// For as long as the source of the ability that made it remains on the
    /// battlefield and phased in: it ends as the source leaves or phases out
    /// (CR 611.2b, 702.26f), and is not made when the source has already left.
    /// [`Self::WhileSourceOnBattlefield`] is "until the source leaves", which
    /// phasing out does not end (CR 702.26d).
    WhileSourcePhasedIn,
    // #7293 (appended)
    /// Until the combat phase it is in, or the next one, ends: "this combat" and "until end
    /// of combat" (CR 500.5a, 511.2). It holds through the end of combat step.
    EndOfCombat,
    // fam-periods (appended)
    /// Until the source, a card that the cost of its ability put into exile, is cast from there: it ends
    /// as that spell becomes cast (CR 611.2a, 601.2i), and never if the card leaves exile another way.
    UntilSourceCast,
    /// For as long as the source, which this body put into exile, stays there: it ends as the card
    /// leaves exile, and is not made when the card did not get there (CR 702.99c, 400.7, 611.2b).
    WhileSourceInExile,
    /// Until the end of the next turn of the controller of the ability that made it, in the cleanup step
    /// (CR 611.2a, 514.2): never the turn it is made in; for a player who left the game, until that
    /// turn would have begun (CR 800.4m).
    EndOfYourNextTurn,
    /// For as long as the controller of the ability that made it controls its source and that remains
    /// tapped: it ends with the first of [`Self::WhileYouControlSource`] and [`Self::WhileSourceTapped`]
    /// that would, and is not made when one of them is over (CR 611.2b).
    WhileYouControlTappedSource,
    /// Until the next end step, whoever's turn it is, begins; made in an end step, it lasts until the one
    /// after (CR 611.2a, 513.1).
    UntilNextEndStep,
    /// During the next combat phase of the player who controls the one object it affects as it is made (CR
    /// 611.2a, 511.3): not the combat phase it is made in. The record ends with that phase, or, for a player
    /// who left the game, as their next turn would have begun (CR 800.4m).
    EndOfItsNextCombat,
    /// Until the controller of the ability that made it pays this cost, a special action (CR 116.2c, 611.2a).
    /// It is an effect of its own source, and for as long as it lasts that object has lost the ability
    /// that made it (CR 613.1f).
    UntilPaid(crate::cost::ManaCost),
    /// During the next turn of that player, found as the effect is made (the controller of the effect's one object:
    /// as a turn begins, CR 109.4): never the turn it is made in, also
    /// when an extra turn of that player comes first (CR 611.2a, 500.7). Until then the effect applies to
    /// nothing; for a player who left the game, it ends as that turn would have begun (CR 800.4m).
    DuringNextTurnOf(crate::filter::PlayerRef),
    /// During the combat phase that the instruction just before it added (CR 500.8, 611.2a), and no other of the turn.
    DuringAddedCombat,
    /// For as long as the one object it affects remains tapped on the battlefield (CR 611.2b, 400.7).
    WhileAffectedTapped,
    /// During the extra turn that the instruction before it added (CR 500.7, 611.2a).
    DuringExtraTurn,
}

/// A continuous effect made at resolution, until end of turn or with no end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Continuous {
    /// How long it lasts.
    pub duration: Duration,
    /// What it does, in printed order.
    pub changes: Vec<Change>,
    /// Whom: a target, or the objects of a set when it is made (611.2c).
    pub on: Recipient,
}

impl Continuous {
    /// Whether each object it is on has a record of its own: one object does, and so does each of a set
    /// when the end is asked of each ("for as long as it has a counter", CR 611.2b).
    #[must_use]
    pub const fn each_has_a_record(&self) -> bool {
        use crate::filter::ObjSet;
        matches!(self.duration, Duration::WhileAffectedHasCounter(_))
            || matches!(
                self.on,
                Recipient::Target(_) | Recipient::Objects(ObjSet::One(_) | ObjSet::Entering(_))
            )
    }
}

impl PartialOrd for Continuous {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Continuous {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.duration
            .cmp(&other.duration)
            .then_with(|| self.on.cmp(&other.on))
            .then_with(|| {
                self.changes
                    .iter()
                    .map(key)
                    .cmp(other.changes.iter().map(key))
            })
    }
}

impl core::hash::Hash for Continuous {
    fn hash<H: core::hash::Hasher>(&self, h: &mut H) {
        self.duration.hash(h);
        self.on.hash(h);
        self.changes.len().hash(h);
        for c in &self.changes {
            key(c).hash(h);
        }
    }
}

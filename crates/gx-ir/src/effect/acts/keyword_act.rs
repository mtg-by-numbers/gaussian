//! `gx-ir::effect::keyword_act`: the payload of [`super::Effect::KeywordAct`]
//! (CR 701): keyword actions the engine performs as one action. Later actions
//! append a variant here.

use crate::filter::{Designation, ObjRef, ObjSet, PlayerRef, PlayerSet};
use crate::flow::Cond;
use crate::value::Value;

/// The binding of the player the controller clashes with (CR 701.30b), and of whether the
/// controller won: apart from every loop's, which count from 0, and every bound number's.
pub const CLASHED: u8 = 250;

/// One keyword action (CR 701).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeywordAct {
    /// The permanent connives `n` times at once (CR 701.50a): its controller
    /// draws `n` cards, then discards `n` cards, and the permanent gets a
    /// +1/+1 counter for each nonland card discarded this way (CR 701.50e).
    /// A permanent gone from the battlefield connives by its last known
    /// information: its last controller still draws and discards, and no
    /// counter is put (CR 701.50c).
    Connive(ObjRef, Value),

    /// The player takes an extra turn after the current one (CR 500.7): the
    /// turn is added right after the current turn, ahead of any extra turn
    /// added earlier, so the newest is taken first. A seat that has left the
    /// game takes none (CR 800.4a).
    ExtraTurn(PlayerRef),
    /// The source permanent becomes monstrous (CR 701.37a): when it is not
    /// monstrous yet it gets `n` +1/+1 counters and the designation
    /// (CR 701.37b); a monstrous or gone source does nothing at all
    /// (CR 701.37a, 608.2b).
    Monstrosity(Value),
    /// The objects of the set phase out together as one batch, with what is
    /// attached to them (CR 702.26g). A set that names none does nothing, and
    /// a member that is gone is skipped.
    PhaseOut(ObjSet),
    /// The objects of the set phase out until the source leaves the battlefield (CR 610.4): their
    /// untap step does not phase them in (CR 610.4a), and nothing happens when the source has left
    /// already (CR 610.4b, 610.4c).
    PhaseOutUntilLeaves {
        /// What phases out.
        objects: ObjSet,
        /// They are tapped as they phase in this way.
        tapped: bool,
    },
    /// The player manifests, cloaks or manifests dread (`kind`) the top of
    /// their own library or of `library`'s, `count` times, one card at a time (CR 701.40a,
    /// 701.40e, 701.58a, 701.58e, 701.62a). The player is also the controller
    /// of each new permanent; `count` is read once (CR 608.2h).
    Manifest {
        /// The acting player, whose library is used.
        who: PlayerRef,
        /// The other player whose library is used instead (CR 701.40a); never for manifest dread.
        library: Option<PlayerRef>,
        /// Which of the three actions.
        kind: ManifestKind,
        /// How many times; a number below one does nothing.
        count: Value,
    },
    /// The Ring tempts the player (CR 701.54a): their Ring emblem is made on
    /// the first tempt and its level rises by one (CR 701.54c); they choose a
    /// creature they control as their Ring-bearer, when they control one; and
    /// the event happens even with none (CR 701.54d). A seat that has left the
    /// game is not tempted (CR 800.4a).
    RingTempts(PlayerRef),
    // #2378 (D-LABEL, appended)
    /// It becomes day or night (CR 732.1): the game's designation is set to
    /// that one, from neither or from the other; when it already is, nothing
    /// happens and nothing is heard.
    BecomeDayNight(crate::flow::DayNight),
    // #5223 (appended)
    /// The permanent is airbent (CR 701.65a): it is exiled, and for as long as
    /// it stays exiled its owner may cast it by paying {2} rather than its
    /// mana cost. A permanent that is gone is not exiled and gets no permission
    /// (CR 608.2b); an airbent spell is not built.
    Airbend(ObjRef),
    /// Every permanent of the set is airbent together, as one batch (CR 701.65a,
    /// 608.2f): "up to two target creatures", "any number of target
    /// permanents", "all other creatures". A target that was not chosen, a
    /// member that is gone and one that is not a permanent are skipped.
    AirbendEach(ObjSet),
    // SIGN: #5159 deck 117 (appended)
    /// The source Vehicle becomes crewed (CR 702.122e): a crew ability of it
    /// resolves, which a "whenever this becomes crewed" trigger hears.
    BecomeCrewed,
    /// `player` chooses `picks.0` to `picks.1` permanents of the battlefield set `what` that can be
    /// attached to the host, as the instruction resolves, and each is attached to it (CR 701.3a,
    /// 608.2d). With no host nothing is attached, and
    /// with several the player picks for one after the other; what cannot be attached to it is no choice
    /// (CR 701.3b).
    AttachChosen {
        /// The Auras, Equipment or Fortifications that may be attached: a battlefield `Zone` set.
        what: ObjSet,
        /// Who chooses.
        player: PlayerRef,
        /// The fewest and the most picked; 255 is any number.
        picks: (u8, u8),
        /// What they are attached to.
        host: AttachHost,
    },
    // #4760 (appended)
    /// "Clash with an opponent" (CR 701.30a, 701.30b): the controller chooses
    /// one opponent, and only those two players clash. Both reveal the top
    /// card of their library; then each, in turn order from the active player,
    /// may put theirs on the bottom (CR 701.30c); then the cards move together.
    /// With no opponent left nobody wins.
    Clash {
        /// The one player to clash with, "defending player" or a target;
        /// `None`: the opponent the controller chooses.
        with: Option<crate::filter::PlayerRef>,
        /// Done only when the controller's card has the greater mana value: "if you win"
        /// (CR 701.30d). A tie is won by nobody. Both lists read the other player as
        /// `PlayerRef::Bound(CLASHED)`.
        won: Vec<crate::effect::Effect>,
        /// Done when the controller does not win, "otherwise".
        lost: Vec<crate::effect::Effect>,
    },
    // SIGN: gx-d99c #5152 list 095, appended
    /// During the next turn of `player`, the creatures that player controls attack
    /// `object` if able (CR 508.1d, 611.2a, 500.1).
    AttackNextTurn {
        /// Whose creatures, and whose next turn.
        player: PlayerRef,
        /// What they attack: a planeswalker or battle.
        object: ObjRef,
    },
    // SIGN: #7313, appended
    /// The controller chooses one permanent of the battlefield set `set` and puts `n` counters
    /// on it (CR 122.1, 608.2d, 701.71a): one pick list. With one candidate it is taken and
    /// nothing is asked; with none nothing happens. `n` is read once, before the choice (CR 608.2h).
    CountersOnChosen {
        /// The permanents to choose among: a battlefield `Zone` set.
        set: ObjSet,
        /// The kind of counter.
        counter: crate::effect::Counter,
        /// How many.
        n: Value,
    },
    // SIGN: gx-a4e7 #7324, appended
    /// The player skips their next occurrence of `part` (CR 500.11, 614.10):
    /// `0` untap step, `1` upkeep step, `2` draw step, `3` combat phase,
    /// `4` turn (`gx_core::control::turn::skip` codes). Two skips skip two
    /// occurrences (CR 614.10b); a skip made during a step applies to the
    /// next one (CR 614.10a).
    SkipNext {
        /// Who skips the turn, phase or step.
        player: PlayerRef,
        /// Which part (`0` untap, `1` upkeep, `2` draw, `3` combat, `4` turn).
        part: u8,
    },
    // SIGN: gx-4e1d ascend, appended
    /// The player gets the city's blessing for the rest of the game (CR 702.131a,
    /// 702.131c). One who has it already gets nothing, and nothing takes it away.
    GetCitysBlessing(PlayerRef),
    /// The controller may sacrifice one creature; if they do, the source exploits
    /// it (CR 702.110a, 702.110b): one pick of up to one creature they control,
    /// and the sacrifice and the exploit are one event.
    Exploit,
    // SIGN: gx-4e1d #5755, appended
    /// Each object of the set becomes suspected: it has menace and can't block until it
    /// leaves the battlefield or is suspected no longer (CR 701.60a, 701.60c); one that is
    /// suspected stays as it is (CR 701.60d).
    Suspect(ObjSet),
    /// Each object of the set is suspected no longer (CR 701.60a).
    Unsuspect(ObjSet),
    // SIGN: gx-7c4e #7481, appended
    /// The player skips their next occurrence of `part` this turn (CR 500.11,
    /// 614.10): `0` untap step, `1` upkeep step, `2` draw step. An unused skip
    /// bound to this turn ends at cleanup (CR 514.2).
    SkipThisTurn {
        /// Who skips the step this turn.
        player: PlayerRef,
        /// Which step (`0` untap, `1` upkeep, `2` draw).
        part: u8,
    },
    // fam-mechanics
    /// A player is chosen as this is followed (CR 608.2d, 102.3), whom the
    /// instructions after it name by [`PlayerRef::Bound`]; with nobody to choose,
    /// what they do with that player does nothing (CR 800.4a).
    ChosePlayer {
        /// The number the player is bound to.
        binding: u8,
        /// Who chooses.
        chooser: PlayerRef,
        /// The players to choose from.
        from: PlayerSet,
        /// Of those, only the players of whom this is true, whom it names by the bound number before it ("a player
        /// with the most life or tied for most life").
        only: Option<(u8, Cond)>,
        /// Whether chance picks, and nobody chooses.
        at_random: bool,
        /// What that player gains control of, or gets onto the battlefield, when the choice is made only for
        /// that: with none of it left the choice would do nothing, so nobody is asked (CR 608.2d).
        gains: Option<ObjSet>,
    },
    // 12-27, keywords (appended)
    /// The turn ends (CR 725.1): the stack is exiled, with what is resolving, and the turn goes
    /// to its cleanup step. Nothing after it in the same instructions happens.
    EndTurn,
    /// The combat phase ends (CR 725.2); outside combat nothing happens (CR 725.2g).
    EndCombat,
    /// Each face-down permanent of the set turns face up (CR 708.8), unless its card is an
    /// instant or a sorcery, which is shown and stays (CR 701.40g).
    TurnFaceUp(ObjSet),
    /// Each attachment of the set comes off what it is attached to and stays (CR 701.3d).
    Unattach(ObjSet),
    /// Each attacking creature of the set becomes blocked, by nothing (CR 509.1h).
    BecomeBlocked(ObjSet),
    /// The controller time travels (CR 701.56a): of the permanents they control
    /// with a time counter and the suspended cards they own they choose any number, and put one
    /// time counter on each chosen or take one off it.
    TimeTravel,
    /// A copy of the card the delayed trigger keeps ([`crate::ability::DelayedTrigger::first`]) is
    /// made in exile, owned by the controller, who may cast it without paying its mana cost
    /// (CR 702.192a, 707.12).
    CastKeptCard,
    /// The ability's source is paired with a creature of the set (CR 702.95a, 702.95b): with the one
    /// object it names, or with one its controller picks from a set of permanents, or none.
    Pair(ObjSet),
    /// Each permanent of the set gets the designation: saddled until the end of the turn (CR 702.171a,
    /// 702.171b), or harnessed while it stays on the battlefield (CR 701.64a).
    Become(Designation, ObjSet),
    /// The player did this act (CR 603.2): what a trigger on the act hears, and nothing else happens.
    Did(PlayerRef, crate::ability::PlayerDeed),
    /// `n` +1/+1 counters are put on the ability's source, which evolves when one or more are (CR 702.100a,
    /// 702.100b).
    Evolve(Value),
    /// The player opens an Attraction (CR 701.51b).
    OpenAttraction(PlayerRef),
    /// The player rolls to visit their Attractions (CR 701.52a).
    RollToVisit(PlayerRef),
    /// The ability's source keeps this choice, in place of the last one: what its static abilities
    /// read as the last chosen value (CR 607.2d). One that has left keeps nothing (CR 400.7).
    KeepChosen(KeptChoice),
}

/// What [`KeywordAct::KeepChosen`] keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeptChoice {
    /// A player.
    Player(PlayerRef),
    /// The word at this place of the two offered.
    Word(u8),
    /// The card name the instruction before chose.
    Name,
    /// The object that the last pick chose (`Effect::ChoosePermanent`).
    Object,
}

/// The three face-down actions of [`KeywordAct::Manifest`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ManifestKind {
    /// Manifest (CR 701.40a).
    Manifest,
    /// Cloak (CR 701.58a).
    Cloak,
    /// Manifest dread (CR 701.62a).
    Dread,
}

/// What [`KeywordAct::AttachChosen`] attaches its picks to.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AttachHost {
    /// This object ("attach any number of Equipment you control to it").
    Object(ObjRef),
    /// One of the set, chosen first by the same player: a battlefield `Zone` set, or the objects just
    /// created, of which "it" is one.
    Among(ObjSet),
    /// Each object of the set, one after the other. One that is gone takes nothing.
    Each(ObjSet),
    /// This player, whom an Aura may enchant (CR 303.4h, 702.5d).
    Player(PlayerRef),
}

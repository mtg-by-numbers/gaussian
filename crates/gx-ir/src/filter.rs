//! `gx-ir::filter`: the typed IR: object references, object and player
//! sets, and filters (02 "Rules designed here": 109, 115).
//!
//! A [`Filter`] is the full boolean algebra the parser emits over object
//! atoms: types, colours, controller and owner relations, zone, identity,
//! numeric comparisons and status. An [`ObjSet`] is one object or every
//! object of a zone that passes a filter; a [`PlayerSet`] is one player,
//! every player, or the opponents of one (CR 102.3). References are
//! relative to the ability: its source, its controller, its targets in
//! announcement order (CR 113.7, 113.8, 115.1).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::cost::PowerTap;
use crate::keyword::Keyword;
use crate::value::{Cmp, Value};

/// A zone (CR 400.1), in 02-signature `zone` bit order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Zone {
    /// 401.
    Library,
    /// 402.
    Hand,
    /// 403.
    Battlefield,
    /// 404.
    Graveyard,
    /// 405.
    Stack,
    /// 406.
    Exile,
    /// 408.
    Command,
}

/// A card type (CR 300.1), in 02-signature `types` bit order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CardType {
    /// 301.
    Artifact,
    /// 310.
    Battle,
    /// 313.
    Conspiracy,
    /// 302.
    Creature,
    /// 314.
    Dungeon,
    /// 303.
    Enchantment,
    /// 304.
    Instant,
    /// 308.
    Kindred,
    /// 305.
    Land,
    /// 312.
    Phenomenon,
    /// 311.
    Plane,
    /// 306.
    Planeswalker,
    /// 314 (scheme).
    Scheme,
    /// 307.
    Sorcery,
    /// 315.
    Vanguard,
}

/// A supertype (CR 205.4), in 02-signature `supertypes` bit order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Supertype {
    /// 205.4a.
    Basic,
    /// 205.4d.
    Legendary,
    /// 205.4e.
    Ongoing,
    /// 205.4f.
    Snow,
    /// 205.4g.
    World,
}

/// A colour (CR 105.1), in WUBRG order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Colour {
    /// White.
    W,
    /// Blue.
    U,
    /// Black.
    B,
    /// Red.
    R,
    /// Green.
    G,
}

/// One object the ability names (CR 400.7: an object, not a card).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObjRef {
    /// The ability's source (CR 113.7).
    Source,
    /// The ability's target `i`, in announcement order (CR 115.1, 601.2c).
    Target(u8),
    /// The object the ability's source is attached to (CR 301.5, 303.4),
    /// using the source's last-known attachment when the source has left its
    /// zone (CR 113.7a, 603.10c, 608.2h).
    AttachedToSource,
    /// The source's card in whatever zone it is now, as the same card even
    /// after a zone change made it a new object (CR 400.7: "it" in an ability
    /// that refers to the card the source became).
    SourceCard,
    /// The object paid for cost part `k` of this activated ability (CR 400.7j:
    /// an effect finds what its cost moved; CR 608.2h: as it last existed).
    Paid(u8),
    /// The object the source is or was last attached to (CR 608.2h, 303.4).
    AttachedToSourceLki,
    // M1L-19 (seam M1-IR2)
    /// The object target `i` became by its last zone change (CR 400.7e);
    /// none when it went to a hidden zone or moved again.
    TargetBecame(u8),
    /// The object the source became by its last zone change (CR 400.7e,
    /// 603.10a); none when it went to a hidden zone or moved again.
    SourceBecame,
    /// The object the trigger's event subject became (CR 400.7e, 603.6e).
    EventDestination,
    // SK-E1 (seam 12-04)
    /// The object the trigger's event is about, as it last existed when it
    /// has left its zone (CR 603.2, 608.2h): "that creature".
    EventSubject,
    // #5518 (CR 115.1, 707.10d)
    /// The only target of the spell the trigger's event names, an object
    /// (CR 115.1, 608.2b): "the sole target of that spell". It reads nothing
    /// when the spell has no target, more than one, or a player. As what a damage
    /// event about its source is dealt to, the source is that spell (CR 115.9c, 603.2).
    EventSpellSoleTarget,
    // #5515 (CR 701.40a, 701.58a, 701.62a, 608.2c)
    /// The face-down object the body's `n`th manifest, cloak or manifest dread
    /// made (counting those instructions in order, from 0): "put two +1/+1
    /// counters on that creature". It reads nothing when the library gave none.
    Manifested(u8),
    // #5515 (CR 406.1, 406.2, 608.2c)
    /// The card the body's `n`th single-card top-of-library exile moved to
    /// exile (counting those instructions in order, from 0): "exile the top
    /// card of your library. If it's a land card, ...". It reads nothing when
    /// the library was empty or a replacement sent the card elsewhere.
    Exiled(u8),
    // #5515 (CR 400.7, 608.2c)
    /// The object the body's `n`th return of one object to the battlefield
    /// made (counting those instructions in order, from 0): "return it to the
    /// battlefield. It gains haste". It is a new object (CR 400.7), never the
    /// one that left; it reads nothing when a replacement sent the card
    /// elsewhere.
    Returned(u8),
    // #3755 (CR 608.2c, 608.2d)
    /// The permanent the body's `n`th pick ([`Effect::ChoosePermanent`], counting
    /// those instructions in order, from 0) chose: "choose a creature you
    /// control. It deals damage equal to its power". It reads nothing when the
    /// set had no candidate.
    Picked(u8),
    /// The one object effect `k` of the body moved, where it went ([`ObjSet::Moved`] names all it moved): "exile a
    /// card from a graveyard. ... a copy of that card" (CR 400.7j, 608.2c). It reads nothing when nothing moved.
    Moved(u8),
    // #5766 (CR 301.5, 303.4, 608.2h)
    /// The object target `i` is attached to when the effect resolves, or was
    /// last attached to once the target left: "the creature it was attached
    /// to". It reads nothing when the target was attached to nothing.
    HostOfTarget(u8),
    /// The object the source's host is attached to, the host read as
    /// [`ObjRef::AttachedToSourceLki`] does: "the permanent enchanted Equipment
    /// is attached to". It reads nothing when either link is absent.
    HostOfSourceHost,
    // #7292 (CR 608.2c, 608.2f)
    /// The object an enclosing "for each object" instruction
    /// ([`ForEachObj`](crate::each::ForEachObj)) is at, by its binding.
    Bound(u8),
    /// The object that one is attached to, or was last (CR 301.5, 303.4, 608.2h).
    HostOfBound(u8),
    /// The object whose static ability gave this ability to its source (CR 113.10, 201.5a):
    /// "this Equipment" inside "equipped creature has '...'". It is that very object as it was
    /// when the ability was activated or triggered (CR 400.7), last known once it left (608.2h).
    GrantingObject,
    /// The other object of the trigger's event, beside the one it is about (CR 603.2): "that spell
    /// or ability" of "whenever this creature becomes the target of a spell or ability". It is that
    /// very object as it was then (CR 400.7), last known once it left the stack (608.2h).
    EventOther,
    /// The source of the ability on the stack that is target `i` (CR 113.7, 113.7a), as it was when
    /// that ability was put there (CR 400.7), read before the body's first instruction.
    SourceOf(u8),
    /// "Your Ring-bearer" (CR 701.54a, 701.54e): the creature on the battlefield under the ability's
    /// controller's control that has the designation, as the instruction runs; none when there is none.
    RingBearer,
}

/// One player the ability names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PlayerRef {
    /// The ability's controller, "you" (CR 109.5, 113.8).
    You,
    /// The ability's target `i`, a player (CR 115.1).
    Target(u8),
    /// The controller of an object (CR 108.4, 110.2).
    ControllerOf(ObjRef),
    /// The owner of an object (CR 108.3).
    OwnerOf(ObjRef),
    /// The player an enclosing "for each player" instruction is at
    /// (CR 608.2c), by the order it names them.
    Bound(u8),
    /// The player the triggering event names, "that player" of a triggered
    /// ability (CR 603.2, 603.7c); read only by a trigger body.
    EventSubject,
    /// The opponent the gift was promised to (CR 702.174a).
    GiftedPlayer,
    /// The active player (CR 102.1): the only player whose creatures can be
    /// declared as attackers, so "the attacking creature's controller" on an
    /// attack trigger (CR 508.1a, 508.3a).
    ActivePlayer,
    /// The defending player of an attacking object (CR 506.2, 508.5): the
    /// player it attacks, or the controller of the planeswalker or the
    /// protector of the battle it attacks. Nobody when the object never
    /// attacked, and the player it was attacking once it has left combat
    /// (CR 508.5a).
    DefendingPlayerOf(ObjRef),
    /// The player a delayed trigger keeps (CR 603.7c), read by its body only
    /// (`DelayedTrigger::player`).
    Held,
    // #3247 curses (D-LABEL append)
    /// The player the Aura of an object is attached to, "enchanted player"
    /// (CR 303.4, 701.3a): the player host of `ObjRef`, which is the ability's
    /// source in a Curse's own text. Nobody when it is attached to no player.
    EnchantedBy(ObjRef),
    /// The player the ability's source chose as it entered, "the chosen player" (CR 607.2d,
    /// 614.12). Nobody when none was chosen or that player left the game (CR 607.5a, 800.4a).
    Chosen,
}

/// A set of players (CR 102.1, 102.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PlayerSet {
    /// One player.
    One(PlayerRef),
    /// Every player in the game.
    All,
    /// Every opponent of a player (in a free-for-all game, every other seat, 102.3).
    Opponents(PlayerRef),
    // D-LABEL (m1c other-opp)
    /// Every opponent of the ability's controller except one player: "each
    /// opponent other than that player" (CR 102.3, 603.2). The player is
    /// read once, when the set is used.
    OpponentsExcept(PlayerRef),
}

/// Whose object a filter names, relative to the ability's controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Relation {
    /// "You control" or "you own" (CR 109.5).
    You,
    /// "An opponent controls" or "an opponent owns".
    Opponent,
    /// Controlled by the player chosen as target slot `k` (CR 115.1).
    TargetPlayer(u8),
    /// Controlled by the defending player of the ability's source, an
    /// attacking creature: the player it attacks, or the controller of the
    /// planeswalker or protector of the battle it attacks (CR 506.2,
    /// 508.1b). Read only while the source is attacking.
    DefendingPlayerOfSource,
    /// Controlled by the player the triggering event names ("that player",
    /// CR 603.2): for "deals combat damage to a player", the player
    /// dealt the damage (CR 510.2). Read only by a triggered ability's
    /// target, from the subject seat its stack object holds.
    EventSubject,
    /// Controlled by the `i`-th opponent of the ability's controller, in seat
    /// order (CR 115.1c, 109.4): the slot of a target announced once per
    /// opponent.
    OpponentSeat(u8),
    // SIGN (D2, #2913): appended last.
    /// Controlled by the player the enclosing "for each player" loop is at,
    /// by the binding it names them by (CR 608.2c, 101.4, 109.5): "for each
    /// creature they control". Read only by a count inside the loop body
    /// (`gx_compile::routine::players`); any other site refuses by name.
    Bound(u8),
    // SIGN (D2, #3247): appended last.
    /// Controlled by the player the ability's source Aura is attached to
    /// (CR 303.4, 701.3a, 109.5): "a creature enchanted player controls".
    /// Read from the source's attachment, so a site that fills no attachment
    /// refuses it by name.
    EnchantedPlayer,
    // fam-objects: appended last.
    /// Controlled by the player who controls the named object, now or as it last
    /// existed (CR 109.4, 608.2h): "each other creature its controller controls".
    /// A target that is a player names that player (CR 115.4).
    ControllerOf(ObjRef),
    /// Controlled by the player the named attacking creature attacks (CR 506.2, 508.5).
    DefendingPlayerOf(ObjRef),
    /// Controlled by the opponent whom the controller named to choose this target (CR 601.2c):
    /// "target creature of an opponent's choice they control". Any opponent, till one is named.
    NamedOpponent,
    /// Controlled by the player the ability's source chose as it entered (CR 607.2d, 109.4).
    ChosenPlayer,
}

/// A numeric characteristic a filter compares (CR 208.1, 202.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Prop {
    /// Power.
    Power,
    /// Toughness.
    Toughness,
    /// Mana value.
    ManaValue,
    /// How many colours the object is (CR 105.2, 202.2): 0 for a colourless
    /// one (CR 105.2c).
    ColorCount,
    /// The number of counters a station cost puts on its permanent (CR 702.184a,
    /// 702.184c): its toughness where a static rule makes it station by toughness,
    /// else its power.
    StationPower,
}

/// A quality chosen as a permanent enters that an object may have ([`Filter::ChosenQuality`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChosenQuality {
    /// The chosen card type (CR 205.2a).
    CardType,
    /// The chosen land type (CR 205.3i).
    LandType,
    /// A mana value that is odd or even as chosen (CR 202.3).
    Parity,
    /// It is the chosen object itself, for as long as it is that object (CR 400.7, 607.2d).
    Object,
}

/// A fact of an object in this turn ([`Filter::ThisTurn`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TurnFact {
    /// Its controller has controlled the permanent since the turn began (CR 302.6). Lowered only where that
    /// is the player whose turn it is: the engine knows it since a player's own last turn began.
    ControlledSinceItBegan,
}

/// What a creature did in combat ([`Filter::CombatHistory`]), whoever controls it now and whether or not it is still
/// in combat (CR 506.4, 400.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CombatHistory {
    /// The bits of what it did, one or more of [`Self::ATTACKED`] and on: any of them is enough.
    pub did: u8,
    /// In the combat phase that is on now (CR 506.1), not in the whole turn.
    pub this_combat: bool,
    /// The creature that it blocked, or that blocked it; `None` for any.
    pub with: Option<ObjRef>,
}

impl CombatHistory {
    /// It was declared as an attacker (CR 508.1); one put onto the battlefield attacking never attacked (508.4).
    pub const ATTACKED: u8 = 1;
    /// It was declared as a blocker (CR 509.1g); one put onto the battlefield blocking never blocked (509.4).
    pub const BLOCKED: u8 = 2;
    /// It became blocked (CR 509.1h); with [`Self::with`], that creature was declared as its blocker.
    pub const WAS_BLOCKED: u8 = 4;
    /// It enlisted a creature in this combat (CR 702.154c).
    pub const ENLISTED: u8 = 8;
    /// It, a card in a graveyard, was put there during this combat (CR 404.1, 506.1).
    pub const PUT_IN_YARD: u8 = 16;
    /// "It blocked this turn".
    pub const BLOCKED_THIS_TURN: Self = Self {
        did: Self::BLOCKED,
        this_combat: false,
        with: None,
    };
}

/// How a card came to its graveyard this turn ([`Filter::ArrivedThisTurn`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Arrival {
    /// From any other zone.
    Anywhere,
    /// From this zone.
    From(Zone),
    /// It was milled (CR 701.17a).
    Milled,
    /// It was discarded (CR 701.9a).
    Discarded,
}

/// A filter over objects: the parser's boolean algebra (CR 109.2, 115.1).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Filter {
    /// Every object.
    Any,
    /// Every filter holds.
    AllOf(Vec<Filter>),
    /// Some filter holds.
    AnyOf(Vec<Filter>),
    /// The filter does not hold.
    Not(Box<Filter>),
    /// The object has the card type.
    Type(CardType),
    /// The object has the subtype (a subtype name: vocabulary, not text).
    Subtype(String),
    /// The object has the supertype.
    Supertype(Supertype),
    /// The object is the colour (CR 105.2).
    Colour(Colour),
    /// The object is colourless (CR 105.2c).
    Colourless,
    /// The object is multicoloured (CR 105.2b).
    Multicoloured,
    /// Its controller is (or is an opponent of) the ability's controller.
    Controller(Relation),
    /// Its owner is (or is an opponent of) the ability's controller.
    Owner(Relation),
    /// It is in the zone.
    Zone(Zone),
    /// It is the referenced object.
    SameObject(ObjRef),
    /// `prop cmp value`.
    Compare(Prop, Cmp, Value),
    /// The property is an odd number (`true`) or an even one; zero is even (CR 107.1).
    Parity(Prop, bool),
    /// The object has an odd (`true`) or even number of counters of every kind on it; zero is even
    /// (CR 122.1, 107.1).
    CounterParity(bool),
    /// Tapped (CR 110.5).
    Tapped,
    /// Attacking (CR 506.4).
    Attacking,
    /// Blocking (CR 506.4).
    Blocking,
    /// A token (CR 111.1).
    Token,
    /// A card, not a token or copy (CR 108.2).
    Card,
    /// A permanent (CR 110.1).
    Permanent,
    /// It has the keyword (CR 702).
    Keyword(Keyword),
    /// A spell: an object on the stack that is not an ability, a card or a copy (CR 112.1, 707.10).
    Spell,
    /// The object is a commander (CR 903.3); a token or copy never is.
    Commander,
    /// The object has the creature type its source's controller chose as it
    /// entered (CR 607.2, 205.3m).
    ChosenType,
    /// The object is the colour its source's controller chose as it entered
    /// (CR 607.2, 105.1).
    ChosenColour,
    /// The object has the card name chosen for its source as it entered, or by the resolving
    /// ability (CR 201.2a, 201.4, 607.2).
    ChosenName,
    /// The object has what its source's controller chose as it entered (CR 607.2d).
    ChosenQuality(ChosenQuality),
    /// Attacking that player (CR 508.1b).
    AttackingPlayer(Relation),
    // M1L-25 (seam M1-IR2)
    /// The object has `cmp value` counters of kind `kind` (CR 122.1).
    Counters {
        /// The kind; [`Counter::EachKind`](crate::effect::Counter::EachKind) counts every counter on the object.
        kind: crate::effect::Counter,
        /// The comparison.
        cmp: Cmp,
        /// The threshold.
        value: Value,
    },
    // M1S-7 (seam M1-IR2)
    /// The object's controller was dealt combat damage by the ability's
    /// source this turn (CR 120.2a, 510.2).
    DealtDamageToControllerBySource,
    // CORE-1 (seam CORE)
    /// A card in exile that an ability of the source linked under `link`
    /// exiled (CR 607.1, 607.2a): only cards that ability exiled, while they
    /// stay in exile.
    ExiledWith {
        /// The link number (the index the linking ability gave it).
        link: u8,
    },
    /// The token was created by an ability of the ability's source linked to this one (CR 607.2c), its
    /// source there or gone (CR 113.7a).
    CreatedWith,
    /// What is true of the object in this turn (CR 500.1).
    ThisTurn(TurnFact),
    /// The creature did one of these things in combat this turn, or this combat (CR 508.1, 509.1).
    CombatHistory(CombatHistory),
    // M1Z-11 (seam M1Z-3)
    /// The object attacked the ability's controller this combat, as declared:
    /// a reselect does not change it, a removal from combat does not erase it
    /// (CR 508.7a, 506.4).
    AttackedControllerThisCombat,
    // SEAM-LAY-1 (LAY-T1, seam 12-04)
    /// The permanent is transformed: its back face is up (CR 701.27a,
    /// 712.11a).
    Transformed,
    // #3625 ninjutsu (D-LABEL append)
    /// An unblocked attacking creature (CR 509.1h, 702.49c): attacking with no
    /// blocker declared for it, after blockers are declared (declare blockers,
    /// combat damage, and end of combat steps).
    Unblocked,
    // #3607 per-object this-turn history (D-LABEL append)
    /// The object entered the battlefield this turn (CR 400.7, 403.4).
    EnteredThisTurn,
    /// The object was dealt damage this turn, regardless of whether damage is
    /// still marked on it (CR 120.3, 120.3d, 701.15a).
    WasDealtDamageThisTurn,
    /// The object was declared as an attacker this turn (CR 508.4, 508.6).
    AttackedThisTurn,
    /// The object dealt damage this turn (CR 120.2a, 120.3).
    DealtDamageThisTurn,
    // #4076 inverse attachment filter (D-LABEL append)
    /// The permanent is attached to the referenced object (CR 301.5, 303.4,
    /// 608.2c): "attached to it", "attached to target creature", "attached to
    /// ~".
    AttachedTo(ObjRef),
    // #4322 attachment-state filters (D-LABEL append)
    /// The permanent is modified (CR 700.9): it has a counter of any kind, an
    /// Equipment attached to it, or an Aura its own controller controls
    /// attached to it.
    Modified,
    /// An Equipment is attached to the permanent (CR 301.5, 700.9).
    Equipped,
    /// An Aura is attached to the permanent (CR 303.4, 700.9).
    Enchanted,
    // #4398 keyword families with no signature bit (D-LABEL append)
    /// The object has the keyword family (CR 702.51a): read from the face the
    /// object has (its copy value), in every zone, so a copy of a spell that has
    /// it has it and a face-down one has not. Granting the family to an object
    /// ("the next spell you cast this turn has convoke") is not lowered yet;
    /// when it is, it must set this fact too.
    HasFamily(KeywordFamily),
    // #4667 attacking a player or their planeswalker (D-LABEL append)
    /// Attacking that player or a planeswalker that player controls (CR
    /// 508.1b, 506.4c): a battle is neither (CR 310.8), and a planeswalker
    /// that has left or changed controller is no longer one of theirs.
    AttackingPlayerOrWalker(Relation),
    // #3940 (D-LABEL append)
    /// The object's name is exactly `.0` (a name: vocabulary, not text).
    Named(String),
    /// The object has no name (CR 201.2a): a permanent that is face down, for one (CR 708.2a).
    Nameless,
    // #4988 shares a name with an earlier target (D-LABEL append)
    /// The object has the same name as the referenced object (CR 201.2a): the
    /// name the reference has as the effect applies. Only an earlier target
    /// is lowered.
    SharesNameWith(ObjRef),
    // #2733 statics over the spells you cast (D-LABEL append)
    /// The spell was cast from this zone (CR 601.2a): read where a spell is being
    /// cast and its cost is set (a cost modifier's spell filter, CR 601.2f); a
    /// copy was not cast (CR 707.10).
    CastFrom(Zone),
    // #4858 reconfigure (D-LABEL append)
    /// The permanent is attached to an object (CR 301.5, 303.4, 702.151a):
    /// "activate only if this permanent is attached to a creature" reads it on
    /// the source.
    IsAttached,
    // #4924 (D-LABEL append)
    /// The creature had to attack this combat: an effect required it to attack
    /// when attackers were declared (CR 506.7).
    HadToAttack,
    // #5626 blocked-by filter (D-LABEL append)
    /// The attacking creature is blocked by the referenced blocker (CR 509.1h,
    /// 509.2, 608.2h), using the blocker's last-known combat pairing when it
    /// has left the battlefield while the attacker remains blocked in combat.
    BlockedBy(ObjRef),
    // #4971 (D-LABEL append)
    /// An ability of the permanent was activated this turn (CR 700.10): a
    /// mana ability is not counted yet, a loyalty ability is.
    ActivatedThisTurn,
    // #2365 damage-pair history filter (D-LABEL append)
    /// The object was dealt damage by the referenced object this turn (CR 120.3).
    WasDealtDamageBy(ObjRef),
    // #4850 (D-LABEL append)
    /// The creature convoked the ability's source spell (CR 702.51c): read
    /// from the spell's `CONVOKED` link rows (carried onto the permanent the
    /// spell becomes on entry, CR 400.7).
    ConvokedSource,
    // #2365 player-damage history filter (D-LABEL append)
    /// The permanent dealt damage to a player of `players` this turn (CR 120.3a):
    /// `combat` limits it to combat damage (CR 510.2). `You` and `Opponent` are
    /// read against the ability's controller; "a player" is their `AnyOf`.
    DealtDamageToPlayer {
        /// Which players, relative to the ability's controller.
        players: Relation,
        /// Only combat damage counts.
        combat: bool,
    },
    /// Counters were put on the object this turn (CR 122.6), those it entered with included, by a
    /// player of `by`, read against the ability's controller, or by anyone.
    CountersPut {
        /// Who put them; `None` for any player.
        by: Option<Relation>,
        /// Only +1/+1 counters count, not every kind.
        plus_one: bool,
    },
    /// The creature is paired with another (CR 702.95b); under `Not`, "unpaired".
    Paired {
        /// Only with the ability's source: "the creature [this] is paired with".
        with_source: bool,
    },
    /// The creature was declared as an attacker (CR 508.1) during the last finished turn of its
    /// controller, or with `yours` of the ability's controller.
    AttackedLastTurn {
        /// "Your last turn", not its controller's.
        yours: bool,
    },
    /// The permanent has dealt damage since it became the object it is (CR 120.2a, 400.7), or with
    /// `combat` combat damage; under `Not`, it "hasn't dealt damage yet".
    HasDealtDamage {
        /// Only combat damage counts (CR 510.2).
        combat: bool,
    },
    // #4988 shares a characteristic with an earlier target (D-LABEL append)
    /// The object shares the characteristic with the referenced object (CR
    /// 109.3, 105.2, 205.2): "each other creature that shares a color with it".
    /// Only an earlier target is lowered.
    SharesWith(SharedProp, ObjRef),
    /// The later of two targets of one word that must have `prop` in common, or, with `none`,
    /// must not (CR 601.2c): "two target permanents that share a card type". `first` is the
    /// earlier target. The rule is of the two alike: both are illegal once it does not hold
    /// (CR 608.2b), unlike "another target that shares a card type with it".
    Alike {
        /// What the two have in common.
        prop: SharedProp,
        /// The first target of the word.
        first: u8,
        /// They must have none in common.
        none: bool,
    },
    /// The candidate is a player with this quality (CR 115.1, 601.2c). Only in the filter of a
    /// target that is a player.
    Player(Box<crate::players::Quality>),
    // #2365 damage-pair history filter, the damager side (D-LABEL append)
    /// The object dealt damage to the referenced object this turn (CR 120.3,
    /// 603.10a): "if it dealt damage to that creature this turn" reads the
    /// event's object.
    DealtDamageTo(ObjRef),
    /// The object was tapped this turn to pay the cost of a crew ability, or of a saddle ability,
    /// of the referenced object (CR 702.122c, 702.171c).
    Crewed(PowerTap, ObjRef),
    /// [`Self::Crewed`] the other way round: the referenced object was tapped to crew, or to
    /// saddle, the candidate this turn.
    CrewedBy(PowerTap, ObjRef),
    // #5766 the host's own characteristics (D-LABEL append)
    /// The permanent is attached to a permanent that matches the filter (CR
    /// 301.5, 303.4): "Aura attached to a creature you control". The host is
    /// read by its current characteristics (CR 613); only the host-fact bits
    /// (types, "you" or opponent control, attacking) compile.
    AttachedToMatching(Box<Filter>),
    // #4988 shares a colour with colours among permanents (D-LABEL append)
    /// The object shares a colour with the colours among a set of permanents
    /// (CR 105.1, 105.2): read from the battlefield as the filter is tested.
    /// Colourless is no colour, so a set with no colour is shared with by none.
    SharesColourAmong(ColourAmong),
    /// The object has the property in common with some object of the set (CR 109.3): "with the same
    /// name as a card in your graveyard". The set is read as the filter is tested; it names no
    /// object of the resolution.
    SharesWithSet(SetProp, Box<ObjSet>),
    // #5152 spell with a target that matches (D-LABEL append)
    /// The spell has an object target that matches the filter (CR 115.1, 601.2c,
    /// 115.9b): read where a cost is set, after targets are chosen (CR 601.2f).
    /// Only a cost modifier's spell filter lowers it, as the whole filter.
    HasTargetMatching(Box<Filter>),
    // SIGN: #5159 list 098, appended
    /// The card was put into the graveyard it is in this turn (CR 400.7, 404.1,
    /// 500.4), from anywhere or in the way [`Arrival`] names. A token or a copy is not a
    /// card (CR 111.7, 707.10).
    ArrivedThisTurn(Arrival),
    // #6522 an earlier place of the same word (D-LABEL append)
    /// The object the earlier place `k` of this target's own word names: under `Not`,
    /// a later place of one word "target" of several places ("two target creatures",
    /// CR 115.3). It reads as `SameObject(ObjRef::Target(k))` does; it is kept apart
    /// from "another target", a word of its own, because a copy may leave the second
    /// kind's target unchanged though illegal (CR 707.10c), never the first kind's.
    WordPlace(u8),
    // #7328 face-down object state (CR 708.2, 406.3; D-LABEL append)
    /// The object is face down (CR 708.2, 406.3): a face-down permanent on the
    /// battlefield, a face-down spell on the stack, or a face-down exiled card.
    /// Face-up objects are expressed as `Filter::Not(Box::new(Filter::FaceDown))`.
    FaceDown,
    // #2735 the other side of a block pair (D-LABEL append)
    /// The object is a creature blocking the named one (CR 509.1g): the other side of
    /// [`Filter::BlockedBy`], read from the combat as it is; an object that has left is
    /// out of every pair (CR 506.4).
    BlockingObject(ObjRef),
    // #7304 abilities on the stack (D-LABEL append)
    /// The object is an ability on the stack of the named sort (CR 113.1, 113.3,
    /// 405.1): never a spell, and never a mana ability, which does not use the
    /// stack (CR 605.3b).
    StackAbility(StackAbility),
    /// The object is an ability on the stack whose source matches the filter
    /// (CR 113.7): the source as it is now, or as it last existed once it has
    /// left the zone it was in (CR 113.7a, 608.2h). A spell never matches.
    AbilityOf(Box<Filter>),
    /// The spell or ability has a player target (CR 115.1, 115.9b): any player, or one
    /// that stands in the relation to the filter's "you".
    HasTargetPlayer(Option<Relation>),
    /// The spell or ability has one target: one instance of the word was answered, whatever
    /// became of the target since (CR 115.9a).
    SingleTarget,
    /// Every target of the spell or ability is one same object or player (CR 115.9c): it
    /// "targets only" what the filter beside this one describes.
    OneSameTarget,
    // fam-state-condition
    /// The object has the designation (CR 701.37b, 702.112b, 701.60c).
    Designated(Designation),
    /// An attacking creature that became blocked this combat (CR 509.1h): not the negation of
    /// [`Self::Unblocked`], for before blockers are declared a creature is neither.
    Blocked,
    /// The creature's power compares with its toughness as stated (CR 208.1).
    PowerVsToughness(Cmp),
    /// The base power, or the base toughness, compares with the number as stated (CR 208.4b): `Prop` is
    /// [`Prop::Power`] or [`Prop::Toughness`]. With no number, the power it has compares with its base
    /// power.
    BaseSize(Prop, Cmp, Option<i32>),
    // fam-objects: appended last.
    /// The object has a permanent attached to it that passes the filter, "you" being the
    /// filter's own (CR 301.5, 303.4): "enchanted by an Aura you control".
    HasAttached(Box<Filter>),
    // fam-records (D-LABEL append)
    /// The spell is the `n`th spell matching the filter that its caster, the ability's
    /// controller, casts this turn (CR 601.2i): read where a cost is set, when the spell being
    /// paid for is not yet among those cast (CR 601.2f).
    NthCast(Box<Filter>, u8),
    /// The spell was cast for its warp cost (CR 702.185a, 702.185c): read of a spell as it
    /// becomes cast.
    Warped,
    /// The creature is goaded, by any player (CR 701.15b). Read only of what a trigger's
    /// event names: an attacker, or the source of combat damage.
    Goaded,
    /// The only attacking creature, or the only blocking one (CR 506.5).
    Alone,
    /// The object's spell, or the permanent it became, was cast (CR 601.2a, 603.4); a copy or an
    /// object put onto the battlefield was not (CR 707.10, 400.7).
    WasCast,
    /// The object entered the battlefield from this zone (CR 603.6a). Only of the objects that
    /// entered together in a trigger's event ([`ObjSet::EventGroupWhere`]).
    EnteredFrom(Zone),
    /// Some mana was spent to cast the object's spell (CR 601.2h): none was for a copy, or an object
    /// that was not cast. Read where [`Self::EnteredFrom`] is.
    ManaWasSpent,
    /// [`Self::SharesWithSet`] of the other objects of the set: "with the same name as another
    /// permanent" (CR 201.2a). The object itself is not compared with itself.
    SharesWithOther(SetProp, Box<ObjSet>),
    /// It has a sticker of one of these kinds on it (CR 123.4), a bit each as in
    /// [`PutSticker`](crate::effect::PutSticker).
    Stickered(u8),
    /// The permanent is attached to the named player (CR 303.4, 603.2).
    AttachedToPlayer(PlayerRef),
    /// The permanent's controller controls a number of battlefield permanents matching `filter`
    /// satisfying `cmp` against `count` (CR 109.4, 611.3a).
    ControllerHas {
        /// Comparison against `count` (e.g. `Ge` or `Le`).
        cmp: crate::value::Cmp,
        /// Threshold count (0..=127).
        count: u8,
        /// What permanents the controller must control.
        filter: Box<Filter>,
    },
    /// The creature's power and toughness added up compare with the number as stated (CR 208.1).
    TotalSize(Cmp, i32),
    /// The object was cast by its controller (CR 601.2a, 603.4, 112.2): `WAS_CAST` and not cast
    /// by another player (`CAST_BY_OTHER == 0`).
    WasCastByYou,
}

/// What a player has been given, and keeps until a rule takes it (`flow::Cond::Holds`). The number is
/// the designation's id in the engine's events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum SeatDesignation {
    /// The monarch (CR 726.2).
    Monarch = 0,
    /// The initiative (CR 727.2).
    Initiative = 1,
    /// The city's blessing (CR 702.131d).
    CitysBlessing = 2,
    /// An enduring story (CR 702.195b).
    EnduringStory = 3,
}

/// What an object has been marked as ([`Filter::Designated`]); no part of its characteristics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Designation {
    /// Monstrous (CR 701.37b).
    Monstrous,
    /// Renowned (CR 702.112b).
    Renowned,
    /// Suspected (CR 701.60c).
    Suspected,
    /// Prepared.
    Prepared,
    /// Saddled (CR 702.171b).
    Saddled,
    /// Cast with an optional additional cost paid (CR 601.2b), kicker or another: "was kicked" is
    /// this beside [`KeywordFamily::Kicker`].
    PaidOption,
    /// The token was made by its card's own embalm ability (CR 702.128a).
    Embalmed,
    /// Harnessed (CR 701.64b).
    Harnessed,
    /// Its left door is unlocked (CR 709.5c).
    LeftUnlocked,
    /// Its right door is unlocked (CR 709.5c).
    RightUnlocked,
}

/// The sort of ability a [`Filter::StackAbility`] names (CR 113.3b, 113.3c).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum StackAbility {
    /// Any ability.
    Any,
    /// An activated ability (CR 602.1), a loyalty ability among them (CR 606.1).
    Activated,
    /// A triggered ability (CR 603.1).
    Triggered,
}

/// The permanents whose colours a [`Filter::SharesColourAmong`] reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ColourAmong {
    /// The most common colour among all permanents, or one tied for it (CR 105.1).
    MostCommonPermanents,
    /// Any colour of a creature the ability's controller controls (CR 109.4).
    YourCreatures,
}

/// How an object compares with the objects of a set ([`Filter::SharesWithSet`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SetProp {
    /// It has a name in common with one of them (CR 201.2a).
    Name,
    /// It shares a colour with one of them (CR 105.2).
    Colours,
    /// It shares a card type with one of them (CR 205.2a).
    CardTypes,
    /// It shares a creature type with one of them (CR 205.3m).
    CreatureTypes,
    /// It shares a land type with one of them (CR 205.3i).
    LandTypes,
}

/// A characteristic two objects can share ([`Filter::SharesWith`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SharedProp {
    /// At least one colour in common (CR 105.2, 105.4): a colourless object
    /// shares none.
    Colours,
    /// At least one card type in common (CR 205.2a).
    CardTypes,
    // #4988 shares a creature type (D-LABEL append)
    /// At least one creature type in common (CR 205.3m, 702.73a): a changeling
    /// shares with any object that has a creature type.
    CreatureTypes,
    /// At least one permanent type in common (CR 110.4): two kindred objects share none by that.
    PermanentTypes,
}

/// A keyword family a filter asks about that no signature bit holds, one fact
/// of the object's face ([`Filter::HasFamily`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeywordFamily {
    /// Convoke (CR 702.51a): the face has a casting record that taps creatures
    /// to pay.
    Convoke,
    // #4398 part 2 (D-LABEL append)
    /// Flashback (CR 702.34a): the face has a casting record that lets its
    /// owner cast it from their graveyard for another cost.
    Flashback,
    /// Unearth (CR 702.84a): the face has the keyword.
    Unearth,
    /// Morph (CR 702.37a), megamorph included (CR 702.37b); disguise
    /// (CR 702.168) is a keyword of its own and does not count.
    Morph,
    /// Disguise (CR 702.168a): the face has the keyword; morph does not count.
    Disguise,
    /// Suspend (CR 702.62a): the face has the keyword.
    Suspend,
    // fam-state-condition
    /// {X} in the mana cost (CR 107.3).
    HasX,
    /// The card has an Adventure (CR 716.1), whichever of its faces the object has.
    Adventure,
    /// Kicker, multikicker included (CR 702.33c): the face has the keyword.
    Kicker,
    /// Cycling, typecycling included (CR 702.29f): the card has the ability in every zone (CR 702.29b).
    Cycling,
    /// Any ability at all, as the object is now (CR 113.1a, 113.10): "with no abilities" is its `Not`.
    AnyAbility,
    /// A mana ability, activated or triggered (CR 605.1).
    ManaAbility,
    /// An activated ability (CR 602.1).
    Activated,
    /// An activated ability that is no mana ability (CR 605.1a).
    ActivatedNotMana,
    /// The card has a face on each side (CR 712.1).
    DoubleFaced,
    /// Warp (CR 702.185a): the face has the keyword.
    Warp,
    /// Disturb (CR 702.146a): the face has the keyword, which its back face has not.
    Disturb,
    /// Doctor's companion (CR 702.124m).
    DoctorsCompanion,
    /// Partner, partner with a name and partner with a text (CR 702.124n), no other partner ability.
    Partner,
    /// Awaken (CR 702.113a).
    Awaken,
    /// Fading (CR 702.32a).
    Fading,
    /// Level up (CR 702.87a).
    LevelUp,
    /// Modular (CR 702.43a).
    Modular,
    /// Freerunning (CR 702.173a).
    Freerunning,
    /// Rampage (CR 702.23a).
    Rampage,
    /// Islandwalk (CR 702.14a), and no other landwalk.
    Islandwalk,
    /// A modal spell (CR 700.2): the face's own text offers modes.
    Modal,
    /// Hexproof, or hexproof from a quality (CR 702.11d).
    AnyHexproof,
    /// Mutate (CR 702.140a): the card has the keyword.
    Mutate,
}

/// A set of objects (CR 109).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ObjSet {
    /// One object.
    One(ObjRef),
    /// Every object in a zone whose owner (for a player's zone) is in
    /// `players`, that passes `filter` (CR 400.1, 608.2c).
    Zone {
        /// The zone.
        zone: Zone,
        /// For a library, hand or graveyard: whose (None: every player's).
        players: Option<PlayerSet>,
        /// What each object must be.
        filter: Filter,
    },
    /// The objects of the triggering event batch ("those creatures", "the
    /// creatures that died this way"; CR 603.2c, 608.2c).
    EventGroup,
    /// The objects the creating instruction numbered `.0` made (CR 111.1,
    /// 608.2c: "each of those creatures"; `Operation::CreateTokens` `result`).
    Created(u8),
    /// The objects in any one of the arms: a flattened parser `Union`, which a
    /// characteristic read as the greatest or the total sums over its members
    /// (CR 608.2f, 107.1a). The arms are disjoint in every lowering that
    /// makes one, so a member is read once.
    Union(Vec<ObjSet>),
    // CHUNK-m1thisway (M1D-1c) (seam M1-IR2)
    /// The objects the body's effect at index `i` moved, as they are now
    /// ("sacrificed this way", "destroyed this way"; CR 400.7j, 608.2c).
    Moved(u8),
    // M1P-3b
    /// The card a reveal-until with result register `.0` found, "the
    /// discovered card" of a discover (CR 701.57c), read as it was when found
    /// (CR 608.2h); empty when it found none.
    Found(u8),
    // Cards chunk 27 (D-LABEL append)
    /// Up to `n` permanents of a battlefield set, of any controller, that a
    /// player chooses as the instruction runs (CR 608.2d, 609.3): "untap up to
    /// four lands".
    ChosenUpTo(Box<ChosenUpTo>),
    // Mill this-way slice (D-LABEL append)
    /// The objects the body's effect at index `.0` moved that pass `.1`, as they
    /// are now ("a land card was milled this way"; CR 400.7j, 608.2c).
    MovedWhere(u8, Box<Filter>),
    /// The objects this delayed trigger holds that are still the objects they
    /// were when it was created (CR 603.7c, 400.7); valid only in the body of
    /// a `DelayedTrigger` whose `hold` is `Some`.
    Held,
    /// The objects the body's effect at index `.0` moved that passed `.1` as
    /// they last existed before the move ("creatures they controlled that were
    /// exiled this way"; CR 608.2h, 400.7j).
    MovedBefore(u8, Box<Filter>),
    // #6080 an X-bounded target word past eight places (D-LABEL append)
    /// The picks of the spell's X-bounded target word, a run kept in the stack
    /// object's targets after its fixed places ("untap X target lands"; CR 601.2c,
    /// 107.3, 608.2b). The run is as long as the announced X.
    RunWord,
    // #7290 "those creatures" after an effect on a set (D-LABEL append)
    /// The objects the body's effect at index `.0` acted on, a group fixed as
    /// that effect began ("untap them" after a change of control over a set;
    /// CR 608.2c, 611.2c).
    Affected(u8),
    // #7488 what a put makes, as it enters (D-LABEL append)
    /// The objects the body's put onto the battlefield at index `.0` makes, as they
    /// enter: only a `Continuous` right after that put affects them, for an effect that
    /// says they "are" or "have" something (CR 611.2e). One that says they "become" or
    /// "gain" it is over [`Self::Created`], once they are there.
    Entering(u8),
    // fam-objects: appended last.
    /// The top cards of a player's library, where they lie as the instruction runs,
    /// fewer when the library holds fewer (CR 401.1, 608.2c): "put the top card of your
    /// library into your graveyard", which mills nothing.
    Top(Box<Top>),
    /// The members of a zone set `.0` that are none of `.1`, what an earlier instruction made or
    /// moved: "all other creatures" after "create X tokens", "each card in their graveyard that wasn't
    /// put there this way" (CR 608.2c, 400.7j).
    Without(Box<ObjSet>, Box<ObjSet>),
    /// The objects the creating instruction numbered `.0` made that pass `.1` as they are now: "if the
    /// token isn't a creature, it becomes one" (CR 111.1, 608.2c).
    CreatedWhere(u8, Box<Filter>),
    /// The objects of the triggering event batch that pass the filter: "if none of them were cast"
    /// (CR 603.2c, 603.4). The filter asks only how each came to enter, which never changes.
    EventGroupWhere(Box<Filter>),
}

/// The payload of [`ObjSet::Top`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Top {
    /// Whose library or graveyard.
    pub player: PlayerRef,
    /// How many cards from that end.
    pub n: Value,
    /// Which ordered zone (`Zone::Library` or `Zone::Graveyard`).
    pub zone: Zone,
    /// `true` for the bottom end, `false` for the top end.
    pub bottom: bool,
    /// Filter each taken card must pass (`Filter::Any` for plain take).
    pub filter: Filter,
}

/// The payload of [`ObjSet::ChosenUpTo`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChosenUpTo {
    /// Who chooses.
    pub player: PlayerRef,
    /// The permanents to choose among: a battlefield `Zone` set.
    pub set: ObjSet,
    /// The most chosen, from 1; the chooser may take fewer, none included.
    pub n: u8,
}

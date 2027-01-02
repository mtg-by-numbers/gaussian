use crate::keyword::Keyword;
/// A fixed amount or the value of X when the effect was made (CR 611.2d, 107.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Amount {
    Fixed(i16),
    X,
}
/// One change a continuous effect makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// Layer 7c: power and toughness change by these amounts.
    Pump { power: Amount, toughness: Amount },
    /// Layer 6: gains the keyword.
    GrantKeyword(Keyword),
    /// Layer 2: the effect's controller controls the object.
    Control,
    /// Layer 2: the monarch controls the object; nothing while there is none (CR 726.5).
    MonarchControls,
    /// A characteristic-defining ability's change (CR 604.3; `crate::cda`).
    Cda(Box<crate::cda::Cda>),
    /// A change to a rule of the game (CR 613.11; `crate::rule`).
    Rule(Box<crate::rule::Rule>),
    /// Layer 7c: power and toughness change by computed numbers evaluated when the effect is made (CR 611.2d, 613.4c).
    PumpExpr {
        /// Power delta.
        power: crate::value::Value,
        /// Toughness delta.
        toughness: crate::value::Value,
    },
    /// Layer 7c: power and toughness each become this many times their current value, the
    /// value the walk holds for that object (CR 613.4c, 701.10a, 701.11a): 2 doubles, 3 triples, 1
    /// leaves the side as it is. A negative value grows too (CR 701.10c, 701.11c).
    Times { power: u8, toughness: u8 },
    /// The seat may cast the spells the filter passes as though they had
    /// flash (CR 601.3e, 702.8a): boxed because a filter is not `Copy`.
    FlashFor(Box<crate::filter::Filter>),
    // M1S-4 (seam M1-IR2)
    /// The affected players can't lose (`win: false`) or can't win
    /// (`win: true`) the game (CR 101.2, 104.3a, 104.2b).
    ProhibitGameEnd { win: bool },
    // CORE-1 (seam CORE)
    /// Layer 1a: the affected objects' copiable values become those of the
    /// named object, taken when the effect begins (CR 707.2, 613.1a, 613.2a),
    /// with these exceptions (CR 707.9).
    CopyOf(crate::filter::ObjRef, Box<crate::tokens::CopyExcept>),
    // GT-Q1 (D-GT1)
    /// Layer 6: the affected objects gain the ability (CR 613.1f, 113.10). The
    /// payload is an activated or a triggered ability; it is the grantee that
    /// has it, so its own source is the grantee (CR 113.10b).
    GrantAbility(Box<crate::ability::Ability>),
    // M1Z-5 (seam M1Z-3)
    /// Layer 7b: power and toughness become those of the last creature card
    /// exiled under link `n` with the source, as that card last existed
    /// (CR 613.4b, 608.2h, 400.7).
    SetPtFromLinked(u8),
    /// Layer 4: gains the creature types of the card exiled under link `n`
    /// (CR 613.1d, 205.3).
    AddTypesFromLinked(u8),
    // M1P-0b (seam M1P): Rule is Copy and a filter is not, so the permission
    // and mana rules live here, where Change already boxes its filters.
    /// The seat may play the cards on top of their library passing `filter`,
    /// and look at the top card when `look`, spending mana as any type when
    /// `any_mana_type` or `any_colour` (CR 601.3, 305.1, 401.5, 609.4b).
    PlayFromTop {
        /// What a playable card must be.
        filter: Box<crate::filter::Filter>,
        /// The top card of the library is revealed to its owner.
        look: bool,
        /// Mana of any type may be spent to cast it.
        any_mana_type: bool,
        /// Mana of any colour, not {C}, may be spent (CR 609.4b, 107.4c).
        any_colour: bool,
    },
    /// The seat may cast spells passing the filter from their hand without
    /// paying their mana costs (CR 601.3, 118.9).
    CastFromHandFree(Box<crate::filter::Filter>),
    /// The seat may play a land and cast a spell of each card type from their
    /// graveyard (CR 601.3, 305.1, 401.5).
    PlayFromGraveyardPerType,
    /// The seat's mana of this colour does not empty as steps and phases end
    /// (CR 500.4).
    RetainMana(crate::filter::Colour),
    /// The affected players can't gain life (CR 119.7).
    NoLifeGain,
    /// The affected players can't lose life (CR 119.8): with [`Change::NoLifeGain`], their life total
    /// can't change.
    NoLifeLoss,
    /// [`Change::PlayFromTop`] whose cast spell also gains `grant` until end
    /// of turn as it becomes a permanent ("if you cast a creature spell this
    /// way, it gains haste until end of turn", CR 611.2c, 400.7). Appended
    /// under D-LABEL: `PlayFromTop`'s own fields stay as they are.
    PlayFromTopGrant {
        /// What a playable card must be.
        filter: Box<crate::filter::Filter>,
        /// The top card of the library is revealed to its owner.
        look: bool,
        /// Mana of any type may be spent to cast it.
        any_mana_type: bool,
        /// The keyword the permanent the spell becomes has until end of turn.
        grant: Keyword,
        /// As [`Change::PlayFromTop`]'s `any_colour`.
        any_colour: bool,
    },
    /// Layer 6: loses the keyword (CR 613.1f). For parameterised keyword
    /// families whose removal drops every instance (`Protection(0)`,
    /// `Landwalk(0)`, `Ward(ManaCost::default())`), the zero parameter names
    /// the whole family; `Keyword::Hexproof` drops every `HexproofFrom` too
    /// (CR 702.11e). Appended under D-LABEL.
    LoseKeyword(Keyword),
    /// The affected player may play land cards that pass the filter from
    /// their graveyard (CR 305.1, 305.2, 601.3). Each play is the turn's land
    /// play; no allowance of its own. Appended under D-LABEL.
    PlayLandsFromGraveyard(Box<crate::filter::Filter>),
    /// The affected player may cast, once each turn, one spell that passes the
    /// filter from `from` (their graveyard, their hand or the top card of
    /// their library): for its normal mana cost, or for free when `free`
    /// (CR 118.9, 601.3). With `your_turn` only during their own turns; the
    /// use is the source's own, spent as the cast begins and freed at the
    /// turn's end (CR 514.2, 400.7). Appended under D-LABEL.
    PlayLimited {
        /// The zone the spell is cast from.
        from: crate::filter::Zone,
        /// The spells it covers.
        filter: Box<crate::filter::Filter>,
        /// The spell is cast without paying its mana cost (CR 118.9).
        free: bool,
        /// Only during the controller's turns.
        your_turn: bool,
        /// Any number of times: no use is spent.
        any_number: bool,
        /// A land that passes the filter may be played with the use instead (CR 305.1, 601.1a).
        lands: bool,
    },
    /// The affected player may play one land, or cast one spell for its own costs, each turn out of the cards in
    /// every player's graveyard that the filter passes (CR 305.1, 601.3). The use is the source's own, as
    /// [`Change::PlayLimited`]'s.
    PlayFromYards {
        /// The cards it covers.
        filter: Box<crate::filter::Filter>,
        /// The use is for a land, else for a spell.
        lands: bool,
    },
    /// Layer 7b: base power, base toughness or both become computed numbers evaluated
    /// when the effect is made (CR 611.2c, 613.4b), as [`Change::PumpExpr`]'s are.
    /// Appended under D-LABEL (#4988).
    SetBasePtExpr {
        /// The base power; `None` leaves it.
        power: Option<crate::value::Value>,
        /// The base toughness; `None` leaves it.
        toughness: Option<crate::value::Value>,
    },
    // SIGN: #5159 list 096 PR a, appended
    /// Boast abilities the affected player activates cost `generic` less, for
    /// each permanent passing `each` when it is set (CR 702.142a, 601.2f,
    /// 118.7). Only generic mana is reduced (CR 118.7a).
    BoastCostLess {
        /// How much generic mana each step takes off.
        generic: u8,
        /// The permanents counted, one step for each; `None` takes off once.
        each: Option<Box<crate::filter::Filter>>,
    },
    // #7295 (D-LABEL append)
    /// The affected players can't draw more than this many cards each turn (CR 121.2b), with 0 can't
    /// draw cards (CR 101.2, 121.3): the mirror of [`Change::NoLifeGain`].
    NoDraws(u8),
    /// Layer 6: has every activated ability of the objects of the set, read anew as it changes
    /// (CR 113.10, 613.1f, 611.3a). Appended under D-LABEL.
    GainActivatedOf(Box<crate::filter::ObjSet>),
    /// The affected players play with cards revealed (CR 401.5, 402.3, 701.20), their hand or the top
    /// card of their library, or each may look at those cards at any time. Appended under D-LABEL.
    PlayRevealed {
        /// The hand, not the top card of the library.
        hand: bool,
        /// Only the player whose cards they are sees them.
        alone: bool,
    },
    /// The affected player may play cards from exile (CR 305.1, 601.3, 607.2a), each for its own costs:
    /// those of the set, which are the cards exiled with the source or those a filter passes.
    /// Appended under D-LABEL.
    PlayFromExile {
        /// The cards.
        cards: Box<crate::filter::ObjSet>,
        /// What a card is cast as (CR 601.3e): one face of it can pass and another not.
        spells: Box<crate::filter::Filter>,
        /// Lands may be played.
        lands: bool,
        /// Spells may be cast.
        casts: bool,
        /// Mana of any type may be spent to cast them (CR 609.4b).
        any_mana_type: bool,
        /// They may be cast as though they had flash (CR 601.3e, 702.8a).
        flash: bool,
    },
    /// The affected player may look at face-down creatures others control at any time (CR 708.5).
    /// Appended under D-LABEL.
    LookFaceDown,
    /// Layer 6: loses the keyword as [`Change::LoseKeyword`] does, and can't have or gain it
    /// (CR 113.11). Appended under D-LABEL.
    CantHaveKeyword(Keyword),
    /// What goes with a spell cast by the permission beside this one, a [`Change::PlayLimited`] or, for
    /// `flash`, a [`Change::PlayFromTop`]: what its permanent enters with (CR 614.1c, 614.1d, 122.1h), where the
    /// spell goes and when it may be cast. Appended under D-LABEL.
    CastEnters {
        /// Tapped.
        tapped: bool,
        /// With a finality counter.
        finality: bool,
        /// With an additional +1/+1 counter, only when it is a creature spell (CR 614.1c).
        plus: bool,
        /// None of this, but the spell itself is exiled where it would be put into a graveyard (CR 614.1a).
        exiled: bool,
        /// None of this, but an ability of the permanent hears that the permission was used, for a spell or a
        /// land ([`ObjectDeed::LendsPlay`](crate::ability::ObjectDeed), CR 603.12).
        heard: bool,
        /// None of this, but it may be cast as though it had flash (CR 601.3e, 702.8a).
        flash: bool,
    },
    /// Layer 6: has each keyword of a list that an object of a set has (CR 113.10, 613.1f), read anew by
    /// a static ability (CR 611.3a) and once, as it is made, by an effect (CR 611.2c). Appended under
    /// D-LABEL.
    GainKeywordsOf(Box<KeywordsOf>),
    /// The affected player may look at these cards in exile at any time (CR 406.3, 607.2a). Appended under
    /// D-LABEL.
    LookExiled(Box<crate::filter::ObjSet>),
    /// What a spell cast by the permission beside this one, a [`Change::PlayLimited`], costs (CR 118.8, 118.9,
    /// 601.2b). Appended under D-LABEL.
    CastCost {
        /// What is paid.
        cost: GivenCost,
        /// In addition to the spell's other costs, and not rather than its mana cost.
        added: bool,
    },
    /// The affected player may pay `cost` rather than the mana cost of a spell they cast (CR 118.9, 601.2b), from
    /// wherever they may cast it. Appended under D-LABEL.
    CostInstead {
        /// What is paid.
        cost: GivenCost,
        /// The spells.
        spells: Box<crate::filter::Filter>,
        /// Once each turn: the use is the source's own (CR 400.7).
        once: bool,
        /// Only during their own turns.
        your_turn: bool,
        /// Only for the first spell they cast in the turn.
        first: bool,
    },
    /// Layer 6: has every loyalty ability of the objects of the set, read anew as it changes
    /// (CR 113.10, 606.2, 613.1f, 611.3a). Appended under D-LABEL.
    GainLoyaltyOf(Box<crate::filter::ObjSet>),
}

/// The cost of a [`Change::CostInstead`], a [`Change::CastCost`] or a permission
/// ([`GrantPrice::Instead`](crate::effect::GrantPrice::Instead)).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GivenCost {
    /// The same for every spell; no part is "without paying its mana cost".
    Parts(Box<crate::cost::Cost>),
    /// Life equal to the spell's mana value (CR 119.4, 202.3).
    LifeOfManaValue,
    /// Energy equal to it (CR 107.14, 202.3).
    EnergyOfManaValue,
    /// Generic mana equal to it (CR 202.3).
    ManaOfManaValue,
    /// The cost of a keyword that a rule gives cards (CR 702.185a, 702.190a): paid as [`Self::Parts`], and the spell is
    /// cast for that keyword's cost. Appended under D-LABEL.
    Keyword(crate::casting::AltCost, Box<crate::cost::Cost>),
    /// Of a permission alone: whichever cost of this keyword the card has, printed or given (CR 118.9b). Appended under
    /// D-LABEL.
    Using(crate::casting::AltCost),
}

/// The keywords of [`Change::GainKeywordsOf`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeywordsOf {
    /// The objects.
    pub set: crate::filter::ObjSet,
    /// The keywords it can have from them. "Protection" is [`Keyword::Protection`] of no colour and
    /// "landwalk" [`Keyword::Landwalk`] of no land, each with every quality; so is "hexproof" (CR 702.11e).
    pub keywords: Vec<Keyword>,
}

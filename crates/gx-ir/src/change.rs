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
    /// Layer 7c: power and toughness each become twice their current value, the
    /// value the walk holds for that object (CR 613.4c, 701.10a).
    Double,
    /// The objects can't be blocked by objects that pass the filter
    /// (CR 509.1b): boxed because a filter is not `Copy`, while every other
    /// change is.
    BlockedBy(Box<crate::filter::Filter>),
    /// The seat may cast the spells the filter passes as though they had
    /// flash (CR 601.3e, 702.8a): boxed because a filter is not `Copy`.
    FlashFor(Box<crate::filter::Filter>),
    // M1S-4 (seam M1-IR2)
    /// The affected players can't lose (`win: false`) or can't win
    /// (`win: true`) the game (CR 101.2, 104.3a, 104.2b).
    ProhibitGameEnd { win: bool },
    // M1L-22 (seam M1-IR2)
    /// The objects can't be blocked by more than `n` creatures (CR 509.1b).
    MaxBlockers(u8),
    // CORE-1 (seam CORE)
    /// Layer 1a: the affected objects' copiable values become those of the
    /// named object, taken when the effect begins (CR 707.2, 613.1a, 613.2a).
    CopyOf(crate::filter::ObjRef),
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
    // SB-BLOCK (single-blocker run 11)
    /// The objects can't block objects that pass the filter ("can block only
    /// creatures with flying", "can't block Warriors", CR 509.1b): the mirror
    /// of [`Change::BlockedBy`], whose subject is the blocker.
    CantBlock(Box<crate::filter::Filter>),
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
    },
    /// Layer 7b: base power and toughness become computed numbers evaluated
    /// when the effect is made (CR 611.2c, 613.4b), as [`Change::PumpExpr`]'s are.
    /// Appended under D-LABEL (#4988).
    SetBasePtExpr {
        /// The base power.
        power: crate::value::Value,
        /// The base toughness.
        toughness: crate::value::Value,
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
    /// The objects can't be blocked except by `n` or more creatures (CR 509.1b,
    /// 702.111a; `n` at least 2). Mirror of [`Change::MaxBlockers`]; appended
    /// under D-LABEL.
    MinBlockers(u8),
    // #7295 (D-LABEL append)
    /// The affected players can't draw cards (CR 101.2, 121.3): the mirror of
    /// [`Change::NoLifeGain`].
    NoDraws,
    /// Creatures in scope can block this many creatures more than one
    /// (CR 509.1a); `u8::MAX` is "any number of creatures". Several add.
    BlockExtra(u8),
    /// The objects assign no combat damage (CR 510.1a); damage dealt to them is
    /// not changed.
    NoCombatDamage,
}

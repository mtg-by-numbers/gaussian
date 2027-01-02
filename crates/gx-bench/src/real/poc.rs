//! `gx-bench::real::poc`: the proof of concept's card filter. `load` keeps a
//! lowered card only when every parser kind it used is one the proof of
//! concept's lowering took ([`poc_kind`]) and its shape is one the proof of
//! concept played ([`poc_shape`]: one effect and at most one plain target
//! per spell, mana abilities `{T}: add one mana`, at most one printed), so
//! the bench and the cross-engine comparison play the same games.
//!
//! Cost: run once while the decks are picked; nothing per event, per
//! decision or per slot.
//!
//! Design: [14-speed-alloc.md](../../../../docs/hld/14-speed-alloc.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_front::ir::ability::Ability as IrAbility;
use gx_front::ir::card::Card;
use gx_front::ir::cost::CostPart;
use gx_front::ir::effect::{Effect, Recipient, TargetKind};
use gx_front::ir::filter::{CardType, Filter, Supertype, Zone};

/// The parser kinds the proof of concept's lowering took (its `LOWERED`
/// list): the decks keep exactly the cards it lowered, so the bench and
/// the cross-engine comparison play the same games.
const POC_KINDS: [&str; 53] = [
    "Ability::Keyword",
    "Keyword::WithReminder",
    "Keyword::Flying",
    "Keyword::Reach",
    "Keyword::FirstStrike",
    "Keyword::DoubleStrike",
    "Keyword::Deathtouch",
    "Keyword::Lifelink",
    "Keyword::Trample",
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
    "Ability::Activated",
    "ActivationOrigin::Ordinary",
    "CostPart::TapSymbol",
    "Operation::AddMana",
    "ManaProduction::Amount",
    "Ability::Spell",
    "Instruction::Effect",
    "Expr::Constant",
    "PlayerRef::AbilityController",
    "PlayerRef::Target",
    "PlayerSet::One",
    "PlayerSet::All",
    "Count::Exactly",
    "TargetKind::Player",
    "TargetKind::DamageRecipient",
    "TargetKind::Object",
    "ObjectFilter::Any",
    "ObjectFilter::CardType",
    "ObjectRef::Source",
    "ObjectRef::Target",
    "ObjectSet::One",
    "Recipients::Targets",
    "Operation::DealDamage",
    "Operation::Draw",
    "Operation::GainLife",
    "Operation::LoseLife",
    "Operation::Destroy",
    "EventZone::Battlefield",
    "ObjectKind::Permanent",
];

pub(super) fn poc_kind(k: &str) -> bool {
    POC_KINDS.contains(&k) || k.starts_with("ManaColor::") || k.starts_with("CardType::")
}

/// Whether a lowered card enters the proof-of-concept deck pool: Commander-legal
/// by the release's statuses, with every kind in [`poc_kind`] and a [`poc_shape`]
/// card (so the bench, replay tests and cross-engine comparison play the same
/// decks now that the census pool holds every tracked paper format).
pub(super) fn keep(
    l: &gx_front::lower::Lowered,
    legal: &std::collections::BTreeMap<String, [u8; 7]>,
) -> bool {
    super::legality::is_commander_legal(legal.get(&l.oracle_id))
        && !l.is_meld_result()
        && l.kinds.iter().all(|k| poc_kind(k))
        && poc_shape(&l.card)
}

/// The proof of concept's one-effect spells: damage to the target; draw,
/// gain or lose life for you or the target player; destroy the target. A
/// target must be used, and only these use it.
fn poc_effect(e: &Effect, t: Option<TargetKind>) -> bool {
    use gx_front::ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet};
    let who = |p: &PlayerSet| match p {
        PlayerSet::One(PlayerRef::You) => t.is_none(),
        PlayerSet::One(PlayerRef::Target(0)) => t == Some(TargetKind::Player),
        _ => false,
    };
    let fixed =
        |v: &gx_front::ir::value::Value| matches!(v, gx_front::ir::value::Value::Fixed(0..=255));
    match e {
        Effect::Damage { to, amount } => {
            *to == Recipient::Target(0) && t.is_some() && fixed(amount)
        }
        Effect::Draw(p, n) | Effect::GainLife(p, n) | Effect::LoseLife(p, n) => who(p) && fixed(n),
        Effect::Destroy(ObjSet::One(ObjRef::Target(0))) => {
            matches!(t, Some(TargetKind::Object(Zone::Battlefield)))
        }
        _ => false,
    }
}

/// Whether a lowered card is in the proof of concept's subset (its shape
/// rules: one effect and at most one plain target per spell, mana
/// abilities `{T}: add one mana`, at most one printed).
pub(super) fn poc_shape(c: &Card) -> bool {
    let land = c.is(CardType::Land);
    let one_shot = c.is(CardType::Instant) || c.is(CardType::Sorcery);
    if c.cost.is_some_and(|m| m.x > 0) || (one_shot && c.types.len() > 1) {
        return false;
    }
    // Its characteristics: six card types, basic and legendary only.
    let types_ok = c.types.iter().all(|t| {
        matches!(
            t,
            CardType::Artifact
                | CardType::Creature
                | CardType::Enchantment
                | CardType::Instant
                | CardType::Land
                | CardType::Sorcery
        )
    });
    if !types_ok
        || !c
            .supertypes
            .iter()
            .all(|s| matches!(s, Supertype::Basic | Supertype::Legendary))
    {
        return false;
    }
    let intrinsic = if land {
        c.subtypes
            .iter()
            .filter(|s| {
                matches!(
                    s.as_str(),
                    "Plains" | "Island" | "Swamp" | "Mountain" | "Forest"
                )
            })
            .count()
    } else {
        0
    };
    let mut activated = 0;
    for a in &c.abilities {
        match a {
            IrAbility::Keyword(_) => {
                if !c.is(CardType::Creature) {
                    return false;
                }
            }
            IrAbility::Activated { cost, limits, body } => {
                activated += 1;
                let one_mana = matches!(body.effects.as_slice(), [Effect::AddMana(v)] if v.len() == 1 && v[0].1 == 1);
                if cost.parts != [CostPart::Tap]
                    || *limits != Default::default()
                    || !body.targets.is_empty()
                    || !one_mana
                {
                    return false;
                }
            }
            IrAbility::Spell(b) => {
                let [e] = b.effects.as_slice() else {
                    return false;
                };
                let plain = b.targets.iter().all(|t| {
                    matches!(t.filter, Filter::Any | Filter::Type(CardType::Creature))
                        && matches!(
                            t.kind,
                            TargetKind::Player
                                | TargetKind::Any
                                | TargetKind::Object(Zone::Battlefield)
                        )
                });
                if b.targets.len() > 1 || !plain {
                    return false;
                }
                if !poc_effect(e, b.targets.first().map(|t| t.kind)) {
                    return false;
                }
            }
            // Not a proof-of-concept shape: the decks stay as they were.
            IrAbility::Triggered { .. }
            | IrAbility::Static(_)
            | IrAbility::Enter(_)
            | IrAbility::CostMod(_)
            | IrAbility::Scoped(_)
            | IrAbility::Casting(_)
            | IrAbility::Prototype { .. }
            | IrAbility::CantBeCountered(_)
            | IrAbility::CantBeCopied
            | IrAbility::Anchored { .. }
            | IrAbility::ColourIndicator(_)
            | IrAbility::CounterBand(_)
            | IrAbility::EntersPrepared
            | IrAbility::CanBeCommander
            | IrAbility::DeckCopies(_)
            | IrAbility::TriggersAgain(_)
            | IrAbility::Replacement(_) => return false,
        }
    }
    if activated - intrinsic > 1 {
        return false;
    }
    let creature = c.is(CardType::Creature);
    !(!creature && !land && !one_shot && (activated == 0 || c.is(CardType::Enchantment)))
}

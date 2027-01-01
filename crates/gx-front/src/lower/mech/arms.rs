//! The `Hideaway`, `LivingWeapon`, `Afterlife`, `Reinforce` and `Affinity`
//! arms of [`super::mechanic`], moved out of `mech.rs` unchanged to keep it
//! under the line cap.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::super::{Refusal, args, kind, null};
use super::kw2;
use crate::json::Value;
use gx_ir::ability::{Ability, AbilitySort, Limits, TriggerEvent};
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Counter, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{
    CardType, Colour, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone,
};
use gx_ir::keyword::Keyword;
use gx_ir::library::Library;
use gx_ir::scoped::{ScopeZone, Scoped};
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::Value as Num;

/// The `Hideaway` arm of [`mechanic`] (CR 702.75a): a constant 0 to 255, no
/// cost or filter.
pub(super) fn hideaway(x: &Value, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) {
        return Err(refused());
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| u8::try_from(v).ok())
        .ok_or_else(refused)?;
    Ok(Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::Library(Box::new(Library::Hideaway { n, link: 0 }))],
            ..Default::default()
        },
    })
}

/// The `LivingWeapon` arm of [`mechanic`] (CR 702.92a).
pub(super) fn living_weapon(x: &Value, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    let face = TokenFace {
        types: vec![CardType::Creature],
        subtypes: vec!["Phyrexian".to_owned(), "Germ".to_owned()],
        colours: vec![Colour::B],
        pt: Some((0, 0)),
        ..TokenFace::default()
    };
    Ok(Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![kw2::living_weapon_effect(CreateTokens {
                count: Num::Fixed(1),
                who: PlayerRef::You,
                face,
            })],
            ..Default::default()
        },
    })
}

/// The `Afterlife` arm of [`mechanic`].
pub(super) fn afterlife(x: &Value, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("filter")) {
        return Err(refused());
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| i32::try_from(v).ok())
        .filter(|&v| v > 0)
        .ok_or_else(refused)?;
    let face = TokenFace {
        types: vec![CardType::Creature],
        subtypes: vec!["Spirit".to_owned()],
        colours: vec![Colour::W, Colour::B],
        pt: Some((1, 1)),
        abilities: kw2::afterlife_token_abilities(),
        ..TokenFace::default()
    };
    Ok(Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: Some(Zone::Battlefield),
            to: Zone::Graveyard,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![Effect::CreateTokens(Box::new(CreateTokens {
                count: Num::Fixed(n),
                who: PlayerRef::You,
                face,
            }))],
            ..Default::default()
        },
    })
}

/// The `Ninjutsu` arm of [`mechanic`] (CR 702.49a, 702.49c): a hand-scoped
/// activated ability whose cost pays `[Cost]` and returns an unblocked
/// attacking creature you control to its owner's hand, putting this card onto
/// the battlefield tapped and attacking the same player, planeswalker or
/// battle. With `commander` (CR 702.49d) the ability works from the command
/// zone as well as from a hand.
pub(super) fn ninjutsu(
    x: &Value,
    refused: &dyn Fn() -> Refusal,
    c: &dyn Fn() -> Result<ManaCost, Refusal>,
    commander: bool,
) -> Result<Ability, Refusal> {
    if !null(x.get("filter")) || !null(x.get("amount")) {
        return Err(refused());
    }
    Ok(Ability::Scoped(Box::new(Scoped {
        zone: if crate::toggle::on("ninjutsu-works-from-graveyard") {
            ScopeZone::Graveyard
        } else if commander {
            ScopeZone::HandOrCommand
        } else {
            ScopeZone::Hand
        },
        cycling: false,
        reinforce: false,
        ability: Ability::Activated {
            cost: Cost {
                parts: vec![
                    CostPart::Mana(c()?),
                    CostPart::Move {
                        set: ObjSet::Zone {
                            zone: Zone::Battlefield,
                            players: Some(PlayerSet::One(PlayerRef::You)),
                            filter: Filter::AllOf(vec![
                                Filter::Type(CardType::Creature),
                                Filter::Attacking,
                                Filter::Unblocked,
                            ]),
                        },
                        count: 1,
                        to: Destination::Hand,
                    },
                ],
            },
            limits: Limits {
                sort: Some(AbilitySort::Ninjutsu),
                ..Limits::default()
            },
            body: Body {
                targets: Vec::new(),
                effects: vec![Effect::PutSelfAttacking { paid: 1 }],
                ..Default::default()
            },
        },
    })))
}

/// The `Reinforce` arm of [`mechanic`].
pub(super) fn reinforce(
    x: &Value,
    refused: &dyn Fn() -> Refusal,
    c: &dyn Fn() -> Result<ManaCost, Refusal>,
) -> Result<Ability, Refusal> {
    if !null(x.get("filter")) {
        return Err(refused());
    }
    let n = x
        .get("amount")
        .filter(|v| kind(v) == Some("Constant"))
        .and_then(|v| args(v).int())
        .and_then(|v| i32::try_from(v).ok())
        .filter(|&v| v > 0)
        .ok_or_else(refused)?;
    let n = kw2::reinforce_count(n);
    Ok(Ability::Scoped(Box::new(Scoped {
        zone: ScopeZone::Hand,
        cycling: false,
        reinforce: true,
        ability: Ability::Activated {
            cost: Cost {
                parts: vec![
                    CostPart::Mana(c()?),
                    CostPart::Discard {
                        count: 1,
                        filter: Filter::SameObject(ObjRef::Source),
                        random: false,
                    },
                ],
            },
            limits: Limits::default(),
            body: Body {
                targets: vec![Target {
                    kind: TargetKind::Object(Zone::Battlefield),
                    filter: Filter::Type(CardType::Creature),
                    players: Players::All,
                }],
                effects: vec![Effect::AddCounters {
                    on: ObjSet::One(ObjRef::Target(0)),
                    counter: Counter::PlusOne,
                    count: Num::Fixed(n),
                }],
                ..Default::default()
            },
        },
    })))
}

/// The `Affinity` arm of [`mechanic`] (CR 702.41a): card type or subtype, else
/// any filter, over the permanents you control.
pub(super) fn affinity(x: &Value, refused: &dyn Fn() -> Refusal) -> Result<Ability, Refusal> {
    if !null(x.get("cost")) || !null(x.get("amount")) {
        return Err(refused());
    }
    let f = x.get("filter").ok_or_else(refused)?;
    let c = match kind(f) {
        Some("CardType") => {
            let t = args(f)
                .str()
                .and_then(|s| crate::lower::filter::card_type(s).ok())
                .ok_or_else(refused)?;
            Casting::Affinity(t)
        }
        Some("Subtype") => {
            let s = args(f)
                .str()
                .filter(|s| !s.is_empty())
                .ok_or_else(refused)?;
            Casting::AffinitySubtype(crate::lower::filter::subtype(s).to_owned())
        }
        // CR 702.41a: any other filter counts the permanents you control that
        // it matches (a filter that does not lower stays refused).
        _ => {
            let filter = crate::lower::filter::filter(f).map_err(|_| refused())?;
            // The wrong compile: every controller's permanents count.
            let mine = !crate::toggle::on("affinity-filter-counts-any-controller");
            Casting::ReduceByCount(Box::new(ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: if mine {
                    Filter::AllOf(vec![Filter::Controller(Relation::You), filter])
                } else {
                    filter
                },
            }))
        }
    };
    Ok(Ability::Casting(Box::new(c)))
}

/// Enchant player (CR 702.5d, 303.4a): any player, or an opponent of the
/// Aura's controller ("enchant opponent"); any other player set is refused.
pub(super) fn enchant_player(p: &Value) -> Result<Keyword, Refusal> {
    match super::super::filter::player_set(p)? {
        PlayerSet::All => Ok(Keyword::EnchantPlayer(None)),
        p => match super::super::filter::relation_of(p) {
            Some(r @ Relation::Opponent) => Ok(Keyword::EnchantPlayer(Some(r))),
            _ => Err("engine:enchant filter".to_owned()),
        },
    }
}

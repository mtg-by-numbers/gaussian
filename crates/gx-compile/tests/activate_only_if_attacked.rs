//! Compiling "activate only if you attacked (with N or more creatures) this
//! turn" (`ActCond::TurnHistory` of `History::Attacked` for the activator, CR
//! 602.5b, 508.1a) in `gx_compile::layout`: one `REQUIRES_CONTROL` leg with
//! `tally::ACT_HISTORY` and the constant, whose filter slot names the
//! ability's own watch of declared attackers (`tally::watch_local`), listed in
//! the ability row; on a graveyard ability too. Hand-built IR, no card data.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{AbilityRow, compile};
use gx_ir::ability::{Ability, ActCond, Limits};
use gx_ir::arith::History;
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};
use gx_ir::scoped::{ScopeZone, Scoped};
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::{Filter as ProgFilter, cmp};
use gx_prog::spell::leg;
use gx_prog::spell::tally::{self, Watch, edge};

fn attacked(who: PlayerSet, n: u8) -> ActCond {
    ActCond::TurnHistory {
        who,
        history: History::Attacked,
        cmp: Cmp::Ge,
        n,
    }
}

fn activated(cond: ActCond) -> Ability {
    Ability::Activated {
        cost: Cost {
            parts: vec![CostPart::Mana(ManaCost {
                generic: 1,
                ..ManaCost::default()
            })],
        },
        limits: Limits {
            cond: Some(cond),
            ..Limits::default()
        },
        body: Body {
            effects: vec![Effect::GainLife(
                PlayerSet::One(PlayerRef::You),
                Value::Fixed(1),
            )],
            ..Default::default()
        },
    }
}

fn card(ability: Ability) -> Card {
    Card {
        types: vec![CardType::Creature],
        abilities: vec![ability],
        ..Card::default()
    }
}

fn row(ability: Ability) -> Result<AbilityRow, String> {
    let mut row = compile(&card(ability), &Subtypes::default())?;
    assert_eq!(row.abilities.len(), 1);
    Ok(row.abilities.remove(0))
}

/// The one leg and the one watch an attack condition of `n` compiles to.
fn assert_attack_leg(ab: &AbilityRow, n: u16) {
    assert_eq!(ab.legs.len(), 1, "one leg, the restriction");
    let l = &ab.legs[0];
    assert_eq!(l.kind, leg::REQUIRES_CONTROL);
    assert_eq!(l.n, tally::ACT_HISTORY | n);
    let local = tally::watch_local(0);
    assert_eq!(tally::history_of(&l.filter), Some((local, cmp::GE)));
    let every_attacker = Watch {
        edge: edge::ATTACKED,
        filter: ProgFilter::ANY,
        batches: false,
        span: 0,
    };
    assert_eq!(ab.watches, vec![every_attacker], "the ability lists its watch");
    let cap = ab.tally.of(usize::from(tally::WATCH_FROM));
    assert_eq!(cap, n + 1, "the loop fingerprint keeps the tally past n");
}

#[test]
fn attacked_with_n_creatures_compiles_to_a_watch_leg() {
    let you = PlayerSet::One(PlayerRef::You);
    assert_attack_leg(&row(activated(attacked(you, 3))).expect("compiles"), 3);
    assert_attack_leg(&row(activated(attacked(you, 1))).expect("compiles"), 1);
}

/// "Raid — return this card from your graveyard": the leg and the watch ride
/// on the graveyard row (zone 2, CR 113.6b).
#[test]
fn a_graveyard_ability_keeps_its_attack_leg() {
    let scoped = Ability::Scoped(Box::new(Scoped {
        zone: ScopeZone::Graveyard,
        cycling: false,
        reinforce: false,
        ability: activated(attacked(PlayerSet::One(PlayerRef::You), 1)),
    }));
    let ab = row(scoped).expect("compiles");
    assert_ne!(ab.zone, 0, "a graveyard row");
    assert_attack_leg(&ab, 1);
}

/// Every player's attackers is no activator's tally: refused by name.
#[test]
fn every_players_attacks_refuses() {
    let err = row(activated(attacked(PlayerSet::All, 1))).err();
    assert_eq!(err.as_deref(), Some("engine:m1p raid not built"));
}

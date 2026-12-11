//! A static ability that works from its owner's graveyard (CR 113.6b)
//! compiles to a static row flagged `yard`, its condition the static's own
//! (CR 611.3a); a graveyard scope around a static with no layer part refuses
//! by name. Invented IR only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{Row, compile};
use gx_compile::statics::cond;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::filter::{CardType, Filter, ObjSet, Relation, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::scoped::{ScopeZone, Scoped};
use gx_ir::statics::{Scope, StaticAbility, StaticCond};

/// "Creatures you control have haste" while its controller controls a land.
fn static_over_creatures(cond: Option<StaticCond>) -> StaticAbility {
    StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::You),
            ]),
        }),
        changes: vec![Change::GrantKeyword(Keyword::Haste)],
        cond,
    }
}

fn card(s: StaticAbility, zone: ScopeZone) -> Card {
    Card {
        abilities: vec![Ability::Scoped(Box::new(Scoped {
            zone,
            cycling: false,
            reinforce: false,
            ability: Ability::Static(s),
        }))],
        ..Card::default()
    }
}

fn rows(c: &Card) -> Result<Row, String> {
    compile(c, &Subtypes::default())
}

/// CR 113.6b: the row is flagged, and a plain static of the same text is not.
#[test]
fn a_graveyard_static_is_flagged() {
    let c = card(
        static_over_creatures(Some(StaticCond::ControlsAtLeast(CardType::Land, 1))),
        ScopeZone::Graveyard,
    );
    let r = rows(&c).expect("compiles");
    assert_eq!(r.statics.len(), 1);
    assert!(r.statics[0].yard);
    assert_eq!(r.statics[0].cond, cond::CONTROLS_AT_LEAST);
    let plain = Card {
        abilities: vec![Ability::Static(static_over_creatures(None))],
        ..Card::default()
    };
    assert!(!rows(&plain).expect("compiles").statics[0].yard);
}

/// A hand scope around a static is no ability the engine lists: it refuses.
#[test]
fn a_hand_static_refuses() {
    let c = card(static_over_creatures(None), ScopeZone::Hand);
    assert_eq!(rows(&c).expect_err("refuses"), "engine:scoped static");
}

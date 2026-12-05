//! Seam KICK-NM: the appended `Casting::KickerCost` (a kicker cost with a
//! part that is not mana, CR 702.33a, 118.3) is reachable and refused by name
//! ("engine:kicker non-mana cost not built"); the LOW-KICK-NM lane replaces
//! that arm and deletes this file in the same pull request.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::Body;
use gx_ir::filter::{CardType, Filter, ObjSet, Zone};

#[test]
fn a_non_mana_kicker_cost_is_refused_by_name() {
    let cost = Cost {
        parts: vec![CostPart::Sacrifice {
            count: 1,
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::Type(CardType::Land),
            },
        }],
    };
    let card = Card {
        types: vec![CardType::Sorcery],
        abilities: vec![
            Ability::Casting(Box::new(Casting::KickerCost(Box::new(cost)))),
            Ability::Spell(Body::default()),
        ],
        ..Card::default()
    };
    assert_eq!(
        layout::compile(&card, &Subtypes::default())
            .err()
            .as_deref(),
        Some("engine:kicker non-mana cost not built")
    );
}

//! Craft (CR 702.167a, 602.5d, 712.11a): the lowered ability compiles to a
//! material leg, the source's exile leg and a transformed return.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::compile;
use gx_compile::routine::assemble_text;
use gx_ir::ability::{Ability, Limits};
use gx_ir::card::Card;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::library::{Chosen, Dest, Library};
use gx_prog::spell_legs::{CRAFT_EXILE, MOVE_SELF_EXILE};

fn card(materials: Filter, n: u8) -> Card {
    let zone = |zone, filter| ObjSet::Zone {
        zone,
        players: Some(PlayerSet::One(PlayerRef::You)),
        filter,
    };
    let other = Filter::Not(Box::new(Filter::SameObject(ObjRef::Source)));
    let mv = |set, count| CostPart::Move {
        set,
        count,
        to: Destination::Exile,
    };
    let mana = ManaCost {
        generic: 2,
        pips: [1, 0, 0, 0, 0, 0],
        ..ManaCost::default()
    };
    let materials = ObjSet::Union(vec![
        zone(Zone::Battlefield, Filter::AllOf(vec![materials.clone(), other])),
        zone(Zone::Graveyard, materials),
    ]);
    let put = Library::Put {
        from: Chosen::Set(ObjSet::Zone {
            zone: Zone::Exile,
            players: None,
            filter: Filter::SameObject(ObjRef::SourceCard),
        }),
        to: Dest::BattlefieldTurned(gx_ir::library::Turned::Transformed),
        tapped: false,
        controller: PlayerRef::OwnerOf(ObjRef::SourceCard),
    };
    Card {
        types: vec![CardType::Artifact],
        abilities: vec![Ability::Activated {
            cost: Cost {
                parts: vec![
                    CostPart::Mana(mana),
                    mv(ObjSet::One(ObjRef::Source), 1),
                    mv(materials, n),
                ],
            },
            limits: Limits {
                sorcery: true,
                ..Limits::default()
            },
            body: Body {
                effects: vec![Effect::Library(Box::new(put))],
                ..Default::default()
            },
        }],
        ..Card::default()
    }
}

/// CR 702.167a: `n` materials from the battlefield or the graveyard, then the
/// source's own exile (a cost that removes the source is paid last, so the
/// materials are chosen while it still stands); the body puts the source card back transformed
/// (flags: transformed 2, owner 32).
#[test]
fn craft_compiles_to_self_exile_and_two_zone_material_leg() {
    for n in [1u8, 2] {
        let row = compile(&card(Filter::Type(CardType::Artifact), n), &Subtypes::default())
            .expect("craft compiles");
        let ab = &row.abilities[0];
        let legs: Vec<(u8, u16)> = ab.legs.iter().map(|l| (l.kind, l.n)).collect();
        assert_eq!(
            legs,
            vec![(CRAFT_EXILE, u16::from(n)), (MOVE_SELF_EXILE, 1)]
        );
        assert!(ab.sorcery, "craft is sorcery speed (CR 602.5d)");
        let put = assemble_text("PUT_ONTO_BATTLEFIELD r1, ctx.controller, #2")
            .expect("assembles")[0]
            .code();
        let op = ab
            .ops
            .iter()
            .find(|o| o.code() == put)
            .expect("the body puts the card onto the battlefield");
        assert_eq!(op.c, 34, "transformed (2) under its owner (32)");
    }
}

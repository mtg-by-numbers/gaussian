//! A routine that holds two targets and a filter aggregate compiles: the
//! registers an aggregate's sub-routine took are free again once its result is
//! read (CR 701.21a, 608.2d). Invented card only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::cost::{FlexList, ManaCost};
use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetBase, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;
use gx_ir::value::{Cmp, Value};

fn creatures_of_target() -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AllOf(vec![
                Filter::Type(CardType::Creature),
                Filter::Controller(Relation::TargetPlayer(0)),
            ]),
        ]),
    }
}

/// "Target opponent sacrifices a creature with the greatest power among
/// creatures they control."
fn sacrifice_greatest() -> Effect {
    let greatest = Value::Expr(Box::new(Expr::Most(Prop::Power, creatures_of_target())));
    Effect::Sacrifice {
        players: PlayerSet::One(PlayerRef::Target(0)),
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Permanent,
                Filter::AllOf(vec![
                    Filter::Type(CardType::Creature),
                    Filter::Compare(Prop::Power, Cmp::Eq, greatest),
                ]),
            ]),
        },
        one: true,
    }
}

fn card(effects: Vec<Effect>) -> Card {
    Card {
        types: vec![CardType::Instant],
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        cost: Some(ManaCost {
            pips: [0, 0, 2, 0, 0, 0],
            generic: 1,
            x: 0,
            flex: FlexList::EMPTY,
        }),
        pt: None,
        abilities: vec![
            Ability::Keyword(Keyword::Gift),
            Ability::Spell(Body {
                targets: vec![
                    Target {
                        kind: TargetKind::Player,
                        filter: Filter::Any,
                        players: Players::Opponents,
                    },
                    Target {
                        kind: TargetKind::GiftOnly(TargetBase::Object(Zone::Graveyard)),
                        filter: Filter::AllOf(vec![
                            Filter::Type(CardType::Creature),
                            Filter::AllOf(vec![
                                Filter::Zone(Zone::Graveyard),
                                Filter::Owner(Relation::You),
                            ]),
                        ]),
                        players: Players::All,
                    },
                ],
                effects,
                ..Default::default()
            }),
        ],
    }
}

fn promised(then: Vec<Effect>, otherwise: Vec<Effect>) -> Effect {
    Effect::If {
        cond: Cond::GiftPromised,
        then,
        otherwise,
    }
}

fn give_back() -> Effect {
    Effect::Move(ObjSet::One(ObjRef::Target(1)), Destination::Hand)
}

/// The sacrifice with its aggregate compiles in both arms of the gift test
/// beside a second target: the first arm's registers are free for the second.
#[test]
fn a_sacrifice_by_greatest_power_beside_two_targets_compiles() {
    let st = Subtypes::default();
    let both = card(vec![
        promised(
            vec![Effect::Draw(
                PlayerSet::One(PlayerRef::GiftedPlayer),
                Value::Fixed(1),
            )],
            Vec::new(),
        ),
        promised(
            vec![sacrifice_greatest(), give_back()],
            vec![sacrifice_greatest()],
        ),
    ]);
    layout::compile(&both, &st).expect("compiles");
}

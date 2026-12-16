//! `Effect::Meld` and `Filter::Named` compile with no card id in the routine
//! (CR 701.42a, 701.42b): the name is the meld-partner atom the engine reads
//! through `Program::meld_pair`, and `MELD`'s card operand is 0. Invented IR.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::ability::{Ability, Limits, Step, TriggerEvent};
use gx_ir::card::{Card, Layout};
use gx_ir::cost::Cost;
use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::keyword::Keyword;
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::value::{Cmp, Value};
use gx_prog::op::{Arg, Instr, Opcode};

fn body(filter: Filter) -> Body {
    Body {
        effects: vec![Effect::Meld {
            objects: ObjSet::Zone { zone: Zone::Battlefield, players: None, filter },
            into: "Whole Stand In".into(),
        }],
        ..Default::default()
    }
}

#[test]
fn a_meld_chooses_the_named_partner_and_melds_it_with_the_source() {
    let b = body(Filter::AllOf(vec![Filter::Permanent, Filter::Named("Left Half".into())]));
    let c = routine::compile(&b, &Subtypes::default()).expect("compiles");
    let ins: Vec<Instr> = c.ops.iter().map(|&o| Instr::decode(o).expect("decodes")).collect();
    for want in [Opcode::Load, Opcode::ChooseObj, Opcode::ForEachIn, Opcode::Meld] {
        assert!(ins.iter().any(|i| i.op == want), "{want:?} in {:?}", ins.iter().map(|i| i.op).collect::<Vec<_>>());
    }
    let meld = ins.iter().find(|i| i.op == Opcode::Meld).expect("a MELD");
    assert_eq!(meld.args[2], Arg::Imm(0), "the card the pair makes is the program's, not named");
}

#[test]
fn a_meld_over_a_set_that_names_no_card_refuses() {
    let b = body(Filter::Permanent);
    assert_eq!(
        routine::compile(&b, &Subtypes::default()).err().as_deref(),
        Some("engine:meld without a partner")
    );
}

/// A "partner with [name]" card: the keyword, and the entry trigger by which a
/// target player searches for the named card (CR 702.124j). Invented IR.
fn partner_card(keyword: &str, searched: &str) -> Card {
    let who = PlayerRef::Target(0);
    let search = Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: vec![Target {
                kind: TargetKind::Player,
                filter: Filter::Any,
                players: Players::All,
            }],
            effects: vec![
                Effect::Library(Box::new(Library::Search {
                    searcher: who,
                    owner: who,
                    filter: Filter::Named(searched.into()),
                    max: 1,
                    exact: false,
                    into: 0,
                })),
                Effect::Library(Box::new(Library::RevealFound(0))),
                Effect::Library(Box::new(Library::Put {
                    from: Chosen::Selected(0),
                    to: Dest::Zone(Destination::Hand),
                    tapped: false,
                    controller: who,
                })),
                Effect::Library(Box::new(Library::Shuffle(PlayerSet::One(who)))),
            ],
            ..Default::default()
        },
    };
    Card {
        abilities: vec![Ability::Keyword(Keyword::PartnerWith(keyword.into())), search],
        ..Card::default()
    }
}

#[test]
fn the_search_of_a_partner_with_card_reads_the_name_it_carries() {
    let card = partner_card("Mate Stand In", "Mate Stand In");
    let rows = gx_compile::layout::compile_card(&[&card], Layout::Normal, &Subtypes::default())
        .expect("compiles");
    assert!(!rows.is_empty());
}

#[test]
fn a_search_for_another_name_than_the_partner_keeps_its_refusal() {
    let card = partner_card("Mate Stand In", "Some Other Card");
    let got = gx_compile::layout::compile_card(&[&card], Layout::Normal, &Subtypes::default());
    assert_eq!(got.err().as_deref(), Some("engine:name filter"));
}

fn own_and_control_both(cond_name: &str) -> Cond {
    let mine = Filter::AllOf(vec![
        Filter::Controller(Relation::You),
        Filter::Owner(Relation::You),
    ]);
    let partner_set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Named(cond_name.into()),
            Filter::Controller(Relation::You),
            Filter::Owner(Relation::You),
        ]),
    };
    Cond::All(vec![
        Cond::Is(ObjRef::Source, mine),
        Cond::Compare(Value::Count(Box::new(partner_set)), Cmp::Ge, Value::Fixed(1)),
    ])
}

fn meld_effect(meld_name: &str) -> Effect {
    Effect::Meld {
        objects: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Permanent,
                Filter::Type(CardType::Creature),
                Filter::Named(meld_name.into()),
            ]),
        },
        into: "Whole Stand In".into(),
    }
}

#[test]
fn activated_meld_if_condition_compiles_for_its_partner_and_refuses_other_names() {
    let make = |cond_name: &str| Card {
        abilities: vec![Ability::Activated {
            cost: Cost::default(),
            body: Body {
                effects: vec![Effect::If {
                    cond: own_and_control_both(cond_name),
                    then: vec![meld_effect("Left Half")],
                    otherwise: Vec::new(),
                }],
                ..Default::default()
            },
            limits: Limits::default(),
        }],
        ..Card::default()
    };
    let rows = gx_compile::layout::compile_card(&[&make("Left Half")], Layout::Meld, &Subtypes::default())
        .expect("activated meld card compiles when If names its meld partner");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].abilities.len(), 1);
    let foreign = gx_compile::layout::compile_card(&[&make("Foreign Card")], Layout::Meld, &Subtypes::default());
    assert_eq!(foreign.err().as_deref(), Some("engine:name filter"));
}

#[test]
fn triggered_meld_intervening_if_compiles_for_its_partner_and_refuses_other_names() {
    let make = |cond_name: &str| Card {
        abilities: vec![Ability::Triggered {
            event: TriggerEvent::Step {
                step: Step::BeginCombat,
                players: PlayerSet::One(PlayerRef::You),
            },
            body: Body {
                effects: vec![
                    Effect::Intervening(own_and_control_both(cond_name)),
                    meld_effect("Left Half"),
                ],
                ..Default::default()
            },
        }],
        ..Card::default()
    };
    let rows = gx_compile::layout::compile_card(&[&make("Left Half")], Layout::Meld, &Subtypes::default())
        .expect("triggered meld card compiles when intervening-if names its meld partner");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].triggers.len(), 1);
    assert!(
        rows[0].triggers[0].members[1].filter.reads_meld_partner(),
        "trigger row's second member reads the meld-partner atom"
    );
    let foreign = gx_compile::layout::compile_card(&[&make("Foreign Card")], Layout::Meld, &Subtypes::default());
    assert_eq!(foreign.err().as_deref(), Some("engine:name filter"));
}

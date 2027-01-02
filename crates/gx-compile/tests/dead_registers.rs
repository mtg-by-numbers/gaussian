//! A routine that holds two targets and a filter aggregate compiles: the
//! registers an aggregate's sub-routine took are free again once its result is
//! read (CR 701.21a, 608.2d). Invented card only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout;
use gx_compile::routine;
use gx_ir::ability::Ability;
use gx_ir::arith::Expr;
use gx_ir::card::Card;
use gx_ir::change::{Amount, Change};
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Counter, Destination, Effect, Players, Recipient, Target, TargetBase, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Relation, Zone};
use gx_ir::flow::{Cond, Measure};
use gx_ir::keyword::Keyword;
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::modal::Modal;
use gx_ir::pay::Pay;
use gx_ir::tokens::{CreateTokens, TokenFace};
use gx_ir::value::{Cmp, Value};
use gx_prog::op::{Arg, Instr, Opcode, Slot};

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
        lights: 0,
        stickers: None,
        paragraphs: Vec::new(),
        types: vec![CardType::Instant],
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        cost: Some(ManaCost {
            pips: [0, 0, 2, 0, 0, 0],
            generic: 1,
            ..ManaCost::default()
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

fn compile_ok(targets: Vec<Target>, effects: Vec<Effect>) -> Vec<Instr> {
    let body = Body {
        targets,
        effects,
        ..Default::default()
    };
    let c = routine::compile(&body, &Subtypes::default()).expect("routine compiles");
    let ops: Vec<Instr> = c
        .ops
        .iter()
        .map(|op| Instr::decode(*op).expect("valid op"))
        .collect();
    let scalar = c.regs & 0x0f;
    for (pc, instr) in ops.iter().enumerate() {
        let skip_a = matches!(
            instr.op,
            Opcode::ChooseObj | Opcode::ChooseHand | Opcode::ChooseObjs
        );
        for (idx, (slot, arg)) in instr.op.info().slots.iter().zip(instr.args).enumerate() {
            if (idx == 0 && skip_a) || matches!(slot, Slot::Set | Slot::Other) {
                continue;
            }
            if let Arg::Reg(r) = arg {
                assert!(
                    r < scalar,
                    "op {pc} ({:?}) uses r{r}, regs={scalar}",
                    instr.op
                );
            }
        }
    }
    ops
}

fn written_reg(instr: &Instr) -> Option<u8> {
    if matches!(
        instr.op,
        Opcode::ChooseObj | Opcode::ChooseHand | Opcode::ChooseObjs | Opcode::Search
    ) {
        return None;
    }
    instr
        .op
        .info()
        .slots
        .iter()
        .zip(instr.args)
        .find_map(|(s, a)| match (*s, a) {
            (Slot::Dst, Arg::Reg(r)) => Some(r),
            _ => None,
        })
}

fn assert_preserved(ops: &[Instr], reg: u8, start: usize, end: usize, what: &str) {
    assert!(start < end, "{what}: producer {start} not before {end}");
    for (pc, instr) in ops.iter().enumerate().take(end).skip(start + 1) {
        assert_ne!(
            written_reg(instr),
            Some(reg),
            "{what}: r{reg} clobbered at pc {pc} by {:?}",
            instr.op
        );
    }
}

fn find_reg(ops: &[Instr], pred: impl Fn(&Instr) -> bool, idx: usize) -> Option<(usize, u8)> {
    ops.iter().enumerate().find_map(|(pc, i)| match i.args[idx] {
        Arg::Reg(r) if pred(i) => Some((pc, r)),
        _ => None,
    })
}

fn zone_set(ty: CardType) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(ty),
            Filter::Controller(Relation::You),
        ]),
    }
}

fn you() -> PlayerSet {
    PlayerSet::One(PlayerRef::You)
}

fn opps() -> PlayerSet {
    PlayerSet::Opponents(PlayerRef::You)
}

fn count_of(ty: CardType) -> Value {
    Value::Count(Box::new(zone_set(ty)))
}

fn expr_val(e: Expr) -> Value {
    Value::Expr(Box::new(e))
}

fn most_creature(p: Prop) -> Value {
    expr_val(Expr::Most(p, zone_set(CardType::Creature)))
}

fn sum_power() -> Value {
    expr_val(Expr::Sum(Prop::Power, zone_set(CardType::Creature)))
}

fn creature_target() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
        players: Players::All,
    }
}

fn scratch_draw() -> Effect {
    Effect::Draw(you(), most_creature(Prop::Power))
}

fn plus_one_each(on: CardType, count: Value) -> Effect {
    Effect::AddCounters {
        on: zone_set(on),
        counter: Counter::PlusOne,
        count,
    }
}

fn token_1_1() -> Effect {
    Effect::CreateTokens(Box::new(CreateTokens {
        count: Value::Fixed(1),
        who: PlayerRef::You,
        face: TokenFace {
            types: vec![CardType::Creature],
            subtypes: vec!["Soldier".into()],
            pt: Some((1, 1)),
            ..TokenFace::default()
        },
    }))
}

/// A four-mode spell compiles once dead registers are released between modes.
#[test]
fn modal_spell_releases_registers_between_modes() {
    let modes = vec![
        (
            0,
            vec![
                Effect::Draw(you(), sum_power()),
                Effect::GainLife(you(), count_of(CardType::Creature)),
            ],
        ),
        (
            1,
            vec![
                plus_one_each(CardType::Creature, count_of(CardType::Artifact)),
                Effect::LoseLife(opps(), count_of(CardType::Creature)),
            ],
        ),
        (
            1,
            vec![
                Effect::GainLife(you(), most_creature(Prop::Toughness)),
                Effect::Draw(you(), count_of(CardType::Artifact)),
            ],
        ),
        (
            1,
            vec![plus_one_each(
                CardType::Artifact,
                most_creature(Prop::ManaValue),
            )],
        ),
    ];
    compile_ok(
        vec![creature_target()],
        vec![Effect::Modal(Box::new(Modal { modes }))],
    );
}

/// Sequential effects release dead scratch registers and record true peak `c.regs`.
#[test]
fn sequential_effects_release_dead_registers() {
    let opp_more = |then| Effect::If {
        cond: Cond::OpponentHasMore(Measure::Life),
        then,
        otherwise: Vec::new(),
    };
    compile_ok(
        vec![creature_target()],
        vec![
            opp_more(vec![Effect::GainLife(you(), count_of(CardType::Creature))]),
            opp_more(vec![token_1_1()]),
            plus_one_each(CardType::Creature, count_of(CardType::Artifact)),
            Effect::Draw(you(), sum_power()),
            Effect::LoseLife(opps(), count_of(CardType::Creature)),
        ],
    );
}

/// A set-scoped continuous effect releases its set-fill registers before `X_REGS`.
#[test]
fn continuous_set_loop_releases_before_x_pump() {
    let pump = Continuous {
        duration: Duration::EndOfTurn,
        changes: vec![Change::Pump {
            power: Amount::X,
            toughness: Amount::X,
        }],
        on: Recipient::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![
                Filter::Permanent,
                Filter::Type(CardType::Creature),
                Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(0)))),
            ]),
        }),
    };
    compile_ok(
        vec![creature_target(), creature_target()],
        vec![
            plus_one_each(CardType::Creature, count_of(CardType::Artifact)),
            Effect::LoseLife(opps(), count_of(CardType::Creature)),
            Effect::Continuous(pump),
        ],
    );
}

/// `t.copies` (target pre-move LKI copy, CR 608.2h) survives an intervening effect.
#[test]
fn target_copy_register_survives_intervening_effect() {
    let ops = compile_ok(
        vec![creature_target()],
        vec![
            Effect::Destroy(ObjSet::One(ObjRef::Target(0))),
            scratch_draw(),
            Effect::GainLife(you(), expr_val(Expr::Of(Prop::Power, ObjRef::Target(0)))),
        ],
    );
    let (start, r) = find_reg(&ops, |i| i.op == Opcode::Load && i.args[1] == Arg::Reg(0), 0)
        .expect("prologue LOAD copy of r0");
    let end = ops
        .iter()
        .enumerate()
        .find_map(|(pc, i)| (pc > start && i.op == Opcode::Get && i.args[1] == Arg::Reg(r)).then_some(pc))
        .expect("post-move GET reading copy");
    assert_preserved(&ops, r, start, end, "t.copies");
}

fn assert_gain_preserves(ops: &[Instr], producer_op: Opcode, what: &str) {
    let (end, r) = find_reg(ops, |i| i.op == Opcode::GainLife, 1).expect("GAIN_LIFE reg");
    let start = ops[..end]
        .iter()
        .position(|i| i.op == producer_op && i.args[0] == Arg::Reg(r))
        .expect("producer op");
    assert_preserved(ops, r, start, end, what);
}

/// `t.bound_values` (`Effect::BindValue`) survives an intervening effect.
#[test]
fn bound_value_register_survives_intervening_effect() {
    let ops = compile_ok(
        Vec::new(),
        vec![
            Effect::BindValue(0, count_of(CardType::Creature)),
            scratch_draw(),
            Effect::GainLife(you(), Value::Bound(0)),
        ],
    );
    assert_gain_preserves(&ops, Opcode::Count, "t.bound_values");
}

/// `t.this_way` captured property (`Sum(Toughness, Moved(0))`) survives an intervening effect.
#[test]
fn sacrificed_sum_register_survives_intervening_effect() {
    let ops = compile_ok(
        Vec::new(),
        vec![
            Effect::Sacrifice {
                players: you(),
                set: zone_set(CardType::Creature),
                one: true,
            },
            scratch_draw(),
            Effect::GainLife(you(), expr_val(Expr::Sum(Prop::Toughness, ObjSet::Moved(0)))),
        ],
    );
    assert_gain_preserves(&ops, Opcode::Get, "t.this_way.captured");
}

/// `t.this_way` drawn card (`DRAWN rN`) survives an intervening effect before `REVEAL`.
#[test]
fn drawn_card_register_survives_intervening_effect() {
    let ops = compile_ok(
        Vec::new(),
        vec![
            Effect::Draw(you(), Value::Fixed(1)),
            scratch_draw(),
            Effect::Reveal(ObjSet::Moved(0)),
        ],
    );
    let (start, r) = find_reg(&ops, |i| i.op == Opcode::Drawn, 0).expect("DRAWN");
    let end = ops
        .iter()
        .position(|i| i.op == Opcode::Reveal && i.args[0] == Arg::Reg(r))
        .expect("REVEAL");
    assert_preserved(&ops, r, start, end, "t.this_way.drawn");
}

/// `t.performed` (`Expr::Performed(0)`) survives an intervening effect.
#[test]
fn performed_amount_register_survives_intervening_effect() {
    let ops = compile_ok(
        Vec::new(),
        vec![
            Effect::LoseLife(you(), Value::Fixed(3)),
            scratch_draw(),
            Effect::GainLife(you(), expr_val(Expr::Performed(0))),
        ],
    );
    assert_gain_preserves(&ops, Opcode::Max, "t.performed");
}

/// `PAY_COST` result register survives an intervening effect before `Cond::Paid(0)`.
#[test]
fn pay_result_register_survives_intervening_effect() {
    let pay = Pay {
        cost: Cost {
            parts: vec![CostPart::Mana(ManaCost {
                generic: 2,
                ..ManaCost::default()
            })],
        },
    };
    let ops = compile_ok(
        Vec::new(),
        vec![
            Effect::Pay(Box::new(pay)),
            scratch_draw(),
            Effect::If {
                cond: Cond::Paid(0),
                then: vec![Effect::GainLife(you(), Value::Fixed(2))],
                otherwise: Vec::new(),
            },
        ],
    );
    let (start, r) = ops
        .iter()
        .enumerate()
        .rev()
        .find_map(|(pc, i)| match i.args[0] {
            Arg::Reg(r) if i.op == Opcode::PayCost => Some((pc, r)),
            _ => None,
        })
        .expect("PAY_COST");
    let end = ops
        .iter()
        .enumerate()
        .find_map(|(pc, i)| (pc > start && i.op == Opcode::Max && i.args[1] == Arg::Reg(r)).then_some(pc))
        .expect("Cond::Paid copy");
    assert_preserved(&ops, r, start, end, "PAY_COST result");
}

/// `t.done` survives the boundary from an effect into its following `Effect::Reflexive`.
#[test]
fn reflexive_done_register_survives_into_trigger() {
    let ops = compile_ok(
        Vec::new(),
        vec![
            Effect::Draw(you(), Value::Fixed(1)),
            Effect::Reflexive {
                after: 0,
                body: Box::new(Body {
                    effects: vec![Effect::GainLife(you(), Value::Fixed(2))],
                    ..Default::default()
                }),
            },
        ],
    );
    let reflex = ops.iter().position(|i| i.op == Opcode::Reflex).expect("REFLEX");
    let jump = ops[..reflex]
        .iter()
        .rposition(|i| i.op == Opcode::JumpIf)
        .expect("guard JUMP_IF");
    let Arg::Reg(r) = ops[jump].args[0] else {
        panic!("expected register in JUMP_IF");
    };
    let producer = ops[..jump]
        .iter()
        .rposition(|i| written_reg(i) == Some(r))
        .expect("done producer");
    assert_preserved(&ops, r, producer, jump, "t.done");
}

/// Releasing `t.token_dest` clears the cached destination so a later
/// `CreateTokens` does not clobber a register allocated to `BindValue`.
#[test]
fn token_dest_does_not_clobber_later_bound_value() {
    let ops = compile_ok(
        Vec::new(),
        vec![
            token_1_1(),
            Effect::BindValue(0, count_of(CardType::Creature)),
            token_1_1(),
            Effect::GainLife(you(), Value::Bound(0)),
        ],
    );
    assert_gain_preserves(&ops, Opcode::Count, "bound value past CreateTokens");
}

/// `t.found_live` survives an intervening effect between `Search` and `Put`,
/// and still refuses a second `Search` before `Put`.
#[test]
fn found_live_survives_intervening_effect() {
    let search = || {
        Effect::Library(Box::new(Library::Search {
            searcher: PlayerRef::You,
            owner: PlayerRef::You,
            filter: Filter::Type(CardType::Land),
            max: 1,
            exact: false,
            into: 0,
        }))
    };
    let put = Effect::Library(Box::new(Library::Put {
        from: Chosen::Selected(0),
        to: Dest::Zone(Destination::Hand),
        tapped: false,
        controller: PlayerRef::You,
    }));
    compile_ok(Vec::new(), vec![search(), scratch_draw(), put.clone()]);
    let two = Body {
        effects: vec![search(), scratch_draw(), search(), put],
        ..Default::default()
    };
    assert_eq!(
        routine::compile(&two, &Subtypes::default()).unwrap_err(),
        "engine:two searches"
    );
}

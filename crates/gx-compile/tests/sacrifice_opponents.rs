//! Compiling `Effect::Sacrifice` with `PlayerSet::Opponents(PlayerRef::You)`
//! and `one: true` (CR 701.21a, 101.4, 102.3): compiles to the APNAP `CHOOSE_OBJ`
//! form (`LOAD rK, #255; CHOOSE_OBJ r0, #<f>, rK; MOVE_SET s0, #3, #2`) with
//! `Filter::Controller(Relation::Opponent)` conjoined into the filter constant.

gx_alloc::install!();

use gx_compile::filter::{self, Site, Subtypes};
use gx_compile::routine::{self, assemble_text};
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_prog::filter::{self as pf, Candidate, FilterCx, sig};
use gx_prog::op::{Arg, Instr, Opcode};

/// CR 701.21a, 101.4, 102.3: "Each opponent sacrifices a creature" compiles
/// to APNAP `CHOOSE_OBJ` with a filter matching creatures controlled by an
/// opponent of the spell's controller.
#[test]
fn each_opponent_sacrifices_one_compiles_with_opponent_controller_filter() {
    let st = Subtypes::default();
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::Opponents(PlayerRef::You),
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::Type(CardType::Creature),
            },
            one: true,
        }],
        ..Default::default()
    };
    let compiled = routine::compile(&body, &st).expect("opponents sacrifice compiles");
    let want_ops = assemble_text("LOAD r0, #255\nCHOOSE_OBJ r0, #0, r0\nMOVE_SET s0, #3, #2\nRET")
        .expect("expected text assembles");
    assert_eq!(
        format!("{:?}", compiled.ops),
        format!("{want_ops:?}"),
        "ops match APNAP choose + move_set"
    );
    assert_eq!(compiled.regs >> 4, 1, "one set register");

    let ops: Vec<Instr> = compiled
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("valid op"))
        .collect();
    let choose = ops
        .iter()
        .find(|i| i.op == Opcode::ChooseObj)
        .expect("routine contains CHOOSE_OBJ");
    let Arg::Imm(at) = choose.args[1] else {
        panic!("expected filter immediate in CHOOSE_OBJ, got {choose:?}");
    };
    let got = pf::Filter::decode(&compiled.words[usize::from(at) - compiled.adds.len()..])
        .expect("CHOOSE_OBJ filter decodes")
        .with_reads();
    let want = filter::compile(
        &Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::Opponent),
        ]),
        Site::Other,
        &st,
    )
    .expect("expected filter compiles");
    assert_eq!(
        got, want,
        "filter decodes to creature AND opponent controls"
    );

    // Check against four seats: caster (seat 0) fails, seats 1..=3 pass.
    let cx = FilterCx {
        controller: 0,
        source: 0,
        attached: 0,
        source_card: 0,
        ..FilterCx::default()
    };
    let creature_of = |seat: u32| Candidate {
        sig: (1u128 << (sig::TYPES + filter::type_bit(CardType::Creature)))
            | (1u128 << (sig::CTL + seat)),
        ..Candidate::default()
    };
    let passing: Vec<u32> = (0..4)
        .filter(|&s| pf::test(&got, &creature_of(s), &cx))
        .collect();
    assert_eq!(passing, [1, 2, 3]);
}

/// Flattening when the input filter is already `Filter::AllOf`.
#[test]
fn each_opponent_sacrifices_one_flattens_all_of_filter() {
    let st = Subtypes::default();
    let body = Body {
        targets: Vec::new(),
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::Opponents(PlayerRef::You),
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::AllOf(vec![Filter::Permanent, Filter::Type(CardType::Creature)]),
            },
            one: true,
        }],
        ..Default::default()
    };
    let compiled = routine::compile(&body, &st).expect("AllOf opponents sacrifice compiles");
    let got = pf::Filter::decode(&compiled.words)
        .expect("filter decodes")
        .with_reads();
    let want = filter::compile(
        &Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::Opponent),
        ]),
        Site::Other,
        &st,
    )
    .expect("expected filter compiles");
    assert_eq!(got, want);
}

/// `Opponents` of another player (`Target(0)`) and `one: false` with
/// `Opponents(You)` stay refused `engine:sacrifice players`.
#[test]
fn opponents_of_other_player_and_all_opponents_stay_refused() {
    let st = Subtypes::default();

    let target_opponents = Body {
        targets: vec![Target {
            kind: TargetKind::Player,
            filter: Filter::Any,
            players: Players::All,
        }],
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::Opponents(PlayerRef::Target(0)),
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::Type(CardType::Creature),
            },
            one: true,
        }],
        ..Default::default()
    };
    assert_eq!(
        routine::compile(&target_opponents, &st).err().as_deref(),
        Some("engine:sacrifice players")
    );

    let all_opponents = Body {
        targets: Vec::new(),
        effects: vec![Effect::Sacrifice {
            players: PlayerSet::Opponents(PlayerRef::You),
            set: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: Filter::Type(CardType::Creature),
            },
            one: false,
        }],
        ..Default::default()
    };
    assert_eq!(
        routine::compile(&all_opponents, &st).err().as_deref(),
        Some("engine:sacrifice players")
    );
}

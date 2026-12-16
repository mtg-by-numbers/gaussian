//! The M1T-15 compiles: `Effect::SacrificeAny` (CR 701.21a, 608.2d: the
//! controller chooses any number of their permanents as it resolves, all
//! sacrificed at once, and a later count reads those sacrificed, CR 608.2c)
//! and the tap of the object the source is or was last attached to
//! (`Effect::Tap(One(AttachedToSourceLki))`, CR 608.2h, 303.4).
//!
//! The bodies are invented IR: no card text.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{self, Compiled};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::Value;
use gx_prog::op::{Instr, Opcode};

fn battlefield(filter: Filter) -> ObjSet {
    ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter,
    }
}

/// "Sacrifice any number of other permanents."
fn any(players: PlayerSet) -> Effect {
    Effect::SacrificeAny {
        players,
        set: battlefield(Filter::AllOf(vec![
            Filter::Permanent,
            Filter::Not(Box::new(Filter::SameObject(ObjRef::Source))),
        ])),
    }
}

/// "Draw that many cards."
fn draw_that_many() -> Effect {
    Effect::Draw(
        PlayerSet::One(PlayerRef::You),
        Value::Count(Box::new(ObjSet::Moved(0))),
    )
}

fn compile(effects: Vec<Effect>) -> Result<Compiled, String> {
    routine::compile(
        &Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
        &Subtypes::default(),
    )
}

fn ops(c: &Compiled) -> Vec<Opcode> {
    c.ops
        .iter()
        .map(|o| Instr::decode(*o).expect("a compiled op decodes").op)
        .collect()
}

fn index(ops: &[Opcode], op: Opcode) -> usize {
    ops.iter()
        .position(|o| *o == op)
        .unwrap_or_else(|| panic!("{op:?} missing from {ops:?}"))
}

/// CR 701.21a, 608.2d: one pick list of the permanents (never a yes or no per
/// permanent), the picks sacrificed by one move; "that many" counts the set the
/// move left (CR 608.2c), after the move.
#[test]
fn any_number_is_one_pick_list_then_sacrificed_at_once() {
    let c = compile(vec![any(PlayerSet::One(PlayerRef::You)), draw_that_many()])
        .expect("a sacrifice of any number then a draw of that many compiles");
    let o = ops(&c);
    let (pick, mv, count, draw) = (
        index(&o, Opcode::ChooseObjs),
        index(&o, Opcode::MoveSet),
        index(&o, Opcode::CountSet),
        index(&o, Opcode::Draw),
    );
    assert!(pick < mv && mv < count && count < draw, "{o:?}");
    assert_eq!(o.iter().filter(|&&x| x == Opcode::MoveSet).count(), 1);
    assert!(!o.contains(&Opcode::ChooseMay), "{o:?}");
    assert!(!o.contains(&Opcode::ForEachObj), "{o:?}");
    assert!(!o.contains(&Opcode::BatchOpen), "{o:?}");
}

/// The routine is the one the scenario
/// `a-real-sacrifice-of-any-number-is-one-pick-list` runs: a count word of up
/// to 255 picks over the controller's other permanents (CR 701.21a: a player
/// sacrifices only a permanent they control).
#[test]
fn the_pick_list_is_any_count_of_the_controllers_permanents() {
    let c = compile(vec![any(PlayerSet::One(PlayerRef::You)), draw_that_many()]).expect("compiles");
    let mut text = String::new();
    gx_prog::op::disassemble(&c.ops, &mut text).expect("disassembles");
    let want = "ADD r0, ctx.controller, k12\nCHOOSE_OBJS r1, #0, r0\n\
MOVE_SET #0, #3, #2\nCOUNT_SET r0, #0, #0\nDRAW ctx.controller, r0\nRET\nRET\n";
    assert_eq!(text, want);
}

/// Any chooser but the ability's controller, or a set that is not a
/// battlefield zone set, refuses by name.
#[test]
fn another_chooser_or_set_refuses_by_name() {
    for players in [
        PlayerSet::All,
        PlayerSet::Opponents(PlayerRef::You),
        PlayerSet::One(PlayerRef::Target(0)),
    ] {
        assert_eq!(
            compile(vec![any(players)]).expect_err("refuses"),
            "engine:sacrifice any players"
        );
    }
    let e = Effect::SacrificeAny {
        players: PlayerSet::One(PlayerRef::You),
        set: ObjSet::One(ObjRef::Source),
    };
    assert_eq!(
        compile(vec![e]).expect_err("refuses"),
        "engine:sacrifice any set"
    );
    let hand = Effect::SacrificeAny {
        players: PlayerSet::One(PlayerRef::You),
        set: ObjSet::Zone {
            zone: Zone::Hand,
            players: None,
            filter: Filter::Type(CardType::Land),
        },
    };
    assert_eq!(
        compile(vec![hand]).expect_err("refuses"),
        "engine:sacrifice any set"
    );
}

/// CR 608.2h, 303.4: the tap reads the source's attached object (its last
/// known one once the source left) and taps it; the read comes first.
#[test]
fn tap_of_the_last_known_host_reads_it_then_taps() {
    let c = compile(vec![Effect::Tap(ObjSet::One(ObjRef::AttachedToSourceLki))])
        .expect("a tap of the last-known host compiles");
    let o = ops(&c);
    assert!(index(&o, Opcode::Get) < index(&o, Opcode::Tap), "{o:?}");
}

/// Every other use of the reference reads the host first too (CR 608.2h,
/// 303.4): an untap, a destroy, a regeneration shield.
#[test]
fn every_other_use_of_the_last_known_host_reads_it_first() {
    let host = ObjSet::One(ObjRef::AttachedToSourceLki);
    for e in [
        Effect::Untap(host.clone()),
        Effect::Destroy(host.clone()),
        Effect::Regenerate(host),
    ] {
        let c = compile(vec![e.clone()]).unwrap_or_else(|w| panic!("{e:?}: {w}"));
        let o = ops(&c);
        assert_eq!(index(&o, Opcode::Get), 0, "{e:?}: {o:?}");
    }
}

/// CR 701.26b, 608.2d: "untap up to N lands" restricts its `CHOOSE_OBJS`
/// candidate filter to tapped permanents so untapped lands are never offered
/// and zero tapped lands resolve without posing a choice.
#[test]
fn untap_chosen_up_to_requires_tapped_permanents() {
    use gx_ir::filter::ChosenUpTo;
    let plain = Effect::Untap(ObjSet::ChosenUpTo(Box::new(ChosenUpTo {
        player: PlayerRef::You,
        set: battlefield(Filter::Type(CardType::Land)),
        n: 2,
    })));
    let already = Effect::Untap(ObjSet::ChosenUpTo(Box::new(ChosenUpTo {
        player: PlayerRef::You,
        set: battlefield(Filter::AllOf(vec![
            Filter::Type(CardType::Land),
            Filter::Tapped,
        ])),
        n: 2,
    })));
    let c_plain = compile(vec![plain]).expect("untap up to lands compiles");
    let c_already = compile(vec![already]).expect("untap up to tapped lands compiles");
    assert_eq!(
        c_plain.words, c_already.words,
        "Filter::Tapped conjoined once onto the CHOOSE_OBJS filter"
    );
    let f = gx_prog::filter::Filter::decode(&c_plain.words).expect("filter decodes");
    let tapped_bit = 1u128 << gx_prog::filter::sig::STATUS;
    assert_ne!(f.clauses[0].mask & tapped_bit, 0, "tapped bit tested");
    assert_ne!(f.clauses[0].want & tapped_bit, 0, "tapped bit required");
}

/// CR 608.2c, 701.26a: a tap of a zone set that a later count reads fills a set
/// register with each permanent as it taps it, one add before each tap.
#[test]
fn a_tap_of_a_zone_set_a_count_reads_leaves_the_taps_in_a_set() {
    let c = compile(vec![
        Effect::Tap(battlefield(Filter::Permanent)),
        Effect::GainLife(
            PlayerSet::One(PlayerRef::You),
            Value::Count(Box::new(ObjSet::Moved(0))),
        ),
    ])
    .expect("a tap and the count of its taps compile");
    let o = ops(&c);
    assert!(index(&o, Opcode::SetAdd) < index(&o, Opcode::Tap), "{o:?}");
}

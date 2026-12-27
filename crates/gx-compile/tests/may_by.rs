//! "[Another player] may do X" (CR 608.2d, 608.2h, 800.4a): `Effect::MayBy`
//! poses `CHOOSE_MAY` to the named player's seat, never the controller's.
//! Invented effects only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::effect::{Body, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::players::{ForEach, Seats};
use gx_ir::value::Value;

fn gain() -> Effect {
    Effect::GainLife(PlayerSet::One(PlayerRef::You), Value::Fixed(2))
}

fn creature_target() -> Target {
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::Type(CardType::Creature),
        players: Players::All,
    }
}

fn compile(targets: Vec<Target>, effects: Vec<Effect>) -> Result<routine::Compiled, String> {
    let b = Body {
        targets,
        effects,
        ..Body::default()
    };
    routine::compile(&b, &Subtypes::default())
}

fn asm(c: &routine::Compiled) -> String {
    let mut s = String::new();
    gx_prog::op::disassemble(&c.ops, &mut s).unwrap();
    s
}

fn search(who: PlayerRef) -> Effect {
    Effect::Library(Box::new(Library::Search {
        searcher: who,
        owner: who,
        filter: Filter::Type(CardType::Land),
        max: 1,
        exact: false,
        into: 0,
    }))
}

fn put(who: PlayerRef) -> Effect {
    Effect::Library(Box::new(Library::Put {
        from: Chosen::Selected(0),
        to: Dest::Zone(Destination::Hand),
        tapped: false,
        controller: who,
    }))
}

/// The decider is a target player: the question goes to that seat.
#[test]
fn a_target_player_decides() {
    let t = Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::All,
    };
    let c = compile(vec![t], vec![Effect::MayBy(PlayerRef::Target(0), vec![gain()])]).unwrap();
    let asked = asm(&c);
    assert!(asked.contains("CHOOSE_MAY r1, r0"), "{asked}");
    assert!(!asked.contains("CHOOSE_MAY r1, ctx.controller"), "{asked}");
}

/// CR 608.2h: the controller of a target is read from the target's copy.
#[test]
fn a_targets_controller_decides() {
    let who = PlayerRef::ControllerOf(ObjRef::Target(0));
    let c = compile(
        vec![creature_target()],
        vec![
            Effect::Move(ObjSet::One(ObjRef::Target(0)), Destination::Exile),
            Effect::MayBy(who, vec![gain()]),
        ],
    )
    .unwrap();
    // The copy made before the exile (`r1`) names the controller, then the
    // decision is posed to that seat (`r2`), not to the caster.
    let want = "LOAD r1, r0\nEXILE r0\nGET r2, r1, #4\nCHOOSE_MAY r3, r2\nJUMP_IF_NOT r3, #6\nGAIN_LIFE ctx.controller, #2\nRET\nRET\n";
    assert_eq!(asm(&c), want);
}

/// The player the event names decides.
#[test]
fn the_event_player_decides() {
    let c = compile(vec![], vec![Effect::MayBy(PlayerRef::EventSubject, vec![gain()])]);
    // Outside a trigger the event is not there: a refusal by name.
    assert_eq!(c.unwrap_err(), "engine:event subject outside a trigger");
}

/// The same player decides and searches their own library.
#[test]
fn the_decider_searches_their_own_library() {
    let who = PlayerRef::Target(0);
    let t = Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::All,
    };
    let c = compile(
        vec![t],
        vec![Effect::MayBy(who, vec![search(who), put(who)])],
    )
    .unwrap();
    let asked = asm(&c);
    assert!(asked.contains("CHOOSE_MAY r1, r0"), "{asked}");
    assert!(asked.contains(", r0\n"), "{asked}");
}

/// A search of another player's library by anyone but the controller keeps its refusal.
#[test]
fn a_search_of_another_library_refuses() {
    let e = Effect::Library(Box::new(Library::Search {
        searcher: PlayerRef::Target(0),
        owner: PlayerRef::ActivePlayer,
        filter: Filter::Any,
        max: 1,
        exact: false,
        into: 0,
    }));
    assert_eq!(
        compile(vec![], vec![e]).unwrap_err(),
        "engine:search another library"
    );
}

/// The controller searches another player's library (CR 701.23a): a header word says so, and a
/// register keeps whose it is.
#[test]
fn the_controller_searches_another_library() {
    let e = Effect::Library(Box::new(Library::Search {
        searcher: PlayerRef::You,
        owner: PlayerRef::ActivePlayer,
        filter: Filter::Any,
        max: 1,
        exact: false,
        into: 0,
    }));
    let c = compile(vec![], vec![e]).unwrap();
    let asked = asm(&c);
    assert!(asked.starts_with("ADD r0, ctx.active, #0\n"), "{asked}");
    assert!(asked.contains(", r0\n"), "{asked}");
    assert_eq!(c.words.first(), Some(&0x1_00FF));
}

/// A pick of one object by the decider is never a yes or no, then a pick.
#[test]
fn a_pick_by_the_decider_refuses() {
    let who = PlayerRef::Target(0);
    let t = Target {
        kind: TargetKind::Player,
        filter: Filter::Any,
        players: Players::All,
    };
    let sac = Effect::Sacrifice {
        players: PlayerSet::One(who),
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Any,
        },
        one: true,
    };
    assert_eq!(
        compile(vec![t], vec![Effect::MayBy(who, vec![sac])]).unwrap_err(),
        "compile:optional pick by another player"
    );
}

/// A body that opens a batch may not suspend: the loop refuses by name.
#[test]
fn a_batch_refuses_the_decision() {
    let fe = ForEach {
        seats: Seats::All,
        binding: 0,
        body: vec![
            Effect::MayBy(PlayerRef::Bound(0), vec![gain()]),
            Effect::Move(ObjSet::One(ObjRef::Source), Destination::Exile),
        ],
    };
    assert_eq!(
        compile(vec![], vec![Effect::ForEachPlayer(Box::new(fe))]).unwrap_err(),
        "compile:optional decider in a batch"
    );
}

/// "For each player ... may": each bound player is asked, one after another.
#[test]
fn each_bound_player_is_asked() {
    let fe = ForEach {
        seats: Seats::All,
        binding: 0,
        body: vec![Effect::MayBy(PlayerRef::Bound(0), vec![gain()])],
    };
    let c = compile(vec![], vec![Effect::ForEachPlayer(Box::new(fe))]).unwrap();
    let asked = asm(&c);
    assert!(asked.contains("CHOOSE_MAY"), "{asked}");
    assert!(!asked.contains("ctx.controller\nJUMP_IF_NOT"), "{asked}");
}

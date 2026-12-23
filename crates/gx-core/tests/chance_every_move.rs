//! A card that "would be put into a graveyard from anywhere: shuffle it into its
//! owner's library instead" (CR 614.6, 701.24a), moved by every op that can put
//! a card into a graveyard, on a game with a tape and no seed: the shuffle is
//! drawn from the chance source the op was given, never from the store's header
//! generator (which a taped game does not have; `ExecError::Unseeded`). A case
//! that fails names its op. Ops that can never put a card into a graveyard are
//! listed in `NEVER` with the reason. `SURVEIL` stages its graveyard move and
//! returns to the run loop, which flushes with the source; manifest dread, which
//! flushed its own graveyard move without it, needs a choice and is the scenario
//! `a-manifest-dread-that-mills-a-card-that-shuffles-itself-away`.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types};
use gx_compile::replace as c;
use gx_core::exec::{Context, Done, Exec, ExecError, Routine, Work};
use gx_ir::ability::{Ability, Repl};
use gx_ir::card::Card;
use gx_ir::filter::CardType;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::assemble;
use gx_state::event::{Event, EventKind as K, Purpose, SourceFlag, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::repl_index::ReplDef;

type St = n4::Store;
type Dv = n4::Derived;

/// The one card with the replacement.
const SHUFFLER: u16 = 4;

/// Ops that never put a card into a graveyard, and why (each is a `flush`
/// that does not take the chance source).
const NEVER: &[(&str, &str)] = &[
    ("turns", "ends turns and combat, drops pending triggers, exiles the stack: no graveyard move"),
    ("status", "phasing, designations, exert; the ring emblem is created in the command zone"),
    ("faces", "copies, face changes, tokens created onto the battlefield"),
    ("seat_ops", "draw moves library to hand; counters and mana move no card"),
    ("token_ops", "manifest puts one card onto the battlefield; dread's graveyard step is the scenario"),
    ("library/scry", "the look is only a flush of `LookAt`; surveil's graveyard move is tested"),
    ("sets/random", "puts members on a library's bottom in random order: the destination is a library"),
    ("follow", "holds an open batch for `until` delays; its rows are a trigger's own, ended by `flush_held`"),
];

struct Cards {
    shuffle: [ReplDef; 1],
}

fn def() -> ReplDef {
    let card = Card {
        types: vec![CardType::Creature],
        abilities: vec![Ability::Replacement(Repl::SelfToLibraryShuffled {
            reveal: true,
        })],
        ..Card::default()
    };
    let row = layout::compile(&card, &Subtypes::default()).expect("the card compiles");
    let [d] = row.repl.as_slice() else {
        panic!("one definition")
    };
    assert_eq!(d.kind, c::kind::ZONE_MOVE);
    ReplDef {
        kind: K::ZoneMove,
        zq: d.zq,
        qualifier: d.qualifier,
        class: d.class,
        flags: d.flags,
        routine: d.routine,
        affected: d.affected,
        source: d.source,
    }
}

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: if card == SHUFFLER { types::CREATURE } else { 0 },
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _part: u8) -> Option<Part> {
        None
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _face: u8) -> &[ReplDef] {
        if card == SHUFFLER { &self.shuffle } else { &[] }
    }
}

/// Counts the `Shuffle` rows.
struct Log(u32);

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        self.0 += u32::from(ev.event_kind() == Some(K::Shuffle));
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

/// A tape: every shuffle is the identity, every pick the first.
struct Tape;

impl ChanceSource for Tape {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _purpose: Purpose, _bound: u32) -> Result<u32, ChanceError> {
        Ok(0)
    }
    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        for (i, o) in order.iter_mut().enumerate() {
            *o = i as u16;
        }
        Ok(())
    }
}

struct Game {
    prog: Cards,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    next: u16,
    log: Log,
}

impl Game {
    /// Two seats, a library of three cards each, and no generator seed.
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        for s in 0..2 {
            g.seats[s].life = 20;
        }
        let mut t = Self {
            prog: Cards { shuffle: [def()] },
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            next: 0,
            log: Log(0),
        };
        for s in 0..2u8 {
            for _ in 0..3 {
                t.card(s, zone::library(usize::from(s)), 7);
            }
        }
        t
    }

    fn card(&mut self, owner: u8, to: u8, card: u16) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Log(0), &ev, &[]).unwrap()
    }

    /// The shuffler in zone `to` of seat 0.
    fn shuffler(&mut self, to: u8) -> ObjRef {
        self.card(0, to, SHUFFLER)
    }

    fn run(&mut self, text: &str, regs: &[u32]) -> Result<Done, ExecError> {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[1, 40],
        };
        let mut staged = [Event::ZERO; 64];
        let mut payload = [0u16; 128];
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&self.prog, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        ex.run::<Full, dyn FullLog, St, Tape>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Tape,
            &routine,
            1000,
        )
    }

    fn count(&self, z: u8) -> usize {
        self.g.zone_slots(z).len()
    }

    /// Whether any card of seat 0's library is the shuffler.
    fn shuffler_in_library(&self) -> bool {
        self.g
            .zone_slots(zone::library(0))
            .iter()
            .any(|&s| self.g.slots[usize::from(s)].card == SHUFFLER)
    }
}

/// One case: where the shuffler starts, the program, its registers (the
/// shuffler's reference is `r0` when `obj`), and the zone it must not end in.
struct Case {
    op: &'static str,
    from: fn() -> u8,
    text: &'static str,
    obj: bool,
}

const LIB: fn() -> u8 = || zone::library(0);
const BF: fn() -> u8 = || zone::battlefield(n4::N);
const HAND: fn() -> u8 = || zone::hand(0);

const CASES: &[Case] = &[
    Case { op: "DESTROY", from: BF, text: "DESTROY r0\nRET", obj: true },
    Case { op: "DESTROY_NO_REGEN", from: BF, text: "DESTROY_NO_REGEN r0\nRET", obj: true },
    Case { op: "SACRIFICE", from: BF, text: "SACRIFICE r0\nRET", obj: true },
    Case { op: "DISCARD object", from: HAND, text: "DISCARD r0, #0, #0\nRET", obj: true },
    Case { op: "MOVE", from: HAND, text: "MOVE r0, #3, #0\nRET", obj: true },
    Case { op: "MILL", from: LIB, text: "MILL ctx.controller, #1\nRET", obj: false },
];

/// CR 614.6, 701.24a: every op that can put a card into a graveyard leaves
/// the shuffler in its owner's library, shuffled by the tape.
#[test]
fn every_moving_op_draws_the_shuffle_from_its_chance_source() {
    let mut failed = Vec::new();
    for case in CASES {
        let mut t = Game::new();
        let from = (case.from)();
        let o = if from == LIB() {
            // On top of the library, where `MILL` takes it.
            let ev = Event::zone_move(0, u32::from(t.next), pack_dest(from, Pos::Top), Cause::Create)
                .with_b(u32::from(SHUFFLER));
            t.next += 1;
            emit::<Full, dyn FullLog, St>(&mut t.g, &mut t.d, &mut Log(0), &ev, &[]).unwrap()
        } else {
            t.shuffler(from)
        };
        let regs = if case.obj { [o.to_u32()] } else { [0] };
        let r = t.run(case.text, &regs);
        let ok = r.is_ok()
            && t.count(zone::graveyard(0)) == 0
            && t.shuffler_in_library()
            && t.log.0 > 0;
        if !ok {
            failed.push(format!("{}: {r:?}", case.op));
        }
    }
    assert!(failed.is_empty(), "ops that fail: {failed:#?}");
}

#[test]
fn ops_that_never_reach_a_graveyard_are_named() {
    assert!(NEVER.iter().all(|(_, why)| !why.is_empty()));
}

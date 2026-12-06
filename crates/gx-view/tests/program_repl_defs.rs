//! A program-served replacement definition (CR 614.1, 615.1; 07 "Data"): the
//! index lists an entry for a permanent whose card the program serves
//! definitions for, and none once the permanent leaves the battlefield or
//! loses all its abilities in layer 6 (CR 613.1f). The stub table is not
//! consulted for a real card id, and a program that serves none
//! (`Program::has_repl_defs` false) lists none either.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_state::event::{Event, emit};
use gx_state::journal::NoJournal;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars;
use gx_view::repl_index::{self, ReplDef, class, filter, flags, qual, routine};
use std::sync::{Mutex, MutexGuard};

/// Card 1 carries the program's prevention definition; card 2 removes every
/// creature's abilities (layer 6); card 3 has neither.
const WALL: u16 = 1;
const REMOVER: u16 = 2;
const PLAIN: u16 = 3;

/// "Prevent all combat damage that would be dealt to this" (CR 615.1).
const PREVENT: ReplDef = ReplDef {
    kind: gx_state::event::EventKind::DamageDealt,
    zq: 0,
    qualifier: qual::ANY,
    class: class::OTHER,
    flags: flags::PREVENTION,
    routine: routine::code(routine::PREVENT, routine::ALL),
    affected: filter::SELF,
    source: filter::ANY,
};

/// The definitions each card serves.
const DEFS: [ReplDef; 1] = [PREVENT];

/// The remover's static: one layer-6 part over every creature.
const REMOVER_STATIC: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: 0,
}];

const ALL_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

/// The program: every card is a 3/3 creature; card 1 serves a replacement
/// definition, card 2 removes abilities.
struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 3,
            toughness: 3,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == REMOVER {
            &REMOVER_STATIC
        } else {
            &[]
        }
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine, part).eq(&(2, 0)).then_some(Part {
            ext: 0,
            layer: layer::L6,
            op: Op::RemoveAll,
            arg: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: ALL_CREATURES,
        })
    }
    fn has_repl_defs(&self) -> bool {
        true
    }
    fn repl_defs(&self, card: u16, _face: u8) -> &[ReplDef] {
        if card == WALL { &DEFS } else { &[] }
    }
}

/// The same program with its definitions hidden behind the flag: a program
/// that serves none lists none, whatever `repl_defs` would answer.
struct ProgOff;

impl Program for ProgOff {
    fn face(&self, card: u16, face: u8) -> Face {
        Prog.face(card, face)
    }
    fn repl_defs(&self, _card: u16, _face: u8) -> &[ReplDef] {
        &DEFS
    }
}

macro_rules! suite {
    ($m:ident) => {
        mod $m {
            use super::*;
            use gx_state::scratch::$m::Scratch;
            use gx_state::store::$m as lay;

            type St = lay::Store;
            type Dv = lay::Derived;
            const N: usize = lay::N;

            static SCRATCH: Mutex<Scratch> = Mutex::new(Scratch::ZERO);
            fn sc() -> MutexGuard<'static, Scratch> {
                SCRATCH.lock().unwrap_or_else(|e| e.into_inner())
            }

            /// A game with no cards, in a format with no commander.
            fn game() -> (Box<St>, Box<Dv>) {
                let mut g = Box::new(St::EMPTY);
                g.set_rng(&gx_state::rng::Xoshiro256::from_seed(7));
                (g, Box::new(Dv::ZERO))
            }

            /// Creates `card` for seat 0 in zone `to` at `slot`, and reads it.
            fn create(g: &mut St, d: &mut Dv, slot: u32, card: u16, to: u8) -> u32 {
                let ev = Event::zone_move(0, slot, pack_dest(to, Pos::Bottom), Cause::Create)
                    .with_b(u32::from(card));
                emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("emit");
                g.obj(slot as u16).expect("the created object").to_u32()
            }

            /// Entries the pulled index holds.
            fn entries<P: Program>(g: &St, d: &mut Dv, prog: &P) -> usize {
                chars::pull(&*g, d, prog, &mut *sc()).expect("chars");
                let n = {
                    let idx = repl_index::pull(&*g, d, prog, &mut *sc()).expect("repl_index");
                    repl_index::count(&idx.live()) as usize
                };
                assert!(
                    repl_index::numbering_in_order(&*g, &*d, prog),
                    "entry numbering (D17)"
                );
                n
            }

            /// The definition of the single entry the index holds.
            fn entry<P: Program>(
                g: &St,
                d: &mut Dv,
                prog: &P,
            ) -> gx_state::store::d07_replacement::ReplEntry {
                let idx = repl_index::pull(&*g, d, prog, &mut *sc()).expect("repl_index");
                idx.entry(repl_index::first(&idx.live()).expect("one entry"))
            }

            /// CR 614.1: a permanent whose card the program serves a definition
            /// for is a source, and the entry is that definition's.
            #[test]
            fn a_program_served_definition_appears_with_its_permanent() {
                let (mut g, mut d) = game();
                let armed = gx_alloc::check::arm();
                let wall = create(&mut g, &mut d, 0, WALL, zone::battlefield(N));
                assert_eq!(entries(&*g, &mut *d, &Prog), 1);
                let e = entry(&*g, &mut *d, &Prog);
                assert_eq!(e.routine, PREVENT.routine);
                assert_eq!(e.affected_filter, filter::SELF);
                assert_eq!(e.source, wall, "the permanent's ObjRef");
                assert_eq!(armed.disarm(), 0, "the pulls allocated");
            }

            /// CR 614.4: a permanent that left is no source, so its entry goes.
            #[test]
            fn a_departed_permanent_lists_none() {
                let (mut g, mut d) = game();
                let wall = create(&mut g, &mut d, 0, WALL, zone::battlefield(N));
                assert_eq!(entries(&*g, &mut d, &Prog), 1);
                let ev = Event::zone_move(
                    0,
                    wall,
                    pack_dest(zone::graveyard(N), Pos::Top),
                    Cause::Destroy,
                );
                emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).expect("emit");
                assert_eq!(entries(&*g, &mut d, &Prog), 0);
            }

            /// CR 613.1f: a permanent that lost all its abilities in layer 6
            /// lists none (the `chars` flag the refresh reads).
            #[test]
            fn a_permanent_that_lost_its_abilities_lists_none() {
                let (mut g, mut d) = game();
                create(&mut g, &mut d, 0, WALL, zone::battlefield(N));
                create(&mut g, &mut d, 1, REMOVER, zone::battlefield(N));
                assert_eq!(entries(&*g, &mut d, &Prog), 0);
            }

            /// A card the program serves nothing for lists none, and neither
            /// does any card of a program that serves none at all: the flag
            /// gates the read, so a program with no such card pays it once.
            #[test]
            fn a_card_with_no_definition_lists_none() {
                let (mut g, mut d) = game();
                create(&mut g, &mut d, 0, PLAIN, zone::battlefield(N));
                assert_eq!(entries(&*g, &mut d, &Prog), 0);
                create(&mut g, &mut d, 1, WALL, zone::battlefield(N));
                assert_eq!(entries(&*g, &mut d, &ProgOff), 0);
            }
        }
    };
}

suite!(n4);
suite!(n8);

//! A later target's filter that asks for "the same name as" an earlier target
//! (`atom::SHARES_NAME`, CR 201.2a, 115.3, 601.2c) reads the names of the
//! targets the castability search holds, filled with the targets themselves.
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, SORCERY};
use gx_core::control::{Ctx, Env, StoreRng, cast};
use gx_core::exec::zone_code;
use gx_prog::filter::{Atom, Filter, atom, cmp};
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::Full;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const IN_PLAY: u8 = 1 << zone_code::BATTLEFIELD;

struct Prog {
    targets: &'static [Target],
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            1 => Face { types: CREATURE, name: 7, power: 2, toughness: 2, ..Face::default() },
            2 => Face { types: ARTIFACT, name: 9, ..Face::default() },
            4 => Face { types: ARTIFACT, name: 7, ..Face::default() },
            _ => Face { types: SORCERY, name: 11, ..Face::default() },
        }
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn features(&self) -> Features { Features::NONE }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == 3).then_some(Spell { routine: 51, targets: self.targets, timing: Timing::Instant, ..Spell::EMPTY })
    }
}

fn place(g: &mut St, d: &mut Dv, slot: u16, card: u16, to: u8, batch: u16) -> ObjRef {
    let ev = Event::zone_move(batch, u32::from(slot), pack_dest(to, Pos::Top), Cause::Create).with_b(u32::from(card));
    emit::<J, (), _>(g, d, &mut (), &ev, &[]).unwrap();
    ObjRef { slot, incarnation: g.regions().slots[usize::from(slot)].incarnation }
}

/// A sorcery with a creature target and an artifact target named like the
/// creature: it can be cast only while such an artifact exists.
#[test]
fn a_second_target_with_the_name_of_the_first_is_offered_only_for_a_namesake() {
    let (mut g, mut d, mut scratch) = (Box::new(St::EMPTY), Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    let setup = Event::new(K::GameSetup, 1).with_c(2).with_b(20).with_seat(0);
    emit::<J, (), _>(&mut *g, &mut *d, &mut (), &setup, &[]).unwrap();
    let bf = zone::battlefield(4);
    place(&mut g, &mut d, 0, 1, bf, 2);
    place(&mut g, &mut d, 1, 2, bf, 3);
    let spell = place(&mut g, &mut d, 5, 3, zone::hand(0), 4);

    let mut same_name = Filter::ANY;
    (same_name.atoms[0], same_name.atoms_n) = (Atom { kind: atom::SHARES_NAME, cmp: cmp::EQ, value: 0, clauses: 0xff }, 1);
    let targets: &'static [Target] = Box::leak(Box::new([
        Target::plain(IN_PLAY, CREATURE, false),
        Target { filter: same_name.with_reads(), ..Target::plain(IN_PLAY, ARTIFACT, false) },
    ]));
    let prog = Prog { targets };
    let mut srng = StoreRng;
    let check = |g: &mut St, d: &mut Dv, scratch: &mut Scratch, srng: &mut StoreRng| {
        let mut log = ();
        let mut env = Env::new(srng, &prog, scratch);
        let mut cx = Ctx::<J, (), _, _>::new(g, d, &mut log, &mut env);
        cast::castable(&mut cx, 0, spell.slot).unwrap()
    };

    let armed = gx_alloc::check::arm();
    // The artifact has another name than the creature: no second target.
    assert!(!check(&mut g, &mut d, &mut scratch, &mut srng));
    // An artifact named like the creature: the pair exists.
    place(&mut g, &mut d, 2, 4, bf, 5);
    assert!(check(&mut g, &mut d, &mut scratch, &mut srng));
    assert_eq!(armed.disarm(), 0);
}

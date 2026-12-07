//! An Aura's compiled enchant filter ("enchant tapped creature", CR 702.5a,
//! 303.4a) is tested again by the state-based check of 704.5m: the Aura stays
//! while its host matches, falls off when the host untaps, and an Aura with no
//! served filter never reads one.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile};
use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_ir::filter::{CardType, Filter as Ir};
use gx_prog::filter::Filter;
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program, attach};
use gx_view::sba_cand::{self, obj};
use std::sync::{Mutex, MutexGuard};

type St = n4::Store;
type Dv = n4::Derived;

const HOST: u16 = 1;
const WRAP: u16 = 2;
const PLAIN: u16 = 3;

/// Two Auras: card `WRAP` enchants a tapped creature, card `PLAIN` any creature.
struct Prog {
    tapped_creature: Filter,
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            HOST => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: 1,
                ..Face::default()
            },
            WRAP | PLAIN => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: if card == PLAIN { CREATURE } else { 0 },
                name: u32::from(card),
                ..Face::default()
            },
            _ => Face::default(),
        }
    }
    fn has_enchant_filters(&self) -> bool {
        true
    }
    fn enchant_filter(&self, card: u16, _: u8) -> Option<&Filter> {
        (card == WRAP).then_some(&self.tapped_creature)
    }
}

static SCRATCH: Mutex<Scratch> = Mutex::new(Scratch::ZERO);
fn sc() -> MutexGuard<'static, Scratch> {
    SCRATCH.lock().unwrap_or_else(|e| e.into_inner())
}

fn em(g: &mut St, d: &mut Dv, ev: Event) -> ObjRef {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap()
}

fn prog() -> Prog {
    let ir = Ir::AllOf(vec![Ir::Type(CardType::Creature), Ir::Tapped]);
    Prog {
        tapped_creature: compile(&ir, Site::SpellTarget, &Subtypes::default()).unwrap(),
    }
}

/// A tapped creature with `aura` attached; true when the Aura is flagged
/// illegal (704.5m) after each step: as set up, after the host untaps, after
/// it taps again.
fn flags(aura: u16) -> [bool; 3] {
    let prog = prog();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = zone::battlefield(n4::N);
    let o: Vec<ObjRef> = [HOST, aura]
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let ev = Event::zone_move(0, i as u32, pack_dest(bf, Pos::Top), Cause::Create)
                .with_b(u32::from(c));
            em(&mut g, &mut d, ev)
        })
        .collect();
    em(&mut g, &mut d, Event::new(K::Tap, 0).with_a(o[0].to_u32()));
    em(
        &mut g,
        &mut d,
        Event::new(K::Attach, 0)
            .with_a(o[1].to_u32())
            .with_b(o[0].to_u32()),
    );
    let bad = |g: &St, d: &mut Dv| {
        let c = sba_cand::pull(g, d, &prog, &mut *sc()).expect("sba_cand builds");
        c.slots(obj::AURA)[0] & 2 != 0
    };
    let first = bad(&g, &mut d);
    em(
        &mut g,
        &mut d,
        Event::new(K::Untap, 0).with_a(o[0].to_u32()),
    );
    let untapped = bad(&g, &mut d);
    em(&mut g, &mut d, Event::new(K::Tap, 0).with_a(o[0].to_u32()));
    [first, untapped, bad(&g, &mut d)]
}

/// CR 702.5a, 704.5m: the Aura stays on a tapped creature, is illegal once the
/// creature untaps, and is legal again when it taps.
#[test]
fn an_aura_enchanting_a_tapped_creature_is_illegal_once_it_untaps() {
    assert_eq!(flags(WRAP), [false, true, false]);
}

/// CR 303.4a: an Aura with no served filter reads only its card types.
#[test]
fn an_aura_with_no_filter_ignores_the_hosts_status() {
    assert_eq!(flags(PLAIN), [false, false, false]);
}

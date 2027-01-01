//! `sba_cand::attach::bits` reads each tested attachment's face once, not
//! twice (CR 704.5m, 704.5n, 704.5p, 303.4, 301.5, 701.3b).

gx_alloc::install!();

use core::cell::Cell;
use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program, attach};
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::sba_cand::{self, obj};
use std::sync::{Mutex, MutexGuard};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

const HOST_A: u16 = 1;
const HOST_B: u16 = 2;
const LEGAL_AURA: u16 = 3;
const BAD_AURA: u16 = 4;
const BAD_GEAR: u16 = 5;
const FREE_EN: u16 = 6;
const BAD_ATTACH: u16 = 7;

struct CountingProg {
    total: Cell<u32>,
    per_card: [Cell<u32>; 8],
}

impl CountingProg {
    fn new() -> Self {
        Self {
            total: Cell::new(0),
            per_card: core::array::from_fn(|_| Cell::new(0)),
        }
    }

    fn reset(&self) {
        self.total.set(0);
        for c in &self.per_card {
            c.set(0);
        }
    }

    fn calls_for(&self, card: u16) -> u32 {
        self.per_card[usize::from(card)].get()
    }
}

impl Program for CountingProg {
    fn face(&self, card: u16, _: u8) -> Face {
        self.total.set(self.total.get() + 1);
        if let Some(c) = self.per_card.get(usize::from(card)) {
            c.set(c.get() + 1);
        }
        let body = Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            ..Face::default()
        };
        let aura = Face {
            types: ENCHANTMENT,
            attach: attach::AURA,
            enchant: CREATURE,
            ..Face::default()
        };
        match card {
            HOST_A => Face { name: 1, ..body },
            HOST_B => Face {
                types: LAND,
                name: 2,
                ..Face::default()
            },
            LEGAL_AURA => Face { name: 3, ..aura },
            BAD_AURA => Face { name: 4, ..aura },
            BAD_GEAR => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name: 5,
                ..Face::default()
            },
            FREE_EN => Face {
                types: ENCHANTMENT,
                name: 6,
                ..Face::default()
            },
            BAD_ATTACH => Face { name: 7, ..body },
            _ => Face::default(),
        }
    }
}

static SCRATCH: Mutex<Scratch> = Mutex::new(Scratch::ZERO);
fn sc() -> MutexGuard<'static, Scratch> {
    SCRATCH.lock().unwrap_or_else(|e| e.into_inner())
}

fn em(g: &mut St, d: &mut Dv, ev: Event) -> ObjRef {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap()
}

fn game(cards: &[u16]) -> (Box<St>, Box<Dv>, Vec<ObjRef>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = zone::battlefield(N);
    let o = cards
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let ev = Event::zone_move(0, i as u32, pack_dest(bf, Pos::Top), Cause::Create)
                .with_b(u32::from(c));
            em(&mut g, &mut d, ev)
        })
        .collect();
    (g, d, o)
}

fn attach_ev(a: ObjRef, h: ObjRef) -> Event {
    Event::new(K::Attach, 0)
        .with_a(a.to_u32())
        .with_b(h.to_u32())
}

fn check_bits(c: sba_cand::SbaCand<'_>, n: usize) -> [u32; 3] {
    [obj::AURA, obj::EQUIPMENT, obj::UNATTACHABLE].map(|k| {
        (0..n)
            .filter(|&s| c.slots(k)[s / 8] & (1 << (s % 8)) != 0)
            .fold(0, |m, s| m | (1 << s))
    })
}

/// CR 704.5m, 704.5n, 704.5p: legal and illegal attached Auras, Equipment on
/// a non-creature, an unattached enchantment, and an attached creature yield
/// exact SBA candidate bits with one `face()` call per attachment tested.
#[test]
fn sba_cand_reads_each_attachment_face_once() {
    let prog = CountingProg::new();
    let (mut g, mut d, o) = game(&[
        HOST_A, HOST_B, LEGAL_AURA, BAD_AURA, BAD_GEAR, FREE_EN, BAD_ATTACH,
    ]);
    // Legal Aura on creature (slot 2 -> slot 0).
    em(&mut g, &mut d, attach_ev(o[2], o[0]));
    // Illegal Aura on non-creature land (slot 3 -> slot 1, CR 704.5m).
    em(&mut g, &mut d, attach_ev(o[3], o[1]));
    // Equipment on non-creature land (slot 4 -> slot 1, CR 704.5n).
    em(&mut g, &mut d, attach_ev(o[4], o[1]));
    // Attached creature on land (slot 6 -> slot 1, CR 704.5p).
    em(&mut g, &mut d, attach_ev(o[6], o[1]));

    // Pull `chars` first so `sba_cand::pull` only counts its own face reads.
    chars::pull(&*g, &mut *d, &prog, &mut *sc()).expect("chars builds");

    let armed = gx_alloc::check::arm();
    prog.reset();
    let c = sba_cand::pull(&*g, &mut *d, &prog, &mut *sc()).expect("sba_cand builds");

    // Hard-coded origin/main candidate bits.
    let expected_obj = (1 << obj::AURA) | (1 << obj::EQUIPMENT) | (1 << obj::UNATTACHABLE);
    assert_eq!(c.summary() & !sba_cand::seat_summary_mask(), expected_obj);
    assert_eq!(check_bits(c, 7), [1 << 3, 1 << 4, 1 << 6]);

    // Unattached non-enchantments skip `face()`; every attachment and
    // unattached enchantment tested calls `face()` exactly once.
    assert_eq!(prog.calls_for(HOST_A), 0, "unattached creature skips face");
    assert_eq!(prog.calls_for(HOST_B), 0, "unattached land skips face");
    assert_eq!(prog.calls_for(LEGAL_AURA), 1, "legal Aura reads face once");
    assert_eq!(prog.calls_for(BAD_AURA), 1, "illegal Aura reads face once");
    assert_eq!(prog.calls_for(BAD_GEAR), 1, "Equipment reads face once");
    assert_eq!(
        prog.calls_for(FREE_EN),
        1,
        "unattached enchantment reads face once"
    );
    assert_eq!(
        prog.calls_for(BAD_ATTACH),
        1,
        "attached creature reads face once"
    );
    assert_eq!(prog.total.get(), 5, "one face read per tested slot");
    assert_eq!(armed.disarm(), 0);
}

/// CR 303.4, 301.5, 701.3b: the public `host_fits` wrapper used by the attach
/// op checks legality and reads `face()` once.
#[test]
fn host_fits_public_wrapper_reads_face_once() {
    let prog = CountingProg::new();
    let (g, mut d, _) = game(&[HOST_A, HOST_B, LEGAL_AURA, BAD_GEAR, FREE_EN]);
    chars::pull(&*g, &mut *d, &prog, &mut *sc()).expect("chars builds");
    let v = d.view();
    let host_a = chars::get(&v, 0).unwrap();
    let host_b = chars::get(&v, 1).unwrap();
    let aura = chars::get(&v, 2).unwrap();
    let gear = chars::get(&v, 3).unwrap();
    let plain = chars::get(&v, 4).unwrap();

    let armed = gx_alloc::check::arm();
    for ((x, att), (h, host), want) in [
        ((2, &aura), (0, &host_a), true),
        ((2, &aura), (1, &host_b), false),
        ((3, &gear), (0, &host_a), true),
        ((3, &gear), (1, &host_b), false),
        ((4, &plain), (0, &host_a), false),
    ] {
        prog.reset();
        assert_eq!(
            sba_cand::attach::host_fits(
                &prog,
                (&g.slots, &v, &[]),
                (x, h),
                att,
                host,
                gx_view::chars::chosen::Marks::EMPTY
            ),
            want
        );
        assert_eq!(prog.total.get(), 1);
    }
    assert_eq!(armed.disarm(), 0);
}

//! Attachments in the views: an attachment's static affects the object it
//! is attached to and follows the link; `sba_cand` flags illegal
//! attachments (Aura 704.5m, Equipment 704.5n, anything else 704.5p) and
//! protection's attach ban (702.16c, 702.16d), re-testing a changed host's
//! attach chain; the incremental views equal a full recompute and nothing
//! allocates (docs/hld/06-layers.md, 09-sba.md; CR 301.5f, 303.4m, 613.7e).

gx_alloc::install!();

use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer};
use gx_view::chars;
use gx_view::derive::Buffer;
use gx_view::sba_cand::{self, obj};
use std::sync::{Mutex, MutexGuard};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND};
const RED: u8 = 1 << 3;

/// Cards: 1 a 2/2 bear; 2 an Aura (enchant creature, +2/+2 to what it
/// enchants); 3 Equipment (+1/+0 to what it equips); 4 a 2/2 with
/// protection from red; 5 a red Aura like 2; 6 a land; 7 an Aura (sets
/// enchanted creature's base P/T to 1/1); 8 an Equipment (sets equipped
/// creature's base P/T to 5/5).
struct Prog;

const PUMP: [Static; 1] = [Static {
    routine: 10,
    parts: 1,
    zones: 0,
}];
const EQUIP: [Static; 1] = [Static {
    routine: 11,
    parts: 1,
    zones: 0,
}];
const SET_SMALL: [Static; 1] = [Static {
    routine: 12,
    parts: 1,
    zones: 0,
}];
const SET_LARGE: [Static; 1] = [Static {
    routine: 13,
    parts: 1,
    zones: 0,
}];

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        let bear = Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: 1,
            ..Face::default()
        };
        let aura = Face {
            types: ENCHANTMENT,
            attach: attach::AURA,
            enchant: CREATURE,
            name: 2,
            ..Face::default()
        };
        match card {
            1 => bear,
            2 => aura,
            3 => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name: 3,
                ..Face::default()
            },
            4 => Face {
                keywords: chars::kw::PROTECTION,
                protection: RED,
                name: 4,
                ..bear
            },
            5 => Face {
                colours: RED,
                name: 5,
                ..aura
            },
            6 => Face {
                types: LAND,
                name: 6,
                ..Face::default()
            },
            7 => Face { name: 7, ..aura },
            8 => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name: 8,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            2 | 5 => &PUMP,
            3 => &EQUIP,
            7 => &SET_SMALL,
            8 => &SET_LARGE,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let (layer, op, p, t) = match (routine, i) {
            (10, 0) => (layer::L7C, Op::ModPt, 2, 2),
            (11, 0) => (layer::L7C, Op::ModPt, 1, 0),
            (12, 0) => (layer::L7B, Op::SetPt, 1, 1),
            (13, 0) => (layer::L7B, Op::SetPt, 5, 5),
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer,
            op,
            arg: 0,
            p,
            t,
            from_regs: false,
            cda: false,
            filter: Filter::ATTACHED,
        })
    }
}

static SCRATCH: Mutex<Scratch> = Mutex::new(Scratch::ZERO);
fn sc() -> MutexGuard<'static, Scratch> {
    SCRATCH.lock().unwrap_or_else(|e| e.into_inner())
}

fn em(g: &mut St, d: &mut Dv, ev: Event) -> ObjRef {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap()
}

/// Slot i holds card `cards[i]`, seat 0's, on the battlefield.
fn game(cards: &[u32]) -> (Box<St>, Box<Dv>, Vec<ObjRef>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let bf = zone::battlefield(N);
    let o = cards
        .iter()
        .enumerate()
        .map(|(i, &c)| {
            let ev =
                Event::zone_move(0, i as u32, pack_dest(bf, Pos::Top), Cause::Create).with_b(c);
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

/// Each object check's set bits of slots `0..n`, from the incremental
/// `derived`, after checking it equals a full recompute.
fn sba(g: &St, d: &mut Dv, fresh: &mut Dv, n: usize) -> [u32; 3] {
    *fresh = Dv::ZERO;
    let read = |d: &mut Dv| {
        let c = sba_cand::pull(g, d, &Prog, &mut *sc()).expect("sba_cand builds");
        [obj::AURA, obj::EQUIPMENT, obj::UNATTACHABLE].map(|k| {
            (0..n)
                .filter(|&s| c.slots(k)[s / 8] & 1 << (s % 8) != 0)
                .fold(0, |m, s| m | 1 << s)
        })
    };
    let inc = read(d);
    assert_eq!(inc, read(fresh), "incremental equals full");
    inc
}

/// Power and toughness of slot `s` from the incremental `derived`, after
/// checking its full `chars` entry equals a recompute from `Dv::ZERO`.
fn pt(g: &St, d: &mut Dv, fresh: &mut Dv, s: usize) -> (i16, i16) {
    *fresh = Dv::ZERO;
    let read = |d: &mut Dv| {
        chars::pull(g, d, &Prog, &mut *sc()).expect("chars builds");
        let mut e = chars::get(&d.view(), s).unwrap();
        (e.r#gen, e.changed) = (0, 0);
        e
    };
    let inc = read(d);
    assert_eq!(inc, read(fresh), "incremental equals full");
    (inc.power, inc.toughness)
}

/// CR 303.4m, 613.7e: the Aura's static affects the creature it enchants,
/// and moves with it when it is attached to another.
#[test]
fn an_attachment_static_follows_the_link() {
    let (mut g, mut d, o) = game(&[1, 1, 2, 3]);
    let mut f = Box::new(Dv::ZERO);
    let armed = gx_alloc::check::arm();
    em(&mut g, &mut d, attach_ev(o[2], o[0]));
    em(&mut g, &mut d, attach_ev(o[3], o[0]));
    assert_eq!(pt(&g, &mut d, &mut f, 0), (5, 4));
    em(&mut g, &mut d, attach_ev(o[2], o[1]));
    assert_eq!(pt(&g, &mut d, &mut f, 0), (3, 2));
    assert_eq!(pt(&g, &mut d, &mut f, 1), (4, 4));
    em(
        &mut g,
        &mut d,
        Event::new(K::Unattach, 0).with_a(o[3].to_u32()),
    );
    assert_eq!(pt(&g, &mut d, &mut f, 0), (2, 2));
    assert_eq!(armed.disarm(), 0);
}

/// CR 613.7e: attaching stamps the attachment, so two non-commutative layer-7b
/// setters on the same creature apply in attach order and re-attaching the
/// earlier one makes it the latest.
#[test]
fn a_noncommutative_attachment_order_follows_the_latest_attach() {
    let (mut g, mut d, o) = game(&[1, 1, 7, 8]);
    let mut f = Box::new(Dv::ZERO);
    let armed = gx_alloc::check::arm();
    em(&mut g, &mut d, attach_ev(o[2], o[0]));
    assert_eq!(pt(&g, &mut d, &mut f, 0), (1, 1));
    em(&mut g, &mut d, attach_ev(o[3], o[0]));
    assert_eq!(pt(&g, &mut d, &mut f, 0), (5, 5));
    em(&mut g, &mut d, attach_ev(o[2], o[1]));
    assert_eq!(pt(&g, &mut d, &mut f, 0), (5, 5));
    assert_eq!(pt(&g, &mut d, &mut f, 1), (1, 1));
    em(&mut g, &mut d, attach_ev(o[2], o[0]));
    assert_eq!(pt(&g, &mut d, &mut f, 0), (1, 1));
    assert_eq!(pt(&g, &mut d, &mut f, 1), (2, 2));
    assert_eq!(armed.disarm(), 0);
}

/// CR 704.5m, 704.5n, 704.5p: an unattached Aura, an Aura whose creature
/// died, Equipment on a land and a creature attached to anything.
#[test]
fn illegal_attachments_are_candidates() {
    let (mut g, mut d, o) = game(&[1, 2, 3, 6, 1]);
    let mut f = Box::new(Dv::ZERO);
    let armed = gx_alloc::check::arm();
    assert_eq!(
        sba(&g, &mut d, &mut f, 5),
        [1 << 1, 0, 0],
        "an Aura attached to nothing"
    );
    em(&mut g, &mut d, attach_ev(o[1], o[0]));
    em(&mut g, &mut d, attach_ev(o[2], o[0]));
    assert_eq!(sba(&g, &mut d, &mut f, 5), [0, 0, 0]);
    em(&mut g, &mut d, attach_ev(o[2], o[3]));
    em(&mut g, &mut d, attach_ev(o[4], o[0]));
    assert_eq!(sba(&g, &mut d, &mut f, 5), [0, 1 << 2, 1 << 4]);
    // The host dies: only the chain re-test sees its Aura (704.5m).
    let gy = pack_dest(zone::graveyard(0), Pos::Top);
    em(
        &mut g,
        &mut d,
        Event::zone_move(0, o[0].to_u32(), gy, Cause::Destroy),
    );
    assert_eq!(sba(&g, &mut d, &mut f, 5), [1 << 1, 1 << 2, 1 << 4]);
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.16c: protection from red: a red Aura cannot stay attached; a
/// colourless one can.
#[test]
fn protection_bans_matching_attachments() {
    let (mut g, mut d, o) = game(&[4, 5, 2]);
    let mut f = Box::new(Dv::ZERO);
    em(&mut g, &mut d, attach_ev(o[1], o[0]));
    em(&mut g, &mut d, attach_ev(o[2], o[0]));
    let armed = gx_alloc::check::arm();
    assert_eq!(sba(&g, &mut d, &mut f, 3), [1 << 1, 0, 0]);
    assert_eq!(armed.disarm(), 0);
}

//! A view whose refresh failed is rebuilt in full on its next pull (D4,
//! D11; 14 "Incremental behaviour"): the failed refresh may have left its
//! region half written, and a quiet or incremental refresh must not seal
//! that. One case per view; each compares the pulled bytes with a rebuild
//! from a zeroed `derived` (CR 603.2, 614.4, 613.1, 704.5j, 704.5f).

gx_alloc::install!();

use gx_state::event::{EmitDerived, Event, emit};
use gx_state::journal::NoJournal;
use gx_state::store::d06_layers::ChEntry as ZeroEntry;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::derive::{self, Buffer, DeriveError, ViewId};
use gx_view::sba_cand::{self, obj};
use gx_view::{repl_index, trig_index};
use std::sync::Mutex;

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;
const S: usize = n4::S;

static SCRATCH: Mutex<gx_state::scratch::n4::Scratch> =
    Mutex::new(gx_state::scratch::n4::Scratch::ZERO);

/// Cards 10 and 11 carry one static each (layers 7c and 7a, so the sorted
/// entry order differs from slot order); card 2000 is a non-legend 0/0 creature; the
/// others are legendary 2/2 creatures named by their id.
struct Prog;

const A: [Static; 1] = [Static {
    routine: 10,
    parts: 1,
    zones: 0,
}];
const B: [Static; 1] = [Static {
    routine: 11,
    parts: 1,
    zones: 0,
}];
const M: [Static; 1] = [Static {
    routine: 12,
    parts: 2,
    zones: 0,
}];

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        let zero = card == 2000;
        Face {
            types: 1 << 3,
            supertypes: if matches!(card, 10 | 11 | 2000) { 0 } else { 2 },
            power: if zero { 0 } else { 2 },
            toughness: if zero { 0 } else { 2 },
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            10 => &A,
            11 => &B,
            12 => &M,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, _: u8) -> Option<Part> {
        let l = if routine == 10 {
            layer::L7C
        } else {
            layer::L7A
        };
        Some(Part {
            layer: l,
            op: Op::ModPt,
            arg: 0,
            p: 1,
            t: 1,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: true,
                types_any: 0,
                ctl: Rel::Any,
                other: false,
                attached: false,
            },
        })
    }
}

fn em(g: &mut St, d: &mut Dv, ev: Event) {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).unwrap();
}

fn put(g: &mut St, d: &mut Dv, slot: u32, card: u16) {
    let to = pack_dest(zone::battlefield(N), Pos::Bottom);
    em(
        g,
        d,
        Event::zone_move(0, slot, to, Cause::Create).with_b(u32::from(card)),
    );
}

/// Slot `slot` (a battlefield object) to its owner's graveyard.
fn bury(g: &mut St, d: &mut Dv, slot: u32) {
    let o = g.obj(slot as u16).unwrap().to_u32();
    let gone = pack_dest(zone::graveyard(0), Pos::Top);
    em(g, d, Event::zone_move(0, o, gone, Cause::Destroy));
}

fn pull(g: &St, d: &mut Dv, v: ViewId) -> Result<derive::Pull, DeriveError> {
    let mut x = SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    derive::pull(g, d, &Prog, &mut *x, v)
}

/// The next pull of `v` rebuilds in full: its region equals one pulled from
/// a zeroed `derived` over the same store, whatever `pick` names.
fn rebuilt(g: &St, d: &mut Dv, (via, _): (ViewId, ViewId), pick: fn(&Dv) -> Vec<u8>) {
    let armed = gx_alloc::check::arm();
    let r = pull(g, d, via);
    assert_eq!(armed.disarm(), 0);
    r.expect("fits now");
    let mut fresh = Box::new(Dv::ZERO);
    pull(g, &mut fresh, via).expect("fits");
    assert!(pick(d) == pick(&fresh), "the region equals a full rebuild");
}

fn stall(g: &St, d: &mut Dv, (via, v): (ViewId, ViewId)) {
    let armed = gx_alloc::check::arm();
    let r = pull(g, d, via);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(r.err(), Some(DeriveError::Capacity(v)), "a stall");
    assert!(d.regions().rebuild_owed(v as usize), "the rebuild is owed");
}

/// `fill` objects of `card`, a build that fits, then one more (the stall),
/// which then leaves: the offending source is gone and the region must be
/// whole again.
fn case((via, v): (ViewId, ViewId), cap: usize, cards: fn(usize) -> u16, pick: fn(&Dv) -> Vec<u8>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for k in 0..cap {
        put(&mut g, &mut d, k as u32, cards(k));
    }
    pull(&g, &mut d, via).expect("exactly fits");
    put(&mut g, &mut d, cap as u32, cards(0));
    stall(&g, &mut d, (via, v));
    bury(&mut g, &mut d, cap as u32);
    rebuilt(&g, &mut d, (via, v), pick);
    assert!(!d.regions().rebuild_owed(v as usize), "paid");
}

/// 08 "Failure modes": 320 entries at 640 slots.
#[test]
fn trig_index_stall_is_rebuilt() {
    case(
        (ViewId::TrigIndex, ViewId::TrigIndex),
        S / 2,
        |_| trig_index::stub::DEATH_WATCH,
        |d| d.view().trig_index.to_vec(),
    );
}

/// 07 "Failure modes": 160 entries at 640 slots.
#[test]
fn repl_index_stall_is_rebuilt() {
    case(
        (ViewId::ReplIndex, ViewId::ReplIndex),
        S / 4,
        |_| repl_index::stub::DRAW_TWO,
        |d| d.view().repl_index.to_vec(),
    );
}

/// 06: 320 entries; the old list is sorted (layer 7a first), the partial
/// overwrite is in slot order.
#[test]
fn ce_stall_is_rebuilt() {
    case(
        (ViewId::Chars, ViewId::Ce),
        S / 2,
        |k| 10 + (k % 2) as u16,
        |d| {
            let v = d.view();
            let mut b = v.ce_entries.to_vec();
            b.extend_from_slice(&v.ce_orders[..8]);
            b
        },
    );
}

/// 704.5j, 704.5f: a non-legend slot dirty at a legend-table stall is
/// tested right, and the legend pair is found after the stall.
#[test]
fn sba_cand_stall_is_rebuilt() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    pull(&g, &mut d, ViewId::SbaCand).expect("empty");
    let cap = S / 8;
    for k in 0..cap {
        put(&mut g, &mut d, k as u32, 100 + k as u16);
    }
    // The name one too many, a 0/0 non-legend permanent, a repeated name.
    put(&mut g, &mut d, cap as u32, 99);
    put(&mut g, &mut d, cap as u32 + 1, 2000);
    put(&mut g, &mut d, cap as u32 + 2, 100);
    let armed = gx_alloc::check::arm();
    let r = pull(&g, &mut d, ViewId::SbaCand);
    assert_eq!(armed.disarm(), 0);
    assert!(r.is_err(), "the legend table overflows");
    bury(&mut g, &mut d, cap as u32);
    let v = (ViewId::SbaCand, ViewId::SbaCand);
    rebuilt(&g, &mut d, v, |d| d.view().sba_cand.to_vec());
    let mut x = SCRATCH.lock().unwrap_or_else(|e| e.into_inner());
    let c = sba_cand::pull(&*g, &mut *d, &Prog, &mut *x).unwrap();
    let toughness: u32 = c.slots(obj::TOUGHNESS).iter().map(|b| b.count_ones()).sum();
    assert_eq!(
        toughness, 1,
        "the 0/0 creature, dirty at the stall (704.5f)"
    );
    let pair: u32 = c.slots(obj::LEGEND).iter().map(|b| b.count_ones()).sum();
    assert_eq!(pair, 2, "704.5j: both legends named alike");
}

/// 06 "Cost and allocation": 64 started multi-part effects stall the walk.
/// After the 64th leaves, `chars` equals a rebuild from a zeroed `derived`.
/// (The stalled pull leaves its dirty bits, so this case can pass without
/// the owed bit; it pins the behaviour.)
#[test]
fn chars_stall_is_rebuilt() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for k in 0..63 {
        put(&mut g, &mut d, k, 12);
    }
    pull(&g, &mut d, ViewId::Chars).expect("63 fit");
    put(&mut g, &mut d, 63, 12);
    let armed = gx_alloc::check::arm();
    let r = pull(&g, &mut d, ViewId::Chars);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(r.err(), Some(DeriveError::Capacity(ViewId::Chars)));
    assert!(d.regions().rebuild_owed(ViewId::Chars as usize));
    bury(&mut g, &mut d, 63);
    let armed = gx_alloc::check::arm();
    pull(&g, &mut d, ViewId::Chars).expect("fits again");
    assert_eq!(armed.disarm(), 0);
    let mut fresh = Box::new(Dv::ZERO);
    pull(&g, &mut fresh, ViewId::Chars).expect("fits");
    let (a, b) = (d.view(), fresh.view());
    for si in 0..S {
        let mut x = gx_view::chars::get(&a, si).unwrap_or(ZeroEntry::ZERO);
        let mut y = gx_view::chars::get(&b, si).unwrap_or(ZeroEntry::ZERO);
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        assert!(x == y, "slot {si}");
    }
}

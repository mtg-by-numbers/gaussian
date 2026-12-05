//! LKI rows hold canonical `chars` bytes (review #1313 item 7; CR 608.2h,
//! 603.10a, 702.33d): a snapshot zeroes the derived `ChEntry.gen` counter
//! (bytes 28..30), so two equal stores with different derived refresh history
//! write the same LKI bytes. Covers the pending-trigger source image
//! (`PendingLki`, `act/lki/pending.rs`) and a departed subject's `TriggerPend`
//! image (`trigger/image.rs::lki_image`). Every engine call is armed and
//! allocates nothing.

gx_alloc::install!();

use gx_core::act;
use gx_state::event::emit::NO_LKI;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{PullCx, ViewId};
use gx_view::trig_index::stub;

use gx_compile::layout::types::CREATURE;

type St = n4::Store;
type Dv = n4::Derived;

/// Byte range of `ChEntry.gen` (06 "ChEntry": a derived refresh counter).
const GEN: core::ops::Range<usize> = 28..30;

/// The +1/+1 counter id (CR 122.1a).
const PLUS_ONE: u32 = 1;

/// Every card is a 3/3 creature.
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
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
}

fn world() -> World {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    World {
        g,
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
    }
}

impl World {
    fn create(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = {
            let r = gx_state::event::EmitStore::regions(&mut *self.g);
            (0..r.slots.len())
                .find(|&i| zone::bit(r.free, i))
                .expect("a free slot")
        };
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        self.act(&[ev]);
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }

    fn act(&mut self, evs: &[Event]) {
        let armed = gx_alloc::check::arm();
        let mut pcx = PullCx::new(&Prog, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, evs, &[], &[])
            .expect("act");
        assert_eq!(armed.disarm(), 0, "act allocated");
    }

    fn pull(&mut self) {
        let mut pcx = PullCx::new(&Prog, &mut *self.x);
        pcx.pull(&*self.g, &mut *self.d, ViewId::Chars)
            .expect("pull chars");
    }

    /// Refreshes `o`'s derived `chars` entry three extra times (a +1/+1
    /// counter each, pulled between) so its `gen` is above 1.
    fn churn(&mut self, o: ObjRef) {
        for _ in 0..3 {
            let add = Event::new(K::AddCounters, 0)
                .with_a(o.to_u32())
                .with_c(PLUS_ONE | 1 << 8);
            self.act(&[add]);
            self.pull();
        }
        let at = gx_state::store::d06_layers::ChEntry::SIZE * usize::from(o.slot);
        let n = u16::from_le_bytes([self.d.chars[at + GEN.start], self.d.chars[at + GEN.end - 1]]);
        assert!(n > 1, "derived gen was refreshed (got {n})");
    }

    fn pending(&self) -> Vec<gx_state::store::d08_triggers::Pending> {
        (0..self.g.pending.len())
            .filter(|&i| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .map(|i| self.g.pending[i])
            .collect()
    }
}

fn to_graveyard(obj: ObjRef, cause: Cause) -> Event {
    Event::zone_move(
        0,
        obj.to_u32(),
        pack_dest(zone::graveyard(0), Pos::Top),
        cause,
    )
}

/// CR 608.2h, 702.33d, 704.5f: a kicked creature with a pending enters trigger
/// dies to an SBA before `TriggerPut`; the `PendingLki` row's `chars_copy`
/// has `gen` zeroed (and the kick bits in `changed`).
#[test]
fn pending_lki_zeroes_the_derived_gen() {
    std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(|| {
            let mut w = world();
            let src = w.create(0, stub::ENTER_WATCH);
            w.churn(src);
            w.g.slots[src.slot as usize].cast_flags = 1;
            w.act(&[to_graveyard(src, Cause::Sba)]);
            let p = w.pending();
            assert_eq!(p.len(), 1);
            assert_ne!(p[0].source_lki, NO_LKI, "source LKI captured");
            let lki = w.g.lki[p[0].source_lki as usize];
            assert_eq!(lki.old, src.to_u32());
            assert_eq!(&lki.chars_copy[GEN], &[0, 0], "gen is canonical");
            let ch = gx_view::chars::from_bytes(&lki.chars_copy);
            assert_eq!(ch.changed & gx_prog::casting::kick::MASK, 1);
        })
        .expect("spawn")
        .join()
        .expect("pending_lki_zeroes_the_derived_gen");
}

/// CR 603.10a, 608.2h: a dies trigger's departed subject image (`lki_image`)
/// has `gen` zeroed.
#[test]
fn trigger_subject_lki_zeroes_the_derived_gen() {
    std::thread::Builder::new()
        .stack_size(16 << 20)
        .spawn(|| {
            let mut w = world();
            let _watch = w.create(0, stub::OWN_DEATH_WATCH);
            let other = w.create(0, stub::VANILLA);
            w.churn(other);
            w.act(&[to_graveyard(other, Cause::Destroy)]);
            let p = w.pending();
            assert_eq!(p.len(), 1);
            assert_eq!(p[0].subject, other.to_u32());
            let lki = w.g.lki[p[0].subject_lki as usize];
            assert_eq!(lki.old, other.to_u32());
            assert_eq!(&lki.chars_copy[GEN], &[0, 0], "gen is canonical");
        })
        .expect("spawn")
        .join()
        .expect("trigger_subject_lki_zeroes_the_derived_gen");
}

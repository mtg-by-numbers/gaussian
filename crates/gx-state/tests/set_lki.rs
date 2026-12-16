//! `SetLki` (D-20261216-1; CR 608.2h, 400.7j): a run held until a drop or the frame's pop;
//! a full pool is refused; a rollback restores the pools.

gx_alloc::install!();

use gx_state::event::emit::{
    COLLECT_NONE, NO_BODY, RESOLVE_KIND, TRIG_LKI_WORDS, bytes_to_words, frame_bytes, frame_set,
    lki_to_bytes, set_tail,
};
use gx_state::event::{EmitError, EmitStore, Event, EventKind as K, emit, open_mark, rollback};
use gx_state::journal::Undo;
use gx_state::store::d01_store_identity_zones::Lki;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Pos};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const TAIL: usize = 16 + FrameResolve::SIZE;

struct World {
    g: Box<St>,
    d: Box<Dv>,
    objs: [ObjRef; 3],
}

fn em(w: &mut World, ev: &Event, payload: &[u16]) -> Result<ObjRef, EmitError> {
    emit::<J, (), St>(&mut w.g, &mut w.d, &mut (), ev, payload)
}

impl World {
    /// Three battlefield objects and a `Resolve` frame with one set register.
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        let bf = zone::battlefield(4);
        for i in 0..3u16 {
            g.create(i, 100 + i, 0, 0, bf, Pos::Bottom).unwrap();
        }
        let objs = [g.obj(0).unwrap(), g.obj(1).unwrap(), g.obj(2).unwrap()];
        let mut w = Self { g, d: Box::new(Dv::ZERO), objs };
        let push = |size: usize, kind: u8| {
            Event::new(K::FramePush, 1).with_a(NO_BODY).with_c(frame_bytes(kind, size, 0))
        };
        em(&mut w, &push(16, 0), &[]).unwrap();
        let size = FrameResolve::SIZE + set_tail::SETS + w.g.slots.len() / 8;
        em(&mut w, &push(size, RESOLVE_KIND), &[]).unwrap();
        for (o, v) in [(set_tail::K, 1), (set_tail::COLLECT, u64::from(COLLECT_NONE))] {
            let ev = Event::new(K::FrameSet, 0).with_b(v as u32).with_c(frame_set((TAIL + o) as u16, 1));
            em(&mut w, &ev, &[]).unwrap();
        }
        w
    }

    fn capture(&mut self, i: usize, n: usize) -> Result<ObjRef, EmitError> {
        let rec = Lki {
            old: self.objs[i].to_u32(),
            from: zone::battlefield(4),
            to: zone::exile(4),
            ..Lki::ZERO
        };
        let mut words = [0u16; TRIG_LKI_WORDS];
        assert!(bytes_to_words(&lki_to_bytes(&rec), &mut words));
        let ev = Event::new(K::SetLki, 5)
            .with_b(i as u32)
            .with_c(n as u32);
        em(self, &ev, &words)
    }

    fn drop_set(&mut self) -> Result<ObjRef, EmitError> {
        let ev = Event::new(K::SetLki, 5).with_cause(1);
        em(self, &ev, &[])
    }

    fn pop(&mut self) {
        em(self, &Event::new(K::FramePop, 5), &[]).unwrap();
    }

    fn free(&self) -> (bool, bool) {
        let t = (0..self.g.targets.len()).all(|i| zone::bit(&self.g.targets_free, i));
        let l = (0..self.g.lki.len()).all(|i| zone::bit(&self.g.lki_free, i));
        (t, l)
    }
}

/// CR 608.2h: three captures hold three rows in one run; the frame's pop frees all.
#[test]
fn a_run_of_images_is_held_until_the_frame_pops() {
    let mut w = World::new();
    let armed = gx_alloc::check::arm();
    for i in 0..3 {
        w.capture(i, 3).unwrap();
    }
    let (first, count) = w.g.regions().set_lki_run().expect("the tail names the run");
    assert_eq!(count, 3);
    for (i, o) in w.objs.iter().enumerate() {
        let t = w.g.targets[first + i];
        assert_eq!(t.incarnation, 0, "an LKI entry, not a live object");
        assert_eq!(w.g.lki[usize::from(t.slot)].old, o.to_u32());
    }
    assert_eq!(w.free(), (false, false));
    w.pop();
    assert_eq!(w.free(), (true, true), "the pop freed every row and the run");
    assert_eq!(armed.disarm(), 0);
}

/// A capture never overwrites: entry 0 over a live run, and an entry twice, are refused.
#[test]
fn a_live_run_and_a_filled_entry_are_never_overwritten() {
    let mut w = World::new();
    w.capture(0, 2).unwrap();
    assert!(matches!(w.capture(0, 2), Err(EmitError::BadOperand(K::SetLki))));
    w.capture(1, 2).unwrap();
    assert!(matches!(w.capture(1, 2), Err(EmitError::BadOperand(K::SetLki))));
}

/// A full targets pool refuses the capture as a stall and writes nothing.
#[test]
fn a_full_pool_is_refused_and_nothing_is_written() {
    let mut w = World::new();
    w.g.targets_free.iter_mut().for_each(|x| *x = 0);
    let r = w.capture(0, 1);
    assert!(matches!(r, Err(EmitError::Capacity(_))), "{r:?}");
    assert!(w.g.regions().set_lki_run().is_none());
    assert!((0..w.g.lki.len()).all(|i| zone::bit(&w.g.lki_free, i)), "no LKI row taken");
}

/// A rollback to the mark before the captures restores the pools and the run word.
#[test]
fn a_rollback_restores_the_pools() {
    let mut w = World::new();
    let before = w.g.frames.to_vec();
    let m = open_mark::<J, (), St>(&mut w.g, &()).unwrap();
    for i in 0..3 {
        w.capture(i, 3).unwrap();
    }
    w.drop_set().unwrap();
    assert_eq!(w.free(), (true, true), "a drop frees the run");
    w.capture(0, 1).unwrap();
    rollback::<J, (), St>(&mut w.g, &mut w.d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(w.free(), (true, true));
    assert_eq!(w.g.frames.to_vec(), before);
}

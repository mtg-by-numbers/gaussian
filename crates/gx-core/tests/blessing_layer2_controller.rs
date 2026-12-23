//! Blessing-gated static abilities test the controller after Layer 2, not the
//! stored controller (CR 702.131c, 702.131d, 613.1b; issue #1268 finding 2).
//! Every `chars` pull runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_state::event::{Event, EventKind as K, designation};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    Face, Filter, Op, Part, Program, Rel, Static, layer, static_cond, zone_bit,
};
use gx_view::chars;
use gx_view::derive::Buffer;

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const FILL: u16 = 1;
const ANTHEM: u16 = 2; // enchantment: while city's blessing, your creatures get +1/+1
const VANILLA: u16 = 3; // 2/2 creature
const STEAL_AURA: u16 = 4; // enchantment: layer-2 control of attached permanent

const RT_ANTHEM: u16 = 100;
const RT_STEAL: u16 = 101;

const DECK: [u16; 30] = [FILL; 30];

const ANTHEM_STATICS: [Static; 1] = [Static {
    routine: RT_ANTHEM,
    parts: 1,
    zones: zone_bit::BATTLEFIELD,
}];

const STEAL_STATICS: [Static; 1] = [Static {
    routine: RT_STEAL,
    parts: 1,
    zones: zone_bit::BATTLEFIELD,
}];

struct Book;

impl Program for Book {
    fn face(&self, card: u16, face: u8) -> Face {
        if face != 0 {
            return Face::default();
        }
        match card {
            ANTHEM | STEAL_AURA => Face {
                types: ENCHANTMENT,
                name: u32::from(card),
                ..Face::default()
            },
            VANILLA => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn statics(&self, card: u16, face: u8) -> &[Static] {
        if face != 0 {
            return &[];
        }
        match card {
            ANTHEM => &ANTHEM_STATICS,
            STEAL_AURA => &STEAL_STATICS,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if part != 0 {
            return None;
        }
        match routine {
            RT_ANTHEM => Some(Part {
                ext: 0,
                layer: layer::L7C,
                op: Op::ModPt,
                arg: 0,
                p: 1,
                t: 1,
                from_regs: false,
                cda: false,
                filter: Filter {
                    types_any: CREATURE,
                    ctl: Rel::You,
                    ..Filter::default()
                },
            }),
            RT_STEAL => Some(Part {
                ext: 0,
                layer: layer::L2,
                op: Op::Control,
                arg: Part::EFFECT_CONTROLLER,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter {
                    attached: true,
                    ..Filter::default()
                },
            }),
            _ => None,
        }
    }

    fn has_static_conds(&self) -> bool {
        true
    }

    fn static_cond(&self, card: u16, face: u8, i: u8) -> u8 {
        if face == 0 && i == 0 && card == ANTHEM {
            static_cond::CITYS_BLESSING
        } else {
            static_cond::NONE
        }
    }
}

#[derive(Default)]
struct NoopLog;

impl FullLog for NoopLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: NoopLog,
}

impl World {
    fn new(seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let book = Book;
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let mut log = NoopLog;
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
            game::start(
                &mut cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap();
        }
        Self { g, d, x, book, log }
    }

    fn put_bf(&mut self, card: u16, owner: u8) -> ObjRef {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
        let slot = (0..cx.g.slots.len())
            .find(|&i| zone::bit(&cx.g.free, i))
            .expect("free slot") as u16;
        let b = cx.batch().unwrap();
        let ev = Event::zone_move(
            b,
            u32::from(slot),
            pack_dest(zone::battlefield(4), Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        cx.emit_with(&ev, &[]).unwrap()
    }

    fn bless(&mut self, seat: u8) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
        let b = cx.batch().unwrap();
        let ev = Event::new(K::Designate, b)
            .with_seat(seat)
            .with_c(u32::from(designation::CITYS_BLESSING));
        cx.emit_with(&ev, &[]).unwrap();
    }

    fn attach(&mut self, aura: ObjRef, target: ObjRef) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
        let b = cx.batch().unwrap();
        let ev = Event::new(K::Attach, b)
            .with_a(aura.to_u32())
            .with_b(target.to_u32());
        cx.emit_with(&ev, &[]).unwrap();
    }

    fn pull_chars(&mut self) {
        let armed = gx_alloc::check::arm();
        chars::pull(&*self.g, &mut *self.d, &self.book, &mut *self.x).unwrap();
        assert_eq!(armed.disarm(), 0, "chars pull must not allocate");
    }

    fn pt(&mut self, obj: ObjRef) -> (i16, i16) {
        self.pull_chars();
        let v = self.d.view();
        let ch = chars::get(&v, usize::from(obj.slot)).expect("live slot");
        (ch.power, ch.toughness)
    }

    fn derived_controller(&mut self, obj: ObjRef) -> u8 {
        self.pull_chars();
        let v = self.d.view();
        chars::get(&v, usize::from(obj.slot))
            .expect("live slot")
            .controller()
    }
}

/// Seat 1 (unblessed) owns ANTHEM and a 2/2; seat 2 (blessed) owns a 2/2 and
/// takes ANTHEM via a Layer-2 control Aura. Before any SBA/follow::sync runs,
/// ANTHEM's stored controller is still 1, yet seat 2's creature must get +1/+1.
#[test]
fn a_blessed_taker_gets_the_stolen_anthem() {
    let mut w = World::new(1);
    let anthem = w.put_bf(ANTHEM, 1);
    let c1 = w.put_bf(VANILLA, 1);
    let c2 = w.put_bf(VANILLA, 2);
    w.bless(2);

    assert_eq!(w.pt(c1), (2, 2));
    assert_eq!(w.pt(c2), (2, 2));

    let aura = w.put_bf(STEAL_AURA, 2);
    w.attach(aura, anthem);

    // No SBA sync has run: stored controller is still seat 1, Layer-2 is seat 2.
    assert_eq!(w.g.slots[usize::from(anthem.slot)].controller(), 1);
    assert_eq!(w.derived_controller(anthem), 2);
    assert_eq!(
        w.pt(c2),
        (3, 3),
        "blessed seat 2 took ANTHEM in Layer 2 and must get +1/+1 before SBA sync"
    );
    assert_eq!(
        w.pt(c1),
        (2, 2),
        "seat 1 no longer controls ANTHEM and stays 2/2"
    );
}

/// Mirror: seat 1 (blessed) owns ANTHEM and a 2/2; seat 2 (unblessed) owns a
/// 2/2 and takes ANTHEM via a Layer-2 control Aura. Before any SBA sync runs,
/// stored controller is still 1 (blessed), yet neither seat's creature gets +1/+1.
#[test]
fn an_unblessed_taker_does_not_get_the_stolen_anthem() {
    let mut w = World::new(2);
    let anthem = w.put_bf(ANTHEM, 1);
    let c1 = w.put_bf(VANILLA, 1);
    let c2 = w.put_bf(VANILLA, 2);
    w.bless(1);

    assert_eq!(w.pt(c1), (3, 3));
    assert_eq!(w.pt(c2), (2, 2));

    let aura = w.put_bf(STEAL_AURA, 2);
    w.attach(aura, anthem);

    // No SBA sync has run: stored controller is still seat 1, Layer-2 is seat 2.
    assert_eq!(w.g.slots[usize::from(anthem.slot)].controller(), 1);
    assert_eq!(w.derived_controller(anthem), 2);
    assert_eq!(
        w.pt(c2),
        (2, 2),
        "unblessed seat 2 took ANTHEM in Layer 2 and must not get +1/+1"
    );
    assert_eq!(
        w.pt(c1),
        (2, 2),
        "seat 1 no longer controls ANTHEM and stays 2/2"
    );
}

/// Control case: with no control change, the anthem applies only while its
/// controller holds the city's blessing, including after a `Designate` following
/// a prior `chars` pull.
#[test]
fn blessing_anthem_applies_only_for_blessed_controller() {
    let mut w = World::new(3);
    let _anthem = w.put_bf(ANTHEM, 1);
    let c1 = w.put_bf(VANILLA, 1);
    let c2 = w.put_bf(VANILLA, 2);

    assert_eq!(w.pt(c1), (2, 2));
    assert_eq!(w.pt(c2), (2, 2));

    w.bless(1);
    assert_eq!(w.pt(c1), (3, 3));
    assert_eq!(w.pt(c2), (2, 2));
}

/// Granting the city's blessing to the Layer-2 taker after a prior `chars` pull
/// (and still before any SBA sync) must refresh `chars` and activate the anthem.
#[test]
fn blessing_granted_after_layer2_steal_refreshes_chars() {
    let mut w = World::new(4);
    let anthem = w.put_bf(ANTHEM, 1);
    let c1 = w.put_bf(VANILLA, 1);
    let c2 = w.put_bf(VANILLA, 2);

    let aura = w.put_bf(STEAL_AURA, 2);
    w.attach(aura, anthem);
    assert_eq!(w.pt(c1), (2, 2));
    assert_eq!(w.pt(c2), (2, 2));

    w.bless(2);
    assert_eq!(w.g.slots[usize::from(anthem.slot)].controller(), 1);
    assert_eq!(w.derived_controller(anthem), 2);
    assert_eq!(
        w.pt(c2),
        (3, 3),
        "seat 2 gained the blessing while controlling ANTHEM in Layer 2"
    );
    assert_eq!(w.pt(c1), (2, 2));
}

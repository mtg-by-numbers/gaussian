//! Engine-level checks of the departure, attachment, targeting and
//! Commander review fixes (AUDIT-w5 W5-1, W5-2,
//! W5-5, W5-6a) at four seats: CR 800.4a and 113.8 (a departure takes only
//! the leavers' objects and abilities, its split never drops its tail),
//! 704.5m with 400.7 (an Aura whose host ceased goes to the graveyard; a
//! freed slot keeps no chain), 903.9b (the owner decides), 702.11b (hexproof
//! reads the layer-2 controller, D12). Invented cards only.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::{Buffer, ViewId};

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
const AURA: u16 = 102;
const HEX: u16 = 103;
const SHROUDED: u16 = 104;
/// Routine of a layer-2 "gain control of it" to the effect's controller.
const STEAL: u16 = 7;

/// Invented cards: a 2/2; routine [`STEAL`] gives control to its controller.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card == HEX || card == SHROUDED {
            return Face {
                types: 1 << 3,
                power: 2,
                toughness: 2,
                name: card as u32,
                keywords: if card == HEX {
                    gx_view::chars::kw::HEXPROOF
                } else {
                    gx_view::chars::kw::SHROUD
                },
                ..Face::default()
            };
        }
        if card == AURA {
            return Face {
                types: 1 << 5,
                attach: gx_view::ce::part::attach::AURA,
                enchant: 1 << 3,
                name: card as u32,
                ..Face::default()
            };
        }
        if card != BEAR {
            return Face::default();
        }
        Face {
            types: 1 << 3,
            power: 2,
            toughness: 2,
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == STEAL && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
}

static PROG: Cards = Cards;

struct Log {
    ev: [Event; 8192],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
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

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
    card: u16,
}

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
            card: BEAR,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let mut o = w.step();
        for _ in 0..200 {
            match o {
                Outcome::Decision(d) if d.kind != DecisionKind::Priority => o = w.apply(&d, 0),
                _ => break,
            }
        }
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &gx_core::control::Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    /// Seats `mask` concede (CR 104.3a) through `control::game::leave`.
    fn leave(&mut self, mask: u8) -> bool {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        game::leave(&mut cx, mask).unwrap()
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// Puts a bear into zone `z` owned by `owner`, its store controller `ctl`.
    fn create_in(&mut self, z: u8, owner: u8, ctl: u8, flags: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(self.card as u32 | (owner as u32) << 24)
            .with_flags(flags);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(ctl);
        r
    }

    fn create(&mut self, owner: u8, ctl: u8) -> ObjRef {
        self.create_in(zone::battlefield(n4::N), owner, ctl, 0)
    }

    /// A resolved "gain control of `o`" effect controlled by `ctl` (613.1b).
    fn steal(&mut self, k: u32, o: ObjRef, ctl: u8) {
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine: STEAL,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut p = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut p));
        let ev = Event::new(K::CeAdd, 0).with_c(k);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &p).unwrap();
    }

    /// The layer-2 controller of `o` (D12).
    fn controller(&mut self, o: ObjRef) -> u8 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        env.derive
            .pull(&*self.g, &mut *self.d, ViewId::Chars)
            .unwrap();
        gx_view::chars::get(&self.d.view(), o.slot as usize)
            .unwrap()
            .controller()
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    fn rows(&self, from: usize, kind: K) -> impl Iterator<Item = &Event> {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .filter(move |e| e.event_kind() == Some(kind))
    }
}

fn passes(w: &mut W, n: usize) {
    for _ in 0..n {
        match w.step() {
            Outcome::Decision(d) => {
                w.apply(&d, 0);
            }
            _ => break,
        }
    }
}

/// CR 800.4a then 704.5m: seat 1 leaves; its creature ceases to exist; seat
/// 0's Aura on it is attached to nothing and must go to the graveyard at the
/// next state-based check.
#[test]
fn aura_on_a_leavers_creature_goes_to_the_graveyard() {
    let mut w = W::new(11);
    let host = w.create(1, 1);
    w.card = AURA;
    let aura = w.create(0, 0);
    w.em(Event::new(K::Attach, 0)
        .with_a(aura.to_u32())
        .with_b(host.to_u32()));
    passes(&mut w, 2);
    assert_eq!(
        w.zone(aura),
        zone::battlefield(n4::N),
        "attached and legal before"
    );
    assert!(w.leave(1 << 1));
    assert_eq!(w.zone(host), zone::NONE);
    passes(&mut w, 12);
    let s = w.g.slots[aura.slot as usize];
    assert_ne!(
        s.zone,
        zone::battlefield(n4::N),
        "704.5m: the Aura is still on the battlefield, attached to an object that ceased to exist"
    );
}

/// Control: the same Aura when the host is destroyed instead (704.5m works).
#[test]
fn aura_on_a_destroyed_creature_goes_to_the_graveyard() {
    let mut w = W::new(11);
    let host = w.create(1, 1);
    w.card = AURA;
    let aura = w.create(0, 0);
    w.em(Event::new(K::Attach, 0)
        .with_a(aura.to_u32())
        .with_b(host.to_u32()));
    passes(&mut w, 2);
    w.em(Event::zone_move(
        0,
        host.to_u32(),
        pack_dest(zone::graveyard(1), Pos::Top),
        Cause::Destroy,
    ));
    passes(&mut w, 4);
    assert_ne!(w.zone(aura), zone::battlefield(n4::N));
}

/// Undo across a split departure: a mark, the leave (several batches),
/// rollback: the store's live bytes equal the bytes before.
#[test]
fn undo_across_a_split_departure_is_exact() {
    use gx_state::event::{open_mark, rollback};
    let mut w = W::new(13);
    w.next = 100;
    for _ in 0..370 {
        w.create_in(zone::library(1), 1, 1, 0);
    }
    let _own = w.create(1, 1);
    let stolen = w.create(2, 2);
    w.steal(0, stolen, 1);
    let _lent = w.create(3, 1);
    let host = w.create(1, 1);
    w.card = AURA;
    let aura = w.create(0, 0);
    w.em(Event::new(K::Attach, 0)
        .with_a(aura.to_u32())
        .with_b(host.to_u32()));
    let mut g0 = Box::new(St::EMPTY);
    let mut d0 = Box::new(Dv::ZERO);
    gx_state::fork::n4::fork(&w.g, &w.d, &mut g0, &mut d0);
    let h = open_mark::<Full, dyn FullLog, St>(&mut w.g, &*w.log).expect("mark");
    let r = {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::leave(&mut cx, 1 << 1)
    };
    assert!(r.is_ok(), "{r:?}");
    let rb = rollback::<Full, dyn FullLog, St>(&mut w.g, &mut w.d, &mut *w.log, h, &mut [], &[]);
    assert!(rb.is_ok());
    assert!(
        gx_state::fork::n4::live_eq(&w.g, &g0),
        "store differs after undo of a split departure"
    );
}

/// Engine level: a token with two Auras dies; the next state-based check
/// makes it cease to exist (704.5d) and puts both Auras into the graveyard
/// (704.5m). The freed slot must be a clean free slot.
#[test]
fn a_dead_token_with_two_auras_leaves_a_clean_slot() {
    for order in 0..2 {
        let mut w = W::new(11);
        let (a1, a2, tok);
        if order == 0 {
            tok = w.create_in(
                zone::battlefield(n4::N),
                1,
                1,
                gx_state::event::emit::CREATE_TOKEN,
            );
            w.card = AURA;
            a1 = w.create(0, 0);
            a2 = w.create(0, 0);
        } else {
            w.card = AURA;
            a1 = w.create(0, 0);
            a2 = w.create(0, 0);
            w.card = BEAR;
            tok = w.create_in(
                zone::battlefield(n4::N),
                1,
                1,
                gx_state::event::emit::CREATE_TOKEN,
            );
        }
        w.em(Event::new(K::Attach, 0)
            .with_a(a1.to_u32())
            .with_b(tok.to_u32()));
        w.em(Event::new(K::Attach, 0)
            .with_a(a2.to_u32())
            .with_b(tok.to_u32()));
        passes(&mut w, 1);
        w.em(Event::zone_move(
            0,
            tok.to_u32(),
            pack_dest(zone::graveyard(1), Pos::Top),
            Cause::Destroy,
        ));
        passes(&mut w, 3);
        let s = w.g.slots[tok.slot as usize];
        assert_eq!(
            s.attach_head, 0,
            "order {order}: a free slot with a chain head"
        );
    }
}

fn act_rows(w: &mut W, rows: &[Event]) -> gx_core::act::Acted {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &PROG, &mut *w.x);
    gx_core::act::act::<Full, dyn FullLog, St>(
        &mut w.g,
        &mut w.d,
        &mut *w.log,
        &mut env.derive,
        rows,
        &[],
        &[],
    )
    .unwrap()
}

fn designate(w: &mut W, o: ObjRef) {
    w.em(Event::new(K::Designate, 0)
        .with_seat(gx_state::event::SEAT_NONE)
        .with_a(o.to_u32())
        .with_c(10 | 1 << 8));
}

/// W5-5, CR 903.9b: the commander's owner may put it into the command
/// zone. Seat 2's commander is under seat 1's control and is returned to
/// its owner's hand by the stack's resolution path (`act` inside a step):
/// the `Replace` frame asks seat 2.
#[test]
fn a_stolen_commander_bounced_asks_its_owner() {
    let mut w = W::new(11);
    let c = w.create(2, 1); // owner 2, controller 1
    designate(&mut w, c);
    assert_eq!(w.controller(c), 1);
    let ev = Event::zone_move(
        0,
        c.to_u32(),
        pack_dest(zone::hand(2), Pos::Top),
        Cause::Effect,
    );
    let acted = act_rows(&mut w, &[ev]);
    let mut seen = Vec::new();
    for _ in 0..4 {
        match w.step() {
            Outcome::Decision(d) => {
                seen.push((d.kind, d.seat));
                if d.kind == DecisionKind::Choose {
                    break;
                }
                w.apply(&d, 0);
            }
            _ => break,
        }
    }
    assert_eq!(
        seen.last().copied(),
        Some((DecisionKind::Choose, 2)),
        "{acted:?} {seen:?}"
    );
}

/// F3 (CR 800.4a, 113.8): an ability on the stack has no owner. Seat 0
/// leaving leaves seat 2's ability on the stack; seat 1 leaving makes its
/// own ability cease to exist (not exiled).
#[test]
fn a_departure_takes_only_the_leavers_abilities() {
    let mut w = W::new(11);
    let src2 = w.create(2, 2);
    let src1 = w.create(1, 1);
    let stack = zone::stack(n4::N);
    let push = |w: &mut W, seat: u8, src: ObjRef| {
        let slot = w.next;
        w.next += 1;
        w.em(Event::new(K::PushAbility, 0)
            .with_seat(seat)
            .with_a(slot as u32)
            .with_b(src.to_u32()))
    };
    let ab2 = push(&mut w, 2, src2);
    let ab1 = push(&mut w, 1, src1);
    assert!(w.leave(1 << 0));
    assert_eq!(
        w.zone(ab2),
        stack,
        "seat 2's ability stays when seat 0 leaves"
    );
    assert_eq!(
        w.zone(ab1),
        stack,
        "seat 1's ability stays when seat 0 leaves"
    );
    let from = w.log.n;
    assert!(w.leave(1 << 1));
    assert_eq!(w.zone(ab1), zone::NONE, "seat 1's ability ceases to exist");
    assert_eq!(w.zone(ab2), stack);
    assert!(
        w.rows(from, K::ZoneMove)
            .all(|e| e.a != ab1.to_u32() || e.cause == Cause::Cease as u8)
    );
}

/// F4 (CR 800.4a; 13 "Split departure"): when the leaver's own-zone cards
/// fit the first batch but its tail does not, the tail still runs: what it
/// controls but does not own is exiled.
#[test]
fn a_split_departure_keeps_its_tail() {
    let mut w = W::new(11);
    w.next = 100;
    let gy = zone::graveyard(1);
    for _ in 0..280 {
        w.create_in(gy, 1, 1, 0);
    }
    let stolen: Vec<ObjRef> = (0..30).map(|_| w.create(2, 1)).collect();
    assert!(w.leave(1 << 1));
    let exile = zone::exile(n4::N);
    for o in &stolen {
        assert_eq!(w.zone(*o), exile, "a leaver's controlled object is exiled");
    }
    let r = w.g.regions();
    assert!(zone::segment(r.order, r.zones, r.index, gy).is_empty());
}

fn target_ok(w: &mut W, spec: gx_prog::spell::Target, o: ObjRef, by: u8) -> bool {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &PROG, &mut *w.x);
    let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
    gx_core::target::legal(&mut cx, &spec, o.to_u32(), (by, 0), 0).unwrap()
}

/// CR 702.11b: hexproof stops opponents of the permanent's controller. Seat
/// 2's hexproof creature is under seat 1's control (a layer-2 effect, D12).
#[test]
fn hexproof_reads_the_layer_two_controller() {
    let mut w = W::new(11);
    w.card = HEX;
    let c = w.create(2, 2);
    w.steal(0, c, 1);
    assert_eq!(w.controller(c), 1, "seat 1 controls it (613.1b)");
    let spec = gx_prog::spell::Target {
        zones: 1 << 2,
        types: 1 << 3,
        players: false,
        ..Default::default()
    };
    let (by_controller, by_owner) = (target_ok(&mut w, spec, c, 1), target_ok(&mut w, spec, c, 2));
    assert!(by_controller && !by_owner);
}

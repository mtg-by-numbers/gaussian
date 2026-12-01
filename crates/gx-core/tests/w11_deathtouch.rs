//! A deathtouch mark lasts until the state check that reads it (CR 704.5h,
//! 702.2b; issue 570): the check stages one `DeathtouchSeen` per marked
//! creature in the batch that destroys, and the fold clears the mark and
//! keeps the damage. Four seats; every engine call runs armed with zero
//! allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore, open_mark, rollback};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::repl_index::stub;
use gx_view::sba_cand::{self, obj};

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
const NOT_DESTROYED: u16 = stub::NOT_DESTROYED;
const BULWARK: u16 = 102;
const WARD: u16 = 103;
const GRANT: u16 = 9;

/// Invented cards: a 2/2, a stub "players can't lose" artifact, and a 2/2
/// stub "if this would be destroyed, it isn't".
struct Cards;

const WARD_STATIC: [Static; 1] = [Static {
    routine: GRANT,
    parts: 1,
    zones: 0,
}];

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let types = match card {
            BEAR | NOT_DESTROYED | BULWARK => 1 << 3,
            WARD => 1 << 5,
            _ => 1,
        };
        let (power, toughness) = match card {
            BULWARK => (1, 4),
            BEAR | NOT_DESTROYED => (2, 2),
            _ => (0, 0),
        };
        let aura = card == WARD;
        Face {
            types,
            power,
            toughness,
            attach: if aura {
                gx_view::ce::part::attach::AURA
            } else {
                0
            },
            enchant: if aura { 1 << 3 } else { 0 },
            name: card as u32,
            ..Face::default()
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == WARD { &WARD_STATIC } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == GRANT && i == 0).then_some(Part {
            layer: layer::L6,
            op: Op::AddKeywords,
            arg: gx_view::chars::kw::INDESTRUCTIBLE,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::ATTACHED,
        })
    }
}

static PROG: Cards = Cards;

/// A `Full` log of fixed size.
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
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let o = w.step();
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    /// Answers entry 0 until `stop` holds at a decision (returned) or the game ends.
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    /// Passes until a later `Priority` frame (or any `Sba` decision) is reached.
    fn next_check(&mut self) -> Outcome {
        let Outcome::Decision(d) = self.step() else {
            panic!("no decision");
        };
        let first = self.log.n;
        let o = self.apply(&d, 0);
        self.until(o, |w, d| {
            w.posing(d) == Some(FrameKind::Sba)
                || (d.kind == DecisionKind::Priority && w.log.n > first && w.ran_step(first))
        })
    }

    /// Whether a `StepBegin` was logged since row `from`.
    fn ran_step(&self, from: usize) -> bool {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .any(|e| e.event_kind() == Some(K::StepBegin))
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// Puts `card` onto the battlefield under `owner`; `flags` 1 makes a token.
    fn create(&mut self, card: u16, owner: u8, flags: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24)
        .with_flags(flags);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    /// Logged rows of `kind` since row `from`.
    fn rows(&self, from: usize, kind: K) -> impl Iterator<Item = &Event> {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .filter(move |e| e.event_kind() == Some(kind))
    }
}

impl W {
    fn mv(&mut self, o: ObjRef, to: u8) {
        self.em(Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(to, Pos::Top),
            Cause::Effect,
        ));
    }

    fn mark(&mut self, o: ObjRef) {
        self.em(Event::new(K::MarkDamage, 0)
            .with_a(o.to_u32())
            .with_c(1)
            .with_flags(1));
    }

    fn slot(&self, o: ObjRef) -> &gx_state::store::d01_store_identity_zones::Slot {
        &self.g.slots[o.slot as usize]
    }

    fn marked(&self, o: ObjRef) -> bool {
        self.slot(o).status & status::DEATHTOUCHED != 0
    }

    /// A Ward on `host`: its static gives the host indestructible.
    fn ward(&mut self, host: ObjRef) -> ObjRef {
        let ward = self.create(WARD, 1, 0);
        self.em(Event::new(K::Attach, 0)
            .with_a(ward.to_u32())
            .with_b(host.to_u32()));
        ward
    }

    /// Whether the next check lists `o` for `check`.
    fn lists(&mut self, check: usize, o: ObjRef) -> bool {
        let c = sba_cand::pull(&*self.g, &mut *self.d, &PROG, &mut *self.x).unwrap();
        let set = c.slots(check);
        set[o.slot as usize / 8] & 1 << (o.slot % 8) != 0
    }
}

/// CR 704.5h, 702.2b: a plain creature dealt deathtouch damage is destroyed
/// at the first check as before; its batch also reads the mark.
#[test]
fn a_plain_creature_is_destroyed_at_the_first_check() {
    let mut w = W::new(21);
    let bear = w.create(BEAR, 1, 0);
    w.mark(bear);
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(bear), zone::graveyard(1));
    let dies = w
        .rows(from, K::ZoneMove)
        .find(|e| e.cause == Cause::Destroy as u8)
        .copied()
        .unwrap();
    let seen = w.rows(from, K::DeathtouchSeen).next().copied().unwrap();
    assert_eq!(seen.batch, dies.batch, "704.3: one batch");
}

/// CR 704.5h, 702.2b: an indestructible creature survives the check that
/// reads its mark; after it loses indestructible, with the damage still
/// marked, the next check leaves it alive. Damage dealt since is read.
#[test]
fn an_indestructible_creature_keeps_living_once_it_loses_the_ward() {
    let mut w = W::new(22);
    let b = w.create(BULWARK, 1, 0);
    let ward = w.ward(b);
    w.mark(b);
    assert!(w.lists(obj::DEATHTOUCH_SEEN, b));
    assert!(!w.lists(obj::DEATHTOUCH, b), "indestructible: no destroy");
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(b), zone::battlefield(n4::N));
    assert!(!w.marked(b), "the check consumed the mark");
    assert_eq!(w.slot(b).damage, 1, "the damage stays");
    w.mv(ward, zone::graveyard(1));
    assert!(!w.lists(obj::DEATHTOUCH, b));
    assert!(!w.lists(obj::DEATHTOUCH_SEEN, b));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(b), zone::battlefield(n4::N), "704.5h");
    assert_eq!(w.rows(from, K::DeathtouchSeen).count(), 0);
    // Damage dealt after the check marks it again, and is read as before.
    w.mark(b);
    assert!(w.lists(obj::DEATHTOUCH, b));
    w.next_check();
    assert_eq!(w.zone(b), zone::graveyard(1));
}

/// CR 704.5h, 614, 701.8: a creature whose destruction is replaced keeps
/// living, with the mark read; the next check does not destroy it again.
#[test]
fn a_replaced_destroy_keeps_the_creature_and_reads_the_mark_once() {
    let mut w = W::new(23);
    let c = w.create(NOT_DESTROYED, 0, 0);
    w.mark(c);
    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.zone(c), zone::battlefield(n4::N), "not destroyed");
    assert!(!w.marked(c));
    let from = w.log.n;
    w.next_check();
    assert_eq!(w.zone(c), zone::battlefield(n4::N));
    assert_eq!(w.rows(from, K::ZoneMove).count(), 0, "no second destroy");
}

/// D2, D6: rolling the store back across the check restores it byte for
/// byte, the mark included.
#[test]
fn rollback_restores_the_store_across_the_check() {
    let mut w = W::new(24);
    let b = w.create(BULWARK, 1, 0);
    w.ward(b);
    w.mark(b);
    let snap = *w.g;
    let h = open_mark::<Undo, (), St>(&mut w.g, &()).unwrap();
    let armed = gx_alloc::check::arm();
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &PROG, &mut *w.x);
    let mut o = step::<Undo, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env).unwrap();
    for _ in 0..200 {
        let Outcome::Decision(d) = o else { break };
        if w.g.slots[b.slot as usize].status & status::DEATHTOUCHED == 0 {
            break;
        }
        o = apply::<Undo, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env, d.tag, 0)
            .unwrap();
    }
    assert_eq!(armed.disarm(), 0);
    assert!(!w.marked(b), "the check ran");
    assert!(*w.g != snap);
    let mut keeps = [Event::ZERO; 4];
    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert!(*w.g == snap, "store differs after rollback");
    assert!(w.marked(b));
}

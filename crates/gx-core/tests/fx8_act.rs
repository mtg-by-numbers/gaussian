//! The combat check is part of its batch (CR 506.4; 10 "Combat check"; D4):
//! a batch whose only row attaches a control-changing Aura to an attacker
//! removes the attacker from combat in that same batch, and a stall in the
//! removal row's journal rolls the whole batch back, the attach row too.

gx_alloc::install!();

use gx_core::act;
use gx_state::event::{Event, EventKind as K, emit, emit::EmitStore, open_mark};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const BEAR: u16 = 101;
const AURA: u16 = 102;
const STEAL: u16 = 7;
const INFECT_DT: u16 = 103;
const WITHER_DT: u16 = 104;
const DT: u16 = 105;
const BIG: u16 = 106;

/// Invented cards: a 2/2; an Aura whose static gives its host to its
/// controller (layer 2).
struct Cards;

const AURA_STATIC: [Static; 1] = [Static {
    routine: STEAL,
    parts: 1,
    zones: 0,
}];

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            BEAR => Face {
                types: 1 << 3,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            },
            AURA => Face {
                types: 1 << 5,
                attach: gx_view::ce::part::attach::AURA,
                enchant: 1 << 3,
                name: u32::from(card),
                ..Face::default()
            },
            INFECT_DT | WITHER_DT | DT | BIG => {
                use gx_view::chars::kw;
                let keywords = match card {
                    INFECT_DT => kw::INFECT | kw::DEATHTOUCH,
                    WITHER_DT => kw::WITHER | kw::DEATHTOUCH,
                    DT => kw::DEATHTOUCH,
                    _ => 0,
                };
                let (p, t) = if card == BIG { (3, 3) } else { (1, 1) };
                Face {
                    types: 1 << 3,
                    power: p,
                    toughness: t,
                    keywords,
                    name: u32::from(card),
                    ..Face::default()
                }
            }
            _ => Face::default(),
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == AURA { &AURA_STATIC } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == STEAL && i == 0).then_some(Part {
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::ATTACHED,
        })
    }
}

static PROG: Cards = Cards;

struct Log {
    ev: Vec<Event>,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if self.ev.len() < self.ev.capacity() {
            self.ev.push(*ev);
        }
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
    log: Log,
    next: u16,
}

impl W {
    fn new() -> W {
        W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log {
                ev: Vec::with_capacity(1 << 16),
            },
            next: 0,
        }
    }

    fn em(&mut self, ev: Event) -> Result<ObjRef, gx_state::event::emit::EmitError> {
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[])
    }

    fn create(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = self.em(ev).unwrap();
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        self.g.slots[usize::from(r.slot)].status &= !status::SICK;
        r
    }

    fn live_combatants(&mut self) -> usize {
        self.g
            .regions()
            .combatants
            .iter()
            .filter(|c| c.obj != 0)
            .count()
    }

    /// Seat 0's attacker, seat 1's Aura; the attacker attacks seat 1.
    fn scene() -> (W, ObjRef, ObjRef) {
        let mut w = W::new();
        let bear = w.create(BEAR, 0);
        let aura = w.create(AURA, 1);
        w.em(Event::new(K::DeclareAttacker, 1)
            .with_a(bear.to_u32())
            .with_b(1))
            .unwrap();
        assert_eq!(w.live_combatants(), 1);
        (w, bear, aura)
    }

    /// One `act` batch that attaches `aura` to `bear`.
    fn attach(&mut self, aura: ObjRef, bear: ObjRef) -> Result<(), act::ActError> {
        let ev = Event::new(K::Attach, 0)
            .with_a(aura.to_u32())
            .with_b(bear.to_u32());
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        act::act::<Full, Log, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            &[ev],
            &[],
            &[],
        )
        .map(|_| ())
    }
}

/// CR 506.4, 613.1b: the Aura's layer-2 static takes the attacker from its
/// controller; the row that attaches it is the batch's only row, yet the
/// attacker leaves combat in that batch, under the batch's id.
#[test]
fn an_attach_that_steals_an_attacker_removes_it_in_the_same_batch() {
    let (mut w, bear, aura) = W::scene();
    let from = w.log.ev.len();
    let armed = gx_alloc::check::arm();
    let r = w.attach(aura, bear);
    assert_eq!(armed.disarm(), 0);
    r.unwrap();
    let rows = &w.log.ev[from..];
    let att = rows
        .iter()
        .find(|e| e.event_kind() == Some(K::Attach))
        .expect("attached");
    let rem = rows
        .iter()
        .find(|e| e.event_kind() == Some(K::RemoveFromCombat) && e.a == bear.to_u32())
        .expect("removed from combat");
    assert_eq!(rem.batch, att.batch, "one batch (506.4)");
    assert_eq!(w.live_combatants(), 0);
}

/// D6: with the mark buffer nearly full, a batch whose attach row fits but
/// whose removal row does not leaves the store as it found it (no attach
/// without the removal). Swept over the fill, so one step lands in the
/// window; every failure is checked.
#[test]
fn a_stalled_removal_row_rolls_the_whole_batch_back() {
    let fill = |w: &mut W, k: usize| -> bool {
        let o = w.g.obj(0).unwrap().to_u32();
        let ev = if k.is_multiple_of(2) {
            Event::tap(0, o)
        } else {
            Event::untap(0, o)
        };
        w.em(ev).is_ok()
    };
    let scene = |n: usize| {
        let (mut w, bear, aura) = W::scene();
        open_mark::<Full, Log, St>(&mut *w.g, &w.log).unwrap();
        for k in 0..n {
            assert!(fill(&mut w, k));
        }
        (w, bear, aura)
    };
    // The number of fillers the buffer takes.
    let (mut w, _, _) = scene(0);
    let mut cap = 0;
    while fill(&mut w, cap) {
        cap += 1;
    }
    let (mut failed, mut passed) = (0, 0);
    for n in cap.saturating_sub(80)..=cap {
        let (mut w, bear, aura) = scene(n);
        let (slots, combat, header) = (w.g.slots, w.g.combatants, w.g.header);
        let r = w.attach(aura, bear);
        if r.is_err() {
            failed += 1;
            assert!(
                w.g.slots == slots && w.g.combatants == combat && w.g.header == header,
                "fill {n}: the failed batch left the store as it was"
            );
        } else {
            passed += 1;
        }
    }
    assert!(
        failed > 0 && passed > 0,
        "the sweep crosses the stall: {failed} {passed}"
    );
}

impl W {
    /// `src` deals `n` damage to `to`, as one batch.
    fn damage(&mut self, src: ObjRef, to: ObjRef, n: u32) {
        let ev = Event::new(K::DamageDealt, 0)
            .with_a(src.to_u32())
            .with_b(to.to_u32())
            .with_c(n);
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = act::act::<Full, Log, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            &[ev],
            &[],
            &[],
        );
        assert_eq!(armed.disarm(), 0);
        r.unwrap();
    }

    /// Whether the next state-based check lists `o` as dying of deathtouch
    /// damage (CR 704.5h).
    fn deathtouch_candidate(&mut self, o: ObjRef) -> bool {
        let c = gx_view::sba_cand::pull(&*self.g, &mut *self.d, &PROG, &mut *self.x).unwrap();
        let set = c.slots(gx_view::sba_cand::obj::DEATHTOUCH);
        set.get(usize::from(o.slot) / 8)
            .is_some_and(|b| b & (1 << (o.slot % 8)) != 0)
    }
}

/// CR 702.2b, 704.5h, 120.3d: a deathtouch source with infect or wither
/// deals its damage as -1/-1 counters, and the creature it dealt that to
/// still dies at the next check; a plain deathtouch source still does.
#[test]
fn deathtouch_counts_when_the_damage_is_dealt_as_counters() {
    for (card, counters) in [(INFECT_DT, true), (WITHER_DT, true), (DT, false)] {
        let mut w = W::new();
        let src = w.create(card, 0);
        let big = w.create(BIG, 1);
        assert!(!w.deathtouch_candidate(big));
        w.damage(src, big, 1);
        let s = w.g.slots[usize::from(big.slot)];
        assert_ne!(s.status & status::DEATHTOUCHED, 0, "card {card}: flagged");
        assert_eq!(s.damage == 0, counters, "card {card}: damage or counters");
        assert!(
            w.deathtouch_candidate(big),
            "card {card}: destroyed at the check"
        );
    }
}

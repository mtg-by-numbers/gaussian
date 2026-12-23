//! A permanent that does not untap during its controller's untap step
//! (CR 502.3): the rules-layer spare bit keeps it tapped through the step,
//! and once the static that grants the rule is gone it untaps at the next
//! one. A permanent without the bit untaps as usual.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};

type St = n4::Store;
type Dv = n4::Derived;

const HOST: u16 = 101;
const PLAIN: u16 = 102;
const SOURCE: u16 = 103;
/// The rules part's op argument: bit 4 of the part's `arg` is the signature's
/// spare byte (`ch_flag::RULE_SPARE_SHIFT`), whose bit 0 is "does not untap".
const CANT_UNTAP_ARG: u64 = 1 << 4;
/// The source's one rules part.
const ROUTINE: u16 = 7;

const SOURCE_STATIC: [Static; 1] = [Static {
    routine: ROUTINE,
    parts: 1,
    zones: 0,
}];

/// Invented cards: an artifact host, a plain creature, and a source whose
/// static grants the rule to artifact creatures its controller controls.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power, toughness) = match card {
            HOST => (CREATURE | ARTIFACT, 2, 2),
            PLAIN => (CREATURE, 2, 2),
            SOURCE => (ENCHANTMENT, 0, 0),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == SOURCE { &SOURCE_STATIC } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == ROUTINE && i == 0).then_some(Part {
            ext: 0,
            layer: layer::RULES,
            op: Op::Rule,
            arg: CANT_UNTAP_ARG,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any: ARTIFACT,
                ctl: Rel::You,
                other: false,
                attached: false,
            },
        })
    }
    fn has_rules(&self) -> bool {
        true
    }
}

static PROG: Cards = Cards;

struct Log {
    rows: Vec<(u8, u32, u8)>,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if self.rows.len() < self.rows.capacity() {
            self.rows.push((ev.kind, ev.a, ev.batch as u8));
        }
    }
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

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    next: u32,
}

const DECK: [u16; 30] = [1; 30];

impl W {
    fn new() -> W {
        let mut w = W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log {
                rows: Vec::with_capacity(8192),
            },
            next: 500,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            0,
        )
        .unwrap()
    }

    /// Card `card` on the battlefield under `ctl`; its object.
    fn create(&mut self, card: u16, ctl: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let ev = Event::zone_move(0, slot, to, Cause::Create)
            .with_b(u32::from(card) | u32::from(ctl) << 24);
        let o = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap();
        self.g.slots[o.slot as usize].set_controller(ctl);
        o
    }

    fn tap(&mut self, o: ObjRef) {
        let ev = Event::tap(0, o.to_u32());
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap();
    }

    fn destroy(&mut self, o: ObjRef) {
        let ev = Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(zone::graveyard(0), Pos::Top),
            Cause::Destroy,
        );
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap();
    }

    fn tapped(&self, o: ObjRef) -> bool {
        self.g.slots[o.slot as usize].status & status::TAPPED != 0
    }

    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    /// Passes until `seat`'s next turn begins and reaches its first priority.
    fn next_turn_priority(&mut self, mut d: Decision, seat: u8) -> Decision {
        let from = self.log.rows.len();
        let began = |w: &W| w.log.rows[from..].iter().any(|r| r.0 == K::TurnBegin as u8);
        for _ in 0..10_000 {
            let live = self.active();
            if d.kind == DecisionKind::Priority && d.seat == seat && live == seat && began(self) {
                return d;
            }
            d = decision(self.apply(&d));
        }
        panic!("no next turn for seat {seat}");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// CR 502.3: the host stays tapped through its controller's untap step while
/// the source grants the rule, a plain creature untaps, and the host untaps
/// at the following untap step once the source has left.
#[test]
fn the_rule_holds_the_host_tapped_until_the_source_leaves() {
    let mut w = W::new();
    let mut d = decision(w.step());
    for _ in 0..2000 {
        if d.kind == DecisionKind::Priority {
            break;
        }
        d = decision(w.apply(&d));
    }
    let a = d.seat;
    let b = (a + 1) % 4;

    let host = w.create(HOST, b);
    w.tap(host);
    let plain = w.create(PLAIN, b);
    w.tap(plain);
    let source = w.create(SOURCE, b);

    let armed = gx_alloc::check::arm();
    let d = w.next_turn_priority(d, b);
    assert_eq!(armed.disarm(), 0, "the untap step allocated");
    assert_eq!(d.seat, b, "seat B's turn");
    assert!(w.tapped(host), "the rule keeps the host tapped");
    assert!(!w.tapped(plain), "a permanent without the bit untaps");

    w.destroy(source);
    let armed = gx_alloc::check::arm();
    let d = w.next_turn_priority(d, b);
    assert_eq!(armed.disarm(), 0, "the next untap step allocated");
    assert_eq!(d.seat, b, "seat B's next turn");
    assert!(!w.tapped(host), "once the effect is gone the host untaps");
}

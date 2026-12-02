//! The `Sba` pass's staging walk and two departures in the middle of a pass
//! (docs/hld/09-sba.md "Algorithms"; CR 704.3, 704.5j, 704.5m, 800.4a,
//! 117.5, 903.9a). Invented cards only. Every engine call runs armed with
//! zero allocations.
//!
//! - The staged batch of a board wipe and of a mixed pass (lethal damage,
//!   zero toughness, an Aura with no host, a legend pair, 704.5q counters
//!   and a commander return), at four and eight seats, equals row for row
//!   what the full scan of every slot for every check stages
//!   ([`reference`], the pass before the word walk; issue 351).
//! - A legend whose control a departure hands back to its owner is decided
//!   by the owner's 704.5j choice, not by the pass (issue 348).
//! - A seat that concedes at its commander offer does not cost the next
//!   SBA check: the departure's 704.5m Aura goes before priority (issue 386).
//! - The same in the cleanup, at a 704.5j legend choice: the departure
//!   marks the cleanup's `Step` frame, so its 514.3a check runs again after
//!   the emptied pass and the active seat receives priority (#503).
//! - The pass's set walk yields no bit at or past the slot high-water mark,
//!   also inside the last word it reads (#535).

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, designation, emit, emit::EmitStore};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::{CounterCell, Slot};
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d09_sba::SbaFrame;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::sba_cand::{self, OBJ_BUILT, OBJ_CHECKS, SEAT_CHECKS, SeatCheck, counter, obj};

const BEAR: u16 = 101;
const ZERO: u16 = 102;
const LEGEND: u16 = 103;
/// An Aura with "enchant creature".
const AURA: u16 = 106;
/// Routine of a layer-2 "gain control of it" to the effect's controller.
const STEAL: u16 = 7;

/// Invented cards: a 2/2, a 0/0, a legendary 2/2 and an Aura; routine
/// [`STEAL`] gives control of its object to the effect's controller.
struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        let creature = 1 << 3;
        let (supertypes, power, toughness) = match card {
            BEAR => (0, 2, 2),
            ZERO => (0, 0, 0),
            LEGEND => (1 << 1, 2, 2),
            AURA => {
                return Face {
                    types: 1 << 5,
                    attach: gx_view::ce::part::attach::AURA,
                    enchant: creature,
                    name: card as u32,
                    ..Face::default()
                };
            }
            _ => return Face::default(),
        };
        Face {
            types: creature,
            supertypes,
            power,
            toughness,
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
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
            filter: Filter::SELF,
        })
    }
}

static PROG: Cards = Cards;

/// A `Full` log of fixed size.
pub struct Log {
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

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

/// What the pass reads to stage its batch, copied at one moment: the
/// frame's object sets and seat masks, the decided commanders, the slots.
pub struct Snap {
    sets: Vec<Vec<u8>>,
    seats: [u8; SEAT_CHECKS],
    decided: u16,
    losers: u8,
    slots: Vec<Slot>,
    spill: Vec<CounterCell>,
    n: usize,
}

/// The pass's staging before the word walk (issue 351): every slot tested
/// for every check, in check then slot order, the same filters and rows.
fn reference(p: &Snap) -> Vec<Event> {
    let mut out = Vec::new();
    for seat in 0..p.n.min(8) {
        let m = u32::from(p.decided >> (2 * seat) & 3);
        if m != 0 {
            out.push(
                Event::new(K::Undesignate, 0)
                    .with_seat(seat as u8)
                    .with_c(u32::from(designation::CMDR_RETURN) | m << 8),
            );
        }
    }
    let drew = p.seats[SeatCheck::DrewEmpty as usize];
    if drew != 0 {
        out.push(Event::new(K::SbaChecked, 0).with_a(u32::from(drew)));
    }
    if let Some(set) = p.sets.get(obj::DEATHTOUCH_SEEN) {
        for (si, s) in p.slots.iter().enumerate() {
            if set.get(si / 8).is_some_and(|b| b & (1 << (si % 8)) != 0) && s.zone != zone::NONE {
                let o = ObjRef {
                    slot: si as u16,
                    incarnation: s.incarnation,
                };
                out.push(Event::new(K::DeathtouchSeen, 0).with_a(o.to_u32()));
            }
        }
    }
    let exile = zone::exile(p.n);
    let has = |set: &[u8], i: usize| set.get(i / 8).is_some_and(|b| b & (1 << (i % 8)) != 0);
    let mut moved = vec![0u8; p.slots.len() / 8];
    for phase in 0..3u8 {
        for (c, set) in p.sets.iter().enumerate() {
            let stays = matches!(c, obj::COUNTERS | obj::EQUIPMENT | obj::UNATTACHABLE);
            if u8::from(!stays) + u8::from(matches!(c, obj::LETHAL | obj::DEATHTOUCH)) != phase {
                continue;
            }
            let elsewhere = matches!(c, obj::TOKEN_GONE | obj::COPY_GONE | obj::COMMANDER_RETURN);
            for (si, s) in p.slots.iter().enumerate() {
                if !has(set, si)
                    || has(&moved, si)
                    || s.zone == zone::NONE
                    || (s.zone == exile && !elsewhere)
                {
                    continue;
                }
                let o = ObjRef {
                    slot: si as u16,
                    incarnation: s.incarnation,
                }
                .to_u32();
                if c == obj::COUNTERS {
                    let k = sba_cand::counters_in(&p.spill, s, counter::PLUS_ONE)
                        .min(sba_cand::counters_in(&p.spill, s, counter::MINUS_ONE));
                    for id in [counter::PLUS_ONE, counter::MINUS_ONE] {
                        out.push(
                            Event::new(K::RemoveCounters, 0)
                                .with_a(o)
                                .with_c(id as u32 | k.min(0xFFFF) << 8),
                        );
                    }
                } else if stays {
                    out.push(Event::new(K::Unattach, 0).with_a(o));
                } else {
                    let grave = pack_dest(zone::graveyard(s.owner() as usize), Pos::Top);
                    let (to, cause) = match c {
                        obj::COMMANDER_RETURN => {
                            (pack_dest(zone::command(p.n), Pos::Top), Cause::Sba)
                        }
                        obj::TOKEN_GONE | obj::COPY_GONE => {
                            (pack_dest(zone::NONE, Pos::Top), Cause::Cease)
                        }
                        obj::TOUGHNESS | obj::LOYALTY | obj::LEGEND | obj::AURA | obj::ROLE => {
                            (grave, Cause::Sba)
                        }
                        obj::LETHAL | obj::DEATHTOUCH => (grave, Cause::Destroy),
                        _ => continue,
                    };
                    out.push(Event::zone_move(0, o, to, cause));
                    moved[si / 8] |= 1 << (si % 8);
                }
            }
        }
    }
    if p.losers != 0 {
        out.push(Event::new(K::SeatLeaves, 0).with_b(u32::from(p.losers)));
    }
    out
}

/// One world per seat layout (n4, n8): the same harness, its own types.
macro_rules! world {
    ($m:ident) => {
        pub mod $m {
            use super::*;
            use gx_state::scratch::$m::Scratch;
            use gx_state::store::$m;
            pub type St = $m::Store;
            pub const N: usize = $m::N;

            pub struct W {
                pub g: Box<St>,
                pub d: Box<$m::Derived>,
                pub x: Box<Scratch>,
                pub log: Box<Log>,
                next: u16,
            }

            impl W {
                /// A game of format row `format` at its first priority decision.
                pub fn new(seed: u64, format: u8) -> W {
                    let mut g = Box::new(St::EMPTY);
                    g.set_rng(&Xoshiro256::from_seed(seed));
                    let mut w = W {
                        g,
                        d: Box::new($m::Derived::ZERO),
                        x: Box::new(Scratch::ZERO),
                        log: Box::new(Log {
                            ev: [Event::ZERO; 8192],
                            n: 0,
                        }),
                        next: 600,
                    };
                    let decks: Vec<&[u16]> = (0..N).map(|_| &DECK[..]).collect();
                    w.with(|cx| {
                        game::start(
                            cx,
                            &Setup {
                                decks: &decks,
                                life: 20,
                                format,
                            },
                        )
                        .unwrap()
                    });
                    let o = w.step();
                    w.until(o, |_, d| d.kind == DecisionKind::Priority);
                    w
                }

                pub fn with<R>(
                    &mut self,
                    f: impl FnOnce(&mut Ctx<'_, '_, Full, Log, St, StoreRng>) -> R,
                ) -> R {
                    let mut src = StoreRng;
                    let mut env = Env::new(&mut src, &PROG, &mut *self.x);
                    let mut cx = Ctx::<Full, Log, St, StoreRng>::new(
                        &mut *self.g,
                        &mut *self.d,
                        &mut *self.log,
                        &mut env,
                    );
                    f(&mut cx)
                }

                pub fn step(&mut self) -> Outcome {
                    let mut src = StoreRng;
                    let mut env = Env::new(&mut src, &PROG, &mut *self.x);
                    step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env)
                        .unwrap()
                }

                pub fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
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

                /// Answers entry 0 until `stop` holds at a decision (returned).
                pub fn until(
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

                pub fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
                    let r = self.g.regions();
                    frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
                }

                /// Passes priority (entry 0) up to the next decision the
                /// `Sba` frame poses, or to the next seat's priority.
                pub fn to_sba_choice(&mut self) -> Decision {
                    let Outcome::Decision(d) = self.step() else {
                        panic!("no decision");
                    };
                    let o = self.apply(&d, 0);
                    let o = self.until(o, |w, d| w.posing(d) == Some(FrameKind::Sba));
                    match o {
                        Outcome::Decision(d) => d,
                        other => panic!("{other:?}"),
                    }
                }

                pub fn em(&mut self, ev: Event) -> ObjRef {
                    emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[])
                        .unwrap()
                }

                /// Puts `card` onto the battlefield, owned and controlled by `owner`.
                pub fn create(&mut self, card: u16, owner: u8) -> ObjRef {
                    let slot = self.next;
                    self.next += 1;
                    let ev = Event::zone_move(
                        0,
                        slot as u32,
                        pack_dest(zone::battlefield(N), Pos::Bottom),
                        Cause::Create,
                    )
                    .with_b(card as u32 | (owner as u32) << 24);
                    let r = self.em(ev);
                    self.g.slots[r.slot as usize].set_controller(owner);
                    r
                }

                /// A creature of `owner` marked as its commander 0, put into
                /// its graveyard: the 903.9a return is pending (09).
                pub fn dead_commander(&mut self, owner: u8) -> ObjRef {
                    let c = self.create(BEAR, owner);
                    self.em(Event::new(K::Designate, 0)
                        .with_a(c.to_u32())
                        .with_c(u32::from(designation::COMMANDER) | 1 << 8));
                    self.em(Event::zone_move(
                        0,
                        c.to_u32(),
                        pack_dest(zone::graveyard(owner as usize), Pos::Top),
                        Cause::Sba,
                    ))
                }

                /// A resolved "gain control of `o`" effect controlled by `ctl`.
                pub fn steal(&mut self, k: u32, o: ObjRef, ctl: u8) {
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
                    emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &p)
                        .unwrap();
                }

                pub fn zone(&self, o: ObjRef) -> u8 {
                    self.g.slots[o.slot as usize].zone
                }

                /// A board for every check the pass stages: on each seat's
                /// side, creatures with lethal damage (one deathtouched, one
                /// with +1/+1 and -1/-1 counters) and a 0/0; with `mixed`,
                /// also an Aura with no host and seat 1's two legends.
                pub fn board(&mut self, mixed: bool) -> Option<(ObjRef, ObjRef)> {
                    for seat in 0..N as u8 {
                        for i in 0..5u32 {
                            let b = self.create(BEAR, seat);
                            self.em(damage(b, 2 + i % 2, false));
                        }
                        let dt = self.create(BEAR, seat);
                        self.em(damage(dt, 1, true));
                        let k = self.create(BEAR, seat);
                        self.em(counters(k, counter::PLUS_ONE, 2));
                        self.em(counters(k, counter::MINUS_ONE, 1));
                        if seat % 2 == 0 {
                            self.em(damage(k, 3, false));
                        }
                        self.create(ZERO, seat);
                    }
                    if !mixed {
                        return None;
                    }
                    self.create(AURA, 2);
                    let a = self.create(LEGEND, 1);
                    let b = self.create(LEGEND, 1);
                    self.em(damage(b, 2, false));
                    Some((a, b))
                }

                /// The pass's inputs, read from the `Sba` frame at `at`.
                pub fn snap(&mut self, at: u16) -> Snap {
                    let r = self.g.regions();
                    let sb = r.slots.len() / 8;
                    let base = at as usize + SbaFrame::SIZE;
                    let sets = (0..OBJ_CHECKS)
                        .map(|c| r.frames[base + c * sb..base + (c + 1) * sb].to_vec())
                        .collect();
                    let m = base + OBJ_CHECKS * sb;
                    let mut seats = [0u8; SEAT_CHECKS];
                    seats.copy_from_slice(&r.frames[m..m + SEAT_CHECKS]);
                    let d = m + SEAT_CHECKS;
                    let decided = u16::from_le_bytes([r.frames[d], r.frames[d + 1]]);
                    Snap {
                        sets,
                        seats,
                        decided,
                        losers: 0,
                        slots: r.slots.to_vec(),
                        spill: r.counter_spill.to_vec(),
                        n: N,
                    }
                }

                /// The pass's inputs as its gather would copy them: the
                /// built checks' `sba_cand` sets and the live seats' masks.
                pub fn snap_gather(&mut self) -> Snap {
                    let mut src = StoreRng;
                    let mut env = Env::new(&mut src, &PROG, &mut *self.x);
                    let cand = sba_cand::pull(
                        &*self.g,
                        &mut *self.d,
                        &env.derive.prog,
                        &mut env.derive.work,
                    )
                    .unwrap();
                    let sb = self.g.slots.len() / 8;
                    let sets = (0..OBJ_CHECKS)
                        .map(|c| {
                            if OBJ_BUILT & (1 << c) != 0 {
                                cand.slots(c)[..sb].to_vec()
                            } else {
                                vec![0; sb]
                            }
                        })
                        .collect();
                    let mut seats = [0u8; SEAT_CHECKS];
                    seats[SeatCheck::DrewEmpty as usize] = cand.seats(SeatCheck::DrewEmpty);
                    let r = self.g.regions();
                    Snap {
                        sets,
                        seats,
                        decided: 0,
                        losers: 0,
                        slots: r.slots.to_vec(),
                        spill: r.counter_spill.to_vec(),
                        n: N,
                    }
                }

                /// The first `n` staged rows of the last batch.
                pub fn staged(&self, n: usize) -> Vec<Event> {
                    self.x.staged[..n].to_vec()
                }

                /// Zeroes the staging rows, so a batch's length can be read
                /// back: the row after its last stays zero (REVIEW-422 F6).
                pub fn clear_staged(&mut self) {
                    self.x.staged.fill(Event::ZERO);
                }

                /// The staged batch is exactly `want`: no row past it.
                pub fn assert_staged(&self, want: &[Event]) {
                    assert_eq!(self.staged(want.len()), want);
                    assert_eq!(self.x.staged[want.len()], Event::ZERO, "a row past the batch");
                }
            }
        }
    };
}

world!(n4);
world!(n8);

fn damage(o: ObjRef, n: u32, deathtouch: bool) -> Event {
    Event::new(K::MarkDamage, 0)
        .with_a(o.to_u32())
        .with_c(n)
        .with_flags(deathtouch as u8)
}

fn counters(o: ObjRef, id: u8, n: u32) -> Event {
    Event::new(K::AddCounters, 0)
        .with_a(o.to_u32())
        .with_c(id as u32 | n << 8)
}

/// Every check's rows: there is something to compare.
fn assert_rich(want: &[Event], seats: usize) {
    let moves = want
        .iter()
        .filter(|e| e.event_kind() == Some(K::ZoneMove))
        .count();
    let removes = want
        .iter()
        .filter(|e| e.event_kind() == Some(K::RemoveCounters))
        .count();
    assert!(moves >= 7 * seats, "{moves} moves");
    assert_eq!(removes, 2 * seats, "704.5q: two rows per slot");
}

macro_rules! board_wipe {
    ($name:ident, $m:ident, $format:expr) => {
        /// Issue 351: a board wipe's batch (704.5f, 704.5g, 704.5h, 704.5q
        /// on every seat's side) is staged row for row as the full scan.
        #[test]
        fn $name() {
            let mut w = $m::W::new(31, $format);
            w.board(false);
            let Outcome::Decision(d) = w.step() else {
                panic!("no decision");
            };
            let want = reference(&w.snap_gather());
            assert_rich(&want, $m::N);
            w.clear_staged();
            let armed = gx_alloc::check::arm();
            w.apply(&d, 0);
            assert_eq!(armed.disarm(), 0);
            w.assert_staged(&want);
        }
    };
}

board_wipe!(board_wipe_stages_as_the_full_scan_at_four_seats, n4, 0);
board_wipe!(board_wipe_stages_as_the_full_scan_at_eight_seats, n8, 1);

macro_rules! mixed_batch {
    ($name:ident, $m:ident, $format:expr) => {
        /// Issue 351: a mixed pass (the board wipe, an Aura with no host
        /// (704.5m), seat 1's legend pair (704.5j: the kept one has lethal
        /// damage too) and seat 3's commander return (903.9a)), read from
        /// the frame at its last choice, is staged row for row as the full
        /// scan. Eight seats play Brawl (format row 1): Commander is four seats.
        #[test]
        fn $name() {
            let mut w = $m::W::new(32, $format);
            let (a, b) = w.board(true).unwrap();
            let cmdr = w.dead_commander(3);
            let armed = gx_alloc::check::arm();
            let legend = w.to_sba_choice();
            assert_eq!((legend.seat, legend.count), (1, 2), "704.5j");
            let offer = w.apply(&legend, 1);
            let Outcome::Decision(offer) = offer else {
                panic!("{offer:?}");
            };
            assert_eq!(w.posing(&offer), Some(FrameKind::Sba));
            assert_eq!((offer.seat, offer.count), (3, 2), "903.9a");
            assert_eq!(armed.disarm(), 0);
            let mut snap = w.snap(offer.frame);
            // CHOOSE | 1: it goes to the command zone (decided, bit kept).
            snap.decided |= 1 << (2 * 3);
            let want = reference(&snap);
            assert_rich(&want, $m::N);
            w.clear_staged();
            let armed = gx_alloc::check::arm();
            w.apply(&offer, 1);
            assert_eq!(armed.disarm(), 0);
            w.assert_staged(&want);
            assert_eq!(w.zone(a), zone::graveyard(1), "not kept");
            assert_eq!(w.zone(b), zone::graveyard(1), "kept, then 704.5g");
            assert_eq!(w.zone(cmdr), zone::command($m::N), "903.9a");
        }
    };
}

mixed_batch!(mixed_pass_stages_as_the_full_scan_at_four_seats, n4, 0);
mixed_batch!(mixed_pass_stages_as_the_full_scan_at_eight_seats, n8, 1);

/// Issue 348, CR 704.5j, 800.4a: seat 2 controls seat 1's stolen legend and
/// its own of the same name, while seat 1 holds a third. Seat 2 concedes at
/// its 704.5j choice: its legend ceases, the control effect ends and the
/// stolen legend returns to seat 1. Seat 1 now controls two legends of one
/// name and is asked which to keep; the pass does not decide for it.
#[test]
fn a_legend_returned_by_a_departure_is_its_owners_choice() {
    let mut w = n4::W::new(33, 0);
    let stolen = w.create(LEGEND, 1);
    w.steal(0, stolen, 2);
    let own = w.create(LEGEND, 2);
    let held = w.create(LEGEND, 1);
    let armed = gx_alloc::check::arm();
    let d = w.to_sba_choice();
    assert_eq!((d.seat, d.kind, d.count), (2, DecisionKind::Choose, 2));
    assert!(w.with(|cx| game::leave(cx, 1 << 2).unwrap()));
    let o = w.step();
    assert_eq!(armed.disarm(), 0);
    let Outcome::Decision(e) = o else {
        panic!("{o:?}");
    };
    assert_eq!(w.zone(own), zone::NONE, "800.4a: it ceased");
    assert_eq!(w.zone(stolen), zone::battlefield(4), "800.4a: it returned");
    assert_eq!(w.posing(&e), Some(FrameKind::Sba), "704.5j: still a choice");
    assert_eq!((e.seat, e.kind, e.count), (1, DecisionKind::Choose, 2));
    let armed = gx_alloc::check::arm();
    let o = w.apply(&e, 0);
    assert_eq!(armed.disarm(), 0);
    let Outcome::Decision(next) = o else {
        panic!("{o:?}");
    };
    assert_eq!(next.kind, DecisionKind::Priority, "the choice is made once");
    let kept = [stolen, held]
        .iter()
        .filter(|&&o| w.zone(o) == zone::battlefield(4))
        .count();
    assert_eq!(kept, 1, "one kept, the other to its owner's graveyard");
    assert!(
        [stolen, held]
            .iter()
            .any(|&o| w.zone(o) == zone::graveyard(1))
    );
}

/// Issue 386, CR 117.5, 704.3, 800.4a: seat 1 concedes while the `Sba`
/// frame holds its commander offer. The departure leaves seat 2's Aura,
/// which enchanted seat 1's creature, attached to nothing: the Aura goes
/// to its owner's graveyard before any seat receives priority.
#[test]
fn a_concession_at_the_commander_offer_keeps_the_next_check() {
    let mut w = n4::W::new(34, 0);
    let host = w.create(BEAR, 1);
    let aura = w.create(AURA, 2);
    w.em(Event::new(K::Attach, 0)
        .with_a(aura.to_u32())
        .with_b(host.to_u32()));
    w.dead_commander(1);
    let armed = gx_alloc::check::arm();
    let offer = w.to_sba_choice();
    assert_eq!(
        (offer.seat, offer.kind),
        (1, DecisionKind::Choose),
        "903.9a"
    );
    assert!(w.with(|cx| game::leave(cx, 1 << 1).unwrap()));
    let o = w.step();
    assert_eq!(armed.disarm(), 0);
    let Outcome::Decision(next) = o else {
        panic!("{o:?}");
    };
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w.zone(host), zone::NONE, "800.4a");
    assert_eq!(w.zone(aura), zone::graveyard(2), "704.5m before priority");
}

/// #503; CR 514.3a, 704.3, 704.5j, 704.5m, 800.4a. In the cleanup, the
/// 514.3a check asks seat L which of its two legends to keep. L concedes at
/// that choice: its legends and its creature cease, so the rebuilt pass
/// performs nothing, and seat O's Aura, which enchanted L's creature, is on
/// nothing. The cleanup checks again, puts the Aura into O's graveyard and
/// gives the active seat priority in the cleanup (514.3a), not the next
/// turn's first priority.
#[test]
fn a_concession_at_a_cleanup_legend_choice_keeps_the_next_check() {
    let mut w = n4::W::new(35, 0);
    let o = w.step();
    let o = w.until(o, |w, d| {
        let a = step::active(&mut *w.g);
        d.kind == DecisionKind::Priority
            && w.g.turn_plan.cursor == step::id::END
            && d.seat == (a + N4 - 1) % N4
    });
    let Outcome::Decision(last) = o else {
        panic!("{o:?}");
    };
    let a = step::active(&mut *w.g);
    let (leaver, other) = ((a + 1) % N4, (a + 2) % N4);
    let host = w.create(BEAR, leaver);
    let aura = w.create(AURA, other);
    w.em(Event::new(K::Attach, 0)
        .with_a(aura.to_u32())
        .with_b(host.to_u32()));
    let pair = [w.create(LEGEND, leaver), w.create(LEGEND, leaver)];
    let o = w.apply(&last, 0);
    // Discards to hand size (514.1) answer entry 0.
    let o = w.until(o, |w, d| w.posing(d) == Some(FrameKind::Sba));
    let Outcome::Decision(choice) = o else {
        panic!("{o:?}");
    };
    assert_eq!(w.g.turn_plan.cursor, step::id::CLEANUP);
    assert_eq!(
        (choice.seat, choice.kind, choice.count),
        (leaver, DecisionKind::Choose, 2),
        "704.5j"
    );
    let armed = gx_alloc::check::arm();
    assert!(w.with(|cx| game::leave(cx, 1 << leaver).unwrap()));
    let o = w.step();
    assert_eq!(armed.disarm(), 0);
    let Outcome::Decision(next) = o else {
        panic!("{o:?}");
    };
    assert!(pair.iter().all(|&l| w.zone(l) == zone::NONE), "800.4a");
    assert_eq!(w.zone(host), zone::NONE, "800.4a");
    assert_eq!(
        w.g.turn_plan.cursor,
        step::id::CLEANUP,
        "514.3a: priority in the cleanup"
    );
    assert_eq!((next.seat, next.kind), (a, DecisionKind::Priority));
    assert_eq!(w.zone(aura), zone::graveyard(other as usize), "704.5m");
}

/// #535 item 3: `sba::bits` yields the set bits below `hi` and none at or
/// past it, also those in the last 64-slot word it reads.
#[test]
fn the_set_walk_stops_at_the_high_water_mark() {
    let mut set = [0u8; 16];
    for i in [0usize, 5, 63, 64, 69, 70, 100, 127] {
        set[i / 8] |= 1 << (i % 8);
    }
    let walk = |set: &[u8], hi: usize| {
        let mut out = [usize::MAX; 8];
        let armed = gx_alloc::check::arm();
        let mut n = 0;
        for (o, i) in out.iter_mut().zip(gx_core::control::sba::bits(set, hi)) {
            *o = i;
            n += 1;
        }
        assert_eq!(armed.disarm(), 0);
        out[..n].to_vec()
    };
    assert_eq!(walk(&set, 70), [0, 5, 63, 64, 69]);
    assert_eq!(walk(&set, 64), [0, 5, 63]);
    assert_eq!(walk(&set, 1), [0]);
    assert!(walk(&set, 0).is_empty());
    assert_eq!(walk(&set, 128), [0, 5, 63, 64, 69, 70, 100, 127]);
    // A set whose last word is short (12 bytes).
    assert_eq!(walk(&set[..12], 96), [0, 5, 63, 64, 69, 70]);
}

/// Seats at four.
const N4: u8 = 4;

/// D23, CR 704.5h, 704.5k: the deathtouch seen set has its own index (the 24th
/// set); index 7 stays unbuilt, reserved for the world rule.
#[test]
fn the_seen_set_has_its_own_index_and_704_5k_keeps_7() {
    assert_eq!(OBJ_CHECKS, 24);
    assert_eq!(obj::DEATHTOUCH_SEEN, 23);
    assert_ne!(OBJ_BUILT & (1 << obj::DEATHTOUCH_SEEN), 0);
    assert_eq!(OBJ_BUILT & (1 << 7), 0);
    assert!(SeatCheck::TeamLife.summary_bit().trailing_zeros() as usize >= OBJ_CHECKS);
}

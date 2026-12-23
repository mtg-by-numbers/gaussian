//! w9-step-leave: an empty step end reads no view (CR 514.2, 611.2b; #392)
//! and a seat that concedes inside a mana ability leaves no `Activate`
//! frame behind (CR 605.3b, 616.1, 800.4a; #375); a control Aura's
//! departures (CR 800.4a, 613.1b, 704.5m; review F1). Design:
//! docs/hld/04-control-stack.md (frames), 13-multiplayer.md "Leave". Every
//! engine call runs armed with zero allocations.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::step::none_used;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, GENERIC, Spell, Timing, mana_bit};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4, n8};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer};
use gx_view::derive::{Buffer, ViewId};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

// ------------------------------------------------------------------ #392

/// CR 514.2, 611.2b (#392): the "no live record" test of a step end. The
/// free masks are padded to whole 64-row pairs of words and the padding is
/// never free, so at four seats (S/4 = 160 `ce` records, S/16 = 40 shields)
/// a whole-word test never held and every step end pulled `chars` and
/// walked every record. An empty pool now reads as unused at both seat
/// counts, and one record in use (or ended again) is seen.
#[test]
fn an_empty_pool_reads_as_unused_at_four_and_eight_seats() {
    let mut g4 = Box::new(n4::Store::EMPTY);
    let mut g8 = Box::new(n8::Store::EMPTY);
    let armed = gx_alloc::check::arm();
    let r = g4.regions();
    assert!(
        !r.ce_free.iter().all(|&w| w == u32::MAX),
        "the four-seat mask has padding"
    );
    assert!(
        none_used(r.ce_free, r.ce.len()),
        "no ce record at four seats"
    );
    assert!(none_used(r.shields_free, r.shields.len()), "no shield");
    let r = g8.regions();
    assert!(
        none_used(r.ce_free, r.ce.len()),
        "no ce record at eight seats"
    );
    assert!(none_used(r.shields_free, r.shields.len()));
    assert_eq!(armed.disarm(), 0);
    let mut p = [0u16; RECORD_WORDS];
    let rec = CeRecord {
        dur_kind: dur::END_OF_TURN,
        ..CeRecord::ZERO
    };
    assert!(record_to_words(&rec, &mut p));
    let mut d = Box::new(Dv::ZERO);
    let mut log = ();
    for k in [0u32, 159] {
        let armed = gx_alloc::check::arm();
        let add = Event::new(K::CeAdd, 0).with_c(k);
        emit::<Full, (), St>(&mut g4, &mut d, &mut log, &add, &p).unwrap();
        let r = g4.regions();
        assert!(!none_used(r.ce_free, r.ce.len()), "record {k} is live");
        let end = Event::new(K::CeEnd, 0).with_c(k);
        emit::<Full, (), St>(&mut g4, &mut d, &mut log, &end, &[]).unwrap();
        let r = g4.regions();
        assert!(none_used(r.ce_free, r.ce.len()), "record {k} ended");
        assert_eq!(armed.disarm(), 0);
    }
    // A short mask word count (a pool of 40 rows in two words).
    assert!(none_used(&[u32::MAX, 0xFF], 40));
    assert!(!none_used(&[u32::MAX, 0x7F], 40));
    assert!(!none_used(&[u32::MAX - 1, 0xFF], 40));
}

/// The scan answers as its definition does (every free bit below `rows` set,
/// word by word) for every row count over four words, with all bits set, one
/// bit cleared anywhere, and padding left clear.
#[test]
fn none_used_matches_its_definition_for_every_row_count() {
    fn defined(free: &[u32], rows: usize) -> bool {
        free.iter().enumerate().all(|(i, &w)| {
            let n = rows.saturating_sub(32 * i).min(32) as u32;
            let want = u32::MAX.checked_shr(32 - n).unwrap_or(0);
            w & want == want
        })
    }
    for words in 0..=4usize {
        for rows in 0..=160usize {
            let mut free = [u32::MAX; 4];
            let m = &mut free[..words];
            assert_eq!(none_used(m, rows), defined(m, rows), "{words} {rows}");
            for bit in 0..32 * words {
                m[bit / 32] ^= 1 << (bit % 32);
                assert_eq!(none_used(m, rows), defined(m, rows), "{words} {rows} {bit}");
                m[bit / 32] ^= 1 << (bit % 32);
            }
            // Padding clear: only the bits below `rows` set.
            for (i, w) in m.iter_mut().enumerate() {
                let n = rows.saturating_sub(32 * i).min(32) as u32;
                *w = u32::MAX.checked_shr(32 - n).unwrap_or(0);
            }
            assert_eq!(none_used(m, rows), defined(m, rows), "{words} {rows} pad");
        }
    }
}

// ------------------------------------------------------------------ #375

const ROUTINE: u16 = 9;
const CARD: u16 = 301;
/// A cost-free "draw a card" marked as a mana ability (CR 605.3b): no
/// stack, no cost part, so no undo mark.
const SPRING: u16 = 312;
const SPRING_R: u16 = 22;

struct Book {
    draw: [Instr; 3],
}

fn spell() -> Spell<'static> {
    let mut cost = [0u8; 8];
    cost[GENERIC] = 2;
    Spell {
        cost,
        timing: Timing::Instant,
        regs: 1,
        routine: ROUTINE,
        ..Spell::EMPTY
    }
}

/// An Aura: "you control enchanted creature" (a static layer-2 effect, CR
/// 303.4e, 613.1b), no `ce` record.
const CLASP: u16 = 102;
const CLASP_R: u16 = 8;
/// A resolved "gain control of this" effect's routine (a `ce` record).
const SEIZE_R: u16 = 7;
use gx_compile::layout::types::CREATURE;
const CLASP_STATIC: [Static; 1] = [Static {
    routine: CLASP_R,
    parts: 1,
    zones: 0,
}];

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let aura = card == CLASP;
        Face {
            types: if aura { 1 << 5 } else { CREATURE },
            power: 2,
            toughness: 2,
            attach: if aura { attach::AURA } else { 0 },
            enchant: if aura { CREATURE } else { 0 },
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == CLASP { &CLASP_STATIC } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let filter = match (routine, i) {
            (SEIZE_R, 0) => Filter::SELF,
            (CLASP_R, 0) => Filter::ATTACHED,
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter,
        })
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        Some(spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(spell)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == SPRING && i == 0).then_some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.draw,
                regs: 1,
                routine: SPRING_R,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == SPRING_R)
            .then(|| self.ability(SPRING, 0, 0))
            .flatten()
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut draw = [Instr::ZERO; 3];
    assemble("DRAW ctx.controller, #1\nRET", &mut draw).unwrap();
    Book { draw }
});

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

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat Commander game at its first priority decision.
    fn new(seed: u64) -> (W, Decision) {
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
        let deck = [CARD; 12];
        let decks: [&[u16]; 4] = [&deck; 4];
        w.with(|cx| {
            let s = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(cx, &s).unwrap()
        });
        let d = w.to(|_, d| d.kind == DecisionKind::Priority);
        (w, d)
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut *self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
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

    /// Steps, then answers entry 0 until `stop` holds at a decision.
    fn to(&mut self, mut stop: impl FnMut(&mut W, &Decision) -> bool) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if stop(self, &d) {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    /// A card `card` owned and controlled by `owner` in zone `z`.
    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Top), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// Whether a frame of `kind` is on the control stack.
    fn has_frame(&mut self, kind: FrameKind) -> bool {
        self.with(|cx| {
            let mut at = cx.top();
            while let Some(f) = at {
                if f.kind == kind {
                    return true;
                }
                if f.below == gx_state::event::emit::frame::NONE_BELOW {
                    break;
                }
                at = cx.frame(f.below);
            }
            false
        })
    }

    /// The index of `slot`'s ability of class `cls` in `d`'s list.
    fn index_ability(&mut self, d: &Decision, cls: u8, slot: u16) -> Option<u16> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| {
                    legal::nth(cx, f, kind, i).is_some_and(|c| {
                        class_of(c) == cls && gx_core::control::activate::split(arg_of(c)).0 == slot
                    })
                })
                .map(|i| i as u16)
        })
    }

    /// Plays on to `seat`'s next priority decision.
    fn priority_of(&mut self, seat: u8) -> Decision {
        let mut first = true;
        self.to(|_, d| {
            let mine = d.kind == DecisionKind::Priority && d.seat == seat;
            mine && !std::mem::take(&mut first)
        })
    }
}

/// CR 605.3b, 616.1, 800.4a (#375): a mana ability with no cost part pays
/// under no undo mark, so the rollback of open casts misses it. Its seat
/// concedes at the draw-replacement choice its effect waits on: no
/// `Activate` frame survives the departure, and the game goes on without
/// asking the left seat anything.
#[test]
fn a_seat_that_concedes_inside_a_mana_ability_leaves_no_frame() {
    let (mut w, d0) = W::new(23);
    let s = d0.seat;
    let bf = zone::battlefield(n4::N);
    let spring = w.put(SPRING, s, bf);
    for seat in 0..4 {
        w.put(stub::MAY_DRAW_TWO, seat, bf);
    }
    let d = w.priority_of(s);
    let i = w
        .index_ability(&d, class::MANA, spring.slot)
        .expect("the mana ability is listed");
    let r = decision(w.apply(&d, i));
    assert_eq!((r.kind, r.answerer), (DecisionKind::Choose, s));
    assert_eq!(w.posing(&r), Some(FrameKind::Replace));
    assert!(w.has_frame(FrameKind::Activate));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    assert_eq!(w.with(|cx| game::leave(cx, 1 << s)), Ok(true));
    assert!(!w.has_frame(FrameKind::Activate), "the frame is gone");
    let mut o = w.step();
    for _ in 0..300 {
        let Outcome::Decision(x) = o else { break };
        assert_ne!(x.answerer, s, "the left seat is asked nothing");
        o = w.apply(&x, 0);
    }
    assert_eq!(armed.disarm(), 0);
    let drew = w.log.ev[from..w.log.n.min(8192)]
        .iter()
        .any(|e| e.event_kind() == Some(K::Draw) && e.seat() == s);
    assert!(!drew, "the effect never runs for the seat that left");
}

// ------------------------------------------------------------- review F1

impl W {
    /// The layer-2 controller of `o` (D12).
    fn controller(&mut self, o: ObjRef) -> u8 {
        let (g, d) = (&*self.g, &mut *self.d);
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        env.derive.pull(g, d, ViewId::Chars).unwrap();
        gx_view::chars::get(&d.view(), o.slot as usize)
            .unwrap()
            .controller()
    }

    /// Passes until every `(object, seat)` has that store controller (the
    /// SBA hook's sync ran, as in play), at a priority decision.
    fn settled(&mut self, want: &[(ObjRef, u8)]) -> Decision {
        self.to(|w, d| {
            d.kind == DecisionKind::Priority
                && want
                    .iter()
                    .all(|&(o, c)| w.g.slots[o.slot as usize].controller() == c)
        })
    }

    /// A resolved "gain control of `o`" effect (record `k`) of seat `ctl`.
    fn seize(&mut self, k: u32, o: ObjRef, ctl: u8) {
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine: SEIZE_R,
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

    fn attach(&mut self, aura: ObjRef, host: ObjRef) {
        let ev = Event::new(K::Attach, 0)
            .with_a(aura.to_u32())
            .with_b(host.to_u32());
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap();
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    /// Seats `mask` concede, then play goes on, armed, for `n` answers with
    /// no left seat asked.
    fn concede_and_play(&mut self, mask: u8, n: usize) {
        let armed = gx_alloc::check::arm();
        assert_eq!(self.with(|cx| game::leave(cx, mask)), Ok(true));
        let mut o = self.step();
        for _ in 0..n {
            let Outcome::Decision(x) = o else { break };
            assert_eq!(mask & (1 << x.answerer), 0, "a left seat is asked");
            o = self.apply(&x, 0);
        }
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 800.4a, 613.1b, 303.4e (review F1): seat 1 owns and controls a control
/// Aura on seat 0's creature, and the store controller has followed layer 2.
/// Seat 1 concedes: the Aura ceases with its owner, its static effect ends,
/// and the creature stays on the battlefield under seat 0, not in exile.
#[test]
fn a_leavers_control_aura_gives_the_creature_back() {
    let (mut w, _) = W::new(61);
    let bf = zone::battlefield(n4::N);
    let bear = w.put(CARD, 0, bf);
    let clasp = w.put(CLASP, 1, bf);
    w.attach(clasp, bear);
    w.settled(&[(bear, 1)]);
    assert_eq!(w.controller(bear), 1, "613.1b");
    w.concede_and_play(1 << 1, 40);
    assert_eq!(w.zone(clasp), zone::NONE, "800.4a: owned objects cease");
    assert_eq!(w.zone(bear), bf, "800.4a: not exiled");
    assert_eq!(w.controller(bear), 0);
}

/// CR 800.4a, 704.5m (review F1, mirror): the creature's owner, seat 0,
/// concedes. Its creature ceases; seat 1's Aura is attached to nothing and
/// goes to its owner's graveyard as a state-based action.
#[test]
fn a_control_aura_whose_host_left_goes_to_its_owners_graveyard() {
    let (mut w, _) = W::new(62);
    let bf = zone::battlefield(n4::N);
    let bear = w.put(CARD, 0, bf);
    let clasp = w.put(CLASP, 1, bf);
    w.attach(clasp, bear);
    w.settled(&[(bear, 1)]);
    w.concede_and_play(1 << 0, 40);
    assert_eq!(
        w.zone(bear),
        zone::NONE,
        "800.4a: the owner's creature ceases"
    );
    assert_eq!(w.zone(clasp), zone::graveyard(1), "704.5m");
}

/// CR 800.4a, 613.1b (review F1, controller only): seat 2 owns the control
/// Aura, seat 1 controls it through a resolved control effect, so seat 1
/// controls seat 0's creature. Seat 1 concedes: its control effect ends,
/// the Aura is seat 2's again and so is the creature; neither is exiled.
#[test]
fn a_leaver_that_only_controls_the_aura_exiles_nothing() {
    let (mut w, _) = W::new(63);
    let bf = zone::battlefield(n4::N);
    let bear = w.put(CARD, 0, bf);
    let clasp = w.put(CLASP, 2, bf);
    // Seized first, then attached (a new timestamp, CR 613.7e): the seizure
    // is a provider of the Aura's effect (CR 613.8a), so dependency order
    // and timestamp order agree here.
    w.seize(0, clasp, 1);
    w.attach(clasp, bear);
    w.settled(&[(clasp, 1), (bear, 1)]);
    assert_eq!((w.controller(clasp), w.controller(bear)), (1, 1));
    w.concede_and_play(1 << 1, 40);
    assert_eq!(w.zone(clasp), bf, "the Aura returns to its owner");
    assert_eq!(w.zone(bear), bf, "the creature is not exiled");
    assert_eq!((w.controller(clasp), w.controller(bear)), (2, 2));
}

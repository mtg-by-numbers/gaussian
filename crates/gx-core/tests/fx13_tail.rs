//! fx13-tail (#584): the lose-the-game op's departure splits like a
//! concession's. The seat header's "departure tail owed" bit (flags bit 3)
//! is set by the first batch of a split departure and cleared by its last;
//! the rest runs before any decision and before the game-over check, and
//! `GameOver` follows the last batch (CR 104.2a, 104.3, 800.4a, 613.1b).
//! Design: docs/hld/13-multiplayer.md "Algorithms" (Leave, Split
//! departure), 13-seat-header.toml (`flags`). The harness follows
//! `fx11_leave.rs`; the log is a `gx-log` record, so every step replays.
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Outcome, StepError, StoreRng, apply, step,
};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_log::replay::{Record, verify_into};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, GENERIC, Spell, Timing, mana_bit};
use gx_state::event::{EmitDerived, EmitStore, Event, EventKind as K, emit};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer};
use gx_view::derive::{Buffer, ViewId};

type St = n4::Store;
type Dv = n4::Derived;
type Rec = Record<St>;

const ROUTINE: u16 = 9;
const CARD: u16 = 301;
/// An Aura: "you control enchanted creature" (a static layer-2 effect, CR
/// 303.4e, 613.1b), no `ce` record.
const CLASP: u16 = 102;
const CLASP_R: u16 = 8;
use gx_compile::layout::types::CREATURE;
const CLASP_STATIC: [Static; 1] = [Static {
    routine: CLASP_R,
    parts: 1,
    zones: 0,
}];
/// A creature with a cost-free mana ability, the issue's sequence: one
/// batch, "you lose the game and the active seat gains 1 life" (CR 104.3,
/// 605.3b, 800.4a).
const SINK: u16 = 315;
const SINK_R: u16 = 25;
/// The seat header's `flags` byte and its "departure tail owed" bit.
const FLAGS: usize = 7;
const TAIL_OWED: u8 = 1 << 3;
const BF: u8 = zone::battlefield(n4::N);

struct Book {
    sink: [Instr; 6],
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
        (routine == CLASP_R && i == 0).then_some(Part {
            ext: 0,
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
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        Some(spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(spell)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == SINK && i == 0).then_some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.sink,
                regs: 1,
                routine: SINK_R,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == SINK_R).then(|| self.ability(SINK, 0, 0)).flatten()
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut sink = [Instr::ZERO; 6];
    let text = "BATCH_OPEN\nLOSE_GAME ctx.controller\nGAIN_LIFE ctx.active, #1\nBATCH_CLOSE\nRET";
    assemble(text, &mut sink).unwrap();
    Book { sink }
});

/// Runs `f` on a thread with room for a few four-seat stores by value.
fn big(f: fn()) {
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(f)
        .expect("spawn")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    rec: Box<Rec>,
    next: u16,
    /// Replay buffers: the replayed store and its `derived`.
    rg: Box<St>,
    rd: Box<Dv>,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat game at its first priority decision, recorded from the
    /// empty seeded store.
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let rec = Box::new(Record::new(*g));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            rec,
            next: 500,
            rg: Box::new(St::EMPTY),
            rd: Box::new(Dv::ZERO),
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

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, Rec, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, Rec, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut *self.rec,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, Rec, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.rec, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        apply::<Full, Rec, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.rec,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    /// As [`W::apply`], with the staged buffer cut to `len` rows first, and
    /// the result returned as it is (a capacity stall is an `Err`).
    fn apply_short(&mut self, d: &Decision, i: u16, len: usize) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let s = core::mem::take(&mut env.staged);
        env.staged = &mut s[..len];
        apply::<Full, Rec, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.rec,
            &mut env,
            d.tag,
            i,
        )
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

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, Rec, St>(&mut self.g, &mut self.d, &mut *self.rec, &ev, &[]).unwrap()
    }

    /// A card `card` owned (and so controlled, CR 110.2) by `owner` in zone `z`.
    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Top), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        assert_eq!(self.g.slots[r.slot as usize].controller(), owner);
        r
    }

    /// Every card seat `s` owns in its library, hand or graveyard is exiled
    /// by an effect: a bare leaver.
    fn bare(&mut self, s: u8) {
        let su = usize::from(s);
        let own = [zone::library(su), zone::hand(su), zone::graveyard(su)];
        for i in 0..self.g.slots.len() {
            let sl = self.g.slots[i];
            if own.contains(&sl.zone) && sl.owner() == s {
                let o = ObjRef {
                    slot: i as u16,
                    incarnation: sl.incarnation,
                };
                let to = pack_dest(zone::exile(n4::N), Pos::Top);
                self.em(Event::zone_move(0, o.to_u32(), to, Cause::Effect));
            }
        }
    }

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

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    fn left(&self) -> u8 {
        self.g.header.seat_fields[4]
    }

    fn owed(&self) -> bool {
        self.g.header.seat_fields[FLAGS] & TAIL_OWED != 0
    }

    /// Seat `owner`'s `card` under seat `thief`'s control Aura, settled at a
    /// priority decision with the store controller following layer 2.
    fn clasped(&mut self, card: u16, owner: u8, thief: u8) -> (ObjRef, ObjRef) {
        let bear = self.put(card, owner, BF);
        let clasp = self.put(CLASP, thief, BF);
        self.em(Event::new(K::Attach, 0)
            .with_a(clasp.to_u32())
            .with_b(bear.to_u32()));
        self.to(|w, d| {
            d.kind == DecisionKind::Priority && w.g.slots[bear.slot as usize].controller() == thief
        });
        assert_eq!(self.controller(bear), thief, "613.1b");
        (bear, clasp)
    }

    /// Whether anything of seat `s` is left in the store: an object it
    /// owns, a permanent or spell whose layer-2 controller it is, a pending
    /// trigger or delayed record it controls (800.4a).
    fn holds_anything_of(&mut self, s: u8) -> bool {
        let r = self.g.regions();
        let used =
            |free: &[u32], i: usize| free.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) == 0);
        let pending = (0..r.pending.len())
            .any(|i| used(r.pending_free, i) && r.pending[i].controller & 15 == s);
        let delayed =
            (0..r.delayed.len()).any(|i| used(r.delayed_free, i) && r.delayed[i].controller == s);
        let (g, d) = (&*self.g, &mut *self.d);
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        env.derive.pull(g, d, ViewId::Chars).unwrap();
        let v = d.view();
        let stack = zone::stack(n4::N);
        let objects = g.slots.iter().enumerate().any(|(i, x)| {
            let ctl = gx_view::chars::get(&v, i).map_or(x.controller(), |e| e.controller());
            let owned = x.owner() == s && x.stack_source == 0;
            let held = (x.zone == BF || x.zone == stack) && ctl == s;
            x.zone != zone::NONE && (owned || held)
        });
        objects || pending || delayed
    }

    /// Rows logged so far.
    fn rows(&self) -> usize {
        self.rec.log.len() as usize
    }

    /// The log rows from `from`.
    fn since(&self, from: usize) -> Vec<Event> {
        (from..self.rows())
            .filter_map(|i| self.rec.log.event(i as u64))
            .collect()
    }

    /// The record replays to the live store (`gx-log` `verify`).
    fn replays(&mut self) {
        verify_into(&*self.rec, &*self.g, &mut *self.rg, &mut *self.rd).expect("replay verifies");
    }

    /// The index of `slot`'s mana ability in `d`'s list.
    fn mana_ability(&mut self, d: &Decision, slot: u16) -> u16 {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| {
                    legal::nth(cx, f, kind, i).is_some_and(|c| {
                        class_of(c) == class::MANA
                            && gx_core::control::activate::split(arg_of(c)).0 == slot
                    })
                })
                .map(|i| i as u16)
        })
        .expect("the mana ability is listed")
    }

    /// Seat `u` activates the mana ability of `src` (under its control) at
    /// its priority: `u` loses the game (the issue's sequence). Then play
    /// goes on, armed, for up to `n` answers with no left seat asked and the
    /// tail bit clear at every decision; with `replay`, the record verifies
    /// after every step. Returns the log index before the activation and the
    /// last outcome.
    fn sink(&mut self, src: ObjRef, u: u8, n: usize, replay: bool) -> (usize, Outcome) {
        let d = self.to(|_, d| d.kind == DecisionKind::Priority && d.seat == u);
        let i = self.mana_ability(&d, src.slot);
        let from = self.rows();
        let armed = gx_alloc::check::arm();
        let o = self.apply(&d, i);
        assert_eq!(armed.disarm(), 0);
        let o = self.play(o, n, replay);
        (from, o)
    }

    /// From outcome `o`, answers entry 0, armed, for up to `n` answers with
    /// no left seat asked and the tail bit clear at every decision; with
    /// `replay`, the record verifies after every step (unarmed: a replay
    /// copies stores).
    fn play(&mut self, mut o: Outcome, n: usize, replay: bool) -> Outcome {
        for _ in 0..n {
            if replay {
                self.replays();
            }
            let Outcome::Decision(x) = o else { break };
            assert!(!self.owed(), "a decision is posed while the tail is owed");
            assert_eq!(self.left() & (1 << x.answerer), 0, "a left seat is asked");
            let armed = gx_alloc::check::arm();
            o = self.apply(&x, 0);
            assert_eq!(armed.disarm(), 0);
        }
        if replay {
            self.replays();
        }
        o
    }

    /// Seats `mask` concede (CR 104.3a), then play goes on for `n` answers.
    fn concede(&mut self, mask: u8, n: usize) -> Outcome {
        let armed = gx_alloc::check::arm();
        assert_eq!(self.with(|cx| game::leave(cx, mask)), Ok(true));
        let o = self.step();
        assert_eq!(armed.disarm(), 0);
        self.play(o, n, false)
    }
}

/// The `TailOwed` rows from `from`, set first and cleared last, with no
/// decision posed between them (no `SetDecision` row: no seat gets
/// priority while the tail is owed), and the bit clear at the end.
fn split_once(w: &W, from: usize) {
    let rows = w.since(from);
    let tail: Vec<(usize, u32)> = rows
        .iter()
        .enumerate()
        .filter(|(_, e)| e.event_kind() == Some(K::TailOwed))
        .map(|(i, e)| (i, e.b))
        .collect();
    assert_eq!(tail.len(), 2, "one split: set, then clear: {tail:?}");
    assert_eq!((tail[0].1, tail[1].1), (1, 0), "set, then clear");
    let posed = rows[tail[0].0..tail[1].0]
        .iter()
        .any(|e| e.event_kind() == Some(K::SetDecision));
    assert!(!posed, "no decision is posed while the tail is owed");
    assert!(!w.owed(), "the bit is clear once the departure ends");
}

// ------------------------------------------------------------- the issue

/// CR 104.3, 800.4a, 613.1b, 605.3b (#584): seat `u` owns a control Aura on
/// the active seat's creature, whose mana ability makes its controller lose
/// the game in one batch with the active seat's life gain; `u` owns no card
/// in its library, hand or graveyard. The creature goes back to its owner,
/// not to exile; the departure is two batches (the bit set, then cleared)
/// and no decision is posed between them.
#[test]
fn a_bare_leavers_lose_game_gives_the_creature_back() {
    big(|| {
        let (mut w, d0) = W::new(131);
        let s = d0.seat;
        let u = (s + 1) % 4;
        let (bear, clasp) = w.clasped(SINK, s, u);
        w.bare(u);
        let (from, _) = w.sink(bear, u, 20, false);
        assert_ne!(w.left() & (1 << u), 0, "104.3: u lost");
        assert_eq!(w.zone(clasp), zone::NONE, "800.4a: owned objects cease");
        assert_eq!(w.zone(bear), BF, "800.4a: not exiled");
        assert_eq!(w.controller(bear), s);
        split_once(&w, from);
    });
}

/// The same with cards left in the leaver's own zones (the ordinary case
/// stays right).
#[test]
fn a_leaver_with_cards_by_lose_game_gives_the_creature_back() {
    big(|| {
        let (mut w, d0) = W::new(132);
        let s = d0.seat;
        let u = (s + 1) % 4;
        let (bear, _) = w.clasped(SINK, s, u);
        let (from, _) = w.sink(bear, u, 20, false);
        assert_eq!(w.zone(bear), BF, "800.4a: not exiled");
        assert_eq!(w.controller(bear), s);
        assert!(!w.holds_anything_of(u), "800.4a: nothing of the leaver's");
        split_once(&w, from);
    });
}

/// Replay (`gx-log`) verifies after every step through a split departure
/// by the lose-game op: the bit's rows fold the same in a replay.
#[test]
fn replay_verifies_at_every_step_through_a_split_departure() {
    big(|| {
        let (mut w, d0) = W::new(133);
        let s = d0.seat;
        let u = (s + 1) % 4;
        let (bear, _) = w.clasped(SINK, s, u);
        w.bare(u);
        w.replays();
        let (from, _) = w.sink(bear, u, 20, true);
        assert_eq!(w.zone(bear), BF);
        split_once(&w, from);
    });
}

// ------------------------------------------------------------- game end

/// What a game-ending departure leaves: whether anything of seat `u`'s,
/// the creature's zone and layer-2 controller, the winners, and whether a
/// departure row follows `GameOver`.
#[derive(Debug, PartialEq, Eq)]
struct End {
    leaver_left_anything: bool,
    zone: u8,
    controller: u8,
    winners: u8,
    late: bool,
}

fn end_of(w: &mut W, bear: ObjRef, u: u8, from: usize) -> End {
    let rows = w.since(from);
    let over = rows
        .iter()
        .position(|e| e.event_kind() == Some(K::GameOver))
        .expect("104.2a: GameOver is logged");
    let departure = [
        K::ZoneMove,
        K::CeEnd,
        K::PopStack,
        K::TriggerPut,
        K::DelayedEnd,
        K::TailOwed,
    ];
    let late = rows[over..]
        .iter()
        .any(|e| e.event_kind().is_some_and(|k| departure.contains(&k)));
    End {
        leaver_left_anything: w.holds_anything_of(u),
        zone: w.zone(bear),
        controller: w.controller(bear),
        winners: w.g.header.seat_fields[5],
        late,
    }
}

/// Seats other than `s` and `u` concede, then `u` leaves holding `s`'s
/// creature, by the lose-game op (`op`) or by a concession; the game ends.
fn last_departure(seed: u64, bare: bool, op: bool) -> End {
    let (mut w, d0) = W::new(seed);
    let s = d0.seat;
    let u = (s + 1) % 4;
    let (bear, _) = w.clasped(SINK, s, u);
    w.put(CARD, u, BF);
    let others = 0b1111 & !(1 << s) & !(1 << u);
    w.concede(others, 10);
    if bare {
        w.bare(u);
    }
    let from = if op {
        let (from, o) = w.sink(bear, u, 10, true);
        assert_eq!(o, Outcome::Over, "104.2a: the game ends");
        from
    } else {
        let from = w.rows();
        let armed = gx_alloc::check::arm();
        assert_eq!(w.with(|cx| game::leave(cx, 1 << u)), Ok(true));
        assert_eq!(w.step(), Outcome::Over);
        assert_eq!(armed.disarm(), 0);
        from
    };
    let end = end_of(&mut w, bear, u, from);
    // #468: the departure ends the game, so after its `SeatLeaves` it is
    // `GameOver` alone; the leaver's objects stay, and `s`'s creature is on
    // the battlefield under `s` (a left seat's control effect applies to
    // nothing).
    assert_eq!(
        end,
        End {
            leaver_left_anything: true,
            zone: BF,
            controller: s,
            winners: 1 << s,
            late: false,
        },
        "800.4a, 104.2a"
    );
    game_over_alone(&w, from);
    end
}

/// After the last `SeatLeaves` since `from`, no 800.4a step row, and
/// `GameOver` alone in its batch beside `TailOwed` 0, the bit clear (#468).
fn game_over_alone(w: &W, from: usize) {
    let rows = w.since(from);
    let is = |e: &Event, k: K| e.event_kind() == Some(k);
    let last = rows
        .iter()
        .rposition(|e| is(e, K::SeatLeaves))
        .expect("left");
    let step = [
        K::ZoneMove,
        K::CeEnd,
        K::PopStack,
        K::TriggerPut,
        K::DelayedEnd,
    ];
    let late = rows[last..].iter().any(|e| step.iter().any(|&k| is(e, k)));
    let over = rows.iter().find(|e| is(e, K::GameOver)).expect("GameOver");
    let mut alone = rows.iter().filter(|e| e.batch == over.batch);
    let alone = alone.all(|e| is(e, K::GameOver) || (is(e, K::TailOwed) && e.b == 0));
    assert!(!late && alone && !w.owed(), "#468: GameOver alone");
}

/// CR 104.2a, 104.3, 800.4a (#584, #468): the last opponent of seat `s`
/// loses the game by the op while holding `s`'s creature: the departure
/// ends the game, so `GameOver` follows its `SeatLeaves` alone and the
/// final store keeps the leaver's objects, as after a concession.
#[test]
fn a_game_ending_lose_game_departure_is_game_over_alone() {
    big(|| {
        let op = last_departure(141, false, true);
        let conceded = last_departure(141, false, false);
        assert_eq!(op, conceded, "the op ends like a concession");
    });
}

/// As above with no card in the leaver's own zones.
#[test]
fn a_game_ending_bare_lose_game_departure_is_game_over_alone() {
    big(|| {
        let op = last_departure(142, true, true);
        let conceded = last_departure(142, true, false);
        assert_eq!(op, conceded, "the op ends like a concession");
    });
}

// ------------------------------------------------------------- concession

/// CR 104.3a, 800.4a, 613.1b: the concession path still splits for a bare
/// leaver, through the same bit.
#[test]
fn a_bare_leavers_concession_still_splits() {
    big(|| {
        let (mut w, d0) = W::new(151);
        let s = d0.seat;
        let u = (s + 1) % 4;
        let (bear, clasp) = w.clasped(CARD, s, u);
        w.bare(u);
        let from = w.rows();
        w.concede(1 << u, 20);
        assert_eq!(w.zone(clasp), zone::NONE);
        assert_eq!(w.zone(bear), BF, "800.4a: not exiled");
        assert_eq!(w.controller(bear), s);
        split_once(&w, from);
    });
}

/// CR 704.5a, 800.4a, 613.1b: as above, the loss found by the `Sba` pass
/// (0 life). Because `SeatLeaves` lands in the SBA pass before `tail_batch`
/// runs and layer 2 now ignores `clasp` for departed seat `u` (CR 800.4a-b),
/// `bear` is already back under `s`; a permanent `lent` that `u` controls
/// without a control effect exercises the SBA `TailOwed` split and is exiled
/// in the second batch while `bear` stays.
#[test]
fn a_bare_leavers_state_based_loss_still_splits() {
    big(|| {
        let (mut w, d0) = W::new(152);
        let s = d0.seat;
        let u = (s + 1) % 4;
        let (bear, clasp) = w.clasped(CARD, s, u);
        let lent = w.put(CARD, s, BF);
        w.g.slots[lent.slot as usize].set_controller(u);
        w.d.regions()
            .set_dirty_slot(lent.slot as usize, gx_state::event::facet::CONTROLLER);
        w.d.regions().bump(gx_state::event::facet::CONTROLLER);
        w.bare(u);
        let from = w.rows();
        w.em(Event::lose_life(0, u, 40, 0));
        // The decision posed before the loss is answered (a pass); the
        // pass runs before the next priority.
        let d = decision(w.step());
        let armed = gx_alloc::check::arm();
        let o = w.apply(&d, 0);
        assert_eq!(armed.disarm(), 0);
        w.play(o, 20, false);
        assert_ne!(w.left() & (1 << u), 0, "704.5a: u lost");
        assert_eq!(w.zone(clasp), zone::NONE);
        assert_eq!(w.zone(bear), BF, "800.4a: not exiled");
        assert_eq!(w.controller(bear), s);
        assert_eq!(
            w.zone(lent),
            zone::exile(n4::N),
            "800.4a: still-controlled permanent exiled"
        );
        split_once(&w, from);
    });
}

/// CR 704.5a, 800.4a, 800.4d; #429: a departure tail whose first batch
/// stalls on capacity is staged again on the next step. The staged buffer
/// holds one row (length 1: the pass's `SeatLeaves` fits, the tail's rows do
/// not), so the pass lands `SeatLeaves` and the tail stalls with nothing
/// emitted; the frame must not say the tail went, or the owed rest never
/// runs and seat `s`'s creature stays under the leaver's control.
#[test]
fn a_stalled_departure_tail_is_staged_again_on_the_next_step() {
    big(|| {
        let (mut w, d0) = W::new(153);
        let s = d0.seat;
        let u = (s + 1) % 4;
        let (bear, clasp) = w.clasped(CARD, s, u);
        w.bare(u);
        w.em(Event::lose_life(0, u, 40, 0));
        let d = decision(w.step());
        let e = w.apply_short(&d, 0, 1);
        assert!(matches!(e, Err(StepError::Stall(_))), "{e:?}");
        assert_ne!(
            w.left() & (1 << u),
            0,
            "704.5a: SeatLeaves landed before the stall"
        );
        assert_eq!(w.zone(clasp), BF, "the tail did not land");
        let o = w.step();
        w.play(o, 20, false);
        assert_eq!(
            w.zone(clasp),
            zone::NONE,
            "800.4a: the tail ran on the next step"
        );
        assert_eq!(
            w.controller(bear),
            s,
            "800.4a: control returns to the owner"
        );
        assert!(!w.owed());
    });
}

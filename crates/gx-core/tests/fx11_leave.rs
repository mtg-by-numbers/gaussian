//! fx11-leave: a seat that leaves owning no card in its library, hand or
//! graveyard still gives back a permanent its control Aura took (CR 800.4a,
//! 613.1b; #499); a game-ending departure, split or not, is its
//! `SeatLeaves` and then `GameOver` alone, the final store keeping the
//! leaver's objects (CR 104.2a, 800.4a; #500, #468); a left seat's mana ability runs no further wherever its frame
//! waited (CR 605.3b, 800.4a; #375). Design: docs/hld/13-multiplayer.md
//! "Algorithms" (Leave, Split departure), 04-control-stack.md (frames).
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, GENERIC, Spell, Timing, mana_bit};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer};
use gx_view::derive::{Buffer, ViewId};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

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
/// A creature with a cost-free mana ability (CR 605.3b, no undo mark):
/// "the active seat draws a card, then the active seat loses 7 life" (each
/// its own batch).
const BROOK: u16 = 313;
const BROOK_R: u16 = 23;
/// A creature with a cost-free mana ability: one batch, "you lose the game
/// and the active seat gains 1 life" (CR 104.3, 800.4a), then "the active
/// seat loses 7 life".
const SINK: u16 = 314;
const SINK_R: u16 = 24;

struct Book {
    brook: [Instr; 6],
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

impl Book {
    fn ops(&self, card: u16) -> Option<(&[Instr], u16)> {
        match card {
            BROOK => Some((&self.brook, BROOK_R)),
            SINK => Some((&self.sink, SINK_R)),
            _ => None,
        }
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
        let (ops, routine) = self.ops(card).filter(|_| i == 0)?;
        Some(Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops,
                regs: 1,
                routine,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        })
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        [BROOK, SINK]
            .into_iter()
            .find(|&c| self.ops(c).is_some_and(|(_, x)| x == r))
            .and_then(|c| self.ability(c, 0, 0))
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let asm = |text: &str| {
        let mut ops = [Instr::ZERO; 6];
        assemble(text, &mut ops).unwrap();
        ops
    };
    Book {
        brook: asm("DRAW ctx.active, #1\nLOSE_LIFE ctx.active, #7\nRET"),
        sink: asm(
            "BATCH_OPEN\nLOSE_GAME ctx.controller\nGAIN_LIFE ctx.active, #1\nBATCH_CLOSE\n\
             LOSE_LIFE ctx.active, #7\nRET",
        ),
    }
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

const BF: u8 = zone::battlefield(n4::N);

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

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// A card `card` owned and controlled by `owner` in zone `z`.
    fn put(&mut self, card: u16, owner: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Top), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn attach(&mut self, aura: ObjRef, host: ObjRef) {
        self.em(Event::new(K::Attach, 0)
            .with_a(aura.to_u32())
            .with_b(host.to_u32()));
    }

    /// Every card seat `s` owns in its library, hand or graveyard is exiled
    /// by an effect, so a departure of `s` has no own-zone card to hold back.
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
        assert!(self.owned_in_own_zones(s) == 0, "nothing to hold back");
    }

    fn owned_in_own_zones(&self, s: u8) -> usize {
        let su = usize::from(s);
        let own = [zone::library(su), zone::hand(su), zone::graveyard(su)];
        self.g
            .slots
            .iter()
            .filter(|x| own.contains(&x.zone) && x.owner() == s)
            .count()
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

    /// Passes until every `(object, seat)` has that store controller.
    fn settled(&mut self, want: &[(ObjRef, u8)]) -> Decision {
        self.to(|w, d| {
            d.kind == DecisionKind::Priority
                && want
                    .iter()
                    .all(|&(o, c)| w.g.slots[o.slot as usize].controller() == c)
        })
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    /// Seat `owner`'s creature under seat `thief`'s control Aura, with the
    /// store controller following layer 2.
    fn clasped(&mut self, owner: u8, thief: u8) -> (ObjRef, ObjRef) {
        self.clasped_card(CARD, owner, thief)
    }

    fn clasped_card(&mut self, card: u16, owner: u8, thief: u8) -> (ObjRef, ObjRef) {
        let bear = self.put(card, owner, BF);
        let clasp = self.put(CLASP, thief, BF);
        self.attach(clasp, bear);
        self.settled(&[(bear, thief)]);
        assert_eq!(self.controller(bear), thief, "613.1b");
        (bear, clasp)
    }

    /// Plays on, armed, for `n` answers with no seat of `gone` asked.
    fn play(&mut self, gone: u8, n: usize) -> Outcome {
        let armed = gx_alloc::check::arm();
        let mut o = self.step();
        for _ in 0..n {
            let Outcome::Decision(x) = o else { break };
            assert_eq!(gone & (1 << x.answerer), 0, "a left seat is asked");
            o = self.apply(&x, 0);
        }
        assert_eq!(armed.disarm(), 0);
        o
    }

    /// Seats `mask` concede (CR 104.3a), then play goes on for `n` answers.
    fn concede(&mut self, mask: u8, n: usize) -> Outcome {
        let armed = gx_alloc::check::arm();
        assert_eq!(self.with(|cx| game::leave(cx, mask)), Ok(true));
        assert_eq!(armed.disarm(), 0);
        self.play(mask, n)
    }

    /// Seat `s` goes to 0 life; the `Sba` pass finds the loss (CR 704.5a)
    /// before the next priority, then play goes on for `n` answers.
    fn lose(&mut self, s: u8, n: usize) -> Outcome {
        self.em(Event::lose_life(0, s, 40, 0));
        // The decision posed before the loss is answered (a pass); the
        // pass runs before the next priority.
        let d = decision(self.step());
        self.apply(&d, 0);
        self.play(1 << s, n)
    }

    fn left(&self) -> u8 {
        self.g.header.seat_fields[4]
    }

    /// Whether anything of seat `s` is left in the store: an object it
    /// owns, a permanent or spell whose layer-2 controller it is, a pending
    /// trigger or delayed record it controls, a shield it is in (800.4a).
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

    /// The log rows from `from`.
    fn since(&self, from: usize) -> &[Event] {
        &self.log.ev[from..self.log.n.min(8192)]
    }
}

// ------------------------------------------------------------- #499 (L1)

/// CR 800.4a, 613.1b, 303.4e (#499): seat 1 owns a control Aura on seat 0's
/// creature and owns no card in its library, hand or graveyard. It
/// concedes: the Aura ceases, its static ends, and the creature stays on
/// the battlefield under seat 0, not in exile.
#[test]
fn a_bare_leavers_control_aura_gives_the_creature_back_by_concession() {
    let (mut w, _) = W::new(71);
    let (bear, clasp) = w.clasped(0, 1);
    w.bare(1);
    w.concede(1 << 1, 40);
    assert_eq!(w.zone(clasp), zone::NONE, "800.4a: owned objects cease");
    assert_eq!(w.zone(bear), BF, "800.4a: not exiled");
    assert_eq!(w.controller(bear), 0);
}

/// CR 800.4a, 704.5a, 613.1b (#499): as above, but seat 1 loses by a
/// state-based action (0 life): the `Sba` pass's departure tail.
#[test]
fn a_bare_leavers_control_aura_gives_the_creature_back_by_a_state_based_loss() {
    let (mut w, _) = W::new(72);
    let (bear, clasp) = w.clasped(0, 1);
    w.bare(1);
    w.lose(1, 40);
    assert_ne!(w.left() & (1 << 1), 0, "704.5a: seat 1 lost");
    assert_eq!(w.zone(clasp), zone::NONE);
    assert_eq!(w.zone(bear), BF, "800.4a: not exiled");
    assert_eq!(w.controller(bear), 0);
}

/// CR 800.4a (#499): the bare thief and a bare third seat concede
/// together.
#[test]
fn a_bare_leaver_and_a_third_seat_leaving_together_give_the_creature_back() {
    let (mut w, _) = W::new(73);
    let (bear, _) = w.clasped(0, 1);
    w.bare(1);
    w.bare(3);
    w.concede(1 << 1 | 1 << 3, 40);
    assert_eq!(w.zone(bear), BF, "800.4a: not exiled");
    assert_eq!(w.controller(bear), 0);
}

/// CR 800.4a, 704.5a (#499, the ordinary case stays right): the thief has
/// cards in its own zones and loses by a state-based action.
#[test]
fn a_leaver_with_cards_gives_the_creature_back_by_a_state_based_loss() {
    let (mut w, _) = W::new(74);
    let (bear, _) = w.clasped(0, 1);
    assert!(w.owned_in_own_zones(1) > 0);
    w.lose(1, 40);
    assert_eq!(w.zone(bear), BF, "800.4a: not exiled");
    assert_eq!(w.controller(bear), 0);
    assert_eq!(w.owned_in_own_zones(1), 0, "800.4a: its cards ceased");
}

// ------------------------------------------------------------- #500 (F2)

/// Seats 2 and 3 concede first; seat 1, holding seat 0's creature through
/// its Aura when `clasp`, then concedes and the game ends (CR 104.2a).
/// Returns the creature (seat 0's) and the log index before the last
/// departure.
fn last_departure(seed: u64, clasp: bool, bare: bool) -> (W, ObjRef, usize) {
    let (mut w, _) = W::new(seed);
    let bear = if clasp {
        w.clasped(0, 1).0
    } else {
        w.put(CARD, 0, BF)
    };
    w.put(CARD, 1, BF);
    w.concede(1 << 2 | 1 << 3, 10);
    if bare {
        w.bare(1);
    }
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    assert_eq!(w.with(|cx| game::leave(cx, 1 << 1)), Ok(true));
    assert_eq!(w.step(), Outcome::Over);
    assert_eq!(armed.disarm(), 0);
    (w, bear, from)
}

/// The final store of a game-ending departure (CR 104.2a, 800.4a; #468):
/// after the leaver's `SeatLeaves` the only row is `GameOver` (seat 0
/// wins), alone in its batch, and the store keeps the leaver's objects and
/// seat 0's creature on the battlefield (800.4a's steps would make a state
/// nothing reads again).
fn assert_final(w: &mut W, bear: ObjRef, from: usize) {
    assert!(
        w.holds_anything_of(1),
        "#468: the leaver's objects are kept"
    );
    assert_eq!(w.zone(bear), BF);
    let rows = w.since(from);
    let leaves = rows
        .iter()
        .position(|e| e.event_kind() == Some(K::SeatLeaves))
        .expect("800.4a: SeatLeaves is logged");
    let over = rows
        .iter()
        .position(|e| e.event_kind() == Some(K::GameOver))
        .expect("104.2a: GameOver is logged");
    assert_eq!(rows[over].b, 1, "seat 0 wins");
    let departure = [
        K::ZoneMove,
        K::CeEnd,
        K::PopStack,
        K::TriggerPut,
        K::DelayedEnd,
        K::ShieldEnd,
    ];
    let steps = rows[leaves..]
        .iter()
        .any(|e| e.event_kind().is_some_and(|k| departure.contains(&k)));
    assert!(!steps, "#468: no 800.4a step after SeatLeaves");
    // Beside it only `TailOwed` 0: the bit the `SeatLeaves` batch set.
    let alone = rows
        .iter()
        .filter(|e| e.batch == rows[over].batch)
        .all(|e| {
            e.event_kind() == Some(K::GameOver) || (e.event_kind() == Some(K::TailOwed) && e.b == 0)
        });
    assert!(alone, "#468: GameOver is alone in its batch");
}

/// CR 104.2a, 800.4a (#500, #468): the last opponent of seat 0 leaves
/// holding seat 0's creature (a departure that would split at 800.4a's
/// "then"); it ends the game, so `GameOver` follows its `SeatLeaves` alone.
#[test]
fn a_game_ending_split_departure_is_game_over_alone() {
    let (mut w, bear, from) = last_departure(81, true, false);
    assert_final(&mut w, bear, from);
}

/// CR 104.2a, 800.4a (#500, #499, #468): as above with no card in the
/// leaver's own zones.
#[test]
fn a_game_ending_bare_split_departure_is_game_over_alone() {
    let (mut w, bear, from) = last_departure(82, true, true);
    assert_final(&mut w, bear, from);
}

/// CR 104.2a, 800.4a (#500, #468, the unsplit comparison): the leaver holds
/// nothing of another's.
#[test]
fn a_game_ending_whole_departure_is_game_over_alone() {
    let (mut w, bear, from) = last_departure(83, false, false);
    assert_final(&mut w, bear, from);
}

// ------------------------------------------------------------- #375 (L4)

impl W {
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

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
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

    /// Seat `u` (not the active seat `s`) controls `s`'s creature `card`
    /// through its control Aura and activates its mana ability at its
    /// priority, with the replacement permanents `stubs` (card, controller)
    /// in play; returns the first replacement choice. The source outlives
    /// `u`'s departure (it goes back to `s`, 800.4a), so only the seat test
    /// can stop the ability.
    fn activate(&mut self, card: u16, s: u8, u: u8, stubs: &[(u16, u8)]) -> Decision {
        let (src, _) = self.clasped_card(card, s, u);
        for &(c, seat) in stubs {
            self.put(c, seat, BF);
        }
        let d = self.to(|_, d| d.kind == DecisionKind::Priority && d.seat == u);
        assert_eq!(self.g.header.seat_fields[2], s, "seat s is active");
        let i = self.mana_ability(&d, src.slot);
        let r = decision(self.apply(&d, i));
        assert_eq!(r.kind, DecisionKind::Choose);
        assert_eq!(self.posing(&r), Some(FrameKind::Replace));
        assert!(self.has_frame(FrameKind::Activate));
        r
    }

    /// Whether a row of `kind` for seat `s` was logged after row `from`.
    fn logged(&self, kind: K, s: u8, from: usize) -> bool {
        self.since(from)
            .iter()
            .any(|e| e.event_kind() == Some(kind) && e.seat() == s)
    }
}

/// CR 605.3b, 616.1, 800.4a (#375 path a): seat `u` runs a mana ability
/// whose first op, the active seat's draw, waits on that seat's optional
/// "draw two instead". `u` concedes meanwhile: the rebuilt `Replace` frame
/// poses the offer again to the active seat, so `u`'s `Activate` frame is
/// not on top when the departure ends. Once the draw is done, the
/// ability's second op (the active seat loses 7 life) never runs: its
/// controller left.
#[test]
fn a_left_seats_mana_ability_under_another_seats_offer_runs_no_further() {
    let (mut w, d0) = W::new(91);
    let s = d0.seat;
    let u = (s + 1) % 4;
    let offer = w.activate(BROOK, s, u, &[(stub::MAY_DRAW_TWO, s)]);
    assert_eq!(offer.answerer, s, "the active seat chooses");
    let armed = gx_alloc::check::arm();
    assert_eq!(w.with(|cx| game::leave(cx, 1 << u)), Ok(true));
    assert_eq!(armed.disarm(), 0);
    assert!(w.has_frame(FrameKind::Activate), "path a: not on top");
    let from = w.log.n;
    w.play(1 << u, 40);
    assert!(!w.has_frame(FrameKind::Activate), "the frame is gone");
    assert!(w.logged(K::Draw, s, from), "the active seat drew");
    assert!(!w.logged(K::LoseLife, s, from), "800.4a: no second op");
}

/// CR 104.3, 605.3b, 616.1, 800.4a (#375 path b): the batch that holds a
/// departure waits on a replacement choice. Seat `u`'s mana ability makes
/// `u` lose the game in one batch with the active seat's life gain, which
/// two "gain one more" effects make wait on that seat's order choice; once
/// it finishes `u` has left, and the ability's second op (the active seat
/// loses 7 life) never runs.
#[test]
fn a_mana_ability_whose_departure_batch_waits_runs_no_further() {
    let (mut w, d0) = W::new(93);
    let s = d0.seat;
    let u = (s + 1) % 4;
    let plus = [(stub::GAIN_PLUS_ONE, s), (stub::GAIN_PLUS_ONE_TOO, s)];
    let offer = w.activate(SINK, s, u, &plus);
    assert_eq!(offer.answerer, s);
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let mut o = w.apply(&offer, 0);
    for _ in 0..40 {
        let Outcome::Decision(x) = o else { break };
        assert_ne!(x.answerer, u, "the left seat is asked nothing");
        o = w.apply(&x, 0);
    }
    assert_eq!(armed.disarm(), 0);
    assert_ne!(w.left() & (1 << u), 0, "104.3: u lost");
    assert!(!w.has_frame(FrameKind::Activate), "the frame is gone");
    assert!(w.logged(K::GainLife, s, from), "the first batch finished");
    assert!(!w.logged(K::LoseLife, s, from), "800.4a: no second op");
}

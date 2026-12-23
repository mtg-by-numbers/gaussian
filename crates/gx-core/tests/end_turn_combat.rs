//! `END_TURN` and `END_COMBAT` inside the combat phase (CR 725.1, 725.2; #869).
//!
//! Tests pending-trigger drop (725.1a, 725.2a), stack exile including the
//! resolving object (725.1b, 725.2b), no-priority SBA check (725.1c, 725.2c),
//! combat removal, duration expiry and step skip to cleanup or postcombat main
//! (725.1d, 725.1e, 725.2d, 725.2e), triggers during the process going on the
//! stack in cleanup / main2 (725.1f, 725.2f), ending the turn during cleanup
//! starting a new cleanup step (725.1d), and byte-equal rollback and replay.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, INSTANT};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_log::replay::{Record, verify_into};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, On, Spell, Target, Timing, Trigger, seat};
use gx_state::event::{EmitStore, Event, EventKind, emit, open_mark, rollback};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, Journal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

type St = n4::Store;
type Dv = n4::Derived;
type Rec = Record<St>;

const FILL: u16 = 1;
const BEAR: u16 = 10;
const DIES_WATCHER: u16 = 11;
const END_STEP_WATCHER: u16 = 12;
const END_COMBAT_WATCHER: u16 = 13;
const END_TURN_SPELL: u16 = 20;
const END_TURN_DMG_SPELL: u16 = 21;
const END_TURN_DESTROY_SPELL: u16 = 22;
const END_COMBAT_SPELL: u16 = 23;
const END_COMBAT_DMG_SPELL: u16 = 24;
const BUFF_COMBAT_SPELL: u16 = 25;
const PING_SPELL: u16 = 26;
const END_TURN_RETURN_SPELL: u16 = 27;
const END_COMBAT_RETURN_SPELL: u16 = 28;
const END_TURN_PING_DRAW_SPELL: u16 = 29;

const RT_END_TURN: u16 = 1;
const RT_END_TURN_DMG: u16 = 2;
const RT_END_TURN_DESTROY: u16 = 3;
const RT_END_COMBAT: u16 = 4;
const RT_END_COMBAT_DMG: u16 = 5;
const RT_BUFF_COMBAT: u16 = 6;
const RT_PING: u16 = 7;
const RT_END_TURN_RETURN: u16 = 8;
const RT_END_COMBAT_RETURN: u16 = 9;
const RT_END_TURN_PING_DRAW: u16 = 10;

const TR_DIES: u16 = 200;
const TR_END_STEP: u16 = 201;
const TR_END_COMBAT: u16 = 202;

const DECK: [u16; 30] = [FILL; 30];
const TARGET_CREATURE: [Target; 1] = [Target::plain(1 << 2, CREATURE, false)];

struct Book {
    end_turn: [Instr; 4],
    end_turn_dmg: [Instr; 4],
    end_turn_destroy: [Instr; 4],
    end_combat: [Instr; 4],
    end_combat_dmg: [Instr; 4],
    buff_combat: [Instr; 4],
    ping: [Instr; 4],
    end_turn_return: [Instr; 3],
    end_combat_return: [Instr; 3],
    end_turn_ping_draw: [Instr; 4],
    gain2: [Instr; 3],
    gain5: [Instr; 3],
    gain7: [Instr; 3],
}

impl Book {
    fn new() -> Self {
        let asm = |s| {
            let mut out = [Instr::ZERO; 4];
            assemble(s, &mut out).unwrap();
            out
        };
        let asm3 = |s| {
            let mut out = [Instr::ZERO; 3];
            assemble(s, &mut out).unwrap();
            out
        };
        Self {
            end_turn: asm("END_TURN\nGAIN_LIFE ctx.controller, #9\nRET"),
            end_turn_dmg: asm("DEAL_DAMAGE ctx.self, r0, #2\nEND_TURN\nRET"),
            end_turn_destroy: asm("DESTROY r0\nEND_TURN\nRET"),
            end_combat: asm("END_COMBAT\nGAIN_LIFE ctx.controller, #9\nRET"),
            end_combat_dmg: asm("DEAL_DAMAGE ctx.self, r0, #2\nEND_COMBAT\nRET"),
            buff_combat: asm("ADD_EFFECT #0, r0, #6\nRET"),
            ping: asm("GAIN_LIFE ctx.controller, #3\nRET"),
            // No trailing `Op::ZERO` padding: ends with `RETURN #0`, not `RET`.
            end_turn_return: asm3("END_TURN\nGAIN_LIFE ctx.controller, #9\nRETURN #0"),
            end_combat_return: asm3("END_COMBAT\nGAIN_LIFE ctx.controller, #9\nRETURN #0"),
            end_turn_ping_draw: asm(
                "DEAL_DAMAGE ctx.self, r0, #1\nDRAW ctx.controller, #2\nEND_TURN\nRET",
            ),
            gain2: asm3("GAIN_LIFE ctx.controller, #2\nRET"),
            gain5: asm3("GAIN_LIFE ctx.controller, #5\nRET"),
            gain7: asm3("GAIN_LIFE ctx.controller, #7\nRET"),
        }
    }

    fn spell_of(&self, r: u16) -> Option<Spell<'_>> {
        let s = |routine, ops, targets| Spell {
            timing: Timing::Instant,
            ops,
            targets,
            routine,
            ..Spell::EMPTY
        };
        Some(match r {
            RT_END_TURN => s(r, &self.end_turn, &[]),
            RT_END_TURN_DMG => s(r, &self.end_turn_dmg, &TARGET_CREATURE),
            RT_END_TURN_DESTROY => s(r, &self.end_turn_destroy, &TARGET_CREATURE),
            RT_END_COMBAT => s(r, &self.end_combat, &[]),
            RT_END_COMBAT_DMG => s(r, &self.end_combat_dmg, &TARGET_CREATURE),
            RT_BUFF_COMBAT => s(r, &self.buff_combat, &TARGET_CREATURE),
            RT_PING => s(r, &self.ping, &[]),
            RT_END_TURN_RETURN => s(r, &self.end_turn_return, &[]),
            RT_END_COMBAT_RETURN => s(r, &self.end_combat_return, &[]),
            RT_END_TURN_PING_DRAW => s(r, &self.end_turn_ping_draw, &TARGET_CREATURE),
            _ => return None,
        })
    }

    fn trig_of(&self, r: u16) -> Option<Trigger<'_>> {
        let t = |routine, on, who, ops| Trigger {
            on,
            seat: who,
            this: 0,
            filter: gx_prog::filter::Filter::ANY,
            effect: Spell {
                timing: Timing::Instant,
                ops,
                routine,
                ..Spell::EMPTY
            },
        };
        Some(match r {
            TR_DIES => t(r, On::Die, seat::ANY, &self.gain2),
            TR_END_STEP => t(r, On::Step(id::END), seat::YOU, &self.gain5),
            TR_END_COMBAT => t(r, On::Step(id::END_COMBAT), seat::YOU, &self.gain7),
            _ => return None,
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let mut f = Face::default();
        match card {
            BEAR | DIES_WATCHER => {
                f.types = CREATURE;
                f.power = 2;
                f.toughness = 2;
            }
            END_STEP_WATCHER | END_COMBAT_WATCHER => f.types = ENCHANTMENT,
            END_TURN_SPELL
            | END_TURN_DMG_SPELL
            | END_TURN_DESTROY_SPELL
            | END_COMBAT_SPELL
            | END_COMBAT_DMG_SPELL
            | BUFF_COMBAT_SPELL
            | PING_SPELL
            | END_TURN_RETURN_SPELL
            | END_COMBAT_RETURN_SPELL
            | END_TURN_PING_DRAW_SPELL => f.types = INSTANT,
            _ => {}
        }
        f
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if routine == RT_BUFF_COMBAT && i == 0 {
            return Some(Part {
                ext: 0,
                layer: layer::L7C,
                op: Op::ModPt,
                arg: 0,
                p: 2,
                t: 2,
                from_regs: false,
                cda: false,
                filter: Filter {
                    self_only: false,
                    types_any: 0,
                    ctl: Rel::Any,
                    other: false,
                    attached: false,
                },
            });
        }
        None
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        let r = match card {
            END_TURN_SPELL => RT_END_TURN,
            END_TURN_DMG_SPELL => RT_END_TURN_DMG,
            END_TURN_DESTROY_SPELL => RT_END_TURN_DESTROY,
            END_COMBAT_SPELL => RT_END_COMBAT,
            END_COMBAT_DMG_SPELL => RT_END_COMBAT_DMG,
            BUFF_COMBAT_SPELL => RT_BUFF_COMBAT,
            PING_SPELL => RT_PING,
            END_TURN_RETURN_SPELL => RT_END_TURN_RETURN,
            END_COMBAT_RETURN_SPELL => RT_END_COMBAT_RETURN,
            END_TURN_PING_DRAW_SPELL => RT_END_TURN_PING_DRAW,
            _ => return None,
        };
        self.spell_of(r)
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell_of(routine)
    }

    fn ability(&self, _card: u16, _face: u8, _i: u8) -> Option<Ability<'_>> {
        None
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        if i != 0 {
            return None;
        }
        let r = match card {
            DIES_WATCHER => TR_DIES,
            END_STEP_WATCHER => TR_END_STEP,
            END_COMBAT_WATCHER => TR_END_COMBAT,
            _ => return None,
        };
        self.trig_of(r)
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        self.trig_of(routine)
    }
}

struct World<'a, J, L> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: L,
    book: &'a Book,
    _j: core::marker::PhantomData<J>,
}

impl<'a, J: Journal, L: FullLog + 'static> World<'a, J, L> {
    fn new(seed: u64, book: &'a Book, mut log: L) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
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
        Self {
            g,
            d,
            x,
            log,
            book,
            _j: core::marker::PhantomData,
        }
    }

    fn put(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let b = gx_state::event::next_batch(&mut *self.g).unwrap();
        let ev = Event::zone_move(
            b,
            slot as u32 | (card as u32) << 16,
            pack_dest(to, Pos::Top),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24);
        emit::<J, dyn FullLog, St>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[]).unwrap()
    }

    fn drive(&mut self, mut stop: impl FnMut(&St, &Decision) -> bool) -> Decision {
        let mut o = step::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .unwrap();
        for _ in 0..20_000 {
            let Outcome::Decision(dec) = o else {
                panic!("expected decision, got {o:?}");
            };
            if stop(&self.g, &dec) {
                return dec;
            }
            o = apply::<J, dyn FullLog, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut self.log,
                &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
                dec.tag,
                0,
            )
            .unwrap();
        }
        panic!("did not reach target state");
    }

    fn pick(&mut self, dec: Decision, want: u32) -> Decision {
        let mut buf = [0u32; 64];
        let mut sink = legal::Sink::all(&mut buf);
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, self.book, &mut *self.x);
            let mut cx =
                Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
            let f = cx.frame(dec.frame).expect("posing frame");
            legal::enumerate(&mut cx, f, dec.kind, &mut sink);
        }
        let n = (sink.count() as usize).min(buf.len());
        let idx = buf[..n]
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("action {want:#x} not in {:?}", &buf[..n]));
        let o = apply::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
            dec.tag,
            idx as u16,
        )
        .unwrap();
        let Outcome::Decision(next) = o else {
            panic!("expected decision, got {o:?}");
        };
        next
    }

    fn cast(&mut self, dec: Decision, obj: ObjRef) -> Decision {
        self.pick(dec, code(class::CAST, u32::from(obj.slot) << 8))
    }

    fn target(&mut self, dec: Decision, obj: ObjRef) -> Decision {
        let arg = gx_core::legal::operand::OBJECT_BASE + u32::from(obj.slot);
        self.pick(dec, code(class::CHOOSE, arg))
    }

    fn pass_round(&mut self, mut dec: Decision) -> Decision {
        for _ in 0..4 {
            let o = apply::<J, dyn FullLog, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut self.log,
                &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
                dec.tag,
                0,
            )
            .unwrap();
            let Outcome::Decision(next) = o else {
                panic!("expected decision, got {o:?}");
            };
            dec = next;
        }
        dec
    }

    fn power(&mut self, obj: ObjRef) -> i16 {
        gx_view::derive::PullCx::new(self.book, &mut *self.x)
            .pull(&*self.g, &mut *self.d, ViewId::Chars)
            .unwrap();
        chars::get(&self.d.view(), obj.slot as usize).unwrap().power
    }
}

/// CR 725.1, 725.1a, 725.1b, 725.1d, 725.1e: ending the turn during combat
/// drops waiting triggers (from DESTROY before END_TURN), exiles the stack
/// including the resolving spell, removes attackers from combat, skips the end
/// step (so end-step triggers do not fire), and moves to the next turn.
#[test]
fn end_turn_exiles_stack_drops_pending_triggers_clears_combat_and_jumps_to_cleanup() {
    let book = Book::new();
    let mut w = World::<Undo, ()>::new(7, &book, ());
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::UPKEEP);
    let active = w.g.turn_plan.active;
    w.g.seats[active as usize].hand_mod = 5;
    let opp = (active + 1) % 4;
    let (bf, hand) = (zone::battlefield(n4::N), zone::hand(active as usize));
    let attacker = w.put(BEAR, active, bf);
    w.g.slots[attacker.slot as usize].status &= !status::SICK;
    let watcher = w.put(DIES_WATCHER, active, bf);
    let _end_watch = w.put(END_STEP_WATCHER, active, bf);
    let ping = w.put(PING_SPELL, active, hand);
    let end_turn = w.put(END_TURN_DESTROY_SPELL, active, hand);
    let dec = w.drive(|_, d| d.kind == DecisionKind::DeclareAttackers);
    let atk = code(
        class::ATTACK,
        gx_core::control::combat::operand(attacker.slot, u32::from(opp)),
    );
    let dec = w.pick(dec, atk);
    assert_eq!(w.g.turn_plan.cursor, id::ATTACKERS);
    assert_ne!(
        w.g.slots[attacker.slot as usize].status & status::ATTACKING,
        0
    );
    let dec = w.cast(dec, ping);
    let dec = w.cast(dec, end_turn);
    let dec = w.target(dec, watcher);
    let turn_before = w.g.turn_plan.turn_no;
    let next = w.pass_round(dec);
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w.g.turn_plan.turn_no, turn_before + 1);
    assert_eq!(w.g.turn_plan.cursor, id::UPKEEP);
    assert_eq!(w.g.slots[ping.slot as usize].zone, zone::exile(n4::N));
    assert_eq!(w.g.slots[end_turn.slot as usize].zone, zone::exile(n4::N));
    assert_eq!(
        w.g.slots[attacker.slot as usize].status & status::ATTACKING,
        0
    );
    assert_eq!(w.g.seats[active as usize].life, 40);
}

/// CR 725.1c, 725.1f, 514.3a: lethal damage marked before `END_TURN` kills the
/// creature during 725.1c's SBA check (before cleanup removes damage); its dies
/// trigger triggers during the ending process and goes on the stack in cleanup,
/// giving priority and repeating cleanup.
#[test]
fn triggers_created_during_end_turn_go_on_stack_in_cleanup_and_repeat_cleanup() {
    let book = Book::new();
    let mut w = World::<Undo, ()>::new(9, &book, ());
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::UPKEEP);
    let active = w.g.turn_plan.active;
    w.g.seats[active as usize].hand_mod = 5;
    let watcher = w.put(DIES_WATCHER, active, zone::battlefield(n4::N));
    let spell = w.put(END_TURN_DMG_SPELL, active, zone::hand(active as usize));
    let dec = w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let dec = w.cast(dec, spell);
    let dec = w.target(dec, watcher);
    let turn_before = w.g.turn_plan.turn_no;
    let next = w.pass_round(dec);
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w.g.turn_plan.turn_no, turn_before);
    assert_eq!(w.g.turn_plan.cursor, id::CLEANUP);
    assert_eq!(
        w.g.slots[watcher.slot as usize].zone,
        zone::graveyard(active as usize)
    );
    assert_eq!(w.g.slots[spell.slot as usize].zone, zone::exile(n4::N));
    assert_eq!(w.g.seats[active as usize].life, 40);
    let next = w.pass_round(next);
    assert_eq!(w.g.seats[active as usize].life, 42);
    assert_eq!(w.g.turn_plan.cursor, id::CLEANUP);
    let next = w.pass_round(next);
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w.g.turn_plan.turn_no, turn_before + 1);
    assert_eq!(w.g.turn_plan.cursor, id::UPKEEP);
}

/// Counts `StepBegin(CLEANUP)` events emitted during a game.
#[derive(Default)]
struct CleanupCount {
    cleanup_begins: u32,
}

impl FullLog for CleanupCount {
    fn append(&mut self, ev: &Event) {
        if ev.event_kind() == Some(EventKind::StepBegin) && ev.c() == u32::from(id::CLEANUP) {
            self.cleanup_begins += 1;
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

/// CR 725.1d: ending the turn during the cleanup step begins a new cleanup step,
/// emitting a second cleanup `StepBegin`, enforcing excess-hand discard (514.1),
/// and clearing damage marked during the first cleanup (514.2).
#[test]
fn end_turn_during_cleanup_begins_new_cleanup_step() {
    let book = Book::new();
    let mut w = World::<Full, CleanupCount>::new(11, &book, CleanupCount::default());
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::UPKEEP);
    let active = w.g.turn_plan.active;
    let (bf, hand) = (zone::battlefield(n4::N), zone::hand(active as usize));
    let bear = w.put(BEAR, active, bf);
    let watcher = w.put(DIES_WATCHER, active, bf);
    let first = w.put(END_TURN_DMG_SPELL, active, hand);
    let second = w.put(END_TURN_PING_DRAW_SPELL, active, hand);
    let dec = w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let hand_now = {
        let r = w.g.regions();
        zone::segment(r.order, r.zones, r.index, hand).len()
    };
    // Set max hand size so cleanup #1 needs no discard, while drawing 2 cards
    // before `END_TURN` in cleanup #1 forces an excess-hand discard in cleanup #2.
    w.g.seats[active as usize].hand_mod = (hand_now as i32 - 1 - 7) as i8;
    let dec = w.cast(dec, first);
    let dec = w.target(dec, watcher);
    let turn_before = w.g.turn_plan.turn_no;
    let dec = w.pass_round(dec);
    assert_eq!(w.g.turn_plan.cursor, id::CLEANUP);
    assert_eq!(w.log.cleanup_begins, 1);
    let dec = w.cast(dec, second);
    let dec = w.target(dec, bear);
    let discard = w.pass_round(dec);
    assert_eq!(discard.kind, DecisionKind::Choose);
    assert_eq!(w.g.turn_plan.cursor, id::CLEANUP);
    assert_eq!(w.g.turn_plan.turn_no, turn_before);
    assert_eq!(w.log.cleanup_begins, 2);
    assert_eq!(w.g.slots[bear.slot as usize].damage, 1);
    let Outcome::Decision(next) = apply::<Full, dyn FullLog, St, StoreRng>(
        &mut w.g,
        &mut w.d,
        &mut w.log,
        &mut Env::new(&mut StoreRng, w.book, &mut *w.x),
        discard.tag,
        0,
    )
    .unwrap() else {
        panic!("expected decision after cleanup #2 discard");
    };
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w.g.turn_plan.turn_no, turn_before + 1);
    assert_eq!(w.g.turn_plan.cursor, id::UPKEEP);
    assert_eq!(w.g.slots[bear.slot as usize].damage, 0);
    assert_eq!(w.g.seats[active as usize].life, 40);
    assert_eq!(w.g.slots[second.slot as usize].zone, zone::exile(n4::N));
}

/// CR 725.2, 725.2a to 725.2f: ending the combat phase during declare attackers
/// exiles the stack, checks SBAs (destroying a lethally damaged creature whose
/// dies trigger waits for MAIN2), removes attackers from combat, expires "until
/// end of combat" effects, skips end of combat (no end-of-combat triggers), and
/// jumps straight to MAIN2 where the 725.2f trigger goes on the stack.
#[test]
fn end_combat_inside_combat_exiles_stack_clears_combat_and_jumps_to_main2() {
    let book = Book::new();
    let mut w = World::<Undo, ()>::new(13, &book, ());
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let active = w.g.turn_plan.active;
    let opp = (active + 1) % 4;
    let (bf, hand) = (zone::battlefield(n4::N), zone::hand(active as usize));
    let attacker = w.put(BEAR, active, bf);
    w.g.slots[attacker.slot as usize].status &= !status::SICK;
    let watcher = w.put(DIES_WATCHER, active, bf);
    let _ec_watch = w.put(END_COMBAT_WATCHER, active, bf);
    let buff = w.put(BUFF_COMBAT_SPELL, active, hand);
    let ping = w.put(PING_SPELL, active, hand);
    let end_combat = w.put(END_COMBAT_DMG_SPELL, active, hand);
    let dec = w.drive(|_, d| d.kind == DecisionKind::DeclareAttackers);
    let atk = code(
        class::ATTACK,
        gx_core::control::combat::operand(attacker.slot, u32::from(opp)),
    );
    let dec = w.pick(dec, atk);
    let dec = w.cast(dec, buff);
    let dec = w.target(dec, attacker);
    let dec = w.pass_round(dec);
    assert_eq!(w.power(attacker), 4);
    let dec = w.cast(dec, ping);
    let dec = w.cast(dec, end_combat);
    let dec = w.target(dec, watcher);
    let next = w.pass_round(dec);
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w.g.turn_plan.cursor, id::MAIN2);
    assert_eq!(
        w.g.slots[attacker.slot as usize].status & status::ATTACKING,
        0
    );
    assert_eq!(w.g.slots[ping.slot as usize].zone, zone::exile(n4::N));
    assert_eq!(w.g.slots[end_combat.slot as usize].zone, zone::exile(n4::N));
    assert_eq!(
        w.g.slots[watcher.slot as usize].zone,
        zone::graveyard(active as usize)
    );
    assert_eq!(w.power(attacker), 2);
    let _ = w.pass_round(next);
    assert_eq!(w.g.seats[active as usize].life, 42);
}

/// D1, D2, D6: `END_TURN` and `END_COMBAT` roll back byte-equal under an `Undo`
/// mark, replay byte-equal from a `Full` log, and allocate nothing while armed.
#[test]
fn end_turn_and_end_combat_rollback_and_replay_byte_equal() {
    let book = Book::new();
    for (spell_card, want_step) in [(END_TURN_SPELL, id::CLEANUP), (END_COMBAT_SPELL, id::MAIN2)] {
        // 1. Undo rollback byte-equality (armed, 0 allocations).
        let mut w = World::<Undo, ()>::new(19, &book, ());
        w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
        let active = w.g.turn_plan.active;
        let spell = w.put(spell_card, active, zone::hand(active as usize));
        let dec = w.drive(|g, d| {
            d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::BEGIN_COMBAT
        });
        let dec = w.cast(dec, spell);
        let snap = *w.g;
        let armed = gx_alloc::check::arm();
        let mark = open_mark::<Undo, (), St>(&mut *w.g, &()).unwrap();
        let _ = w.pass_round(dec);
        assert_eq!(w.g.turn_plan.cursor, want_step);
        let mut keeps = [Event::ZERO; 16];
        rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), mark, &mut keeps, &[]).unwrap();
        assert_eq!(armed.disarm(), 0);
        assert!(*w.g == snap, "rollback must restore byte-equal store");

        // 2. Full log replay byte-equality.
        let mut base = Box::new(St::EMPTY);
        base.set_rng(&Xoshiro256::from_seed(19));
        let mut w2 = World::<Full, Rec>::new(19, &book, Rec::new(*base));
        w2.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
        let active2 = w2.g.turn_plan.active;
        let spell2 = w2.put(spell_card, active2, zone::hand(active2 as usize));
        let dec2 = w2.drive(|g, d| {
            d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::BEGIN_COMBAT
        });
        let dec2 = w2.cast(dec2, spell2);
        let _ = w2.pass_round(dec2);
        assert_eq!(w2.g.turn_plan.cursor, want_step);
        let mut replayed = Box::new(St::EMPTY);
        let mut rd = Box::new(Dv::ZERO);
        verify_into(&w2.log, &*w2.g, &mut *replayed, &mut *rd).unwrap();
    }
}

/// CR 725.1, 725.2, 725.2g: `END_TURN` and in-combat `END_COMBAT` stop
/// execution immediately without running trailing ops even when the routine
/// ends with `RETURN` (not `RET` / `Op::ZERO`); outside combat `END_COMBAT`
/// does nothing and trailing ops still run.
#[test]
fn end_turn_and_end_combat_stop_before_trailing_ops_with_return() {
    let book = Book::new();
    // 1. END_TURN; GAIN_LIFE #9; RETURN #0 in MAIN1 -> life stays 40.
    let mut w = World::<Undo, ()>::new(23, &book, ());
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::UPKEEP);
    let active = w.g.turn_plan.active;
    w.g.seats[active as usize].hand_mod = 5;
    let spell = w.put(END_TURN_RETURN_SPELL, active, zone::hand(active as usize));
    let dec = w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let dec = w.cast(dec, spell);
    let turn_before = w.g.turn_plan.turn_no;
    let next = w.pass_round(dec);
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w.g.turn_plan.turn_no, turn_before + 1);
    assert_eq!(w.g.turn_plan.cursor, id::UPKEEP);
    assert_eq!(w.g.slots[spell.slot as usize].zone, zone::exile(n4::N));
    assert_eq!(w.g.seats[active as usize].life, 40);

    // 2. END_COMBAT; GAIN_LIFE #9; RETURN #0 inside combat -> life stays 40.
    let mut w = World::<Undo, ()>::new(29, &book, ());
    let dec = w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let active = w.g.turn_plan.active;
    let spell = w.put(END_COMBAT_RETURN_SPELL, active, zone::hand(active as usize));
    let _ = dec;
    let dec =
        w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::BEGIN_COMBAT);
    let dec = w.cast(dec, spell);
    let next = w.pass_round(dec);
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w.g.turn_plan.cursor, id::MAIN2);
    assert_eq!(w.g.slots[spell.slot as usize].zone, zone::exile(n4::N));
    assert_eq!(w.g.seats[active as usize].life, 40);

    // 3. END_COMBAT; GAIN_LIFE #9; RETURN #0 outside combat (CR 725.2g) -> life becomes 49.
    let mut w = World::<Undo, ()>::new(31, &book, ());
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::UPKEEP);
    let active = w.g.turn_plan.active;
    let spell = w.put(END_COMBAT_RETURN_SPELL, active, zone::hand(active as usize));
    let dec = w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let dec = w.cast(dec, spell);
    let next = w.pass_round(dec);
    assert_eq!(next.kind, DecisionKind::Priority);
    assert_eq!(w.g.turn_plan.cursor, id::MAIN1);
    assert_eq!(
        w.g.slots[spell.slot as usize].zone,
        zone::graveyard(active as usize)
    );
    assert_eq!(w.g.seats[active as usize].life, 49);
}

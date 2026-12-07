//! `ENTER_BLOCKING` op (CR 506.3e, 509.4, 509.4a, 509.4b; #871).
//!
//! Tests putting a creature onto the battlefield blocking without firing block
//! triggers or setting `header_flag::BLOCKERS` (509.4), ignoring non-attacking
//! targets (509.4a), bypassing flying, menace, tapped status, and "can't block"
//! restrictions (509.4b), refusing attackers not attacking the blocker's
//! controller or their planeswalker (506.3e), and byte-equal rollback and
//! replay with zero allocations while armed.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, INSTANT, PLANESWALKER};
use gx_core::control::combat::{self, kw};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_log::replay::{Record, verify_into};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, On, Spell, Target, Timing, Trigger, seat, this};
use gx_state::event::emit::{combat_at, combat_flag, combat_header_flag, combat_role};
use gx_state::event::{Event, EventKind as K, emit, next_batch, open_mark, rollback};
use gx_state::journal::{Full, FullLog, Journal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::chars::ch_flag;

type St = n4::Store;
type Dv = n4::Derived;
type Rec = Record<St>;

const FILL: u16 = 1;
const BEAR: u16 = 10;
const TRIGGER_GUARD: u16 = 11;
const SKY_MENACE: u16 = 12;
const SITTER: u16 = 13;
const WALKER: u16 = 14;
const RELIC: u16 = 15;
const PUT_BLOCKING_SPELL: u16 = 20;
const PUT_ANY_BLOCKING_SPELL: u16 = 21;

const RT_PUT_BLOCKING: u16 = 1;
const RT_PUT_ANY_BLOCKING: u16 = 2;
const RT_CANT_BLOCK: u16 = 50;
const TR_BLOCKS: u16 = 200;

const DECK: [u16; 30] = [FILL; 30];
const TWO_CREATURES: [Target; 2] = [
    Target::plain(1 << 2, CREATURE, false),
    Target::plain(1 << 2, CREATURE, false),
];
const PERM_AND_CREATURE: [Target; 2] = [
    Target::plain(1 << 2, ARTIFACT | CREATURE, false),
    Target::plain(1 << 2, CREATURE, false),
];
const SITTER_STATIC: [Static; 1] = [Static {
    routine: RT_CANT_BLOCK,
    parts: 1,
    zones: 1,
}];

struct Book {
    enter_blocking: [Instr; 3],
    gain7: [Instr; 3],
}

impl Book {
    fn new() -> Self {
        let asm = |s| {
            let mut out = [Instr::ZERO; 3];
            assemble(s, &mut out).unwrap();
            out
        };
        Self {
            enter_blocking: asm("ENTER_BLOCKING r0, r1\nRET"),
            gain7: asm("GAIN_LIFE ctx.controller, #7\nRET"),
        }
    }

    fn spell_of(&self, r: u16) -> Option<Spell<'_>> {
        let s = |routine, targets| Spell {
            timing: Timing::Instant,
            ops: &self.enter_blocking,
            targets,
            routine,
            ..Spell::EMPTY
        };
        Some(match r {
            RT_PUT_BLOCKING => s(r, &TWO_CREATURES),
            RT_PUT_ANY_BLOCKING => s(r, &PERM_AND_CREATURE),
            _ => return None,
        })
    }

    fn trig_of(&self, r: u16) -> Option<Trigger<'_>> {
        if r == TR_BLOCKS {
            Some(Trigger {
                on: On::Blocks,
                this: this::SOURCE,
                seat: seat::ANY,
                filter: gx_prog::filter::Filter::ANY,
                effect: Spell {
                    timing: Timing::Instant,
                    ops: &self.gain7,
                    routine: TR_BLOCKS,
                    ..Spell::EMPTY
                },
            })
        } else {
            None
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power, toughness, keywords) = match card {
            BEAR | TRIGGER_GUARD | SITTER => (CREATURE, 2, 2, kw::HASTE),
            SKY_MENACE => (CREATURE, 2, 2, kw::HASTE | kw::FLYING | kw::MENACE),
            WALKER => (PLANESWALKER, 0, 0, 0),
            RELIC => (ARTIFACT, 0, 0, 0),
            PUT_BLOCKING_SPELL | PUT_ANY_BLOCKING_SPELL => (INSTANT, 0, 0, 0),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness,
            keywords,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == SITTER { &SITTER_STATIC } else { &[] }
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if routine == RT_CANT_BLOCK && part == 0 {
            Some(Part {
                ext: 0,
                layer: layer::L6,
                op: Op::Rule,
                arg: u64::from(ch_flag::CANT_BLOCK >> ch_flag::RULE_SHIFT),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            })
        } else {
            None
        }
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        match card {
            PUT_BLOCKING_SPELL => self.spell_of(RT_PUT_BLOCKING),
            PUT_ANY_BLOCKING_SPELL => self.spell_of(RT_PUT_ANY_BLOCKING),
            _ => None,
        }
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell_of(routine)
    }

    fn ability(&self, _card: u16, _face: u8, _i: u8) -> Option<Ability<'_>> {
        None
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        if i == 0 && card == TRIGGER_GUARD {
            self.trig_of(TR_BLOCKS)
        } else {
            None
        }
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

impl<'a, J: Journal, L: FullLog> World<'a, J, L> {
    fn new(seed: u64, book: &'a Book, mut log: L) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<J, L, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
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
        let b = next_batch(&mut *self.g).unwrap();
        let ev = Event::zone_move(
            b,
            slot as u32 | (card as u32) << 16,
            pack_dest(to, Pos::Top),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24);
        let r = emit::<J, L, St>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[]).unwrap();
        if card == WALKER && to == zone::battlefield(n4::N) {
            let b = next_batch(&mut *self.g).unwrap();
            let add = Event::new(K::AddCounters, b)
                .with_a(r.to_u32())
                .with_c(u32::from(gx_view::sba_cand::counter::LOYALTY) | (3 << 8));
            emit::<J, L, St>(&mut *self.g, &mut *self.d, &mut self.log, &add, &[]).unwrap();
        }
        r
    }

    fn drive(&mut self, mut stop: impl FnMut(&St, &Decision) -> bool) -> Decision {
        let mut o = step::<J, L, St, StoreRng>(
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
            o = apply::<J, L, St, StoreRng>(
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
                Ctx::<J, L, St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
            let f = cx.frame(dec.frame).expect("posing frame");
            legal::enumerate(&mut cx, f, dec.kind, &mut sink);
        }
        let n = (sink.count() as usize).min(buf.len());
        let idx = buf[..n]
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("action {want:#x} not in {:?}", &buf[..n]));
        let o = apply::<J, L, St, StoreRng>(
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

    fn cast_two(&mut self, dec: Decision, spell: ObjRef, t0: ObjRef, t1: ObjRef) -> Decision {
        let d = self.pick(dec, code(class::CAST, u32::from(spell.slot) << 8));
        assert_eq!(d.kind, DecisionKind::Choose);
        let d = self.pick(
            d,
            code(
                class::CHOOSE,
                legal::operand::OBJECT_BASE + u32::from(t0.slot),
            ),
        );
        assert_eq!(d.kind, DecisionKind::Choose);
        self.pick(
            d,
            code(
                class::CHOOSE,
                legal::operand::OBJECT_BASE + u32::from(t1.slot),
            ),
        )
    }

    fn pass_round(&mut self, mut dec: Decision) -> Decision {
        for _ in 0..4 {
            assert_eq!(dec.kind, DecisionKind::Priority);
            let o = apply::<J, L, St, StoreRng>(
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

    fn attack_with(&mut self, attacker: ObjRef, target: u32) -> Decision {
        let dec = self.drive(|_, d| d.kind == DecisionKind::DeclareAttackers);
        let atk = code(class::ATTACK, combat::operand(attacker.slot, target));
        let dec = self.pick(dec, atk);
        let dec = if dec.kind == DecisionKind::DeclareAttackers {
            self.pick(dec, code(class::DONE, 0))
        } else {
            dec
        };
        assert_eq!(dec.kind, DecisionKind::Priority);
        dec
    }
}

/// CR 509.4: `ENTER_BLOCKING` makes a creature block an attacking creature
/// with `row_flag::ENTERED`, leaves `header_flag::BLOCKERS` clear, does not
/// fire "whenever [creature] blocks" triggers, and trades in combat damage.
#[test]
fn enter_blocking_puts_creature_blocking_without_firing_block_triggers() {
    let book = Book::new();
    let mut w = World::<Undo, ()>::new(11, &book, ());
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let active = w.g.turn_plan.active;
    let def = (active + 1) % 4;
    let bf = zone::battlefield(n4::N);
    let attacker = w.put(BEAR, active, bf);
    let guard = w.put(TRIGGER_GUARD, def, bf);
    let spell = w.put(PUT_BLOCKING_SPELL, def, zone::hand(def as usize));

    let dec = w.attack_with(attacker, u32::from(def));
    let dec = w.pick(dec, code(class::PASS, 0));
    assert_eq!(dec.seat, def);
    let dec = w.cast_two(dec, spell, guard, attacker);
    let _ = w.pass_round(dec);

    assert_ne!(w.g.slots[guard.slot as usize].status & status::BLOCKING, 0);
    assert_eq!(combat::n_pairs(&mut *w.g), 1);
    let brow = (0..combat::n_rows(&mut *w.g))
        .find_map(|i| combat::row(&mut *w.g, i).filter(|c| c.obj == guard.to_u32()))
        .expect("blocker row");
    assert_eq!(brow.flags & combat_role::MASK, combat_role::BLOCKER);
    assert_ne!(brow.flags & combat_flag::ENTERED, 0);
    assert_eq!(
        w.g.combat[combat_at::FLAGS] & combat_header_flag::BLOCKERS,
        0
    );
    assert_eq!(w.g.seats[def as usize].life, 40);

    // Advance to postcombat main: the 2/2 attacker and 2/2 entered blocker traded.
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN2);
    assert_eq!(w.g.seats[def as usize].life, 40);
    assert_eq!(
        w.g.slots[attacker.slot as usize].zone,
        zone::graveyard(active as usize)
    );
    assert_eq!(
        w.g.slots[guard.slot as usize].zone,
        zone::graveyard(def as usize)
    );
}

/// CR 509.4a: `ENTER_BLOCKING` targeting a creature that is not attacking
/// leaves the entering creature on the battlefield, not blocking.
#[test]
fn enter_blocking_non_attacking_target_does_nothing() {
    let book = Book::new();
    let mut w = World::<Undo, ()>::new(12, &book, ());
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let active = w.g.turn_plan.active;
    let def = (active + 1) % 4;
    let bf = zone::battlefield(n4::N);
    let attacker = w.put(BEAR, active, bf);
    let idle = w.put(BEAR, active, bf);
    let guard = w.put(BEAR, def, bf);
    let spell = w.put(PUT_BLOCKING_SPELL, def, zone::hand(def as usize));

    let dec = w.attack_with(attacker, u32::from(def));
    let dec = w.pick(dec, code(class::PASS, 0));
    let dec = w.cast_two(dec, spell, guard, idle);
    let _ = w.pass_round(dec);

    assert_eq!(w.g.slots[guard.slot as usize].zone, bf);
    assert_eq!(w.g.slots[guard.slot as usize].status & status::BLOCKING, 0);
    assert_eq!(combat::n_pairs(&mut *w.g), 0);
}

/// CR 509.4b: `ENTER_BLOCKING` ignores flying, menace, tapped status, and
/// "can't block" restrictions.
#[test]
fn enter_blocking_ignores_flying_and_cant_block_restrictions() {
    let book = Book::new();
    let mut w = World::<Undo, ()>::new(13, &book, ());
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let active = w.g.turn_plan.active;
    let def = (active + 1) % 4;
    let bf = zone::battlefield(n4::N);
    let attacker = w.put(SKY_MENACE, active, bf);
    let sitter = w.put(SITTER, def, bf);
    w.g.slots[sitter.slot as usize].status |= status::TAPPED;
    let spell = w.put(PUT_BLOCKING_SPELL, def, zone::hand(def as usize));

    let dec = w.attack_with(attacker, u32::from(def));
    let dec = w.pick(dec, code(class::PASS, 0));
    let dec = w.cast_two(dec, spell, sitter, attacker);
    let _ = w.pass_round(dec);

    assert_ne!(w.g.slots[sitter.slot as usize].status & status::BLOCKING, 0);
    assert_eq!(combat::n_pairs(&mut *w.g), 1);

    // Advances cleanly past declare blockers (menace is not owed) and trades in damage.
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN2);
    assert_eq!(w.g.seats[def as usize].life, 40);
    assert_eq!(
        w.g.slots[attacker.slot as usize].zone,
        zone::graveyard(active as usize)
    );
    assert_eq!(
        w.g.slots[sitter.slot as usize].zone,
        zone::graveyard(def as usize)
    );
}

/// CR 506.3e (and 506.3a): a creature controlled by a seat the attacker is not
/// attacking stays out of combat; a creature whose controller controls an
/// attacked planeswalker enters blocking; a noncreature never blocks.
#[test]
fn enter_blocking_attacker_attacking_another_seat_does_nothing() {
    let book = Book::new();
    let mut w = World::<Undo, ()>::new(14, &book, ());
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let active = w.g.turn_plan.active;
    let def1 = (active + 1) % 4;
    let def2 = (active + 2) % 4;
    let bf = zone::battlefield(n4::N);
    let attacker = w.put(BEAR, active, bf);
    let bystander = w.put(BEAR, def2, bf);
    let relic = w.put(RELIC, def1, bf);
    let spell_wrong = w.put(PUT_BLOCKING_SPELL, def2, zone::hand(def2 as usize));
    let spell_noncr = w.put(PUT_ANY_BLOCKING_SPELL, def1, zone::hand(def1 as usize));

    let dec = w.attack_with(attacker, u32::from(def1));
    // def1 tries to put a noncreature artifact blocking (506.3a): does nothing.
    let dec = w.pick(dec, code(class::PASS, 0));
    let dec = w.cast_two(dec, spell_noncr, relic, attacker);
    let dec = w.pass_round(dec);
    assert_eq!(w.g.slots[relic.slot as usize].status & status::BLOCKING, 0);
    assert_eq!(combat::n_pairs(&mut *w.g), 0);

    // def2 tries to put its creature blocking an attacker attacking def1 (506.3e).
    let dec = w.pick(dec, code(class::PASS, 0));
    let dec = w.pick(dec, code(class::PASS, 0));
    assert_eq!(dec.seat, def2);
    let dec = w.cast_two(dec, spell_wrong, bystander, attacker);
    let _ = w.pass_round(dec);
    assert_eq!(
        w.g.slots[bystander.slot as usize].status & status::BLOCKING,
        0
    );
    assert_eq!(combat::n_pairs(&mut *w.g), 0);

    // Positive planeswalker check (506.3e): attacker attacks def1's planeswalker,
    // def1's creature enters blocking it.
    let mut w2 = World::<Undo, ()>::new(15, &book, ());
    w2.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let active = w2.g.turn_plan.active;
    let def1 = (active + 1) % 4;
    let attacker = w2.put(BEAR, active, bf);
    let walker = w2.put(WALKER, def1, bf);
    let guard = w2.put(BEAR, def1, bf);
    let spell = w2.put(PUT_BLOCKING_SPELL, def1, zone::hand(def1 as usize));
    let dec = w2.attack_with(attacker, combat::TARGET_OBJ + u32::from(walker.slot));
    let dec = w2.pick(dec, code(class::PASS, 0));
    let dec = w2.cast_two(dec, spell, guard, attacker);
    let _ = w2.pass_round(dec);
    assert_ne!(w2.g.slots[guard.slot as usize].status & status::BLOCKING, 0);
    assert_eq!(combat::n_pairs(&mut *w2.g), 1);
}

/// D1, D2, D6: `ENTER_BLOCKING` rolls back byte-equal under an `Undo` mark with
/// zero allocations while armed, and replays byte-equal from a `Full` log.
#[test]
fn enter_blocking_rollback_and_replay_byte_equal() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);

    // 1. Undo rollback byte-equality (armed, 0 allocations).
    let mut w = World::<Undo, ()>::new(16, &book, ());
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let active = w.g.turn_plan.active;
    let def = (active + 1) % 4;
    let attacker = w.put(BEAR, active, bf);
    let guard = w.put(BEAR, def, bf);
    let spell = w.put(PUT_BLOCKING_SPELL, def, zone::hand(def as usize));
    let dec = w.attack_with(attacker, u32::from(def));
    let dec = w.pick(dec, code(class::PASS, 0));
    let dec = w.cast_two(dec, spell, guard, attacker);
    let snap = *w.g;
    let armed = gx_alloc::check::arm();
    let mark = open_mark::<Undo, (), St>(&mut *w.g, &()).unwrap();
    let _ = w.pass_round(dec);
    assert_ne!(w.g.slots[guard.slot as usize].status & status::BLOCKING, 0);
    let mut keeps = [Event::ZERO; 16];
    rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), mark, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*w.g == snap, "rollback must restore byte-equal store");

    // 2. Full log replay byte-equality.
    let mut base = Box::new(St::EMPTY);
    base.set_rng(&Xoshiro256::from_seed(16));
    let mut w2 = World::<Full, Rec>::new(16, &book, Rec::new(*base));
    w2.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let active = w2.g.turn_plan.active;
    let def = (active + 1) % 4;
    let attacker = w2.put(BEAR, active, bf);
    let guard = w2.put(BEAR, def, bf);
    let spell = w2.put(PUT_BLOCKING_SPELL, def, zone::hand(def as usize));
    let dec = w2.attack_with(attacker, u32::from(def));
    let dec = w2.pick(dec, code(class::PASS, 0));
    let dec = w2.cast_two(dec, spell, guard, attacker);
    let _ = w2.pass_round(dec);
    assert_ne!(w2.g.slots[guard.slot as usize].status & status::BLOCKING, 0);
    let mut replayed = Box::new(St::EMPTY);
    let mut rd = Box::new(Dv::ZERO);
    verify_into(&w2.log, &*w2.g, &mut *replayed, &mut *rd).unwrap();
}

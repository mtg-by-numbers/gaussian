//! Face-down entry rules (CR 701.40a, 701.58a, 701.62, 708.2, 614.12):
//!
//! - A card put onto the battlefield face down (manifest, cloak, manifest dread,
//!   or an already face-down spell resolving from the stack) must not apply its
//!   hidden front face's `Program::entry` modifiers (enters tapped, enters with
//!   counters).
//! - Manifest dread and plain manifest/cloak across a replacement suspension:
//!   after the replacement resolves, the unchosen card is milled, the
//!   "manifests dread" trigger fires, register `a` follows the entered object
//!   (so a following `TURN_FACE_UP r0` works), and `aux` is cleared so a
//!   subsequent manifest dread in the same routine works cleanly.
//!
//! Every engine call runs armed and allocates nothing.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, INSTANT};
use gx_core::act::{self, Acted};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::{Context, Exec, Routine, Work};
use gx_prog::enter::{Entry, flags};
use gx_prog::filter::Filter as ProgFilter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{On, Spell, Timing, Trigger, seat, this};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static, face_down};
use gx_view::derive::PullCx;
use gx_view::repl_index::stub;
use gx_view::sba_cand::counter;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const PLAIN_CARD: u16 = 1;
const ENTRY_CARD: u16 = 2;
const DREAD_WATCH: u16 = 3;
const SPELL_CARD: u16 = 4;

const SPELL_ROUTINE: u16 = 7;
const WATCH_ROUTINE: u16 = 11;

struct Book {
    ops: [Op; 16],
    n: usize,
    regs: u8,
    watch_ops: [Op; 4],
    watch_n: usize,
}

impl Book {
    fn new(text: &str, regs: u8) -> Self {
        let mut ops = [Op::ZERO; 16];
        let n = assemble(text, &mut ops).expect("assemble spell") + 1;
        let mut watch_ops = [Op::ZERO; 4];
        let watch_n = assemble("GAIN_LIFE ctx.controller, #3\nRET", &mut watch_ops)
            .expect("assemble watch")
            + 1;
        Self {
            ops,
            n,
            regs,
            watch_ops,
            watch_n,
        }
    }

    fn spell_def(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &[],
            regs: self.regs,
            routine: SPELL_ROUTINE,
            ..Spell::EMPTY
        }
    }

    fn watch_trigger(&self) -> Trigger<'_> {
        Trigger {
            on: On::ManifestDread,
            seat: seat::YOU,
            this: this::ANY,
            filter: ProgFilter::ANY,
            effect: Spell {
                timing: Timing::Instant,
                ops: &self.watch_ops[..self.watch_n],
                regs: 1,
                routine: WATCH_ROUTINE,
                ..Spell::EMPTY
            },
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, face: u8) -> Face {
        if face != 0 {
            return Face::default();
        }
        match card {
            PLAIN_CARD | ENTRY_CARD => Face {
                types: CREATURE,
                power: 5,
                toughness: 6,
                name: u32::from(card),
                ..Face::default()
            },
            DREAD_WATCH => Face {
                types: ENCHANTMENT,
                name: u32::from(card),
                ..Face::default()
            },
            SPELL_CARD => Face {
                types: INSTANT,
                name: u32::from(card),
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }

    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }

    fn has_entries(&self) -> bool {
        true
    }

    fn entry(&self, card: u16, face: u8) -> Entry {
        if card == ENTRY_CARD && face == 0 {
            Entry {
                flags: flags::TAPPED,
                counters: [(counter::PLUS_ONE, 2), (0, 0)],
                ..Entry::NONE
            }
        } else {
            Entry::NONE
        }
    }

    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == SPELL_CARD).then(|| self.spell_def())
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL_ROUTINE).then(|| self.spell_def())
    }

    fn has_triggers(&self) -> bool {
        true
    }

    fn trigger(&self, card: u16, face: u8, i: u8) -> Option<Trigger<'_>> {
        (card == DREAD_WATCH && face == 0 && i == 0).then(|| self.watch_trigger())
    }

    fn trigger_by_routine(&self, r: u16) -> Option<Trigger<'_>> {
        (r == WATCH_ROUTINE).then(|| self.watch_trigger())
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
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

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(book: Book, deck0: &[u16]) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let filler = [PLAIN_CARD; 15];
        let decks: [&[u16]; 4] = [deck0, &filler, &filler, &filler];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .expect("game start");
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, NoLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, NoLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env)
            .expect("step")
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env, d.tag, i)
            .expect("apply")
    }

    fn first_free(&self) -> u32 {
        (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot") as u32
    }

    fn put_card_at(&mut self, card: u16, seat: u8, z: u8, pos: Pos) -> ObjRef {
        let slot = self.first_free();
        let o = self.with(|cx| {
            let b = cx.batch().expect("batch");
            let to = pack_dest(z, pos);
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).expect("put card")
        });
        self.g.slots[o.slot as usize].set_controller(seat);
        o
    }

    fn put_card(&mut self, card: u16, seat: u8, z: u8) -> ObjRef {
        self.put_card_at(card, seat, z, Pos::Top)
    }

    fn clear_library(&mut self, seat: u8) {
        let lib = zone::library(usize::from(seat));
        loop {
            let first = self.g.zone_slots(lib).first().copied();
            let Some(si) = first else { break };
            let o = ObjRef {
                slot: si,
                incarnation: self.g.slots[usize::from(si)].incarnation,
            };
            self.with(|cx| {
                let b = cx.batch().expect("batch");
                let ev =
                    Event::zone_move(b, o.to_u32(), pack_dest(zone::NONE, Pos::Top), Cause::Cease);
                cx.emit_with(&ev, &[]).expect("cease");
            });
        }
    }

    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }

    /// Advances to a priority decision where seat 0 can cast `SPELL_CARD`.
    fn ready_to_cast(&mut self) -> (Decision, u8) {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("unexpected {o:?}");
            };
            if d.kind == DecisionKind::Priority && d.seat == 0 && d.count > 1 {
                return (d, 0);
            }
            o = self.apply(&d, 0);
        }
        panic!("seat 0 never received a castable priority");
    }

    fn resolve_with_choices(&mut self, start: Decision, choices: &[u16]) -> (u32, u32) {
        let mut d = start;
        let mut ci = 0;
        let mut seen_choose = 0u32;
        let mut triggers_seen = 0u32;
        for _ in 0..128 {
            let pick = if d.kind == DecisionKind::Choose {
                seen_choose += 1;
                let p = choices.get(ci).copied().unwrap_or(0);
                ci += 1;
                p
            } else {
                0
            };
            let o = self.apply(&d, pick);
            let Outcome::Decision(next) = o else {
                panic!("unexpected {o:?}");
            };
            d = next;
            if d.kind == DecisionKind::Priority && self.stack_len() > 0 {
                triggers_seen = triggers_seen.max(self.stack_len() as u32);
            }
            if d.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return (seen_choose, triggers_seen);
            }
        }
        panic!("resolution did not finish");
    }
}

fn counter_count(g: &St, si: usize) -> u32 {
    let s = g.slots[si];
    let mut total = 0u32;
    for w in [s.counters_0, s.counters_1] {
        if w != 0 {
            total += w >> 8;
        }
    }
    total
}

// ---------------------------------------------------------------- Finding 2

/// CR 701.40a, 701.58a, 701.62, 708.2, 614.12: manifesting or cloaking a card
/// whose front face has `Program::entry` (enters tapped, enters with counters)
/// must skip those front-face entry modifiers. Moving it face up still applies them.
#[test]
fn manifest_and_cloak_skip_front_face_entry_modifiers() {
    for kind in [0u8, 1u8] {
        let book = Book::new("RET", 1);
        let mut g = Box::new(St::EMPTY);
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let mut log = NoLog;
        g.regions().seat_fields[0] = 2;

        let lib0 = zone::library(0);
        let bf = zone::battlefield(4);
        let top = {
            let b = *g.regions().batch_next;
            let ev = Event::zone_move(b, 0, pack_dest(lib0, Pos::Top), Cause::Create)
                .with_b(u32::from(ENTRY_CARD));
            let o = emit::<NoJournal, _, _>(&mut *g, &mut *d, &mut log, &ev, &[]).expect("put");
            gx_state::event::next_batch(&mut *g).expect("next_batch");
            o
        };

        let text = if kind == 0 {
            "MANIFEST r0, ctx.controller, #0\nRET"
        } else {
            "MANIFEST r0, ctx.controller, #1\nRET"
        };
        let mut ops = [Op::ZERO; 8];
        let n = assemble(text, &mut ops).expect("assemble");
        let mut staged = [Event::ZERO; 32];
        let mut payload = [0u16; 32];
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&book, &mut *x),
            },
        );
        let mut ch = StoreRng;
        ex.run::<NoJournal, _, _, _>(
            &mut *g,
            &mut *d,
            &mut log,
            &mut ch,
            &Routine {
                ops: &ops[..=n],
                consts: &[],
            },
            100,
        )
        .expect("exec");
        assert_eq!(armed.disarm(), 0);

        let si = usize::from(top.slot);
        let s = g.slots[si];
        assert_eq!(s.zone, bf, "kind {kind}: entered battlefield");
        assert_ne!(s.status & status::FACE_DOWN, 0, "kind {kind}: face down");
        assert_eq!(
            s.status & status::TAPPED,
            0,
            "kind {kind}: face-down entry must not enter tapped (CR 708.2, 614.12)"
        );
        assert_eq!(
            counter_count(&g, si),
            0,
            "kind {kind}: face-down entry must not enter with front-face counters"
        );
    }
}

/// CR 708.2, 708.4, 614.12: a permanent spell already face down on the stack
/// resolving onto the battlefield must not apply its hidden front face's entry
/// modifiers; a face-up card in the same batch still applies its own.
#[test]
fn already_facedown_and_mixed_batch_skip_only_facedown_entries() {
    let book = Book::new("RET", 1);
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let mut log = NoLog;
    g.regions().seat_fields[0] = 2;

    let stack = zone::stack(4);
    let lib0 = zone::library(0);
    let bf = zone::battlefield(4);

    // Slot 0: already face-down spell on the stack (CR 708.4).
    let fd_spell = {
        let b = *g.regions().batch_next;
        let ev = Event::zone_move(b, 0, pack_dest(stack, Pos::Top), Cause::Create)
            .with_b(u32::from(ENTRY_CARD));
        let o = emit::<NoJournal, _, _>(&mut *g, &mut *d, &mut log, &ev, &[]).expect("put");
        gx_state::event::next_batch(&mut *g).expect("next_batch");
        g.slots[usize::from(o.slot)].status |= status::FACE_DOWN;
        g.slots[usize::from(o.slot)].down = face_down::PLAIN;
        o
    };

    // Slot 1: card in library entering face down via TurnFaceDown in same batch.
    let lib_fd = {
        let b = *g.regions().batch_next;
        let ev = Event::zone_move(b, 1, pack_dest(lib0, Pos::Top), Cause::Create)
            .with_b(u32::from(ENTRY_CARD));
        let o = emit::<NoJournal, _, _>(&mut *g, &mut *d, &mut log, &ev, &[]).expect("put");
        gx_state::event::next_batch(&mut *g).expect("next_batch");
        o
    };

    // Slot 2: card in library entering face UP in the same batch.
    let lib_up = {
        let b = *g.regions().batch_next;
        let ev = Event::zone_move(b, 2, pack_dest(lib0, Pos::Top), Cause::Create)
            .with_b(u32::from(ENTRY_CARD));
        let o = emit::<NoJournal, _, _>(&mut *g, &mut *d, &mut log, &ev, &[]).expect("put");
        gx_state::event::next_batch(&mut *g).expect("next_batch");
        o
    };

    let lib_fd_after = ObjRef {
        slot: lib_fd.slot,
        incarnation: zone::next_incarnation(lib_fd.incarnation),
    };
    let rows = [
        Event::zone_move(
            0,
            fd_spell.to_u32(),
            pack_dest(bf, Pos::Top),
            Cause::Resolve,
        ),
        Event::zone_move(0, lib_fd.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect),
        Event::new(K::TurnFaceDown, 0)
            .with_a(lib_fd_after.to_u32())
            .with_cause(face_down::PLAIN),
        Event::zone_move(0, lib_up.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect),
    ];

    let armed = gx_alloc::check::arm();
    let mut pcx = PullCx::new(&book, &mut *x);
    let acted = act::act::<NoJournal, _, _>(&mut *g, &mut *d, &mut log, &mut pcx, &rows, &[], &[])
        .expect("act");
    assert_eq!(armed.disarm(), 0);
    assert!(matches!(acted, Acted::Done { .. }));

    // Face-down spell: face down, untapped, 0 counters.
    let s0 = g.slots[usize::from(fd_spell.slot)];
    assert_eq!(s0.zone, bf);
    assert_ne!(s0.status & status::FACE_DOWN, 0);
    assert_eq!(s0.status & status::TAPPED, 0, "face-down spell untapped");
    assert_eq!(counter_count(&g, usize::from(fd_spell.slot)), 0);

    // Paired TurnFaceDown move: face down, untapped, 0 counters.
    let s1 = g.slots[usize::from(lib_fd.slot)];
    assert_eq!(s1.zone, bf);
    assert_ne!(s1.status & status::FACE_DOWN, 0);
    assert_eq!(
        s1.status & status::TAPPED,
        0,
        "paired TurnFaceDown untapped"
    );
    assert_eq!(counter_count(&g, usize::from(lib_fd.slot)), 0);

    // Face-up move in the same batch: face up, TAPPED, 2 counters.
    let s2 = g.slots[usize::from(lib_up.slot)];
    assert_eq!(s2.zone, bf);
    assert_eq!(s2.status & status::FACE_DOWN, 0);
    assert_ne!(s2.status & status::TAPPED, 0, "face-up entry still taps");
    assert_eq!(counter_count(&g, usize::from(lib_up.slot)), 2);
}

// ---------------------------------------------------------------- Finding 1

/// CR 701.62a, 701.62b, 400.7: manifest dread across a replacement suspension
/// must mill the unchosen card, fire the "manifests dread" trigger, follow the
/// entered object in register `a` (so `TURN_FACE_UP r0` turns it up), and
/// clear `aux` so a second manifest dread in the same routine also succeeds.
#[test]
fn manifest_dread_across_replacement_mills_triggers_follows_reg_and_clears_aux() {
    let deck = [SPELL_CARD; 15];
    let text =
        "MANIFEST r0, ctx.controller, #2\nTURN_FACE_UP r0\nMANIFEST r1, ctx.controller, #2\nRET";
    let mut w = World::new(Book::new(text, 0x12), &deck);
    let (d, caster) = w.ready_to_cast();

    let bf = zone::battlefield(4);
    let lib = zone::library(usize::from(caster));
    let gy = zone::graveyard(usize::from(caster));

    w.put_card(stub::MAY_ENTER, caster, bf);
    w.put_card(DREAD_WATCH, caster, bf);

    w.clear_library(caster);
    // Push top-to-bottom via Pos::Bottom so slot order matches library order
    // (first < second < third < fourth; option 0 picks the top card of each pair).
    let first = w.put_card_at(ENTRY_CARD, caster, lib, Pos::Bottom);
    let second = w.put_card_at(PLAIN_CARD, caster, lib, Pos::Bottom);
    let third = w.put_card_at(PLAIN_CARD, caster, lib, Pos::Bottom);
    let fourth = w.put_card_at(PLAIN_CARD, caster, lib, Pos::Bottom);

    let armed = gx_alloc::check::arm();
    let p = match w.apply(&d, 1) {
        Outcome::Decision(d) => d,
        other => panic!("expected decision {other:?}"),
    };
    // Choices: (1) dread #1 library pick: index 0 (first), (2) MAY_ENTER choice: 0,
    // (3) dread #2 library pick: index 0 (third), (4) MAY_ENTER choice: 0.
    let (choices, _) = w.resolve_with_choices(p, &[0, 0, 0, 0]);
    assert_eq!(armed.disarm(), 0);

    assert!(
        choices >= 4,
        "expected 2 library + 2 replacement choices, got {choices}"
    );

    // First manifest dread: `first` entered face down (no entry modifiers!) then
    // was turned face up by `TURN_FACE_UP r0` (proving r0 followed!).
    let s1 = w.g.slots[usize::from(first.slot)];
    assert_eq!(s1.zone, bf, "first entered battlefield");
    assert_eq!(
        s1.status & status::FACE_DOWN,
        0,
        "TURN_FACE_UP r0 must have turned first face up"
    );
    assert_eq!(
        s1.status & status::TAPPED,
        0,
        "first skipped front-face tap"
    );
    assert_eq!(counter_count(&w.g, usize::from(first.slot)), 0);

    // Unchosen card of dread #1 was milled to graveyard!
    assert_eq!(
        w.g.slots[usize::from(second.slot)].zone,
        gy,
        "second must be milled to graveyard after replacement suspension"
    );

    // Second manifest dread (only works if aux was cleared!): third entered face down,
    // fourth was milled to graveyard.
    let s3 = w.g.slots[usize::from(third.slot)];
    assert_eq!(
        s3.zone, bf,
        "third entered battlefield in second manifest dread"
    );
    assert_ne!(s3.status & status::FACE_DOWN, 0, "third stays face down");
    assert_eq!(
        w.g.slots[usize::from(fourth.slot)].zone,
        gy,
        "fourth milled to graveyard in second manifest dread"
    );

    // Both "manifests dread" triggers fired and resolved (+3 life each: 20 -> 26).
    assert_eq!(
        w.g.seats[usize::from(caster)].life,
        26,
        "both manifests-dread triggers must fire and resolve"
    );
}

/// CR 701.62a, 701.62b, 400.7: 1-card library manifest dread across a
/// replacement suspension fires the trigger, updates `r0`, and clears `aux`.
#[test]
fn manifest_dread_one_card_library_across_replacement_triggers_and_follows_reg() {
    let deck = [SPELL_CARD; 15];
    let mut w = World::new(
        Book::new(
            "MANIFEST r0, ctx.controller, #2\nTURN_FACE_UP r0\nRET",
            0x11,
        ),
        &deck,
    );
    let (d, caster) = w.ready_to_cast();
    let bf = zone::battlefield(4);
    let lib = zone::library(usize::from(caster));

    w.put_card(stub::MAY_ENTER, caster, bf);
    w.put_card(DREAD_WATCH, caster, bf);
    w.clear_library(caster);
    let only = w.put_card(PLAIN_CARD, caster, lib);

    let armed = gx_alloc::check::arm();
    let p = match w.apply(&d, 1) {
        Outcome::Decision(d) => d,
        other => panic!("expected decision {other:?}"),
    };
    let (choices, _) = w.resolve_with_choices(p, &[0]);
    assert_eq!(armed.disarm(), 0);

    assert!(choices >= 1, "expected replacement choice");
    let s = w.g.slots[usize::from(only.slot)];
    assert_eq!(s.zone, bf);
    assert_eq!(
        s.status & status::FACE_DOWN,
        0,
        "TURN_FACE_UP r0 must turn the entered permanent face up"
    );
    assert_eq!(
        w.g.seats[usize::from(caster)].life,
        23,
        "manifests-dread trigger must fire after 1-card suspension"
    );
}

/// CR 701.40a, 701.58a, 400.7: plain manifest (`#0`) and cloak (`#1`) across a
/// replacement suspension update register `a` so `TURN_FACE_UP r0` works, and
/// manifest only one card (not two).
#[test]
fn plain_manifest_and_cloak_across_replacement_follow_reg_and_enter_once() {
    for (kind, text) in [
        (0u8, "MANIFEST r0, ctx.controller, #0\nTURN_FACE_UP r0\nRET"),
        (1u8, "MANIFEST r0, ctx.controller, #1\nTURN_FACE_UP r0\nRET"),
    ] {
        let deck = [SPELL_CARD; 15];
        let mut w = World::new(Book::new(text, 1), &deck);
        let (d, caster) = w.ready_to_cast();
        let bf = zone::battlefield(4);
        let lib = zone::library(usize::from(caster));

        w.put_card(stub::MAY_ENTER, caster, bf);
        w.clear_library(caster);
        let second = w.put_card(PLAIN_CARD, caster, lib);
        let first = w.put_card(PLAIN_CARD, caster, lib);

        let armed = gx_alloc::check::arm();
        let p = match w.apply(&d, 1) {
            Outcome::Decision(d) => d,
            other => panic!("expected decision {other:?}"),
        };
        let (choices, _) = w.resolve_with_choices(p, &[0]);
        assert_eq!(armed.disarm(), 0);

        assert_eq!(choices, 1, "kind {kind}: exactly one replacement choice");
        let s1 = w.g.slots[usize::from(first.slot)];
        assert_eq!(s1.zone, bf, "kind {kind}: first entered");
        assert_eq!(
            s1.status & status::FACE_DOWN,
            0,
            "kind {kind}: TURN_FACE_UP r0 must turn first face up"
        );
        assert_eq!(
            w.g.slots[usize::from(second.slot)].zone,
            lib,
            "kind {kind}: second stays in library"
        );
    }
}

/// CR 701.62a, 701.62b: when an entering replacement (`MAY_EXILE_ENTERING`)
/// suspends manifest dread, the unchosen card is still milled and the
/// "manifests dread" trigger still fires after the replacement resolves.
#[test]
fn manifest_dread_with_may_exile_entering_mills_and_triggers() {
    let deck = [SPELL_CARD; 15];
    let mut w = World::new(
        Book::new("MANIFEST r0, ctx.controller, #2\nRET", 0x11),
        &deck,
    );
    let (d, caster) = w.ready_to_cast();
    let bf = zone::battlefield(4);
    let lib = zone::library(usize::from(caster));
    let gy = zone::graveyard(usize::from(caster));
    let exile = zone::exile(4);

    w.put_card(stub::MAY_EXILE_ENTERING, caster, bf);
    w.put_card(DREAD_WATCH, caster, bf);
    w.clear_library(caster);
    let first = w.put_card_at(PLAIN_CARD, caster, lib, Pos::Bottom);
    let second = w.put_card_at(PLAIN_CARD, caster, lib, Pos::Bottom);

    let armed = gx_alloc::check::arm();
    let p = match w.apply(&d, 1) {
        Outcome::Decision(d) => d,
        other => panic!("expected decision {other:?}"),
    };
    // Choice 0: pick first card; Choice 1: accept exile replacement (option 1).
    let (choices, _) = w.resolve_with_choices(p, &[0, 1]);
    assert_eq!(armed.disarm(), 0);

    assert!(
        choices >= 2,
        "expected library + replacement choice, got {choices}"
    );
    let z1 = w.g.slots[usize::from(first.slot)].zone;
    assert!(
        z1 == bf || z1 == exile,
        "first moved via manifest or exile replacement (got zone {z1})"
    );
    assert_eq!(
        w.g.slots[usize::from(second.slot)].zone,
        gy,
        "second must be milled to graveyard"
    );
    assert_eq!(
        w.g.seats[usize::from(caster)].life,
        23,
        "manifests-dread trigger must fire"
    );
}

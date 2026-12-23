//! Oracle tests for token slot allocation in batches, outside batches,
//! across replacement-choice suspensions, and with departed-seat skips
//! (issue #475; CR 111.1, 111.2, 400.7, 614.1a, 616.1, 800.4b).

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_log::log::FullRing;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::emit::CREATE_TOKEN;
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const ROUTINE: u16 = 7;
const FILL: u16 = 1;
const TOKEN_FACE: u16 = 8;
const DECK: [u16; 100] = [FILL; 100];

/// Occupied battlefield slots past the 400-card decks (12 mid-game permanents),
/// spanning the 415/416 32-bit word boundary so 12 creations skip occupied slots
/// and cross from word 12 into word 13 (a slot word, not a `choices` run).
const BLOCKED_SLOTS: [u32; 12] = [400, 401, 402, 403, 404, 405, 406, 407, 409, 413, 415, 416];

/// Wraps `FullRing` and records every emitted `CREATE_TOKEN` slot in order.
struct SlotLog {
    inner: FullRing,
    slots: [u16; 32],
    len: usize,
}

impl SlotLog {
    fn new() -> Self {
        Self {
            inner: FullRing::new(),
            slots: [0; 32],
            len: 0,
        }
    }

    fn created(&self) -> &[u16] {
        &self.slots[..self.len]
    }
}

impl FullLog for SlotLog {
    fn append(&mut self, ev: &Event) {
        if ev.event_kind() == Some(K::ZoneMove)
            && ev.cause == Cause::Create as u8
            && ev.flags() & CREATE_TOKEN != 0
            && self.len < self.slots.len()
        {
            self.slots[self.len] = (ev.a & 0xFFFF) as u16;
            self.len += 1;
        }
        self.inner.append(ev);
    }

    fn mark(&self) -> FullMark {
        self.inner.mark()
    }

    fn check(&self, m: FullMark) -> Result<(), FullLogError> {
        self.inner.check(m)
    }

    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.inner.restore(m)
    }
}

struct Book {
    ops: [Op; 32],
    n: usize,
    consts: [u32; 4],
    regs: u8,
}

impl Book {
    fn new(text: &str, regs: u8) -> Self {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).unwrap() + 1;
        Self {
            ops,
            n,
            consts: [0; 4],
            regs,
        }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 1],
            additional: [0; 8],
            targets: &[],
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &self.consts,
            regs: self.regs,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face {
            power: 1,
            toughness: 1,
            ..Face::default()
        }
    }

    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }

    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }

    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        Some(self.spell())
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: SlotLog,
    book: Book,
}

impl World {
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: SlotLog::new(),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(0x475));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap();
        });
        for (idx, &slot) in BLOCKED_SLOTS.iter().enumerate() {
            put_card(&mut w, slot, FILL, (idx % 4) as u8);
        }
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<J, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    fn add_mana(&mut self, seat: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            for (ty, n) in [(3u8, 1u8), (5, 1)] {
                let key = mana::key(0, ty, mana::GENERIC);
                let ev = Event::new(K::AddMana, b)
                    .with_seat(seat)
                    .with_c(mana::word(key, n));
                cx.emit_with(&ev, &[]).unwrap();
            }
        });
    }

    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }

    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}");
            };
            if d.kind == DecisionKind::Priority {
                if d.count > 1 {
                    return d;
                }
                for s in 0..4 {
                    self.add_mana(s);
                }
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }

    fn battlefield_tokens(&self) -> usize {
        self.g
            .zone_slots(zone::battlefield(4))
            .iter()
            .filter(|&&s| self.g.slots[usize::from(s)].status & status::TOKEN != 0)
            .count()
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

fn put_card(w: &mut World, slot: u32, card: u16, seat: u8) -> ObjRef {
    let o = w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
        cx.emit_with(&ev, &[]).unwrap()
    });
    w.g.slots[usize::from(o.slot)].set_controller(seat);
    o
}

fn resolve_with(w: &mut World, p: Decision, pick: u16) -> u32 {
    let (mut d, mut choices) = (p, 0);
    for _ in 0..128 {
        let i = if d.kind == DecisionKind::Choose {
            pick
        } else {
            0
        };
        let o = w.apply(&d, i);
        d = decision(o);
        if d.kind == DecisionKind::Choose {
            choices += 1;
        } else if d.kind == DecisionKind::Priority && w.stack_len() == 0 {
            return choices;
        }
    }
    panic!("the resolution never ended");
}

const BATCH_12: &str = "\
BATCH_OPEN
CREATE_TOKEN r0, #8, ctx.controller
CREATE_TOKEN r1, #8, ctx.controller
CREATE_TOKEN r2, #8, ctx.controller
CREATE_TOKEN r3, #8, ctx.controller
CREATE_TOKEN r4, #8, ctx.controller
CREATE_TOKEN r5, #8, ctx.controller
CREATE_TOKEN r6, #8, ctx.controller
CREATE_TOKEN r7, #8, ctx.controller
CREATE_TOKEN r0, #8, ctx.controller
CREATE_TOKEN r1, #8, ctx.controller
CREATE_TOKEN r2, #8, ctx.controller
CREATE_TOKEN r3, #8, ctx.controller
BATCH_CLOSE
RET";

const UNBATCHED_12: &str = "\
CREATE_TOKEN r0, #8, ctx.controller
CREATE_TOKEN r1, #8, ctx.controller
CREATE_TOKEN r2, #8, ctx.controller
CREATE_TOKEN r3, #8, ctx.controller
CREATE_TOKEN r4, #8, ctx.controller
CREATE_TOKEN r5, #8, ctx.controller
CREATE_TOKEN r6, #8, ctx.controller
CREATE_TOKEN r7, #8, ctx.controller
CREATE_TOKEN r0, #8, ctx.controller
CREATE_TOKEN r1, #8, ctx.controller
CREATE_TOKEN r2, #8, ctx.controller
CREATE_TOKEN r3, #8, ctx.controller
RET";

/// Creations 1..=3 are plain tokens; creation 4 enters as `MAY_ENTER` (#65295 =
/// 0xFF0F) without suspending; creation 5 suspends on a replacement choice
/// (`aux = slot + 1`), then `EXILE r4` removes the stub permanent so creations
/// 6..=12 finish without further choices.
const CHOICE_ON_FIFTH_ENTER_12: &str = "\
CREATE_TOKEN r0, #8, ctx.controller
CREATE_TOKEN r1, #8, ctx.controller
CREATE_TOKEN r2, #8, ctx.controller
CREATE_TOKEN r4, #65295, ctx.controller
CREATE_TOKEN r5, #8, ctx.controller
EXILE r4
CREATE_TOKEN r6, #8, ctx.controller
CREATE_TOKEN r7, #8, ctx.controller
CREATE_TOKEN r0, #8, ctx.controller
CREATE_TOKEN r1, #8, ctx.controller
CREATE_TOKEN r2, #8, ctx.controller
CREATE_TOKEN r3, #8, ctx.controller
CREATE_TOKEN r6, #8, ctx.controller
RET";

/// Same as above with `MAY_EXILE_ENTERING` (#65298 = 0xFF12) so applying the
/// replacement drops the 5th creation, leaving its slot free for the 6th.
const CHOICE_ON_FIFTH_DROP_12: &str = "\
CREATE_TOKEN r0, #8, ctx.controller
CREATE_TOKEN r1, #8, ctx.controller
CREATE_TOKEN r2, #8, ctx.controller
CREATE_TOKEN r4, #65298, ctx.controller
CREATE_TOKEN r5, #8, ctx.controller
EXILE r4
CREATE_TOKEN r6, #8, ctx.controller
CREATE_TOKEN r7, #8, ctx.controller
CREATE_TOKEN r0, #8, ctx.controller
CREATE_TOKEN r1, #8, ctx.controller
CREATE_TOKEN r2, #8, ctx.controller
CREATE_TOKEN r3, #8, ctx.controller
CREATE_TOKEN r6, #8, ctx.controller
RET";

/// 12 creations in one batch where #3, #7, and #10 target the departed seat in
/// `r7` (CR 800.4b: skipped without consuming a slot).
const DEPARTED_BATCH_12: &str = "\
LOAD r7, k0
BATCH_OPEN
CREATE_TOKEN r0, #8, ctx.controller
CREATE_TOKEN r1, #8, ctx.controller
CREATE_TOKEN r2, #8, r7
CREATE_TOKEN r3, #8, ctx.controller
CREATE_TOKEN r4, #8, ctx.controller
CREATE_TOKEN r5, #8, ctx.controller
CREATE_TOKEN r6, #8, r7
CREATE_TOKEN r0, #8, ctx.controller
CREATE_TOKEN r1, #8, ctx.controller
CREATE_TOKEN r2, #8, r7
CREATE_TOKEN r3, #8, ctx.controller
CREATE_TOKEN r4, #8, ctx.controller
BATCH_CLOSE
RET";

const DEPARTED_UNBATCHED_12: &str = "\
LOAD r7, k0
CREATE_TOKEN r0, #8, ctx.controller
CREATE_TOKEN r1, #8, ctx.controller
CREATE_TOKEN r2, #8, r7
CREATE_TOKEN r3, #8, ctx.controller
CREATE_TOKEN r4, #8, ctx.controller
CREATE_TOKEN r5, #8, ctx.controller
CREATE_TOKEN r6, #8, r7
CREATE_TOKEN r0, #8, ctx.controller
CREATE_TOKEN r1, #8, ctx.controller
CREATE_TOKEN r2, #8, r7
CREATE_TOKEN r3, #8, ctx.controller
CREATE_TOKEN r4, #8, ctx.controller
RET";

/// Slots chosen on origin/main for 12 tokens on a full 4-seat board (decks occupy
/// 0..400; `BLOCKED_SLOTS` occupy 12 battlefield slots across the 415/416 word edge).
const ORACLE_12_SLOTS: [u16; 12] = [408, 410, 411, 412, 414, 417, 418, 419, 420, 421, 422, 423];

/// Slots chosen on origin/main when creation #5 (slot 414) is dropped by
/// `MAY_EXILE_ENTERING` so creation #6 reuses slot 414; 11 tokens are emitted.
const ORACLE_FIFTH_DROPPED_SLOTS: [u16; 11] =
    [408, 410, 411, 412, 414, 417, 418, 419, 420, 421, 422];

/// Slots chosen on origin/main after seat 2 leaves the game (freeing its 100
/// library/hand slots starting at 200); 9 tokens are created.
const ORACLE_DEPARTED_9_SLOTS: [u16; 9] = [200, 201, 202, 203, 204, 205, 206, 207, 208];

const EMBLEM_FACE: u16 = 9;

const TOKEN_THEN_EMBLEM_BATCH: &str = "\
BATCH_OPEN
CREATE_TOKEN r0, #8, ctx.controller
CREATE_EMBLEM #9, ctx.controller
BATCH_CLOSE
RET";

const TWO_EMBLEMS_BATCH: &str = "\
BATCH_OPEN
CREATE_EMBLEM #9, ctx.controller
CREATE_EMBLEM #9, ctx.controller
BATCH_CLOSE
RET";

#[test]
fn batch_twelve_tokens_match_oracle_slots() {
    let mut w = World::new(Book::new(BATCH_12, 8));
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let p = decision(w.apply(&d, 1));
    let choices = resolve_with(&mut w, p, 0);
    assert_eq!(choices, 0);
    assert_eq!(w.log.created(), &ORACLE_12_SLOTS);
    assert_eq!(w.battlefield_tokens(), 12);
    for &s in &ORACLE_12_SLOTS {
        assert!(!zone::bit(&w.g.free, usize::from(s)));
        assert_eq!(w.g.slots[usize::from(s)].card, TOKEN_FACE);
    }
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn unbatched_twelve_tokens_match_oracle_slots() {
    let mut w = World::new(Book::new(UNBATCHED_12, 8));
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let p = decision(w.apply(&d, 1));
    let choices = resolve_with(&mut w, p, 0);
    assert_eq!(choices, 0);
    assert_eq!(w.log.created(), &ORACLE_12_SLOTS);
    assert_eq!(w.battlefield_tokens(), 12);
    assert_eq!(armed.disarm(), 0);
}

#[test]
fn replacement_choice_on_fifth_creation_matches_oracle_slots() {
    const _: () = assert!(stub::MAY_ENTER == 65295 && stub::MAY_EXILE_ENTERING == 65298);

    // Case A: MAY_ENTER suspends on the 5th creation and still creates the token
    // on restart (`aux = slot + 1`), keeping all 12 slots identical to origin/main.
    let mut w = World::new(Book::new(CHOICE_ON_FIFTH_ENTER_12, 8));
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let p = decision(w.apply(&d, 1));
    let choices = resolve_with(&mut w, p, 0);
    assert_eq!(choices, 1, "replacement choice fired on the 5th creation");
    assert_eq!(w.log.created(), &ORACLE_12_SLOTS);
    assert_eq!(armed.disarm(), 0);

    // Case B: MAY_EXILE_ENTERING applied on the 5th creation drops it (slot 414
    // stays free), so the 6th creation reuses slot 414 on restart.
    let mut w2 = World::new(Book::new(CHOICE_ON_FIFTH_DROP_12, 8));
    let armed2 = gx_alloc::check::arm();
    let d2 = w2.until_cast();
    let p2 = decision(w2.apply(&d2, 1));
    let choices2 = resolve_with(&mut w2, p2, 0);
    assert_eq!(choices2, 1, "replacement choice fired on the 5th creation");
    assert_eq!(w2.log.created(), &ORACLE_FIFTH_DROPPED_SLOTS);
    assert_eq!(armed2.disarm(), 0);

    // Case C: 12 creations in one open batch with MAY_ENTER on the battlefield
    // suspends at BATCH_CLOSE and creates the same 12 slots in order.
    let mut w3 = World::new(Book::new(BATCH_12, 8));
    let armed3 = gx_alloc::check::arm();
    let d3 = w3.until_cast();
    put_card(&mut w3, 430, stub::MAY_ENTER, d3.seat);
    let p3 = decision(w3.apply(&d3, 1));
    let choices3 = resolve_with(&mut w3, p3, 0);
    assert_eq!(choices3, 12);
    assert_eq!(w3.log.created(), &ORACLE_12_SLOTS);
    assert_eq!(armed3.disarm(), 0);
}

#[test]
fn departed_seat_skip_matches_oracle_slots() {
    for text in [DEPARTED_BATCH_12, DEPARTED_UNBATCHED_12] {
        let mut w = World::new(Book::new(text, 8));
        let victim: u8 = 2;
        w.book.consts[0] = u32::from(victim);
        let armed = gx_alloc::check::arm();
        assert_eq!(w.with(|cx| game::leave(cx, 1 << victim)), Ok(true));
        let d = w.until_cast();
        assert_ne!(d.seat, victim);
        let p = decision(w.apply(&d, 1));
        let choices = resolve_with(&mut w, p, 0);
        assert_eq!(choices, 0);
        assert_eq!(w.log.created(), &ORACLE_DEPARTED_9_SLOTS);
        assert_eq!(w.battlefield_tokens(), 9);
        assert_eq!(armed.disarm(), 0);
    }
}

/// #1458 item 17 (CR 111.1, 114.1): `CREATE_EMBLEM` after `CREATE_TOKEN` in an
/// open batch must advance past `create_floor` rather than colliding on slot 0.
#[test]
fn create_token_then_create_emblem_in_open_batch_uses_distinct_slots() {
    let mut w = World::new(Book::new(TOKEN_THEN_EMBLEM_BATCH, 8));
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let p = decision(w.apply(&d, 1));
    let choices = resolve_with(&mut w, p, 0);
    assert_eq!(choices, 0);
    assert_eq!(w.battlefield_tokens(), 1);
    assert_eq!(w.log.created().len(), 1);
    let cmd = w.g.zone_slots(zone::command(4));
    assert_eq!(cmd.len(), 1, "one emblem created in command zone");
    let tok = w.log.created()[0];
    let emb = cmd[0];
    assert_ne!(tok, emb, "token and emblem must occupy distinct slots");
    assert_eq!(w.g.slots[usize::from(tok)].card, TOKEN_FACE);
    assert_eq!(w.g.slots[usize::from(emb)].card, EMBLEM_FACE);
    assert!(!zone::bit(&w.g.free, usize::from(tok)));
    assert!(!zone::bit(&w.g.free, usize::from(emb)));
    assert_eq!(armed.disarm(), 0);
}

/// #1458 item 17 (CR 114.1): two `CREATE_EMBLEM` ops in the same open batch
/// must allocate distinct slots in the command zone.
#[test]
fn two_create_emblems_in_open_batch_use_distinct_slots() {
    let mut w = World::new(Book::new(TWO_EMBLEMS_BATCH, 8));
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let p = decision(w.apply(&d, 1));
    let choices = resolve_with(&mut w, p, 0);
    assert_eq!(choices, 0);
    let cmd = w.g.zone_slots(zone::command(4));
    assert_eq!(cmd.len(), 2, "two emblems created in command zone");
    assert_ne!(cmd[0], cmd[1], "both emblems must occupy distinct slots");
    for &s in cmd {
        assert_eq!(w.g.slots[usize::from(s)].card, EMBLEM_FACE);
        assert!(!zone::bit(&w.g.free, usize::from(s)));
    }
    assert_eq!(armed.disarm(), 0);
}

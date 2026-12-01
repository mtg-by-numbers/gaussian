//! A token creation that waits on a replacement choice (REVIEW-338 F2;
//! CR 111.1, 614.1a, 616.1, 400.7): `CREATE_TOKEN` and `CREATE_TOKEN_COPY`
//! whose entering token meets an optional "enter the battlefield" effect.
//! After the choice the token exists once and the creation left it in its
//! destination register, so the next op reaches it. The stub permanent is
//! `stub::MAY_ENTER`: it rewrites nothing, so only its choice shows. The
//! harness is `resolve_choice.rs`'s. Every run is armed and allocates
//! nothing: tokens are counted with a fixed counter, never collected.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const ROUTINE: u16 = 7;

/// Every card is the same spell: `{R}{1}` plus an additional `{1}`.
struct Book {
    ops: [Op; 8],
    n: usize,
    regs: u8,
}

impl Book {
    fn new(text: &str, regs: u8) -> Self {
        let mut ops = [Op::ZERO; 8];
        let n = assemble(text, &mut ops).unwrap() + 1;
        Self { ops, n, regs }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 1],
            additional: [0, 0, 0, 0, 0, 0, 0, 1],
            targets: &[],
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &[],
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
    fn subtype_types(&self, _: u16) -> u16 {
        0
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

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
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
        step::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, NoLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env, d.tag, i)
            .unwrap()
    }
    fn add_mana(&mut self, seat: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            for (ty, n) in [(3u8, 1u8), (5, 2)] {
                let key = mana::key(0, ty, mana::GENERIC);
                let ev = Event::new(K::AddMana, b)
                    .with_seat(seat)
                    .with_c(mana::word(key, n));
                cx.emit_with(&ev, &[]).unwrap();
            }
        });
    }
    fn stack_len(&self) -> usize {
        let z = &self.g.zones[zone::stack(4) as usize];
        z.len as usize
    }
    /// Passes (entry 0) until a priority decision that lists a cast.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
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
    /// The lowest free slot: where the next creation goes (CR 111.1).
    fn first_free(&self) -> u32 {
        (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("a free slot") as u32
    }
    /// Battlefield tokens: (count, tapped count, lowest tapped slot).
    fn tokens(&self) -> (u32, u32, u16) {
        let (mut n, mut tapped, mut low) = (0, 0, u16::MAX);
        for &s in self.g.zone_slots(zone::battlefield(4)) {
            let st = self.g.slots[s as usize].status;
            if st & status::TOKEN != 0 {
                n += 1;
                if st & status::TAPPED != 0 {
                    tapped += 1;
                    low = low.min(s);
                }
            }
        }
        (n, tapped, low)
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// Puts a card with id `card` onto the battlefield in slot `slot`, under `seat`.
fn put_card(w: &mut World, slot: u32, card: u16, seat: u8) -> ObjRef {
    let o = w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
        cx.emit_with(&ev, &[]).unwrap()
    });
    w.g.slots[o.slot as usize].set_controller(seat);
    o
}

/// Takes object `o` out of the game (CR 111.7): its slot is free again,
/// at a later incarnation.
fn cease(w: &mut World, o: ObjRef) {
    w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::NONE, Pos::Top);
        let ev = Event::zone_move(b, o.to_u32(), to, Cause::Cease);
        cx.emit_with(&ev, &[]).unwrap();
    });
}

/// Answers every decision (entry 0) until the stack is empty again and a
/// priority decision is posed; returns the `Choose` decisions seen.
fn resolve_all(w: &mut World, p: Decision) -> u32 {
    let (mut d, mut choices) = (p, 0);
    for _ in 0..64 {
        let o = w.apply(&d, 0);
        d = decision(o);
        if d.kind == DecisionKind::Choose {
            choices += 1;
        } else if d.kind == DecisionKind::Priority && w.stack_len() == 0 {
            return choices;
        }
    }
    panic!("the resolution never ended");
}

/// Casts the book's spell with the stub on the battlefield under the
/// caster, and resolves it answering entry 0; returns the choices seen.
/// `prep` runs before the cast is put on the stack, with the caster.
fn run(w: &mut World, prep: impl FnOnce(&mut World, u8)) -> u32 {
    let d = w.until_cast();
    let caster = d.seat;
    put_card(w, 300, stub::MAY_ENTER, caster);
    prep(w, caster);
    let p = decision(w.apply(&d, 1));
    resolve_all(w, p)
}

const TAP_FIRST: &str = "CREATE_TOKEN r0, #8, ctx.controller\nTAP r0\nRET";

/// CR 111.1, 614.1a, 616.1, 400.7 (REVIEW-338 F2): the token takes a
/// never-used slot (incarnation 0) and its entry waits on a choice. After
/// the choice it exists once and `TAP r0` reaches it. The same scenario as
/// `resolve_choice.rs`'s ignored token test.
#[test]
fn a_first_token_that_waits_on_a_choice_reaches_the_next_op() {
    let mut w = World::new(Book::new(TAP_FIRST, 1));
    let armed = gx_alloc::check::arm();
    let mut slot = 0;
    let choices = run(&mut w, |w, _| slot = w.first_free());
    assert!(choices >= 1, "the creation waited on a choice");
    assert_eq!(w.g.slots[slot as usize].incarnation, 1, "a never-used slot");
    let (n, tapped, low) = w.tokens();
    assert_eq!((n, tapped), (1, 1), "one token, made once, and tapped");
    assert_eq!(u32::from(low), slot, "the register held the new token");
    assert_eq!(armed.disarm(), 0);
}

/// CR 111.1, 111.7, 400.7: the same on a recycled slot, one a token left
/// before (its incarnation above 0).
#[test]
fn a_token_in_a_recycled_slot_that_waits_on_a_choice_reaches_the_next_op() {
    let mut w = World::new(Book::new(TAP_FIRST, 1));
    let armed = gx_alloc::check::arm();
    let mut slot = 0;
    let choices = run(&mut w, |w, seat| {
        slot = w.first_free();
        let o = put_card(w, slot, 8, seat);
        cease(w, o);
        assert!(
            zone::bit(&w.g.free, slot as usize),
            "the slot is free again"
        );
        assert_eq!(w.first_free(), slot, "and still the lowest");
    });
    assert!(choices >= 1, "the creation waited on a choice");
    let (n, tapped, low) = w.tokens();
    assert_eq!((n, tapped), (1, 1), "one token, made once, and tapped");
    assert_eq!(u32::from(low), slot, "the register held the new token");
    assert!(w.g.slots[slot as usize].incarnation > 1, "a recycled slot");
    assert_eq!(armed.disarm(), 0);
}

/// CR 111.1, 111.7, 400.7: the same with the free slot at index 0. Game
/// start puts a deck card in every low slot, so slot 0 is freed by taking
/// that card (another seat's) out of the game first (its incarnation is then above
/// 0: a never-used slot 0 cannot be free once a game has started).
#[test]
fn a_token_in_slot_zero_that_waits_on_a_choice_reaches_the_next_op() {
    let mut w = World::new(Book::new(TAP_FIRST, 1));
    let armed = gx_alloc::check::arm();
    let choices = run(&mut w, |w, caster| {
        let s0 = w.g.slots[0];
        // Not the card being cast: it is in another seat's hand or library.
        assert_ne!(
            s0.zone,
            zone::hand(usize::from(caster)),
            "slot 0 is not the cast card"
        );
        cease(
            w,
            ObjRef {
                slot: 0,
                incarnation: s0.incarnation,
            },
        );
        assert_eq!(w.first_free(), 0, "slot 0 is the lowest free slot");
    });
    assert!(choices >= 1, "the creation waited on a choice");
    let (n, tapped, low) = w.tokens();
    assert_eq!((n, tapped), (1, 1), "one token, made once, and tapped");
    assert_eq!(low, 0, "the register held the new token");
    assert_eq!(armed.disarm(), 0);
}

/// CR 111.1, 400.7: two creations in a row, each waiting on its choice:
/// each register holds its own token, so `TAP r1` taps the second only.
#[test]
fn two_tokens_that_wait_on_choices_each_keep_their_register() {
    for (text, nth) in [
        (
            "CREATE_TOKEN r0, #8, ctx.controller\nCREATE_TOKEN r1, #8, ctx.controller\nTAP r0\nRET",
            0,
        ),
        (
            "CREATE_TOKEN r0, #8, ctx.controller\nCREATE_TOKEN r1, #8, ctx.controller\nTAP r1\nRET",
            1,
        ),
    ] {
        let mut w = World::new(Book::new(text, 2));
        let armed = gx_alloc::check::arm();
        let mut first = 0;
        let choices = run(&mut w, |w, _| first = w.first_free());
        assert!(choices >= 2, "both creations waited on a choice");
        let (n, tapped, low) = w.tokens();
        assert_eq!((n, tapped), (2, 1), "two tokens, one tapped");
        assert_eq!(
            u32::from(low),
            first + nth,
            "register r{nth} held its token"
        );
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 111.1, 400.7 (the `staged_creations` floor): two creations in one
/// open batch take two slots, and the batch waits on its choices as one;
/// each register holds its own token.
#[test]
fn two_tokens_in_one_batch_that_waits_each_keep_their_register() {
    for (tap, nth) in [("r0", 0), ("r1", 1)] {
        let mut text = [0u8; 160];
        let s = format_program(&mut text, tap);
        let mut w = World::new(Book::new(s, 2));
        let armed = gx_alloc::check::arm();
        let mut first = 0;
        let choices = run(&mut w, |w, _| first = w.first_free());
        assert!(choices >= 1, "the batch waited on a choice");
        let (n, tapped, low) = w.tokens();
        assert_eq!((n, tapped), (2, 1), "two tokens, one tapped");
        assert_eq!(u32::from(low), first + nth, "register {tap} held its token");
        assert_eq!(armed.disarm(), 0);
    }
}

/// The batched program with `TAP <reg>`, written into `buf`.
fn format_program<'a>(buf: &'a mut [u8; 160], reg: &str) -> &'a str {
    let parts = [
        "BATCH_OPEN\nCREATE_TOKEN r0, #8, ctx.controller\n",
        "CREATE_TOKEN r1, #8, ctx.controller\nBATCH_CLOSE\nTAP ",
        reg,
        "\nRET",
    ];
    let mut n = 0;
    for p in parts {
        buf[n..n + p.len()].copy_from_slice(p.as_bytes());
        n += p.len();
    }
    core::str::from_utf8(&buf[..n]).unwrap()
}

/// CR 707.2, 111.1, 400.7: `CREATE_TOKEN_COPY` restarts through the same
/// arm: a copy whose entry waits on a choice is in its register after.
#[test]
fn a_token_copy_that_waits_on_a_choice_reaches_the_next_op() {
    let mut w = World::new(Book::new(
        "CREATE_TOKEN_COPY r0, ctx.self, ctx.controller\nTAP r0\nRET",
        1,
    ));
    let armed = gx_alloc::check::arm();
    let mut slot = 0;
    let choices = run(&mut w, |w, _| slot = w.first_free());
    assert!(choices >= 1, "the creation waited on a choice");
    let (n, tapped, low) = w.tokens();
    assert_eq!((n, tapped), (1, 1), "one copy, made once, and tapped");
    assert_eq!(u32::from(low), slot, "the register held the new token");
    assert_eq!(armed.disarm(), 0);
}

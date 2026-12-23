//! Target last known information (D-LKI1/TLKI-b; CR 608.2h, 400.7, 111.7,
//! 115.1, 601.2c, 608.2b): a resolving spell that moves one of its own targets
//! and then reads that target's characteristics reads the copy the `Resolve`
//! frame holds, one tail entry per object-capable target. The routine reads a
//! register holding the *old* reference (`LOAD rK, r0` before the move), so the
//! read is the stale one a compiler emits (05 "Modes and their targets").
//!
//! Every test drives a real cast through `step`/`apply` with invented cards and
//! a `{0}` cost, and every run is armed: zero allocations.

gx_alloc::install!();

use core::marker::PhantomData;

use gx_compile::layout::types::{CREATURE, SORCERY};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{arg_of, operand::OBJECT_BASE};
use gx_log::log::FullRing;
use gx_prog::filter::{Clause, Filter, prop, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::emit::{CREATE_TOKEN, RESOLVE_KIND, close_mark, open_mark, rollback};
use gx_state::event::facet;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, Journal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::chars::kw;

type St = n4::Store;
type Dv = n4::Derived;

const ROUTINE: u16 = 7;
/// The spell every deck holds.
const VERDICT: u16 = 1;
/// A 3/3 creature.
const BEAR: u16 = 2;
/// A 1/1 indestructible creature.
const POST: u16 = 3;
/// A 1/1 token's face.
const MITE: u16 = 4;

/// 02-signature's zone bit of the battlefield (library 0, hand 1, battlefield 2).
const BATTLEFIELD: u128 = 1 << 2;

/// "Target permanent" (an object-capable spec: `zones != 0`).
const ONE_OBJECT: [Target; 1] = [Target::plain(BATTLEFIELD as u8, 0, false)];
/// "Target player".
const ONE_PLAYER: [Target; 1] = [Target::plain(0, 0, true)];
/// "Target creature, then target player".
const OBJECT_AND_PLAYER: [Target; 2] = [
    Target::plain(BATTLEFIELD as u8, 0, false),
    Target::plain(0, 0, true),
];
/// "Two target permanents".
const TWO_OBJECTS: [Target; 2] = [
    Target::plain(BATTLEFIELD as u8, 0, false),
    Target::plain(BATTLEFIELD as u8, 0, false),
];

/// Exiles `r0` and returns the power the saved reference `r1` held.
fn moved_power() -> String {
    format!(
        "LOAD r1, r0\nEXILE r0\nGET r2, r1, #{}\nGAIN_LIFE ctx.controller, r2\nRET",
        prop::POWER
    )
}

/// Filter matching every creature on the battlefield.
fn any_creature() -> Filter {
    let lit = u128::from(CREATURE) << sig::TYPES | BATTLEFIELD << sig::ZONE;
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: lit,
        want: lit,
        patch: 0,
    };
    f.n = 1;
    f.with_reads()
}

struct Book {
    ops: [Op; 32],
    n: usize,
    consts: [u32; 16],
    targets: &'static [Target],
    regs: u8,
}

impl Book {
    /// A book whose one spell runs `text` with `targets` and `regs` (its high
    /// nibble the count of set registers).
    fn new(text: &str, targets: &'static [Target], regs: u8) -> Self {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).expect("assembles") + 1;
        let f = any_creature();
        let mut consts = [0u32; 16];
        assert!(f.words() <= 16);
        f.encode(&mut consts[..f.words()]);
        Self {
            ops,
            n,
            consts,
            targets,
            regs,
        }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            targets: self.targets,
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
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            VERDICT => Face {
                types: SORCERY,
                ..Face::default()
            },
            BEAR => Face {
                types: CREATURE,
                power: 3,
                toughness: 3,
                ..Face::default()
            },
            POST => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                keywords: kw::INDESTRUCTIBLE,
                ..Face::default()
            },
            MITE => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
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

    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == VERDICT).then(|| self.spell())
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
}

/// The `Full` log this file reads (`Full` journals frame rows, `NoJournal`
/// keeps none; 03): a `FullRing`, plus the size of every `Resolve` frame the
/// game pushes (a `FramePush` row carries its size in `c`; 03), so a test can
/// tell a frame with a target LKI tail from one without.
#[derive(Default)]
struct Log {
    ring: FullRing,
    resolve: [u16; 4],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if ev.event_kind() == Some(K::FramePush)
            && (ev.c() & 0xff) as u8 == RESOLVE_KIND
            && self.n < self.resolve.len()
        {
            self.resolve[self.n] = (((ev.c() >> 8) & 0xfff) * 8) as u16;
            self.n += 1;
        }
        if std::env::var("TLKI_DUMP").is_ok() {
            println!(
                "ev {:?} seat={} a={} b={} c={}",
                ev.event_kind(),
                ev.seat(),
                ev.a,
                ev.b,
                ev.c()
            );
        }
        self.ring.append(ev);
    }
    fn mark(&self) -> FullMark {
        self.ring.mark()
    }
    fn check(&self, mark: FullMark) -> Result<(), FullLogError> {
        self.ring.check(mark)
    }
    fn restore(&mut self, mark: FullMark) -> Result<(), FullLogError> {
        self.ring.restore(mark)
    }
}

const DECK: [u16; 20] = [VERDICT; 20];

/// The world these tests run in: the `Full` journal, a log that counts
/// `Resolve` frame pushes.
type W = World<Full, Log>;

struct World<J: Journal = Full, L: FullLog = Log> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: L,
    _j: PhantomData<J>,
}

impl<J: Journal, L: FullLog + 'static + Default> World<J, L> {
    /// A world whose log is `L`'s default.
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            log: L::default(),
            _j: PhantomData,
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
}

impl<J: Journal, L: FullLog + 'static + Default> World<J, L> {
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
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
        apply::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env, d.tag, i)
            .unwrap()
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }

    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }

    fn lives(&self) -> [i32; 4] {
        [0, 1, 2, 3].map(|s| self.life(s))
    }

    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }

    fn zone_of(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    /// Puts `card` onto the battlefield owned and controlled by `seat`.
    fn put(&mut self, card: u16, seat: u8) -> ObjRef {
        let bf = zone::battlefield(4);
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot as u32, pack_dest(bf, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        let s = &mut self.g.slots[usize::from(o.slot)];
        s.set_owner(seat);
        s.set_controller(seat);
        o
    }

    /// Puts a 1/1 `MITE` token onto the battlefield controlled by `seat`.
    fn put_token(&mut self, seat: u8) -> ObjRef {
        let bf = zone::battlefield(4);
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                slot as u32 | u32::from(MITE) << 16,
                pack_dest(bf, Pos::Top),
                Cause::Create,
            )
            .with_b(u32::from(MITE))
            .with_flags(CREATE_TOKEN);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }

    /// Marks slot `slot`'s facet `f` stale in `derived`, as its event would:
    /// a store byte written outside `emit` (a test's controller change) needs
    /// the chars entry recomputed before a view reads it (06).
    fn touch(&mut self, slot: u16, f: gx_state::event::facet::FacetSet) {
        gx_state::event::EmitDerived::regions(&mut *self.d).set_dirty_slot(usize::from(slot), f);
    }

    /// Moves `o` to exile outside any resolution (a batch of its own).
    fn exile_now(&mut self, o: ObjRef) {
        let owner = self.g.slots[usize::from(o.slot)].owner() as usize;
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                o.to_u32(),
                pack_dest(zone::exile(owner), Pos::Top),
                Cause::Effect,
            );
            cx.emit_with(&ev, &[]).unwrap()
        });
    }

    /// Passes (entry 0) until a priority decision that lists a cast.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}");
            };
            if d.kind == DecisionKind::Priority && d.count > 1 {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }

    /// The candidate of `t` whose operand is `want` (a seat, or `OBJECT_BASE`
    /// plus a slot).
    fn choose(&mut self, t: &Decision, want: u32) -> u16 {
        (0..t.count)
            .find(|&i| arg_of(self.code(t, i)) == want)
            .unwrap_or_else(|| panic!("no candidate {want}"))
    }

    /// Applies `0` until a priority decision with an empty stack: the cast ran
    /// to the end.
    fn resolve(&mut self, d: Decision) -> Decision {
        let mut d = d;
        for _ in 0..64 {
            if d.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return d;
            }
            d = decision(self.apply(&d, 0));
        }
        panic!("the resolution never ended");
    }

    /// Casts the book's spell at `target` and resolves it: the caster's seat
    /// and the priority decision the resolution ends at.
    fn cast_at(&mut self, target: ObjRef) -> (u8, Decision) {
        let d = self.until_cast();
        self.finish_cast(d, target)
    }

    /// [`Self::cast_at`] from an already-offered cast.
    fn finish_cast(&mut self, d: Decision, target: ObjRef) -> (u8, Decision) {
        assert_eq!(self.stack_len(), 0);
        let caster = d.seat;
        let t = decision(self.apply(&d, 1));
        let i = self.choose(&t, OBJECT_BASE + u32::from(target.slot));
        let p = decision(self.apply(&t, i));
        (caster, self.resolve(p))
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// CR 608.2h, 400.7: the routine exiles its own target and then reads the power
/// of the reference it saved first; the spell's controller gains that much life.
#[test]
fn a_moved_target_reads_its_last_power() {
    let mut w = W::new(Book::new(&moved_power(), &ONE_OBJECT, 0));
    let armed = gx_alloc::check::arm();
    let bear = w.put(BEAR, 2);
    let (caster, _) = w.cast_at(bear);
    assert_eq!(w.zone_of(bear), zone::exile(4), "EXILE moved the target");
    assert_eq!(
        w.life(caster as usize),
        23,
        "the caster gains the 3/3's last power"
    );
    assert_eq!(
        w.log.resolve[..w.log.n],
        [144],
        "the frame carries the 16-byte head and one 72-byte entry"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 608.2h, 701.8a: the same read when a `FOR_EACH_OBJ ... DESTROY` sweep
/// moves the target (15b), so no register of the routine names the move.
#[test]
fn a_swept_target_reads_its_last_power() {
    let text = format!(
        "LOAD r1, r0\nFOR_EACH_OBJ r2, #0, #4\nDESTROY r2\nNEXT #1\n\
         GET r3, r1, #{}\nGAIN_LIFE ctx.controller, r3\nRET",
        prop::POWER
    );
    let mut w = W::new(Book::new(&text, &ONE_OBJECT, 0));
    let armed = gx_alloc::check::arm();
    let bear = w.put(BEAR, 2);
    let (caster, _) = w.cast_at(bear);
    assert_eq!(w.zone_of(bear), zone::graveyard(2), "701.8a: destroyed");
    assert_eq!(
        w.life(caster as usize),
        23,
        "the caster gains the 3/3's last power"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 608.2h, 701.21: the same read when a `SACRIFICE` op moves the target
/// (15b).
#[test]
fn a_sacrificed_target_reads_its_last_power() {
    let text = format!(
        "LOAD r1, r0\nSACRIFICE r0\nGET r2, r1, #{}\nGAIN_LIFE ctx.controller, r2\nRET",
        prop::POWER
    );
    let mut w = W::new(Book::new(&text, &ONE_OBJECT, 0));
    let armed = gx_alloc::check::arm();
    let bear = w.put(BEAR, 0);
    let d = w.until_cast();
    let caster = d.seat;
    w.g.slots[usize::from(bear.slot)].set_owner(caster);
    w.g.slots[usize::from(bear.slot)].set_controller(caster);
    w.touch(bear.slot, facet::CONTROLLER);
    let (caster, _) = w.finish_cast(d, bear);
    assert_eq!(
        w.zone_of(bear),
        zone::graveyard(caster as usize),
        "701.21: sacrificed"
    );
    assert_eq!(
        w.life(caster as usize),
        23,
        "the caster gains the 3/3's last power"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 608.2h, 115.1: a moved target's controller and owner are read from its
/// copy (16): a creature owned by seat 1 and controlled by seat 2 answers 2 for
/// `#CONTROLLER` and 1 for `#OWNER`.
#[test]
fn a_moved_target_reads_its_controller_and_owner() {
    let text = format!(
        "LOAD r1, r0\nEXILE r0\nGET r2, r1, #{}\nLOSE_LIFE r2, #3\n\
         GET r3, r1, #{}\nLOSE_LIFE r3, #1\nRET",
        prop::CONTROLLER,
        prop::OWNER
    );
    let mut w = W::new(Book::new(&text, &ONE_OBJECT, 0));
    let armed = gx_alloc::check::arm();
    let bear = w.put(BEAR, 2);
    w.g.slots[usize::from(bear.slot)].set_owner(1);
    let before = w.lives();
    let _ = w.cast_at(bear);
    let mut want = before;
    want[2] -= 3;
    want[1] -= 1;
    assert_eq!(w.lives(), want, "controller 2 loses 3, owner 1 loses 1");
    assert_eq!(armed.disarm(), 0);
}

/// CR 608.2h, 702.12b: a target that never moved (destruction is replaced by
/// indestructibility) reads its live, pumped power: no tail entry is written,
/// and the routine's register still resolves.
#[test]
fn an_indestructible_target_reads_its_live_pumped_power() {
    let text = format!(
        "ADD_COUNTERS r0, #1, #1\nDESTROY r0\nGET r1, r0, #{}\n\
         GAIN_LIFE ctx.controller, r1\nRET",
        prop::POWER
    );
    let mut w = W::new(Book::new(&text, &ONE_OBJECT, 0));
    let armed = gx_alloc::check::arm();
    let post = w.put(POST, 2);
    let (caster, _) = w.cast_at(post);
    assert_eq!(w.zone_of(post), zone::battlefield(4), "702.12b: it stays");
    assert_eq!(
        w.life(caster as usize),
        22,
        "a 1/1 with one +1/+1 counter is 2/2"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 608.2h, 111.7: a token target exiled by the spell ceases to exist (its
/// slot is freed), yet the read still answers from the frame's copy.
#[test]
fn an_exiled_token_reads_its_last_power() {
    let mut w = W::new(Book::new(&moved_power(), &ONE_OBJECT, 0));
    let armed = gx_alloc::check::arm();
    let mite = w.put_token(2);
    let slot = mite.slot;
    let (caster, _) = w.cast_at(mite);
    assert!(
        gx_state::store::resolve(&w.g.slots, mite).is_none(),
        "111.7: the token ceased to exist, so its slot no longer resolves"
    );
    assert_ne!(w.g.slots[usize::from(slot)].zone, zone::battlefield(4));
    assert_eq!(
        w.life(caster as usize),
        21,
        "the caster gains the 1/1 token's last power"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 608.2h: a spell whose only target is a player has no object-capable
/// target, so it pushes a frame of `FrameResolve::SIZE`: no set tail head and
/// no LKI tail at all.
#[test]
fn a_player_only_target_pushes_no_tail() {
    let mut w = W::new(Book::new("LOSE_LIFE r0, #2\nRET", &ONE_PLAYER, 0));
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let caster = d.seat;
    let t = decision(w.apply(&d, 1));
    let seat = (u32::from(caster) + 1) % 4;
    let i = w.choose(&t, seat);
    let p = decision(w.apply(&t, i));
    let _ = w.resolve(p);
    assert_eq!(w.life(seat as usize), 18, "the player target lost 2 life");
    assert_eq!(
        w.log.resolve[..w.log.n],
        [FrameResolve::SIZE as u16],
        "no set tail head, no LKI tail"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 608.2h: two object targets moved by one `MOVE_SET` batch each write their
/// own tail entry, and each is read: a 3/3 and a 1/1 answer 4 between them.
#[test]
fn two_moved_targets_are_both_captured_in_one_batch() {
    let text = format!(
        "SET_ADD s0, r0, #0\nSET_ADD s0, r1, #0\nMOVE_SET s0, #5, #1\n\
         GET r2, r0, #{0}\nGET r3, r1, #{0}\nADD r4, r2, r3\n\
         GAIN_LIFE ctx.controller, r4\nRET",
        prop::POWER
    );
    let mut w = W::new(Book::new(&text, &TWO_OBJECTS, 0x10));
    let armed = gx_alloc::check::arm();
    let bear = w.put(BEAR, 2);
    let mite = w.put(MITE, 3);
    let d = w.until_cast();
    let caster = d.seat;
    let t0 = decision(w.apply(&d, 1));
    let i0 = w.choose(&t0, OBJECT_BASE + u32::from(bear.slot));
    let t1 = decision(w.apply(&t0, i0));
    let i1 = w.choose(&t1, OBJECT_BASE + u32::from(mite.slot));
    let p = decision(w.apply(&t1, i1));
    let _ = w.resolve(p);
    assert_eq!(w.zone_of(bear), zone::exile(4), "the first target moved");
    assert_eq!(w.zone_of(mite), zone::exile(4), "the second target moved");
    assert_eq!(w.life(caster as usize), 24, "the caster gains 3 + 1 life");
    assert_eq!(
        w.log.resolve[..w.log.n],
        [296],
        "56 + 16 + 80 (one set register) + 2 x 72 (two LKI entries)"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 608.2h, D6: rolling back the batch that captures a target restores every
/// frame byte (`TargetLki` journals them), and answering it again writes the
/// same store.
#[test]
fn rollback_restores_the_frame_bytes() {
    let mut w: World<Full, FullRing> = World::new(Book::new(&moved_power(), &ONE_OBJECT, 0));
    let mut before = Box::new(St::EMPTY);
    let mut after = Box::new(St::EMPTY);
    let armed = gx_alloc::check::arm();
    let bear = w.put(BEAR, 2);
    let d = w.until_cast();
    let caster = d.seat as usize;
    let t = decision(w.apply(&d, 1));
    let i = w.choose(&t, OBJECT_BASE + u32::from(bear.slot));
    let p = decision(w.apply(&t, i));
    let mut o = w.apply(&p, 0);
    o = w.apply(&decision(o), 0);
    o = w.apply(&decision(o), 0);
    let d4 = decision(o);
    *before = *w.g;
    let log_before = w.log.mark();

    let h = open_mark::<Full, FullRing, St>(&mut w.g, &w.log).unwrap();
    let _ = w.apply(&d4, 0);
    *after = *w.g;
    let log_after = w.log.mark();
    assert_eq!(w.life(caster), 23, "the resolving batch read the copy");
    let mut keeps = [];
    rollback::<Full, FullRing, St>(&mut w.g, &mut w.d, &mut w.log, h, &mut keeps, &[]).unwrap();
    assert!(*w.g == *before, "store differs after rollback");
    assert_eq!(w.log.mark(), log_before, "log mark differs after rollback");
    assert_eq!(
        w.life(caster),
        20,
        "the read was undone with the frame bytes"
    );

    let h2 = open_mark::<Full, FullRing, St>(&mut w.g, &w.log).unwrap();
    let d5 = decision(w.step());
    let _ = w.apply(&d5, 0);
    assert!(*w.g == *after, "store differs after answering again");
    assert_eq!(
        w.log.mark(),
        log_after,
        "log mark differs after answering again"
    );
    close_mark(&mut *w.g, h2).unwrap();
    assert!(
        gx_state::store::resolve(&w.g.slots, bear).is_none(),
        "the target is exiled again"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 608.2b, 608.2h: with one target of two gone before resolution the spell
/// still resolves, but the gone target's register is dead and no seat answers
/// for it: a `GET` of a zero reference reads nothing, never seat 0's
/// controller out of an empty tail entry.
#[test]
fn a_dead_target_register_gains_no_life() {
    let text = format!(
        "LOAD r2, r0\nGET r3, r2, #{}\nGAIN_LIFE r3, #3\nRET",
        prop::CONTROLLER
    );
    let mut w = W::new(Book::new(&text, &OBJECT_AND_PLAYER, 0));
    let armed = gx_alloc::check::arm();
    let bear = w.put(BEAR, 2);
    let d = w.until_cast();
    let caster = d.seat;
    let t0 = decision(w.apply(&d, 1));
    let i0 = w.choose(&t0, OBJECT_BASE + u32::from(bear.slot));
    let t1 = decision(w.apply(&t0, i0));
    let i1 = w.choose(&t1, (u32::from(caster) + 1) % 4);
    let p = decision(w.apply(&t1, i1));
    // 608.2b: the creature leaves before the frame exists, so there is no copy.
    w.exile_now(bear);
    let before = w.lives();
    let _ = w.resolve(p);
    assert_eq!(w.lives(), before, "no seat answers for the dead reference");
    assert_eq!(armed.disarm(), 0);
}

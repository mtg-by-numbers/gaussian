//! A cost part that takes several objects picks them in one list and moves them together (CR 601.2h,
//! 602.2b, 603.2c, 603.10a): no pick moves anything, an open undo mark takes every pick back, a payer
//! who leaves in the middle leaves nothing behind (CR 800.4a), and a payment saved between two picks
//! by an engine that moved each object at its pick is finished that way. Invented cards, four seats;
//! every engine call runs armed with zero allocations.

gx_alloc::install!();

use core::mem::offset_of;

use gx_compile::layout::types::{ARTIFACT, CREATURE, INSTANT};
use gx_core::control::choose::several;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, activate, apply, cast, frame_at, game,
    step, turn,
};
use gx_core::legal::{self, Sink, class, code, operand};
use gx_prog::casting::{Casting, flag};
use gx_prog::filter::{Filter, patch, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_state::event::emit::{open_mark, rollback};
use gx_state::event::{EmitStore, Event};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d05_cast_resolve::CastFrame;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

/// "As an additional cost, sacrifice two creatures", and an artifact with that as its cost.
const RITE: u16 = 2;
const ALTAR: u16 = 3;
const BODY: u16 = 4;

const TWO: Leg = {
    let mut f = Filter::ANY;
    let (m, c) = ((CREATURE as u128) << sig::TYPES, &mut f.clauses[0]);
    (c.mask, c.want, c.patch, f.n) = (m, m, patch::NONE, 1);
    Leg {
        kind: leg::SACRIFICE,
        n: 2,
        filter: f,
    }
};

struct Book {
    ret: [Op; 2],
    rite: [Casting; 1],
    altar: [Leg; 1],
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            RITE => INSTANT,
            ALTAR => ARTIFACT,
            BODY => CREATURE,
            _ => 0,
        };
        Face {
            types,
            power: 1,
            toughness: 1,
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == RITE).then_some(Spell {
            timing: Timing::Instant,
            ops: &self.ret,
            regs: 1,
            routine: 100,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == 100).then(|| self.spell(RITE, 0)).flatten()
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        if card == RITE { &self.rite } else { &[] }
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let mut a = Ability {
            costs: &self.altar,
            ..Ability::default()
        };
        (a.effect.ops, a.effect.regs, a.effect.routine) = (&self.ret, 1, 101);
        ((card, i) == (ALTAR, 0)).then_some(a)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == 101).then(|| self.ability(ALTAR, 0, 0)).flatten()
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next: u32,
}

/// What a cost of two sacrifices is paid for.
#[derive(Clone, Copy, Debug)]
enum For {
    Spell,
    Ability,
}

impl World {
    /// `for_` on offer, with three creatures to pay with; the decision that asks for the first.
    fn paying(for_: For) -> (Self, Decision, [u32; 3]) {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book {
                ret,
                rite: [Casting {
                    flags: flag::ADDITIONAL,
                    alt: TWO,
                    ..Default::default()
                }],
                altar: [TWO],
            },
            next: 300,
        };
        w.g.set_rng(&Xoshiro256::from_seed(9));
        w.g.turn_plan.cursor = gx_core::control::step::id::MAIN1;
        w.g.turn_plan.turn_no = 1;
        for s in w.g.seats.iter_mut() {
            s.life = 40;
        }
        w.g.header.seat_fields[0] = 4;
        let bf = zone::battlefield(4);
        let rite = w.put(RITE, zone::hand(0));
        let altar = w.put(ALTAR, bf);
        let bodies = [w.put(BODY, bf), w.put(BODY, bf), w.put(BODY, bf)];
        w.with(|cx| turn::enter(cx, gx_core::control::step::id::MAIN1))
            .unwrap();
        let d = w.step();
        let play = match for_ {
            For::Spell => code(class::CAST, cast::operand(rite as u16, 0, 0)),
            For::Ability => code(class::ACTIVATE, activate::operand(altar as u16, 0)),
        };
        let d = w.choose(&d, play);
        (w, d, bodies)
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut log, &mut env))
    }

    fn put(&mut self, card: u16, z: u8) -> u32 {
        let slot = self.next;
        self.next += 1;
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, pack_dest(z, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        u32::from(o.slot)
    }

    fn step(&mut self) -> Decision {
        let armed = gx_alloc::check::arm();
        let (mut src, x) = (StoreRng, &mut *self.x);
        let mut env = Env::new(&mut src, &self.book, x);
        let o = step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap();
        assert_eq!(armed.disarm(), 0);
        decision(o)
    }

    fn list(&mut self, d: &Decision) -> Vec<u32> {
        let mut out = [0u32; 64];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = Sink::all(&mut out);
            legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        out[..n].to_vec()
    }

    fn choose(&mut self, d: &Decision, want: u32) -> Decision {
        let codes = self.list(d);
        let i = codes.iter().position(|&c| c == want);
        let i = i.unwrap_or_else(|| panic!("{want:#x} not in {codes:#x?}"));
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let o = apply::<J, (), St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut env,
            d.tag,
            i as u16,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0);
        decision(o)
    }

    fn dead(&self) -> usize {
        self.g.zones[usize::from(zone::graveyard(0))].len as usize
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected a decision, got {other:?}"),
    }
}

fn pick(s: u32) -> u32 {
    code(class::CHOOSE, s + operand::OBJECT_BASE)
}

/// CR 601.2h, 602.2b: the first pick moves nothing and is offered no more; the second moves both.
/// The list says which payment it is of, to a reader of the frames alone.
#[test]
fn nothing_moves_before_the_last_pick() {
    for for_ in [For::Spell, For::Ability] {
        let (mut w, d, [a, b, c]) = World::paying(for_);
        let r = w.g.regions();
        let f = frame_at(r.frames, r.control.used, d.frame).unwrap();
        let of = several::paid_by(r.frames, r.control.used, f).map(|f| f.kind);
        let want = match for_ {
            For::Spell => FrameKind::Cast,
            For::Ability => FrameKind::Activate,
        };
        assert_eq!((f.kind, of), (FrameKind::Choose, Some(want)), "{for_:?}");
        assert_eq!(w.list(&d), [pick(a), pick(b), pick(c)], "{for_:?}");
        let d = w.choose(&d, pick(b));
        assert_eq!((w.dead(), w.list(&d)), (0, vec![pick(a), pick(c)]), "{for_:?}");
        let d = w.choose(&d, pick(a));
        assert_eq!((d.kind, w.dead()), (DecisionKind::Priority, 2), "{for_:?}");
        assert_eq!(w.g.slots[c as usize].zone, zone::battlefield(4), "{for_:?}");
    }
}

/// A search keeps a mark open at every answer: each pick, and the payment, is taken back whole, and
/// the same picks pay again.
#[test]
fn an_open_mark_takes_every_pick_back() {
    for for_ in [For::Spell, For::Ability] {
        let (mut w, mut d, [a, b, _]) = World::paying(for_);
        let before = w.g.clone();
        for picks in [&[a][..], &[a, b][..]] {
            let h = open_mark::<J, (), St>(&mut w.g, &()).expect("a mark");
            let mut at = d;
            for &p in picks {
                at = w.choose(&at, pick(p));
            }
            assert_eq!(w.dead(), if picks.len() == 2 { 2 } else { 0 }, "{for_:?}");
            let mut keeps = [Event::ZERO; 16];
            rollback::<J, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).unwrap();
            assert!(w.g.slots == before.slots, "{for_:?}: every object is back");
            assert!(w.g.frames == before.frames, "{for_:?}: and the list");
            assert!(w.g.zones == before.zones, "{for_:?}: and the zones");
            d = w.step();
        }
        let d = w.choose(&d, pick(a));
        let d = w.choose(&d, pick(b));
        assert_eq!((d.kind, w.dead()), (DecisionKind::Priority, 2), "{for_:?}");
    }
}

/// CR 800.4a: the payer leaves between two picks. The list goes with the payment, nothing of it is
/// asked again, and the game goes on.
#[test]
fn a_payer_who_leaves_between_two_picks_ends_the_payment() {
    for for_ in [For::Spell, For::Ability] {
        let (mut w, d, [a, ..]) = World::paying(for_);
        w.choose(&d, pick(a));
        w.with(|cx| assert!(game::leave(cx, 1).unwrap()));
        let d = w.step();
        assert_ne!(d.answerer, 0, "{for_:?}");
        assert!(d.count > 0, "{for_:?}: {d:?}");
        assert_eq!(w.g.zones[usize::from(zone::stack(4))].len, 0, "{for_:?}");
    }
}

/// A game saved between two picks by an engine that moved each object at its pick has the picks
/// counted in the payment's own frame and no list: it asks for the rest, one by one, and no more.
#[test]
fn a_payment_half_made_one_by_one_is_finished_that_way() {
    for for_ in [For::Spell, For::Ability] {
        let (mut w, d, [a, b, c]) = World::paying(for_);
        let (paid, slot) = {
            let r = w.g.regions();
            let f = frame_at(r.frames, r.control.used, d.frame).unwrap();
            let f = several::paid_by(r.frames, r.control.used, f).unwrap();
            (f, r.slots[a as usize].incarnation)
        };
        let gone = u32::from(slot) << 16 | a;
        w.with(|cx| {
            cx.answer(d.frame, pick(a)).unwrap();
            cx.pop().unwrap();
            let to = pack_dest(zone::graveyard(0), Pos::Top);
            let b = cx.batch().unwrap();
            cx.emit_with(&Event::zone_move(b, gone, to, Cause::Sacrifice), &[])
                .unwrap();
            let (at, v) = match for_ {
                For::Spell => (offset_of!(CastFrame, cursor), 1),
                For::Ability => (offset_of!(CastFrame, part), 1 << 4),
            };
            cx.set(usize::from(paid.at) + at, 1, v).unwrap();
        });
        let d = w.step();
        assert_eq!((d.frame, w.list(&d)), (paid.at, vec![pick(b), pick(c)]), "{for_:?}");
        let d = w.choose(&d, pick(c));
        assert_eq!((d.kind, w.dead()), (DecisionKind::Priority, 2), "{for_:?}");
    }
}

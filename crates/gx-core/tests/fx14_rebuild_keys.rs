//! A seat leaves while a `Replace` frame is open and the departure changes
//! a surviving source's own entry list (docs/hld/07-replacement.md "Entry
//! numbering", 13-multiplayer.md "Leave"; CR 614.5, 616.1, 903.9b, 800.4a).
//! The frame's applied sets are carried to the new entry numbers by what
//! each entry is, so an entry that applied stays applied and one that did
//! not is still offered. Every engine call around the departure runs armed,
//! allocating nothing.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::act::{self, Acted};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StepError, StoreRng, apply, frame_at,
    step,
};
use gx_core::legal::{self, class, class_of, code};
use gx_core::replace::DECLINE;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{GENERIC, Spell, Timing};
use gx_state::event::{EmitStore, Event, EventKind as K, designation, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::repl_index::{self, flags, stub};

type St = n4::Store;
type Dv = n4::Derived;

/// Every card not named below: a 2/2 creature and an instant costing `{2}`.
const CARD: u16 = 301;
/// An enchantment with "creatures lose all abilities" (layer 6, CR 613.1f).
const LOSER: u16 = 310;
const ROUTINE: u16 = 9;
const LOSE_R: u16 = 40;
use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
const LOSE_STATIC: [Static; 1] = [Static {
    routine: LOSE_R,
    parts: 1,
    zones: 0,
}];

struct Book {
    ret: [Instr; 2],
}

impl Book {
    fn spell(&self) -> Spell<'_> {
        let mut cost = [0u8; 8];
        cost[GENERIC] = 2;
        Spell {
            cost,
            timing: Timing::Instant,
            ops: &self.ret,
            regs: 1,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let enchantment = card == LOSER || card == stub::MAY_EXILE_LEAVING;
        Face {
            types: if enchantment { ENCHANTMENT } else { CREATURE },
            power: 2,
            toughness: 2,
            name: 1,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == LOSER { &LOSE_STATIC } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        (routine == LOSE_R && i == 0).then_some(Part {
            layer: layer::L6,
            op: Op::RemoveAll,
            arg: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any: CREATURE,
                ctl: Rel::Any,
                other: false,
                attached: false,
            },
        })
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        Some(Book::spell(self))
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| Book::spell(self))
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut ret = [Instr::ZERO; 2];
    assemble("RET", &mut ret).unwrap();
    Book { ret }
});

struct Log(Box<[Event; 4096]>, usize);

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.0.get_mut(self.1) {
            *e = *ev;
        }
        self.1 += 1;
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

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    next: u16,
}

const DECK: [u16; 12] = [CARD; 12];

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
            log: Log(Box::new([Event::ZERO; 4096]), 0),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let s = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(cx, &s).unwrap()
        });
        let o = w.step();
        let d = w.until(o, |_, d| d.kind == DecisionKind::Priority);
        (w, decision(d))
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, Log, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn try_step(&mut self) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
    }

    fn step(&mut self) -> Outcome {
        self.try_step().unwrap()
    }

    fn try_apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        apply::<Full, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        )
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        self.try_apply(d, i).unwrap()
    }

    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap()
    }

    /// A permanent of card `card` owned and controlled by `owner`.
    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let ev = Event::zone_move(0, u32::from(slot), to, Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// [`W::bf`], marked as `owner`'s first commander (13, D20).
    fn commander(&mut self, card: u16, owner: u8) -> ObjRef {
        let r = self.bf(card, owner);
        self.em(Event::new(K::Designate, 0)
            .with_a(r.to_u32())
            .with_c(u32::from(designation::COMMANDER) | 1 << 8));
        r
    }

    /// Seats `mask` concede through `control::game::leave`, armed.
    fn concede(&mut self, mask: u8) -> Result<bool, StepError> {
        let armed = gx_alloc::check::arm();
        let r = self.with(|cx| game::leave(cx, mask));
        assert_eq!(armed.disarm(), 0);
        r
    }

    /// The entries `d` offers to apply (its `CHOOSE` actions but the
    /// declines), each as
    /// (index in its legal list, source, whether it is a rules entry).
    fn offered(&mut self, d: &Decision) -> Vec<(u16, u32, bool)> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing).expect("the frame");
            let codes: Vec<(u16, u32)> = (0..u32::from(count))
                .filter_map(|i| legal::nth(cx, f, kind, i).map(|c| (i as u16, c)))
                .filter(|&(_, c)| {
                    class_of(c) == class::CHOOSE && (c & 0xFF_FFFF) & u32::from(DECLINE) == 0
                })
                .collect();
            let idx = repl_index::read(&*cx.d).expect("the index");
            codes
                .into_iter()
                .map(|(i, c)| {
                    let e = idx.entry((c & 0xFF_FFFF) as usize);
                    (i, e.source, e.flags() & flags::RULES != 0)
                })
                .collect()
        })
    }
}

/// CR 614.5, 616.1, 903.9b, 800.4a: a commander carrying a card
/// replacement ("if this would leave the battlefield for a hand or the
/// command zone, you may exile it instead") is bounced while seat B's
/// enchantment strips every creature's abilities (layer 6), so the
/// commander's only entry is its 903.9b rules entry. Its owner applies that
/// entry first (the move now goes to the command zone); seat C's "a
/// permanent leaving for a hand or the command zone may be exiled" is still
/// to be chosen. Seat B concedes: its effect ends (800.4a), and the
/// commander's card entry is indexed again ahead of its rules entry. The
/// rules entry stays applied, so it is never applied twice to the move
/// (614.5), and the card entry, which never applied, is offered beside seat
/// C's entry (616.1).
#[test]
fn a_departure_that_returns_a_commanders_ability_keeps_its_rules_entry_applied() {
    let (mut w, pending) = W::new(71);
    let a = pending.seat;
    let (b, c) = ((a + 1) % 4, (a + 2) % 4);
    w.bf(LOSER, b);
    let x = w.bf(stub::MAY_EXILE_LEAVING, c);
    let cmd = w.commander(stub::MAY_EXILE_SELF_LEAVING, a);
    let bounce = Event::zone_move(
        0,
        cmd.to_u32(),
        pack_dest(zone::hand(usize::from(a)), Pos::Top),
        Cause::Effect,
    );
    let acted = w.with(|cx| {
        let env = &mut *cx.env;
        act::act::<Full, Log, St>(cx.g, cx.d, cx.log, &mut env.derive, &[bounce], &[], &[])
    });
    assert!(matches!(acted, Ok(Acted::Suspended { .. })), "{acted:?}");
    w.with(|cx| cx.answer(pending.frame, code(class::PASS, 0)).unwrap());
    let d = decision(w.step());
    assert_eq!(w.posing(&d), Some(FrameKind::Replace));
    let first = w.offered(&d);
    assert_eq!(first.len(), 2, "the rules entry and seat C's: {first:?}");
    assert!(
        first
            .iter()
            .all(|&(_, s, rules)| s != cmd.to_u32() || rules),
        "the commander's card entry is lost (layer 6): {first:?}"
    );
    let (i, _, _) = *first
        .iter()
        .find(|&&(_, s, rules)| s == cmd.to_u32() && rules)
        .expect("903.9b: the rules entry is offered");
    let d = decision(w.apply(&d, i));
    assert_eq!(w.posing(&d), Some(FrameKind::Replace), "seat C's is left");
    let left = w.offered(&d);
    assert_eq!(left.len(), 1, "{left:?}");
    assert_eq!(left[0].1, x.to_u32());

    assert_eq!(w.concede(1 << b), Ok(true));
    let armed = gx_alloc::check::arm();
    let o = w.try_step().expect("the choice is posed again");
    assert_eq!(armed.disarm(), 0);
    let d = decision(o);
    assert_eq!(w.posing(&d), Some(FrameKind::Replace));
    let now = w.offered(&d);
    assert!(
        now.iter().all(|&(_, _, rules)| !rules),
        "614.5: the rules entry applied once and stays applied: {now:?}"
    );
    assert!(
        now.iter().any(|&(_, s, _)| s == x.to_u32()),
        "616.1: seat C's entry is still offered: {now:?}"
    );
    let (i, _, _) = *now
        .iter()
        .find(|&&(_, s, rules)| s == cmd.to_u32() && !rules)
        .unwrap_or_else(|| panic!("616.1: the card entry never applied: {now:?}"));
    // The card entry exiles the commander (903.9a may later offer the
    // command zone); it never reaches the hand.
    let o = w.apply(&d, i);
    let o = w.until(o, |w, d| w.posing(d) != Some(FrameKind::Replace));
    assert!(matches!(o, Outcome::Decision(_)));
    let z = w.g.slots[cmd.slot as usize].zone;
    assert!(
        z == zone::exile(n4::N) || z == zone::command(n4::N),
        "exiled, not bounced: zone {z}"
    );
}

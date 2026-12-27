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
use gx_state::store::d07_replacement::ReplaceFrame;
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
            ext: 0,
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

type RunApplied = (usize, usize, Vec<usize>);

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

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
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
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
    }

    fn step(&mut self) -> Outcome {
        self.try_step().unwrap()
    }

    fn try_apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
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
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut self.log, &ev, &[]).unwrap()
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

    /// Reads the open four-seat `Replace` frame's `(cursor, cursor_applied, runs)`
    /// directly from the control stack, each applied set as ascending entry indices.
    fn frame_applied(&mut self, d: &Decision) -> (usize, Vec<usize>, Vec<RunApplied>) {
        use core::mem::offset_of;
        let sets = n4::S / 4 / 8;
        let r = self.g.regions();
        let f = frame_at(r.frames, r.control.used, d.frame).expect("the frame");
        assert_eq!(f.kind, FrameKind::Replace);
        let base = f.at as usize;
        let u16_at = |off: usize| -> usize {
            usize::from(u16::from_le_bytes([
                r.frames[base + off],
                r.frames[base + off + 1],
            ]))
        };
        let bits = |off: usize| -> Vec<usize> {
            let mut m = repl_index::from_bytes(&r.frames[base + off..base + off + sets]);
            let mut out = Vec::new();
            while let Some(i) = repl_index::first(&m) {
                repl_index::remove(&mut m, i);
                out.push(i);
            }
            out
        };
        let cursor = u16_at(offset_of!(ReplaceFrame, cursor));
        let k = u16_at(offset_of!(ReplaceFrame, count));
        let m = usize::from(r.frames[base + offset_of!(ReplaceFrame, runs)]);
        let cur_applied = bits(offset_of!(ReplaceFrame, applied));
        let rows_off = offset_of!(ReplaceFrame, rows);
        let run_size = 4 + sets;
        let mut runs = Vec::with_capacity(m);
        for j in 0..m {
            let at = rows_off + 16 * k + j * run_size;
            let first = u16_at(at);
            let len = u16_at(at + 2);
            runs.push((first, len, bits(at + 4)));
        }
        (cursor, cur_applied, runs)
    }

    /// Deterministic FNV-1a digest of every event logged so far.
    fn log_digest(&self) -> (usize, u64) {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        for ev in &self.log.0[..self.log.1] {
            for b in ev.to_bytes() {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x0100_0000_01b3);
            }
        }
        (self.log.1, h)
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
        act::act::<Full, dyn FullLog, St>(cx.g, cx.d, cx.log, &mut env.derive, &[bounce], &[], &[])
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

/// Behaviour-pinning test (CR 800.4a, 614.5, 616.1): two departures while a
/// `Replace` frame is open, both under the armed allocator.
/// 1. Seat B owns two earlier replacement sources (entries 0 and 1); seat A
///    applies its first optional draw replacement (entry 2), creating a
///    waiting child row in a run that inherits `{2}`. Seat B concedes,
///    removing entries 0 and 1 and shifting A's sources down by 2: both the
///    cursor applied set and the run's applied set translate `{2} -> {0}`.
/// 2. Seat A applies its second optional draw replacement (now entry 1),
///    producing two distinct runs (`{0, 1}` and `{0}`). Pure bystander seat D
///    concedes: every applied set stays unchanged and the batch finishes with
///    the exact same event log as origin/main.
#[test]
fn open_frame_departures_preserve_applied_sets_and_log() {
    let (mut w, pending) = W::new(79);
    let a = pending.seat;
    let (b, c, d_seat) = ((a + 1) % 4, (a + 2) % 4, (a + 3) % 4);
    w.bf(stub::GAIN_PLUS_ONE, b);
    w.bf(stub::MAY_EXILE_LEAVING, b);
    let s1 = w.bf(stub::MAY_DRAW_TWO, a);
    let s2 = w.bf(stub::MAY_DRAW_TWO, a);
    let s3 = w.bf(stub::MAY_DRAW_TWO, a);
    w.bf(stub::GAIN_PLUS_ONE, c);

    let log_start = w.log.1;
    let draw = Event::new(K::Draw, 0).with_seat(a);
    let acted = w.with(|cx| {
        let env = &mut *cx.env;
        act::act::<Full, dyn FullLog, St>(cx.g, cx.d, cx.log, &mut env.derive, &[draw], &[], &[])
    });
    assert!(matches!(acted, Ok(Acted::Suspended { .. })), "{acted:?}");
    w.with(|cx| cx.answer(pending.frame, code(class::PASS, 0)).unwrap());
    let dec = decision(w.step());
    assert_eq!(w.posing(&dec), Some(FrameKind::Replace));
    let offered0 = w.offered(&dec);
    assert_eq!(offered0.len(), 3, "{offered0:?}");
    let (pick_s1, _, _) = *offered0
        .iter()
        .find(|&&(_, src, _)| src == s1.to_u32())
        .expect("s1 offered");

    // Apply s1 (entry 2): batch now has 2 draw rows, both with applied = {2}.
    let dec = decision(w.apply(&dec, pick_s1));
    assert_eq!(w.posing(&dec), Some(FrameKind::Replace));
    assert_eq!(w.frame_applied(&dec), (0, vec![2], vec![(1, 1, vec![2])]));

    // Departure 1: seat B concedes, removing earlier entries 0 and 1.
    assert_eq!(w.concede(1 << b), Ok(true));
    let armed = gx_alloc::check::arm();
    let o = w.try_step().expect("choice re-posed after departure 1");
    assert_eq!(armed.disarm(), 0);
    let dec = decision(o);
    assert_eq!(w.posing(&dec), Some(FrameKind::Replace));
    assert_eq!(w.frame_applied(&dec), (0, vec![0], vec![(1, 1, vec![0])]));
    let offered1 = w.offered(&dec);
    assert_eq!(
        offered1.iter().map(|&(_, src, _)| src).collect::<Vec<_>>(),
        vec![s2.to_u32(), s3.to_u32()],
        "614.5: s1 stays applied; s2 and s3 remain offered: {offered1:?}"
    );

    // Apply s2 (now entry 1): batch has 3 draw rows across two distinct runs.
    let (pick_s2, _, _) = *offered1
        .iter()
        .find(|&&(_, src, _)| src == s2.to_u32())
        .expect("s2 offered");
    let armed = gx_alloc::check::arm();
    let o = w.try_apply(&dec, pick_s2).expect("apply s2");
    assert_eq!(armed.disarm(), 0);
    let dec = decision(o);
    assert_eq!(w.posing(&dec), Some(FrameKind::Replace));
    assert_eq!(
        w.frame_applied(&dec),
        (0, vec![0, 1], vec![(1, 1, vec![0, 1]), (2, 1, vec![0])])
    );

    // Departure 2: pure bystander seat D concedes; applied sets stay identical.
    assert_eq!(w.concede(1 << d_seat), Ok(true));
    let armed = gx_alloc::check::arm();
    let o = w.try_step().expect("choice re-posed after departure 2");
    assert_eq!(armed.disarm(), 0);
    let dec = decision(o);
    assert_eq!(w.posing(&dec), Some(FrameKind::Replace));
    assert_eq!(
        w.frame_applied(&dec),
        (0, vec![0, 1], vec![(1, 1, vec![0, 1]), (2, 1, vec![0])])
    );
    let offered2 = w.offered(&dec);
    assert_eq!(
        offered2.iter().map(|&(_, src, _)| src).collect::<Vec<_>>(),
        vec![s3.to_u32()],
        "only s3 remains offered on row 0: {offered2:?}"
    );

    // Decline every remaining optional offer (last entry in each legal list)
    // under the armed allocator until the Replace frame finishes.
    let mut o = Outcome::Decision(dec);
    while let Outcome::Decision(ref cur) = o {
        if w.posing(cur) != Some(FrameKind::Replace) {
            break;
        }
        let decline = cur.count - 1;
        let armed = gx_alloc::check::arm();
        o = w.try_apply(cur, decline).expect("decline optional");
        assert_eq!(armed.disarm(), 0);
    }
    assert!(matches!(o, Outcome::Decision(_)));
    let draws: Vec<u8> = w.log.0[log_start..w.log.1]
        .iter()
        .filter(|e| e.event_kind() == Some(K::Draw))
        .map(Event::seat)
        .collect();
    assert_eq!(draws, vec![a, a, a]);
    // Pinned (215 events, FNV-1a over every Event::to_bytes; updated for
    // SeatLeaves cause CONCEDE = 1 on the two concessions, #423, then for
    // each concession's `SeatLeaves` batch with `TailOwed` 1 before its
    // departure batch with `TailOwed` 0: four rows more, #423 part 2; then for
    // the starting-life `Designate` row each seat writes at setup: four rows
    // more at four seats, CR 103.4, 119.1; then for the seat's turns-begun
    // `Designate` row the turn begin writes, CR 500.1; then for the
    // left-the-battlefield `Tally` row of a permanent leaving the battlefield,
    // CR 400.7: one row more; then for the creature-left `Tally` row beside
    // it, the departing permanent being a creature, CR 400.7: one row more;
    // then for the `FrameSet` of each real choice the turn counts, CR 733.3,
    // and the 24-byte `Turn` frame: six rows more; then for the batch numbers of the
    // three draws, each its own batch, CR 121.2: no row more).
    assert_eq!(w.log_digest(), (215, 2_589_011_060_207_904_760));
}

//! A departure in CR 800.4a's two steps around its "then", and the
//! durations that end at cleanup and at end of combat (docs/hld/13-multiplayer.md
//! "Leave", 04 "Step"):
//!
//! - a permanent a leaver controls by a control effect that ends with the
//!   departure goes back (800.4a, 613.1b): what a leaver "still controls" is
//!   read after its control effects ended, in a second batch;
//! - a leaver's triggered ability on the stack leaves by `PopStack`, so its
//!   LKI rows and its state-trigger mark are released (D17, 603.8);
//! - another seat's open activation never undoes a concession (602.2, 734.1);
//! - every "until end of turn" effect ends at cleanup however full the
//!   cleanup batch is, and a cleanup batch that waits on a choice never
//!   proposes its damage rows again (514.2, 614.5).
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StepError, StoreRng, apply, frame_at,
    step,
};
use gx_core::legal::{self, arg_of, class, class_of};
use gx_core::replace::DECLINE;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, Spell, Target};
use gx_state::event::emit::{
    NO_LKI, RECORD_WORDS, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words, ce_flag, dur, pend,
    pending_to_bytes, pflag, record_to_words, trig_put,
};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, attach, layer};
use gx_view::derive::{Buffer, ViewId};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

/// A 2/2 creature.
const BEAR: u16 = 101;
/// An Aura: "you control enchanted creature" (layer 2, CR 303.4e).
const TETHER: u16 = 102;
/// An artifact: "{T}: (nothing) to target creature", a stack ability.
const ZAP: u16 = 103;
/// A permanent that is no creature (its damage is only marked).
const PLAIN: u16 = 7;
const STEAL: u16 = 7;
const TETHER_R: u16 = 8;
const ZAP_R: u16 = 9;
use gx_compile::layout::types::CREATURE;
const ONE_CREATURE: [Target; 1] = [Target::plain(1 << 2, CREATURE, false)];
const TETHER_STATIC: [Static; 1] = [Static {
    routine: TETHER_R,
    parts: 1,
    zones: 0,
}];

struct Book {
    ret: [Instr; 2],
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let types = match card {
            BEAR => CREATURE,
            TETHER => 1 << 5,
            ZAP => 1,
            _ => 0,
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            attach: if card == TETHER { attach::AURA } else { 0 },
            enchant: if card == TETHER { CREATURE } else { 0 },
            name: card as u32,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == TETHER { &TETHER_STATIC } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let filter = match (routine, i) {
            (STEAL, 0) => Filter::SELF,
            (TETHER_R, 0) => Filter::ATTACHED,
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter,
        })
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == ZAP && i == 0).then(|| self.zap())
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == ZAP_R).then(|| self.zap())
    }
}

impl Book {
    fn zap(&self) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: false,
            effect: Spell {
                targets: &ONE_CREATURE,
                ops: &self.ret,
                routine: ZAP_R,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| {
    let mut ret = [Instr::ZERO; 2];
    assemble("RET", &mut ret).unwrap();
    Book { ret }
});

struct Log {
    ev: [Event; 16384],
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
}

const DECK: [u16; 12] = [PLAIN; 12];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat game at its first priority decision.
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 16384],
                n: 0,
            }),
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

    fn try_apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, StepError> {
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
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        self.try_apply(d, i).unwrap()
    }

    /// Steps, then answers `pick` (else entry 0) until `stop` holds.
    fn to(&mut self, mut stop: impl FnMut(&mut W, &Decision) -> bool) -> Decision {
        let mut o = self.step();
        for _ in 0..4000 {
            let d = decision(o);
            if stop(self, &d) {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    /// The index of the first action of `d`'s legal list that `want` accepts.
    fn index_where(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Option<u16> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| legal::nth(cx, f, kind, i).is_some_and(&want))
                .map(|i| i as u16)
        })
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        self.em_p(ev, &[])
    }

    fn em_p(&mut self, ev: Event, p: &[u16]) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, p).unwrap()
    }

    /// A permanent of card `card` owned and controlled by `owner`.
    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap();
        let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let ev = Event::zone_move(0, slot as u32, to, Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    /// A resolved "gain control of `o`" effect (record `k`) controlled by
    /// `ctl` (613.1b).
    fn steal(&mut self, k: u32, o: ObjRef, ctl: u8) {
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine: STEAL,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        self.ce(k, &r);
    }

    fn ce(&mut self, k: u32, r: &CeRecord) {
        let mut p = [0u16; RECORD_WORDS];
        assert!(record_to_words(r, &mut p));
        self.em_p(Event::new(K::CeAdd, 0).with_c(k), &p);
    }

    /// An "until end of turn" record `k` controlled by `ctl` (514.2).
    fn until_end_of_turn(&mut self, k: u32, ctl: u8) {
        let mut r = CeRecord {
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        self.ce(k, &r);
    }

    fn ce_live(&self, k: usize) -> bool {
        self.g.ce_free[k / 32] & (1 << (k % 32)) == 0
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

    /// Passes priority until `o`'s store controller is `ctl` (the SBA
    /// hook's `follow::sync` ran, as in play) and seat `at` holds priority.
    fn synced(&mut self, o: ObjRef, ctl: u8, at: u8) -> Decision {
        let i = o.slot as usize;
        self.to(|w, d| {
            d.kind == DecisionKind::Priority && d.seat == at && w.g.slots[i].controller() == ctl
        })
    }

    /// Seats `mask` concede through `control::game::leave`, armed.
    fn concede(&mut self, mask: u8) {
        let armed = gx_alloc::check::arm();
        assert_eq!(self.with(|cx| game::leave(cx, mask)), Ok(true));
        assert_eq!(armed.disarm(), 0);
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[o.slot as usize].zone
    }

    fn log_from(&self, from: usize) -> &[Event] {
        &self.log.ev[from..self.log.n.min(self.log.ev.len())]
    }

    /// Plays on, armed, from `o` while no seat in `gone` is asked, `n` answers.
    fn play_on(&mut self, mut o: Outcome, gone: u8, n: usize) {
        let armed = gx_alloc::check::arm();
        for _ in 0..n {
            let Outcome::Decision(x) = o else { break };
            assert_eq!(gone & (1 << x.answerer), 0, "a left seat is asked {x:?}");
            o = self.try_apply(&x, 0).expect("the game goes on");
        }
        assert_eq!(armed.disarm(), 0);
    }
}

fn taken(w: &[u32]) -> usize {
    w.iter().map(|x| x.count_zeros() as usize).sum()
}

// ------------------------------------------------------------- item 1 (B-F1)

/// CR 800.4a, 613.1b, 303.4e (B-F1 (a)): seat 1's control Aura enchants
/// seat 0's creature, and the store controller has followed layer 2. Seat 1
/// concedes: the Aura ceases, so the creature is seat 0's again and stays
/// on the battlefield. Before the fix it was exiled: "still controlled" was
/// read before the leaver's effects ended.
#[test]
fn a_creature_a_leavers_aura_stole_goes_back() {
    let (mut w, _) = W::new(51);
    let bear = w.bf(BEAR, 0);
    let tether = w.bf(TETHER, 1);
    w.em(Event::new(K::Attach, 0)
        .with_a(tether.to_u32())
        .with_b(bear.to_u32()));
    w.synced(bear, 1, 0);
    assert_eq!(w.controller(bear), 1, "613.1b");
    w.concede(1 << 1);
    assert_eq!(w.zone(tether), zone::NONE, "800.4a: owned objects cease");
    assert_eq!(w.zone(bear), zone::battlefield(n4::N), "800.4a: it returns");
    assert_eq!(w.controller(bear), 0);
    let o = w.step();
    w.play_on(o, 1 << 1, 200);
}

/// CR 800.4a, 613.1b, 613.7 (B-F1 (b)): seat 2 and then seat 1 took
/// control of seat 0's creature; seat 1 concedes. Only seat 1's effect
/// ends, so the creature stays, controlled by seat 2.
#[test]
fn a_chain_of_thefts_falls_back_to_the_earlier_thief() {
    let (mut w, _) = W::new(52);
    let x = w.bf(BEAR, 0);
    w.steal(0, x, 2);
    w.steal(1, x, 1);
    w.synced(x, 1, 0);
    w.concede(1 << 1);
    assert_eq!(w.zone(x), zone::battlefield(n4::N));
    assert_eq!(w.controller(x), 2, "seat 2's effect still applies");
    assert!(w.ce_live(0) && !w.ce_live(1));
}

/// CR 800.4a (B-F1 (c)): a permanent a leaver controls by no effect that
/// ends with it (put onto the battlefield under its control) is exiled, as
/// before; a departure with a stolen permanent is two batches, the
/// control effects ending in the first (800.4a's "then").
#[test]
fn a_permanent_a_leaver_still_controls_is_exiled_after_its_effects_end() {
    let (mut w, _) = W::new(53);
    let lent = w.bf(BEAR, 3);
    w.g.slots[lent.slot as usize].set_controller(1);
    let stolen = w.bf(BEAR, 2);
    w.steal(0, stolen, 1);
    w.synced(stolen, 1, 0);
    let from = w.log.n;
    w.concede(1 << 1);
    assert_eq!(w.zone(lent), zone::exile(n4::N), "800.4a: exiled");
    assert_eq!(w.zone(stolen), zone::battlefield(n4::N), "800.4a: returns");
    let rows = |k: K| -> Vec<u16> {
        w.log_from(from)
            .iter()
            .filter(|e| e.event_kind() == Some(k))
            .map(|e| e.batch)
            .collect()
    };
    let (leaves, ends) = (rows(K::SeatLeaves), rows(K::CeEnd));
    let exile: Vec<u16> = w
        .log_from(from)
        .iter()
        .filter(|e| e.event_kind() == Some(K::ZoneMove) && e.cause == Cause::Leave as u8)
        .map(|e| e.batch)
        .collect();
    // `SeatLeaves` is its own batch (#423); the effects end in the first
    // batch of the departure after it.
    assert_eq!(ends.len(), leaves.len());
    assert!(ends[0] > leaves[0], "the departure follows SeatLeaves");
    assert_eq!(exile.len(), 1);
    assert!(exile[0] > ends[0], "the exile in a later batch (800.4a)");
}

// ------------------------------------------------------------ item 3 (B-F13)

/// CR 800.4a, 603.8, D17 (B-F13): seat 1's state-triggered dies trigger,
/// holding a subject and a source LKI row, is on the stack when seat 1
/// concedes. It leaves by `PopStack` (cause `Cease`): both rows are free
/// again and no trigger record says it is on the stack. Before the fix it
/// ceased by `ZoneMove`, which released neither row. Its source is seat 2's
/// and stays, so the departure moves nothing that sweeps the mark: only
/// `PopStack` clears it (#535).
#[test]
fn a_leavers_trigger_on_the_stack_releases_its_lki_rows() {
    let (mut w, _) = W::new(54);
    let src = w.bf(BEAR, 2);
    let (lki0, marks0) = (taken(&w.g.lki_free), taken(&w.g.trig_free));
    let p = Pending {
        source: src.to_u32(),
        subject: src.to_u32(),
        ability: 1,
        flags: pflag::STATE,
        controller: 1,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let mut words = [0u16; TRIG_RECORD_WORDS + 2 * TRIG_LKI_WORDS];
    assert!(bytes_to_words(&pending_to_bytes(&p), &mut words));
    words[TRIG_RECORD_WORDS..TRIG_RECORD_WORDS + TRIG_LKI_WORDS].fill(9);
    words[TRIG_RECORD_WORDS + TRIG_LKI_WORDS..].fill(8);
    let both = pend::SUBJECT_LKI | pend::SOURCE_LKI;
    let row = (0..w.g.pending.len())
        .find(|&i| w.g.pending_free[i / 32] & (1 << (i % 32)) != 0)
        .unwrap() as u32;
    w.em_p(
        Event::new(K::TriggerPend, 0).with_a(row).with_cause(both),
        &words,
    );
    assert_eq!(taken(&w.g.lki_free), lki0 + 2);
    let slot = (0..w.g.slots.len())
        .rfind(|&i| zone::bit(&w.g.free, i))
        .unwrap() as u32;
    let push = Event::new(K::PushAbility, 0)
        .with_seat(1)
        .with_a(slot)
        .with_b(src.to_u32())
        .with_c(1);
    let obj = w.em(push);
    w.em(Event::new(K::TriggerPut, 0)
        .with_a(obj.to_u32())
        .with_c(row)
        .with_cause(trig_put::PUT));
    assert_eq!(w.zone(obj), zone::stack(n4::N));
    let from = w.log.n;
    w.concede(1 << 1);
    assert_eq!(w.zone(obj), zone::NONE, "the ability ceased (800.4a)");
    let pop = w
        .log_from(from)
        .iter()
        .any(|e| e.event_kind() == Some(K::PopStack) && e.cause == Cause::Cease as u8);
    assert!(pop, "it left by PopStack");
    assert_eq!(w.zone(src), zone::battlefield(n4::N), "the source stays");
    assert_eq!(taken(&w.g.lki_free), lki0, "both LKI rows are free (D17)");
    assert_eq!(taken(&w.g.trig_free), marks0, "no on-stack mark (603.8)");
}

// ------------------------------------------------- fx9's activation twin (F1)

/// CR 104.3a, 800.4a, 602.2, 734.1 (fx9-replace-leave F1, the activation
/// twin of `another_seats_open_cast_never_undoes_a_concession`; #433):
/// seat 0 activates seat 2's artifact, which it controls, choosing a
/// target; seat 2 concedes at the target decision. The departure waits for
/// seat 0's open activation, which finishes ({T} paid, the ability on the
/// stack); then the concession lands, so no later rollback undoes it: seat
/// 2 stays out, its artifact is gone and seat 0 holds priority.
#[test]
fn another_seats_open_activation_never_undoes_a_concession() {
    let (mut w, _) = W::new(55);
    let zap = w.bf(ZAP, 2);
    w.steal(0, zap, 0);
    w.bf(BEAR, 1);
    let d = w.synced(zap, 0, 0);
    let i = w
        .index_where(&d, |c| class_of(c) == class::ACTIVATE)
        .expect("the ability is listed");
    let x = decision(w.apply(&d, i));
    assert_eq!(w.posing(&x), Some(FrameKind::Activate), "the target stage");
    assert_eq!(w.with(|cx| game::leave(cx, 1 << 2)), Ok(false), "it waits");
    let d = decision(w.apply(&x, 0));
    assert_eq!((d.kind, d.seat), (DecisionKind::Priority, 0), "activated");
    let from = w.log.n;
    w.concede(1 << 2);
    let o = w.step();
    assert_ne!(
        w.g.regions().header.seat_fields[4] & 1 << 2,
        0,
        "seat 2 stays out"
    );
    assert!(
        w.log_from(from)
            .iter()
            .any(|e| e.event_kind() == Some(K::SeatLeaves))
    );
    assert_eq!(w.zone(zap), zone::NONE, "seat 2's artifact stays gone");
    let d = decision(o);
    assert_eq!((d.kind, d.seat), (DecisionKind::Priority, 0));
    w.play_on(Outcome::Decision(d), 1 << 2, 200);
}

// ------------------------------------------------- item 2 (B-F30, 329-F1/F2)

/// Seat `s`'s permanent `n` times, each with one damage marked.
fn damaged(w: &mut W, s: u8, n: usize) {
    for _ in 0..n {
        let o = w.bf(PLAIN, s);
        w.em(Event::new(K::MarkDamage, 0).with_a(o.to_u32()).with_c(1));
    }
}

fn turn_no(w: &W) -> u32 {
    w.g.turn_plan.turn_no
}

/// CR 514.2 (B-F30, 329-F1): as many damaged permanents as the staged rows
/// hold (S/2), and one "until end of turn" effect. The damage rows fill the
/// cleanup batch, so the effect ends in the next one, never dropped. Before
/// the fix the stage exited when no `CeEnd` fitted, and the effect lasted.
#[test]
fn an_effect_ends_after_a_full_cleanup_batch() {
    let (mut w, d) = W::new(56);
    damaged(&mut w, d.seat, n4::S / 2);
    w.until_end_of_turn(0, d.seat);
    let armed = gx_alloc::check::arm();
    w.to(|w, _| turn_no(w) == 2);
    assert_eq!(armed.disarm(), 0);
    assert!(!w.ce_live(0), "514.2: it ended");
}

/// CR 514.2, 614.5, 616.1 (329-F2): the cleanup batch holds a `ClearDamage`
/// that an optional replacement keeps, and 40 "until end of turn" effects,
/// more than one batch's 32. The batch waits on the choice; once it is
/// made, only the effects left are proposed, never the damage again: the
/// choice is posed once, and every effect ends once.
#[test]
fn a_cleanup_choice_is_posed_once() {
    let (mut w, d) = W::new(57);
    let s = d.seat;
    w.bf(stub::MAY_KEEP_DAMAGE, s);
    damaged(&mut w, s, 1);
    for k in 0..40 {
        w.until_end_of_turn(k, s);
    }
    let from = w.log.n;
    let mut asked = 0;
    let armed = gx_alloc::check::arm();
    let mut o = w.step();
    while turn_no(&w) < 2 {
        let d = decision(o);
        let mut i = 0;
        if w.posing(&d) == Some(FrameKind::Replace) {
            asked += 1;
            let keep = |c: u32| class_of(c) == class::CHOOSE && arg_of(c) & u32::from(DECLINE) == 0;
            i = w.index_where(&d, keep).expect("the keep is listed");
        }
        o = w.apply(&d, i);
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(asked, 1, "the damage row is proposed once (614.5)");
    let ends = w
        .log_from(from)
        .iter()
        .filter(|e| e.event_kind() == Some(K::CeEnd))
        .count();
    assert_eq!(ends, 40, "every effect ends once");
    assert!((0..40).all(|k| !w.ce_live(k)));
}

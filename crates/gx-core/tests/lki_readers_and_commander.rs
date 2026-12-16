//! Regression tests for #1458 items 19-23 (CR 603.10a, 603.10c, 608.2g,
//! 608.2h, 726.2, 800.4a, 903.3). Every engine call runs with the allocation
//! guard armed.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, INSTANT};
use gx_core::act::{self, ActError};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::{Context, Exec, Regs, Routine, Work, damage};
use gx_core::legal::{arg_of, operand::OBJECT_BASE};
use gx_core::trigger::{self, inherent};
use gx_prog::filter::{Atom, Filter, MAX_WORDS, atom, cmp, prop};
use gx_prog::op::{Ctx as OpCtx, assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{On, Spell, Target, Timing, Trigger, seat, this};
use gx_state::event::emit::{
    NO_BODY, NO_LKI, RESOLVE_KIND, RESOLVE_OBJ, frame_bytes, frame_set, set_tail,
};
use gx_state::event::{EmitStore, Event, EventKind as K, SourceFlag, designation, emit};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{
    ObjRef, d01_store_identity_zones::Lki, d04_control_stack::FrameResolve, d08_triggers::Delayed,
    n4,
};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type GCx<'a, 'b> = Ctx<'a, 'b, NoJournal, (), St, StoreRng>;

const ZONE_BIT_BF: u8 = 1 << gx_core::exec::zone_code::BATTLEFIELD;
const ZONE_BIT_STACK: u8 = 1 << gx_core::exec::zone_code::STACK;

const CARD_HOUND: u16 = 50; // 2/2 creature
const CARD_TITAN: u16 = 51; // 5/7 mv 4 artifact creature
const CARD_WATCH_LEAVE: u16 = 52; // enchantment: batch leave -> count commanders
const CARD_SPARK: u16 = 54; // instant {0}: no-op spell
const CARD_SNARE: u16 = 55; // instant {0}: target creature -> no-op
const CARD_SNUFF_STACK: u16 = 56; // instant {0}: target stack object -> no-op
const CARD_SRC_LEAVE: u16 = 57; // 5/7 creature: when this leaves -> no-op trigger
const RT_NAMED_READ: u16 = 301;

const ONE_CREATURE: [Target; 1] = [Target::plain(ZONE_BIT_BF, CREATURE, false)];
const ONE_STACK_OBJ: [Target; 1] = [Target::plain(ZONE_BIT_STACK, 0, false)];
const DECK_PLAIN: [u16; 20] = [CARD_HOUND; 20];
const DECK_SNARE: [u16; 20] = [CARD_SNARE; 20];
const DECK_SNUFF: [u16; 20] = [CARD_SNUFF_STACK; 20];

fn asm<const N: usize>(src: &str) -> ([Op; N], usize) {
    let mut ops = [Op::ZERO; N];
    let n = assemble(src, &mut ops).expect("assemble");
    (ops, n)
}

struct Book {
    named: ([Op; 20], usize),
    watch: ([Op; 6], usize),
    noop: ([Op; 2], usize),
    consts: ([u32; MAX_WORDS], usize),
}

impl Book {
    fn new() -> Self {
        let (p, t, mv, ct, ow) = (
            prop::POWER,
            prop::TOUGHNESS,
            prop::MANA_VALUE,
            prop::CONTROLLER,
            prop::OWNER,
        );
        let src = format!(
            "LOAD r3, #3\nLOAD r4, #3\n\
             LOAD r5, #0\nGET r0, ctx.event_a, #{p}\nGAIN_LIFE r5, r0\n\
             LOAD r5, #1\nGET r1, ctx.event_a, #{t}\nGAIN_LIFE r5, r1\n\
             LOAD r5, #2\nGET r2, ctx.event_a, #{mv}\nGAIN_LIFE r5, r2\n\
             GET r3, ctx.event_a, #{ct}\nGAIN_LIFE r3, #10\n\
             GET r4, ctx.event_a, #{ow}\nGAIN_LIFE r4, #100\nRET",
        );
        let mut f = Filter::EVENT_GROUP;
        f.atoms[1] = Atom {
            kind: atom::COMMANDER,
            cmp: cmp::EQ,
            value: 1,
            clauses: 0xff,
        };
        f.atoms_n = 2;
        let mut c = [0u32; MAX_WORDS];
        let cn = f.with_reads().encode(&mut c);
        Self {
            named: asm(&src),
            watch: asm("COUNT r0, #0\nGAIN_LIFE ctx.controller, r0\nRET"),
            noop: asm("RET"),
            consts: (c, cn),
        }
    }

    fn trig_of(&self, rt: u16) -> Option<Trigger<'_>> {
        let (ops, consts) = (&self.noop.0[..self.noop.1], &[][..]);
        let (on, this, ops, consts, regs) = match rt {
            RT_NAMED_READ => (
                On::Unattached,
                this::ANY,
                &self.named.0[..self.named.1],
                consts,
                0,
            ),
            CARD_WATCH_LEAVE => (
                On::Leave,
                this::ANY | this::BATCH | this::GROUP,
                &self.watch.0[..self.watch.1],
                &self.consts.0[..self.consts.1],
                1,
            ),
            CARD_SRC_LEAVE => (On::Leave, this::SOURCE, ops, consts, 0),
            _ => return None,
        };
        Some(Trigger {
            on,
            seat: seat::ANY,
            this,
            filter: Filter::ANY,
            effect: Spell {
                ops,
                consts,
                routine: rt,
                regs,
                ..Spell::EMPTY
            },
        })
    }

    fn spell_of(&self, rt: u16) -> Option<Spell<'_>> {
        let targets: &[Target] = match rt {
            CARD_SPARK => &[],
            CARD_SNARE => &ONE_CREATURE,
            CARD_SNUFF_STACK => &ONE_STACK_OBJ,
            _ => return None,
        };
        Some(Spell {
            cost: [0; 8],
            targets,
            timing: Timing::Instant,
            ops: &self.noop.0[..self.noop.1],
            routine: rt,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let name = u32::from(card);
        let (types, p, t, mv) = match card {
            CARD_TITAN | CARD_SRC_LEAVE => (CREATURE | ARTIFACT, 5, 7, 4),
            CARD_WATCH_LEAVE => (ENCHANTMENT, 0, 0, 0),
            CARD_SPARK | CARD_SNARE | CARD_SNUFF_STACK => (INSTANT, 0, 0, 0),
            _ => (CREATURE, 2, 2, 2),
        };
        Face {
            types,
            power: p,
            toughness: t,
            mana_value: mv,
            name,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        (i == 0).then(|| self.trig_of(card)).flatten()
    }
    fn trigger_by_routine(&self, rt: u16) -> Option<Trigger<'_>> {
        self.trig_of(rt)
    }
    fn trigger_batch(&self, rt: u16) -> bool {
        rt == CARD_WATCH_LEAVE
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.spell_of(card)
    }
    fn spell_by_routine(&self, rt: u16) -> Option<Spell<'_>> {
        self.spell_of(rt)
    }
}

struct World<'a> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: &'a Book,
}

impl<'a> World<'a> {
    fn new(book: &'a Book, deck: &'a [u16]) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(11));
        let (mut d, mut x) = (Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
        let decks = [deck; 4];
        let (mut log, mut src) = ((), StoreRng);
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = GCx::new(&mut g, &mut d, &mut log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        game::start(&mut cx, &setup).expect("start");
        Self { g, d, x, book }
    }

    fn advance(&mut self, app: Option<(u32, u16)>) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, self.book, &mut *self.x);
        let out = match app {
            None => {
                step::<NoJournal, (), St, StoreRng>(&mut *self.g, &mut *self.d, &mut (), &mut env)
            }
            Some((tag, i)) => apply::<NoJournal, (), St, StoreRng>(
                &mut *self.g,
                &mut *self.d,
                &mut (),
                &mut env,
                tag,
                i,
            ),
        }
        .expect("control");
        match out {
            Outcome::Decision(d) => d,
            other => panic!("unexpected {other:?}"),
        }
    }

    fn drive(&mut self, mut stop: impl FnMut(&mut Self, &Decision) -> bool) -> Decision {
        let mut d = self.advance(None);
        for _ in 0..20_000 {
            if stop(self, &d) {
                return d;
            }
            d = self.advance(Some((d.tag, 0)));
        }
        panic!("drive limit reached");
    }

    fn main1(&mut self) -> (u8, u8) {
        self.drive(|w, d| d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == id::MAIN1);
        let s0 = self.g.turn_plan.active;
        (s0, (s0 + 1) % 4)
    }

    fn em(&mut self, ev: Event, payload: &[u16]) -> ObjRef {
        emit::<NoJournal, (), St>(&mut *self.g, &mut *self.d, &mut (), &ev, payload).expect("emit")
    }

    fn act_evs(&mut self, evs: &[Event]) -> Result<(), ActError> {
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut *self.g, &mut *self.d, &mut (), &mut pcx, evs, &[], &[])
            .map(|_| ())
    }

    fn free_slot(&self) -> usize {
        (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot")
    }

    fn obj_at(&self, slot: usize) -> ObjRef {
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }

    fn spawn(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = self.free_slot();
        let dest = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
        let ev = Event::zone_move(0, slot as u32, dest, Cause::Create)
            .with_b(u32::from(card) | (u32::from(owner) << 24));
        self.act_evs(&[ev]).expect("spawn");
        self.obj_at(slot)
    }

    fn designate_commander(&mut self, o: ObjRef) {
        let c = u32::from(designation::COMMANDER) | (1u32 << 8);
        self.em(
            Event::new(K::Designate, 0).with_a(o.to_u32()).with_c(c),
            &[],
        );
    }

    fn attach(&mut self, a: ObjRef, host: ObjRef) {
        let ev = Event::new(K::Attach, 0)
            .with_a(a.to_u32())
            .with_b(host.to_u32());
        self.act_evs(&[ev]).expect("attach");
    }

    fn destroy(&mut self, o: ObjRef) -> ObjRef {
        let owner = self.g.slots[usize::from(o.slot)].owner() as usize;
        let dest = pack_dest(zone::graveyard(owner), Pos::Top);
        self.act_evs(&[Event::zone_move(0, o.to_u32(), dest, Cause::Destroy)])
            .expect("destroy");
        self.obj_at(usize::from(o.slot))
    }

    fn delay_unattach(&mut self, src: ObjRef, named: ObjRef) {
        let rec = Delayed {
            source: src.to_u32(),
            named: named.to_u32(),
            routine: RT_NAMED_READ,
            named_lki: NO_LKI,
            expires: u16::MAX,
            kind: K::Unattach as u8,
            flags: 1,
            ..Delayed::ZERO
        };
        trigger::delay::<NoJournal, (), St>(&mut *self.g, &mut *self.d, &mut (), &rec, 0)
            .expect("delay");
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    fn top_stack_obj(&mut self) -> ObjRef {
        let si = {
            let r = self.g.regions();
            usize::from(zone::segment(r.order, r.zones, r.index, zone::stack(r.n))[0])
        };
        self.obj_at(si)
    }

    fn pending_count(&mut self) -> usize {
        let r = self.g.regions();
        (0..r.pending.len())
            .filter(|&i| !zone::bit(r.pending_free, i))
            .count()
    }

    fn push_resolve_frame(&mut self, obj: ObjRef, lki_n: usize) {
        let size = FrameResolve::SIZE + if lki_n > 0 { set_tail::SETS + Lki::SIZE * lki_n } else { 0 };
        let push = Event::new(K::FramePush, 0)
            .with_a(NO_BODY)
            .with_c(frame_bytes(RESOLVE_KIND, size, 0));
        self.em(push, &[]);
        let top = usize::from(self.g.control.top);
        let set = |at: usize, w: usize, v: u64| {
            Event::new(K::FrameSet, 0)
                .with_b(v as u32)
                .with_a((v >> 32) as u32)
                .with_c(frame_set(at as u16, w))
        };
        self.em(set(top + RESOLVE_OBJ, 4, u64::from(obj.to_u32())), &[]);
        if lki_n > 0 {
            self.em(
                set(top + FrameResolve::SIZE + set_tail::LKI_N, 1, lki_n as u64),
                &[],
            );
        }
    }

    fn push_spell_from_hand(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = self.free_slot();
        let dest = pack_dest(zone::hand(usize::from(owner)), Pos::Top);
        let in_hand = self.em(
            Event::zone_move(0, slot as u32, dest, Cause::Create)
                .with_b(u32::from(card) | (u32::from(owner) << 24)),
            &[],
        );
        self.em(
            Event::new(K::PushSpell, 0)
                .with_a(in_hand.to_u32())
                .with_seat(owner),
            &[],
        )
    }

    fn cast_and_open_tail(&mut self, d: Decision, target: ObjRef) {
        assert!(d.count > 1, "spell must be castable (d={d:?})");
        let t = self.advance(Some((d.tag, 1)));
        let pick = (0..t.count)
            .find(|&i| {
                let (mut log, mut src) = ((), StoreRng);
                let mut env = Env::new(&mut src, self.book, &mut *self.x);
                let mut cx = GCx::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
                let f = cx.frame(t.frame).expect("frame");
                let code = gx_core::legal::nth(&mut cx, f, t.kind, u32::from(i)).expect("cand");
                arg_of(code) == OBJECT_BASE + u32::from(target.slot)
            })
            .expect("target candidate");
        let _ = self.advance(Some((t.tag, pick)));
        let sp = self.top_stack_obj();
        self.push_resolve_frame(sp, 1);
    }

    fn tail_old(&mut self) -> u32 {
        let tail = self.g.regions().target_lki_tail().expect("tail");
        u32::from_le_bytes(self.g.frames[tail.at..tail.at + 4].try_into().expect("old"))
    }

    fn run_with_spell_above(&mut self, ab: ObjRef, ctx: Context, code: &str) -> Regs {
        let (ops, n) = asm::<16>(code);
        let routine = Routine {
            ops: &ops[..n],
            consts: &[],
        };
        let armed = gx_alloc::check::arm();
        self.push_resolve_frame(ab, 0);
        let spell_above = self.push_spell_from_hand(0, CARD_SPARK);
        assert_eq!(self.top_stack_obj(), spell_above);
        let (mut rng_env, mut rng) = (StoreRng, StoreRng);
        let mut env = Env::new(&mut rng_env, self.book, &mut *self.x);
        let mut exec = Exec::new(ctx, Work::from_env(&mut env));
        let _ = exec
            .run::<NoJournal, (), St, StoreRng>(
                &mut *self.g,
                &mut *self.d,
                &mut (),
                &mut rng,
                &routine,
                1024,
            )
            .expect("exec");
        assert_eq!(armed.disarm(), 0);
        exec.regs
    }
}

/// #1458 item 19 (CR 603.10a, 603.10c, 608.2h): delayed named trigger
/// (`pend_named`) reads departed subject's power, toughness, mana value,
/// controller, and owner from `top_subject_lki_row`.
#[test]
fn delayed_named_trigger_reads_departed_subject_power_controller_and_owner() {
    let book = Book::new();
    let mut w = World::new(&book, &DECK_PLAIN);
    let _ = w.main1();
    let (host, src) = (w.spawn(0, CARD_HOUND), w.spawn(0, CARD_HOUND));
    let slot = w.free_slot();
    let dest = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let named = w.em(
        Event::zone_move(0, slot as u32, dest, Cause::Create)
            .with_b(u32::from(CARD_TITAN) | (2u32 << 24)),
        &[],
    );
    w.g.slots[slot].set_controller(1); // 5/7, mv 4, own=2, ctl=1
    w.attach(named, host);
    w.delay_unattach(src, named);

    let armed = gx_alloc::check::arm();
    w.act_evs(&[Event::new(K::Unattach, 0).with_a(named.to_u32())])
        .expect("unattach");
    assert_eq!(w.pending_count(), 1);
    w.destroy(named);
    w.drive(|w, _| w.stack_len() == 0 && w.pending_count() == 0);
    assert_eq!(armed.disarm(), 0);

    assert_eq!(w.g.seats[0].life, 25, "GET #POWER from subject_lki");
    assert_eq!(
        w.g.seats[1].life, 37,
        "GET #TOUGHNESS (+7) & #CONTROLLER (+10)"
    );
    assert_eq!(
        w.g.seats[2].life, 124,
        "GET #MANA_VALUE (+4) & #OWNER (+100)"
    );
    assert_eq!(
        w.g.seats[3].life, 20,
        "controller/owner GET ops must not skip"
    );
}

/// #1458 item 20 (CR 608.2g, 608.2h): pushing a spell atop a resolving
/// triggered ability keeps all stack-top LKI readers anchored to the
/// innermost `FrameResolve.obj`.
#[test]
fn cast_during_resolution_preserves_resolving_ability_source_and_subject_lki() {
    let book = Book::new();
    let mut w = World::new(&book, &DECK_PLAIN);
    let _ = w.main1();
    let (host_src, host_subj) = (w.spawn(0, CARD_HOUND), w.spawn(0, CARD_HOUND));
    let (src, subj) = (w.spawn(1, CARD_TITAN), w.spawn(2, CARD_TITAN));
    w.attach(subj, host_subj);
    w.delay_unattach(src, subj);
    w.act_evs(&[Event::new(K::Unattach, 0).with_a(subj.to_u32())])
        .expect("unattach");
    w.destroy(subj);
    w.drive(|w, d| d.kind == DecisionKind::Priority && w.pending_count() == 0);
    let ab = w.top_stack_obj();
    w.attach(src, host_src);
    w.destroy(src);

    let (p, att, ow) = (prop::POWER, prop::ATTACHED, prop::OWNER);
    let code = format!(
        "GET r0, ctx.self, #{p}\nGET r1, ctx.self, #{att}\n\
         GET r2, ctx.event_a, #{p}\nGET r3, ctx.event_a, #{ow}\n\
         GET r4, ctx.event_a, #{att}\nRET",
    );
    let mut ctx = Context::seats(0, 0);
    ctx.slots[OpCtx::Source as usize] = src.to_u32();
    ctx.slots[OpCtx::EventA as usize] = subj.to_u32();
    let regs = w.run_with_spell_above(ab, ctx, &code);
    assert_eq!(regs.r[0], 5, "held_source_lki under cast-during-resolution");
    assert_eq!(
        regs.r[1],
        host_src.to_u32(),
        "held_lki_host top_source_lki_row"
    );
    assert_eq!(regs.r[2], 5, "held_lki subject_lki under spell");
    assert_eq!(regs.r[3], 2, "held_lki_owner subject_lki under spell");
    assert_eq!(regs.r[4], host_subj.to_u32(), "held_lki_host subject_lki");

    let mut w2 = World::new(&book, &DECK_PLAIN);
    let _ = w2.main1();
    let (host2, src2) = (w2.spawn(0, CARD_HOUND), w2.spawn(3, CARD_SRC_LEAVE));
    w2.attach(src2, host2);
    w2.destroy(src2);
    w2.drive(|w, d| d.kind == DecisionKind::Priority && w.pending_count() == 0);
    let ab2 = w2.top_stack_obj();

    let code2 =
        format!("GET r0, ctx.self, #{p}\nGET r1, ctx.self, #{ow}\nGET r2, ctx.self, #{att}\nRET");
    let mut ctx2 = Context::seats(3, 0);
    ctx2.slots[OpCtx::Source as usize] = src2.to_u32();
    let regs2 = w2.run_with_spell_above(ab2, ctx2, &code2);
    assert_eq!(regs2.r[0], 5, "held_source_lki source_lki row under spell");
    assert_eq!(
        regs2.r[1], 3,
        "held_lki_owner top_source_lki_row under spell"
    );
    assert_eq!(
        regs2.r[2],
        host2.to_u32(),
        "held_lki_host top_source_lki_row"
    );
}

/// #1458 item 21a (CR 903.3, 608.2h): library `Shuffle` swapping a commander's
/// slot with a non-commander's slot produces neither false negatives nor false
/// positives when evaluating `Filter::Commander` on departed LKI.
#[test]
fn commander_lki_survives_library_shuffle_without_false_negatives_or_positives() {
    let book = Book::new();
    let mut w = World::new(&book, &DECK_PLAIN);
    let (s0, s1) = w.main1();
    w.spawn(s0, CARD_WATCH_LEAVE);

    let cmdr = w.spawn(s1, CARD_HOUND);
    w.designate_commander(cmdr);
    let plain = w.spawn(s1, CARD_HOUND);
    let (cmdr_gy, plain_gy) = (w.destroy(cmdr), w.destroy(plain));
    assert_eq!(w.pending_count(), 2);

    let lib_z = zone::library(usize::from(s1));
    let dest = pack_dest(lib_z, Pos::Top);
    let cmdr_lib = w.em(
        Event::zone_move(0, cmdr_gy.to_u32(), dest, Cause::Effect),
        &[],
    );
    let plain_lib = w.em(
        Event::zone_move(0, plain_gy.to_u32(), dest, Cause::Effect),
        &[],
    );

    let perm: Vec<u16> = {
        let r = w.g.regions();
        let lib = zone::segment(r.order, r.zones, r.index, lib_z);
        let i_cmdr = lib.iter().position(|&s| s == cmdr_lib.slot).expect("cmdr");
        let i_plain = lib
            .iter()
            .position(|&s| s == plain_lib.slot)
            .expect("plain");
        let mut p: Vec<u16> = (0..lib.len() as u16).collect();
        p.swap(i_cmdr, i_plain);
        p
    };
    let armed = gx_alloc::check::arm();
    w.em(Event::shuffle(0, s1, 0, SourceFlag::Tape), &perm);
    assert_eq!(w.g.slots[usize::from(cmdr.slot)].cmdr & 3, 0);
    assert_ne!(w.g.slots[usize::from(plain.slot)].cmdr & 3, 0);

    let mut d = w.drive(|w, d| d.kind == DecisionKind::Priority && w.pending_count() == 0);
    assert_eq!(w.stack_len(), 2);
    while w.stack_len() > 1 {
        d = w.advance(Some((d.tag, 0)));
    }
    assert_eq!(w.g.seats[usize::from(s0)].life, 20, "no false positive");
    while w.stack_len() > 0 {
        d = w.advance(Some((d.tag, 0)));
    }
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(s0)].life, 21, "no false negative");
}

/// #1458 item 21b (CR 903.3, 608.2h, 800.4a): commander LKI survives owner
/// `SeatLeaves` and slot zeroing (`Cause::Cease`).
#[test]
fn commander_lki_survives_owner_seat_leaves() {
    let book = Book::new();
    let mut w = World::new(&book, &DECK_PLAIN);
    let (s0, s1) = w.main1();
    w.spawn(s0, CARD_WATCH_LEAVE);

    let cmdr = w.spawn(s1, CARD_HOUND);
    w.designate_commander(cmdr);
    let cmdr_gy = w.destroy(cmdr);
    assert_eq!(w.pending_count(), 1);

    let armed = gx_alloc::check::arm();
    w.em(Event::new(K::SeatLeaves, 0).with_b(1u32 << s1), &[]);
    let cease = Event::zone_move(
        0,
        cmdr_gy.to_u32(),
        pack_dest(zone::NONE, Pos::Top),
        Cause::Cease,
    );
    w.em(cease, &[]);
    assert_eq!(w.g.slots[usize::from(cmdr.slot)].cmdr & 3, 0);

    w.drive(|w, _| w.stack_len() == 0 && w.pending_count() == 0);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(s0)].life, 21, "survives SeatLeaves");
}

/// #1458 item 22 (CR 726.2, 608.2h): inherent Monarch combat-damage trigger
/// reads `held_lki`, finding a departed attacker in `TargetLki`.
#[test]
fn monarch_inherent_trigger_reads_target_lki_for_departed_attacker() {
    let book = Book::new();
    let mut w = World::new(&book, &DECK_SNARE);
    let (s0, s1) = (0u8, 1u8);
    let mon = Event::new(K::Designate, 0)
        .with_seat(s1)
        .with_c(u32::from(designation::MONARCH));
    w.em(mon, &[]);
    let atk = w.spawn(s0, CARD_HOUND);
    let d = w.drive(|_, d| d.kind == DecisionKind::Priority && d.count > 1);
    w.cast_and_open_tail(d, atk);

    let armed = gx_alloc::check::arm();
    let dest = pack_dest(zone::graveyard(usize::from(s0)), Pos::Top);
    let leave = Event::zone_move(0, atk.to_u32(), dest, Cause::Destroy);
    w.act_evs(&[damage(atk.to_u32(), u32::from(s1), 2, true), leave])
        .expect("combat damage + leave");
    assert_eq!(armed.disarm(), 0);

    let want = inherent::MONARCH_STEAL_BASE | u16::from(s0);
    let r = w.g.regions();
    let found = (0..r.pending.len()).any(|i| {
        !zone::bit(r.pending_free, i)
            && r.pending[i].controller == s1
            && r.pending[i].ability == want
    });
    assert!(found, "Monarch steal trigger must pend via TargetLki");
}

/// #1458 item 23 (CR 608.2h): `lki::watching` / `target_watching` ignores
/// non-move batches and captures both `ZoneMove` and `PopStack`-only target
/// departures.
#[test]
fn lki_watching_handles_non_move_popstack_and_zone_move_target_departures() {
    let book = Book::new();
    let mut w = World::new(&book, &DECK_SNARE);
    let (s0, s1) = (0u8, 1u8);
    let victim = w.spawn(s1, CARD_TITAN);
    let d = w.drive(|_, d| d.kind == DecisionKind::Priority && d.count > 1);
    w.cast_and_open_tail(d, victim);

    let armed = gx_alloc::check::arm();
    w.act_evs(&[Event::new(K::GainLife, 0).with_seat(s0).with_b(1)])
        .expect("gain life");
    assert_eq!(w.tail_old(), 0, "non-move batch must not capture TargetLki");
    w.destroy(victim);
    assert_eq!(w.tail_old(), victim.to_u32(), "ZoneMove captures TargetLki");
    assert_eq!(armed.disarm(), 0);

    let mut w2 = World::new(&book, &DECK_SNUFF);
    let (s0_b, _) = w2.main1();
    let leave_src = w2.spawn(s0_b, CARD_SRC_LEAVE);
    w2.destroy(leave_src);
    let d2 = w2.drive(|w, d| d.kind == DecisionKind::Priority && w.pending_count() == 0);
    let ab = w2.top_stack_obj();
    w2.cast_and_open_tail(d2, ab);

    let armed2 = gx_alloc::check::arm();
    let pop = Event::new(K::PopStack, 0)
        .with_a(ab.to_u32())
        .with_cause(Cause::Counter as u8);
    w2.act_evs(&[pop]).expect("pop stack");
    assert_eq!(
        w2.tail_old(),
        ab.to_u32(),
        "PopStack-only captures TargetLki"
    );
    assert_eq!(armed2.disarm(), 0);
}

//! Forward batch triggers whose event-group members leave their zone while the
//! trigger is pending or on the stack snapshot last-known information via
//! `EventKind::GroupLki` (CR 608.2h, 400.7, 400.7e; #1398 item 18).
//!
//! Every engine call runs with the allocation guard armed (`gx_alloc::check::arm`).

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::act::{self, ActError};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_log::replay::{Record, verify_into};
use gx_prog::filter::{Filter, MAX_WORDS, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_state::event::emit::{
    CREATE_TOKEN, GROUP_LKI_BIT, ability_group, lone_group_word, pflag,
};
use gx_state::event::{EmitStore, Event, open_mark, rollback};
use gx_state::journal::{Full, FullLog, Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type Rec = Record<St>;

/// The `Lki` row stack slot `si` holds in `cast_flags & LKI_MASK` (CR 113.7a,
/// 608.2h), if any.
fn ability_lki_row(w: &World<'_, NoJournal, ()>, si: usize) -> Option<usize> {
    use gx_state::event::push_ability::LKI_MASK;
    let flags = w.g.slots.get(si)?.cast_flags & LKI_MASK;
    flags.checked_sub(1).map(usize::from)
}

const FILL: u16 = 1;
const BEAR: u16 = 10; // 2/2
const BEAST: u16 = 11; // 4/4
const GLASS: u16 = 12; // 4/0 (dies to SBA 704.5f before TriggerPut)
const WATCH_ENTER_GAIN: u16 = 20; // batch On::Enter -> gain sum(power) of EventGroup
const WATCH_SELF_ENTER: u16 = 21; // 4/4 batch On::Enter -> gain self.power*100 + sum(power)
const WATCH_ENTER_EXILE: u16 = 22; // batch On::Enter -> EXILE each EventGroup member
const DECK: [u16; 30] = [FILL; 30];

const RT_ENTER_GAIN: u16 = 201;
const RT_SELF_ENTER: u16 = 202;
const RT_ENTER_EXILE: u16 = 203;

struct Book {
    enter_gain: [Instr; 8],
    self_enter: [Instr; 12],
    enter_exile: [Instr; 6],
    group_consts: [u32; MAX_WORDS],
    group_consts_len: usize,
}

impl Book {
    fn new() -> Self {
        let mut enter_gain = [Instr::ZERO; 8];
        assemble(
            "LOAD r1, #0\nFOR_EACH_OBJ r2, #0, #5\n\
             GET r3, r2, #1\nADD r1, r1, r3\nNEXT #1\n\
             GAIN_LIFE ctx.controller, r1\nRET",
            &mut enter_gain,
        )
        .expect("enter_gain ops");

        let mut self_enter = [Instr::ZERO; 12];
        assemble(
            "GET r4, ctx.self, #1\nLOAD r1, #0\nFOR_EACH_OBJ r2, #0, #6\n\
             GET r3, r2, #1\nADD r1, r1, r3\nNEXT #2\n\
             MUL r4, r4, #100\nADD r1, r1, r4\nGAIN_LIFE ctx.controller, r1\nRET",
            &mut self_enter,
        )
        .expect("self_enter ops");

        let mut enter_exile = [Instr::ZERO; 6];
        assemble(
            "FOR_EACH_OBJ r0, #0, #3\nEXILE r0\nNEXT #0\nRET",
            &mut enter_exile,
        )
        .expect("enter_exile ops");

        let mut group_consts = [0u32; MAX_WORDS];
        let group_consts_len = Filter::EVENT_GROUP.encode(&mut group_consts);
        Self {
            enter_gain,
            self_enter,
            enter_exile,
            group_consts,
            group_consts_len,
        }
    }

    fn consts(&self) -> &[u32] {
        &self.group_consts[..self.group_consts_len]
    }

    fn trig_of(&self, rt: u16) -> Option<Trigger<'_>> {
        let mut creature_filter = Filter::ANY;
        creature_filter.n = 1;
        creature_filter.clauses[0].mask = u128::from(CREATURE) << sig::TYPES;
        creature_filter.clauses[0].want = creature_filter.clauses[0].mask;
        let (on, filter, ops, regs) = match rt {
            RT_ENTER_GAIN => (
                On::Enter,
                creature_filter.with_reads(),
                self.enter_gain.as_slice(),
                4,
            ),
            RT_SELF_ENTER => (
                On::Enter,
                creature_filter.with_reads(),
                self.self_enter.as_slice(),
                5,
            ),
            RT_ENTER_EXILE => (
                On::Enter,
                creature_filter.with_reads(),
                self.enter_exile.as_slice(),
                1,
            ),
            _ => return None,
        };
        Some(Trigger {
            on,
            seat: seat::ANY,
            this: this::ANY | this::BATCH | this::GROUP,
            filter,
            effect: Spell {
                ops,
                consts: self.consts(),
                routine: rt,
                regs,
                ..Spell::EMPTY
            },
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power, toughness) = match card {
            BEAR => (CREATURE, 2, 2),
            BEAST => (CREATURE, 4, 4),
            GLASS => (CREATURE, 4, 0),
            WATCH_ENTER_GAIN | WATCH_ENTER_EXILE => (ENCHANTMENT, 0, 0),
            WATCH_SELF_ENTER => (CREATURE, 4, 4),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }

    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<Trigger<'_>> {
        if i != 0 {
            return None;
        }
        match card {
            WATCH_ENTER_GAIN => self.trig_of(RT_ENTER_GAIN),
            WATCH_SELF_ENTER => self.trig_of(RT_SELF_ENTER),
            WATCH_ENTER_EXILE => self.trig_of(RT_ENTER_EXILE),
            _ => None,
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        self.trig_of(routine)
    }

    fn trigger_batch(&self, routine: u16) -> bool {
        matches!(routine, RT_ENTER_GAIN | RT_SELF_ENTER | RT_ENTER_EXILE)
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
                life: 20,
                format: 0,
            },
        )
        .expect("start");
        Self {
            g,
            d,
            x,
            log,
            book,
            _j: core::marker::PhantomData,
        }
    }

    fn pending_count(&mut self) -> usize {
        let r = self.g.regions();
        (0..r.pending.len())
            .filter(|&i| !zone::bit(r.pending_free, i))
            .count()
    }

    fn first_pending(&mut self) -> (usize, Pending) {
        let r = self.g.regions();
        let idx = (0..r.pending.len())
            .find(|&i| !zone::bit(r.pending_free, i))
            .expect("pending row");
        (idx, r.pending[idx])
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    fn stack_top(&mut self) -> u16 {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n))[0]
    }

    fn apply_zero(&mut self, tag: u32) -> Decision {
        match apply::<J, L, St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
            tag,
            0,
        )
        .expect("apply")
        {
            Outcome::Decision(d) => d,
            other => panic!("unexpected outcome {other:?}"),
        }
    }

    fn main1(&mut self) -> (u8, u8) {
        let Outcome::Decision(mut d) = step::<J, L, St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step") else {
            panic!("expected decision");
        };
        for _ in 0..20_000 {
            if d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == id::MAIN1 {
                let s0 = self.g.turn_plan.active;
                return (s0, (s0 + 1) % 4);
            }
            d = self.apply_zero(d.tag);
        }
        panic!("drive limit reached");
    }

    fn act_evs(&mut self, evs: &[Event]) -> Result<(), ActError> {
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<J, L, St>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut pcx,
            evs,
            &[],
            &[],
        )
        .map(|_| ())
    }

    fn spawn(&mut self, owner: u8, card: u16, to_zone: u8, token: bool) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let b = u32::from(card) | (u32::from(owner) << 24);
        let mut ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(to_zone, Pos::Bottom),
            Cause::Create,
        )
        .with_b(b);
        if token {
            ev = ev.with_flags(CREATE_TOKEN);
        }
        self.act_evs(&[ev]).expect("spawn");
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }

    fn destroy(&mut self, o: ObjRef) {
        let owner = self.g.slots[usize::from(o.slot)].owner() as usize;
        let ev = Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(zone::graveyard(owner), Pos::Top),
            Cause::Destroy,
        );
        self.act_evs(&[ev]).expect("destroy");
    }

    fn put_pending_on_stack(&mut self) -> Decision {
        let Outcome::Decision(mut d) = step::<J, L, St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .expect("step") else {
            panic!("expected decision");
        };
        while self.pending_count() > 0 {
            d = self.apply_zero(d.tag);
        }
        d
    }

    fn drain_stack(&mut self, mut dec: Decision) -> Decision {
        for _ in 0..32 {
            dec = self.apply_zero(dec.tag);
            if self.stack_len() == 0 && self.pending_count() == 0 {
                return dec;
            }
        }
        panic!("stack did not drain");
    }

    fn pools_empty(&self) -> (bool, bool, bool) {
        let targets = (0..self.g.targets.len()).all(|i| zone::bit(&self.g.targets_free, i));
        let choices = (0..self.g.choices.len()).all(|i| zone::bit(&self.g.choices_free, i));
        let lki = (0..self.g.lki.len()).all(|i| zone::bit(&self.g.lki_free, i));
        (targets, choices, lki)
    }
}

/// CR 608.2h, 704.5f: a forward `On::Enter` batch trigger's member enters as a
/// 4/0 creature and dies to an SBA while the trigger is still pending; `GroupLki`
/// captures its pre-death LKI before `TriggerPut` so resolution reads power 4.
#[test]
fn pending_forward_group_member_reads_lki_after_sba_death() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<NoJournal, ()>::new(1, &book, ());
    let (s0, _) = w.main1();
    w.spawn(s0, WATCH_ENTER_GAIN, bf, false);
    let glass_gy = w.spawn(s0, GLASS, zone::graveyard(usize::from(s0)), false);

    let armed = gx_alloc::check::arm();
    let enter = Event::zone_move(
        0,
        glass_gy.to_u32(),
        pack_dest(bf, Pos::Bottom),
        Cause::Effect,
    );
    w.act_evs(&[enter]).expect("enter");
    assert_eq!(w.pending_count(), 1);
    let (_, prow) = w.first_pending();
    assert_ne!(prow.group_at, 0);
    assert_eq!(prow.flags & pflag::GROUP_LKI, 0);

    // Stepping runs SBAs (704.5f puts 4/0 GLASS into graveyard while trigger is
    // still pending) and then puts the trigger on the stack.
    let dec = w.put_pending_on_stack();
    assert_eq!(
        w.g.slots[usize::from(glass_gy.slot)].zone,
        zone::graveyard(usize::from(s0)),
        "GLASS died to SBA 704.5f"
    );
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.g.seats[usize::from(s0)].life,
        24,
        "CR 608.2h: departed pending EventGroup member must read LKI power 4"
    );
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// CR 608.2h: a forward `On::Enter` batch trigger on the stack has two live
/// members (4/4 and 2/2); destroying the 4/4 in response snapshots only that
/// member via `GroupLki` while the 2/2 stays live, so resolution reads 4 + 2 = 6.
#[test]
fn stack_forward_group_mixed_live_and_departed_members() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<NoJournal, ()>::new(2, &book, ());
    let (s0, _) = w.main1();
    w.spawn(s0, WATCH_ENTER_GAIN, bf, false);
    let a_gy = w.spawn(s0, BEAST, zone::graveyard(usize::from(s0)), false);
    let b_gy = w.spawn(s0, BEAR, zone::graveyard(usize::from(s0)), false);

    let armed = gx_alloc::check::arm();
    let evs = [
        Event::zone_move(0, a_gy.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect),
        Event::zone_move(0, b_gy.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect),
    ];
    w.act_evs(&evs).expect("batch enter");
    let dec = w.put_pending_on_stack();
    assert_eq!(w.stack_len(), 1);

    let a_bf = ObjRef {
        slot: a_gy.slot,
        incarnation: w.g.slots[usize::from(a_gy.slot)].incarnation,
    };
    w.destroy(a_bf);

    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.g.seats[usize::from(s0)].life,
        26,
        "CR 608.2h: mixed group must read departed BEAST LKI power 4 + live BEAR power 2"
    );
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// CR 608.2h, 113.7a: permanent `A` triggers on itself entering (`stack_source == A`
/// AND `EventGroup == [A]`); destroying `A` while the trigger is on the stack
/// gives the ability an `Lki` row of its own (`cast_flags & LKI_MASK`) while
/// `emit_group_snaps` sets `GROUP_LKI_BIT` in its `choice_at`, and
/// `PopStack` frees every row cleanly.
#[test]
fn same_batch_source_and_group_member_departure_sets_the_row_and_group_lki_bit() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<NoJournal, ()>::new(3, &book, ());
    let (s0, _) = w.main1();
    let self_gy = w.spawn(
        s0,
        WATCH_SELF_ENTER,
        zone::graveyard(usize::from(s0)),
        false,
    );

    let armed = gx_alloc::check::arm();
    let enter = Event::zone_move(
        0,
        self_gy.to_u32(),
        pack_dest(bf, Pos::Bottom),
        Cause::Effect,
    );
    w.act_evs(&[enter]).expect("self enter");
    let dec = w.put_pending_on_stack();
    assert_eq!(w.stack_len(), 1);

    let trig_slot = usize::from(w.stack_top());
    // A group of one takes no choice word: `choice_at` names its entry (#6576).
    assert!(lone_group_word(w.g.slots[trig_slot].choice_at).is_some());
    assert!(
        !ability_group(&w.g.slots, &w.g.choices, trig_slot)
            .unwrap()
            .1
    );

    let self_bf = ObjRef {
        slot: self_gy.slot,
        incarnation: w.g.slots[usize::from(self_gy.slot)].incarnation,
    };
    w.destroy(self_bf);

    let row = ability_lki_row(&w, trig_slot).expect("the ability holds the source's row");
    assert_eq!(w.g.lki[row].old, self_bf.to_u32());
    let word = lone_group_word(w.g.slots[trig_slot].choice_at).expect("still a lone object");
    assert_ne!(word & GROUP_LKI_BIT, 0, "GroupLki set GROUP_LKI_BIT");

    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    // self LKI power 4 * 100 + group LKI power 4 = 404 life gained.
    assert_eq!(w.g.seats[usize::from(s0)].life, 20 + 404);
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// A game saved by an older program holds the word of a lone event object in a choice run; with a
/// mark open it stays there. The loop check and the search see one position in both forms (#6576).
#[test]
fn a_lone_object_and_its_older_word_have_one_fingerprint() {
    use gx_core::control::loops;
    use gx_prog::spell::tally;
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<NoJournal, ()>::new(3, &book, ());
    let (s0, _) = w.main1();
    let card = w.spawn(
        s0,
        WATCH_SELF_ENTER,
        zone::graveyard(usize::from(s0)),
        false,
    );
    let to = pack_dest(bf, Pos::Bottom);
    let enter = Event::zone_move(0, card.to_u32(), to, Cause::Effect);
    w.act_evs(&[enter]).expect("self enter");
    let _ = w.put_pending_on_stack();
    let si = usize::from(w.stack_top());
    let word = lone_group_word(w.g.slots[si].choice_at).unwrap();
    let see = |g: &mut St| loops::fingerprint(g, &tally::Clamp::MASKED);
    let now = see(&mut w.g);
    w.g.choices[5] = word;
    zone::set_bit(&mut w.g.choices_free, 5, false);
    w.g.slots[si].choice_at = gx_state::event::stack_word::at(5, 1);
    assert_eq!(see(&mut w.g), now);
    w.g.choices[5] = word + 1;
    assert_ne!(see(&mut w.g), now, "another entry is another position");
}

/// Negative CR 400.7e guard: a forward `On::Enter` batch trigger whose body
/// executes `EXILE` on its `EventGroup` member must NOT track that member into
/// the graveyard after it was destroyed in response (`pack_group_lki` zeroes
/// `Lki.new_ref`).
#[test]
fn forward_group_lki_does_not_track_member_into_public_zone_cr_400_7e() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<NoJournal, ()>::new(4, &book, ());
    let (s0, _) = w.main1();
    w.spawn(s0, WATCH_ENTER_EXILE, bf, false);
    let beast_gy = w.spawn(s0, BEAST, zone::graveyard(usize::from(s0)), false);

    let armed = gx_alloc::check::arm();
    let enter = Event::zone_move(
        0,
        beast_gy.to_u32(),
        pack_dest(bf, Pos::Bottom),
        Cause::Effect,
    );
    w.act_evs(&[enter]).expect("enter");
    let dec = w.put_pending_on_stack();
    assert_eq!(w.stack_len(), 1);

    let beast_bf = ObjRef {
        slot: beast_gy.slot,
        incarnation: w.g.slots[usize::from(beast_gy.slot)].incarnation,
    };
    w.destroy(beast_bf);
    assert_eq!(
        w.g.slots[usize::from(beast_gy.slot)].zone,
        zone::graveyard(usize::from(s0))
    );

    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.g.slots[usize::from(beast_gy.slot)].zone,
        zone::graveyard(usize::from(s0)),
        "CR 400.7e: forward trigger GroupLki must NOT exile creature from graveyard"
    );
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// Undo rollback byte-equality and full-log replay parity (`verify_into`)
/// across pending `GroupLki` (SBA death) and stack `GroupLki` (mixed live +
/// departed and same-batch source + group departure).
#[test]
fn group_lki_undo_rollback_and_full_log_replay_are_byte_equal() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);

    // 1. Undo rollback across pending GroupLki + stack GroupLki.
    let mut w = World::<Undo, ()>::new(5, &book, ());
    let (s0, _) = w.main1();
    w.spawn(s0, WATCH_ENTER_GAIN, bf, false);
    let glass_gy = w.spawn(s0, GLASS, zone::graveyard(usize::from(s0)), false);
    let beast_gy = w.spawn(s0, BEAST, zone::graveyard(usize::from(s0)), false);
    let bear_gy = w.spawn(s0, BEAR, zone::graveyard(usize::from(s0)), false);

    let snap = *w.g;
    let armed = gx_alloc::check::arm();
    let mark = open_mark::<Undo, (), St>(&mut *w.g, &()).unwrap();
    w.act_evs(&[Event::zone_move(
        0,
        glass_gy.to_u32(),
        pack_dest(bf, Pos::Bottom),
        Cause::Effect,
    )])
    .unwrap();
    let dec = w.put_pending_on_stack();
    let _ = w.drain_stack(dec);
    assert_eq!(w.g.seats[usize::from(s0)].life, 24);

    w.act_evs(&[
        Event::zone_move(
            0,
            beast_gy.to_u32(),
            pack_dest(bf, Pos::Bottom),
            Cause::Effect,
        ),
        Event::zone_move(
            0,
            bear_gy.to_u32(),
            pack_dest(bf, Pos::Bottom),
            Cause::Effect,
        ),
    ])
    .unwrap();
    let dec = w.put_pending_on_stack();
    let beast_bf = ObjRef {
        slot: beast_gy.slot,
        incarnation: w.g.slots[usize::from(beast_gy.slot)].incarnation,
    };
    w.destroy(beast_bf);
    let _ = w.drain_stack(dec);
    assert_eq!(w.g.seats[usize::from(s0)].life, 30);

    let mut keeps = [Event::ZERO; 16];
    rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), mark, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(
        *w.g == snap,
        "undo rollback across GroupLki must be byte-equal"
    );

    // 2. Full-log replay parity across pending GroupLki, stack mixed GroupLki,
    //    and same-batch source + group member departure.
    let mut base = Box::new(St::EMPTY);
    base.set_rng(&Xoshiro256::from_seed(5));
    let mut w2 = World::<Full, Rec>::new(5, &book, Rec::new(*base));
    let (s0, _) = w2.main1();
    w2.spawn(s0, WATCH_ENTER_GAIN, bf, false);
    let glass_gy = w2.spawn(s0, GLASS, zone::graveyard(usize::from(s0)), false);
    let beast_gy = w2.spawn(s0, BEAST, zone::graveyard(usize::from(s0)), false);
    let bear_gy = w2.spawn(s0, BEAR, zone::graveyard(usize::from(s0)), false);
    let self_gy = w2.spawn(
        s0,
        WATCH_SELF_ENTER,
        zone::graveyard(usize::from(s0)),
        false,
    );

    // Pending GroupLki (SBA death before TriggerPut).
    w2.act_evs(&[Event::zone_move(
        0,
        glass_gy.to_u32(),
        pack_dest(bf, Pos::Bottom),
        Cause::Effect,
    )])
    .unwrap();
    let dec = w2.put_pending_on_stack();
    let _ = w2.drain_stack(dec);

    // Stack GroupLki (mixed live + departed).
    w2.act_evs(&[
        Event::zone_move(
            0,
            beast_gy.to_u32(),
            pack_dest(bf, Pos::Bottom),
            Cause::Effect,
        ),
        Event::zone_move(
            0,
            bear_gy.to_u32(),
            pack_dest(bf, Pos::Bottom),
            Cause::Effect,
        ),
    ])
    .unwrap();
    let dec = w2.put_pending_on_stack();
    let beast_bf = ObjRef {
        slot: beast_gy.slot,
        incarnation: w2.g.slots[usize::from(beast_gy.slot)].incarnation,
    };
    w2.destroy(beast_bf);
    let _ = w2.drain_stack(dec);

    // Stack GroupLki + same-batch source departure (16-word choices promotion).
    w2.act_evs(&[Event::zone_move(
        0,
        self_gy.to_u32(),
        pack_dest(bf, Pos::Bottom),
        Cause::Effect,
    )])
    .unwrap();
    let dec = w2.put_pending_on_stack();
    let self_bf = ObjRef {
        slot: self_gy.slot,
        incarnation: w2.g.slots[usize::from(self_gy.slot)].incarnation,
    };
    w2.destroy(self_bf);
    let _ = w2.drain_stack(dec);

    // 20 + 4 (GLASS) + 6 (BEAST+BEAR) + 4 (WATCH_ENTER_GAIN on WATCH_SELF_ENTER)
    // + 404 (WATCH_SELF_ENTER on itself) = 438.
    assert_eq!(w2.g.seats[usize::from(s0)].life, 438);
    assert_eq!(w2.pools_empty(), (true, true, true));

    let mut replayed = Box::new(St::EMPTY);
    let mut rd = Box::new(Dv::ZERO);
    verify_into(&w2.log, &*w2.g, &mut *replayed, &mut *rd)
        .expect("full replay across pending + stack GroupLki matches byte-for-byte");
}

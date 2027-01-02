//! Batch trigger event groups carried from the pending row to the `Resolve`
//! frame without touching `slot.toml` (CR 603.2c, 603.10a, 608.2c, 608.2h,
//! 400.7, 707.10; #597).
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
use gx_state::event::emit::{CREATE_TOKEN, ability_group, ability_group_word_offset, pflag, trig_put};
use gx_state::event::{
    EmitStore, Event, EventKind as K, emit, next_batch, open_mark, rollback, stack_word,
};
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

const FILL: u16 = 1;
const VOLE: u16 = 10; // 2/2 creature
const STAG: u16 = 11; // 3/3 creature
const WATCH_COUNT_SUM: u16 = 20; // enchantment: batch dies -> gain count*10 + sum(power)
const WATCH_SUM_WITH_SELF: u16 = 21; // 4/4 creature: batch dies -> gain self.power*100 + sum(power)
const WATCH_ENTERS: u16 = 22; // enchantment: batch enters -> +1/+1 counter on each entering
const WATCH_DAMAGE_SELF: u16 = 23; // enchantment: batch dies -> each dying member deals 2 to controller
const WATCH_ENTERS_ASK: u16 = 24; // enchantment: batch enters -> each entering member deals 2 to controller
const DECK: [u16; 30] = [FILL; 30];

const RT_COUNT_SUM: u16 = 101;
const RT_SUM_WITH_SELF: u16 = 102;
const RT_ENTERS: u16 = 103;
const RT_DAMAGE_SELF: u16 = 104;
const RT_ENTERS_ASK: u16 = 105;

struct Book {
    count_sum: [Instr; 12],
    sum_with_self: [Instr; 12],
    enters: [Instr; 6],
    damage_self: [Instr; 6],
    group_consts: [u32; MAX_WORDS],
    group_consts_len: usize,
}

impl Book {
    fn new() -> Self {
        let mut count_sum = [Instr::ZERO; 12];
        assemble(
            "COUNT r0, #0\nLOAD r1, #0\nFOR_EACH_OBJ r2, #0, #6\n\
             GET r3, r2, #1\nADD r1, r1, r3\nNEXT #2\n\
             MUL r0, r0, #10\nADD r1, r1, r0\nGAIN_LIFE ctx.controller, r1\nRET",
            &mut count_sum,
        )
        .expect("count_sum ops");

        let mut sum_with_self = [Instr::ZERO; 12];
        assemble(
            "GET r4, ctx.self, #1\nLOAD r1, #0\nFOR_EACH_OBJ r2, #0, #6\n\
             GET r3, r2, #1\nADD r1, r1, r3\nNEXT #2\n\
             MUL r4, r4, #100\nADD r1, r1, r4\nGAIN_LIFE ctx.controller, r1\nRET",
            &mut sum_with_self,
        )
        .expect("sum_with_self ops");

        let mut enters = [Instr::ZERO; 6];
        assemble(
            "FOR_EACH_OBJ r0, #0, #3\nADD_COUNTERS r0, #1, #1\nNEXT #0\nRET",
            &mut enters,
        )
        .expect("enters ops");

        let mut damage_self = [Instr::ZERO; 6];
        assemble(
            "FOR_EACH_OBJ r0, #0, #3\nDEAL_DAMAGE r0, ctx.controller, #2\nNEXT #0\nRET",
            &mut damage_self,
        )
        .expect("damage_self ops");

        let mut group_consts = [0u32; MAX_WORDS];
        let group_consts_len = Filter::EVENT_GROUP.encode(&mut group_consts);
        Self {
            count_sum,
            sum_with_self,
            enters,
            damage_self,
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
            RT_COUNT_SUM => (On::Die, Filter::ANY, self.count_sum.as_slice(), 4),
            RT_SUM_WITH_SELF => (On::Die, Filter::ANY, self.sum_with_self.as_slice(), 5),
            RT_ENTERS => (
                On::Enter,
                creature_filter.with_reads(),
                self.enters.as_slice(),
                1,
            ),
            RT_DAMAGE_SELF => (On::Die, Filter::ANY, self.damage_self.as_slice(), 1),
            RT_ENTERS_ASK => (
                On::Enter,
                creature_filter.with_reads(),
                self.damage_self.as_slice(),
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
            VOLE => (CREATURE, 2, 2),
            STAG => (CREATURE, 3, 3),
            WATCH_COUNT_SUM | WATCH_ENTERS | WATCH_ENTERS_ASK | WATCH_DAMAGE_SELF => (ENCHANTMENT, 0, 0),
            WATCH_SUM_WITH_SELF => (CREATURE, 4, 4),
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
            WATCH_COUNT_SUM => self.trig_of(RT_COUNT_SUM),
            WATCH_SUM_WITH_SELF => self.trig_of(RT_SUM_WITH_SELF),
            WATCH_ENTERS => self.trig_of(RT_ENTERS),
            WATCH_DAMAGE_SELF => self.trig_of(RT_DAMAGE_SELF),
            WATCH_ENTERS_ASK => self.trig_of(RT_ENTERS_ASK),
            _ => None,
        }
    }

    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        self.trig_of(routine)
    }

    fn trigger_batch(&self, routine: u16) -> bool {
        matches!(
            routine,
            RT_COUNT_SUM | RT_SUM_WITH_SELF | RT_ENTERS | RT_ENTERS_ASK | RT_DAMAGE_SELF
        )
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

    fn destroy_all(&mut self, objs: &[ObjRef]) -> Result<(), ActError> {
        let mut evs = [Event::ZERO; 96];
        for (i, &o) in objs.iter().enumerate() {
            let owner = self.g.slots[usize::from(o.slot)].owner() as usize;
            evs[i] = Event::zone_move(
                0,
                o.to_u32(),
                pack_dest(zone::graveyard(owner), Pos::Top),
                Cause::Destroy,
            );
        }
        self.act_evs(&evs[..objs.len()])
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

#[test]
fn a_wipe_trigger_reads_every_member_that_died_this_way() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<NoJournal, ()>::new(1, &book, ());
    let (s0, s1) = w.main1();
    w.spawn(s0, WATCH_COUNT_SUM, bf, false);
    let a = w.spawn(s1, VOLE, bf, false);
    let b = w.spawn(s1, STAG, bf, false);
    let c = w.spawn(s1, VOLE, bf, false);

    let armed = gx_alloc::check::arm();
    w.destroy_all(&[a, b, c]).expect("wipe");
    assert_eq!(w.pending_count(), 1);
    let (_, prow) = w.first_pending();
    assert_ne!(prow.group_at, 0);
    assert_ne!(prow.flags & pflag::GROUP_LKI, 0);

    let dec = w.put_pending_on_stack();
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    // 3 creatures died, total power = 2 + 3 + 2 = 7 -> 3*10 + 7 = 37 life gained.
    assert_eq!(w.g.seats[usize::from(s0)].life, 20 + 37);
    assert_eq!(w.pools_empty(), (true, true, true));
}

#[test]
fn members_are_read_as_they_last_existed() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<NoJournal, ()>::new(2, &book, ());
    let (s0, s1) = w.main1();
    w.spawn(s0, WATCH_COUNT_SUM, bf, false);
    let a = w.spawn(s1, VOLE, bf, false);
    let b = w.spawn(s1, STAG, bf, false);

    // Put two +1/+1 counters on STAG (3/3 -> 5/5) before the wipe.
    let pump = Event::new(K::AddCounters, 0)
        .with_a(b.to_u32())
        .with_c(1 | (2 << 8));
    w.act_evs(&[pump]).expect("add counters");

    let armed = gx_alloc::check::arm();
    w.destroy_all(&[a, b]).expect("wipe");
    let dec = w.put_pending_on_stack();
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    // 2 creatures died, total LKI power = 2 + 5 = 7 -> 2*10 + 7 = 27 life gained.
    assert_eq!(w.g.seats[usize::from(s0)].life, 20 + 27);
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// CR 603.10a, 608.2h, 702.15c: a departed event-group member dealing damage
/// during its batch trigger's resolution reads lifelink from its held LKI row.
#[test]
fn a_departed_member_deals_damage_with_its_last_known_lifelink() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<NoJournal, ()>::new(2, &book, ());
    let (s0, s1) = w.main1();
    w.spawn(s0, WATCH_DAMAGE_SELF, bf, false);
    let vole = w.spawn(s1, VOLE, bf, false);

    // Grant lifelink via a keyword counter (CR 122.1b) so only LKI retains it after dying.
    let bit = gx_view::chars::kw::LIFELINK.trailing_zeros();
    let kind = u32::from(gx_state::event::counter::KEYWORD_FROM) + bit;
    let grant = Event::new(K::AddCounters, 0)
        .with_a(vole.to_u32())
        .with_c(kind | (1 << 8));
    w.act_evs(&[grant]).expect("add lifelink counter");

    let armed = gx_alloc::check::arm();
    w.destroy_all(&[vole]).expect("destroy vole");
    let dec = w.put_pending_on_stack();
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.seats[usize::from(s0)].life, 18);
    assert_eq!(w.g.seats[usize::from(s1)].life, 22);
    assert_eq!(w.pools_empty(), (true, true, true));
}

#[test]
fn a_token_in_the_group_is_still_read_after_it_ceases_and_its_slot_is_reused() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<NoJournal, ()>::new(3, &book, ());
    let (s0, s1) = w.main1();
    w.spawn(s0, WATCH_COUNT_SUM, bf, false);
    let tok1 = w.spawn(s1, STAG, bf, true);
    let tok2 = w.spawn(s1, STAG, bf, true);
    let vole = w.spawn(s1, VOLE, bf, false);

    let armed = gx_alloc::check::arm();
    w.destroy_all(&[tok1, tok2, vole])
        .expect("wipe with tokens");

    // SBAs cease both tokens; TriggerPut reuses tok1's slot, leaving tok2's free.
    let dec = w.put_pending_on_stack();
    assert_eq!(w.g.slots[usize::from(tok1.slot)].zone, zone::stack(n4::N));
    assert_ne!(
        w.g.slots[usize::from(tok1.slot)].incarnation,
        tok1.incarnation
    );
    assert!(zone::bit(&w.g.free, usize::from(tok2.slot)));

    // Reuse tok2's freed slot with a brand-new 2/2 token while trigger is on stack.
    let reused = w.spawn(s1, VOLE, bf, true);
    assert_eq!(reused.slot, tok2.slot);
    assert_ne!(reused.incarnation, tok2.incarnation);

    // Trigger resolves and still reads both departed 3/3 tokens' LKI.
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    // 3 creatures died, total LKI power = 3 + 3 + 2 = 8 -> 3*10 + 8 = 38 life gained.
    assert_eq!(w.g.seats[usize::from(s0)].life, 20 + 38);
    assert_eq!(w.pools_empty(), (true, true, true));
}

#[test]
fn run_and_lki_holds_are_freed_on_resolve_and_on_drop() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<NoJournal, ()>::new(4, &book, ());
    let (s0, s1) = w.main1();
    w.spawn(s0, WATCH_COUNT_SUM, bf, false);
    let a = w.spawn(s1, VOLE, bf, false);
    let b = w.spawn(s1, STAG, bf, false);

    let armed = gx_alloc::check::arm();
    w.destroy_all(&[a, b]).expect("wipe");
    assert_eq!(w.pools_empty(), (false, true, false));
    let (pidx, _) = w.first_pending();

    let batch = next_batch(&mut *w.g).unwrap();
    let drop_ev = Event::new(K::TriggerPut, batch)
        .with_cause(1) // put::DROP
        .with_a(pidx as u32);
    emit::<NoJournal, (), St>(&mut *w.g, &mut *w.d, &mut (), &drop_ev, &[]).expect("drop pending");
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.pending_count(), 0);
    assert_eq!(w.pools_empty(), (true, true, true));
}

#[test]
fn copy_stack_clones_group_run_and_lki_holds() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<NoJournal, ()>::new(5, &book, ());
    let (s0, s1) = w.main1();
    w.spawn(s0, WATCH_COUNT_SUM, bf, false);
    let a = w.spawn(s1, VOLE, bf, false);
    let b = w.spawn(s1, STAG, bf, false);

    let armed = gx_alloc::check::arm();
    w.destroy_all(&[a, b]).expect("wipe");
    let dec = w.put_pending_on_stack();

    let orig_slot = w.stack_top();
    let orig = ObjRef {
        slot: orig_slot,
        incarnation: w.g.slots[usize::from(orig_slot)].incarnation,
    };
    let copy_slot = (0..w.g.slots.len())
        .find(|&i| zone::bit(&w.g.free, i))
        .expect("free slot");
    let batch = next_batch(&mut *w.g).unwrap();
    let copy_ev = Event::new(K::CopyStack, batch)
        .with_a(copy_slot as u32)
        .with_b(orig.to_u32())
        .with_seat(s0);
    emit::<NoJournal, (), St>(&mut *w.g, &mut *w.d, &mut (), &copy_ev, &[]).expect("copy stack");

    let (at1, lki1) = ability_group(&w.g.slots, &w.g.choices, usize::from(orig_slot)).unwrap();
    let (at2, lki2) = ability_group(&w.g.slots, &w.g.choices, copy_slot).unwrap();
    assert_ne!(at1, at2);
    assert!(lki1 && lki2);

    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    // Both original and copy resolved: 2 * (2*10 + 5) = 50 life gained.
    assert_eq!(w.g.seats[usize::from(s0)].life, 20 + 50);
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// CR 113.7a, 608.2h: the source leaving while a grouped trigger is on the
/// stack gives the ability an `Lki` row and leaves its one-word group run
/// alone (the row, not a run of `choices`, holds the source image).
#[test]
fn source_leaving_while_grouped_trigger_is_on_stack_keeps_its_one_word_run() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<NoJournal, ()>::new(6, &book, ());
    let (s0, s1) = w.main1();
    let watch = w.spawn(s0, WATCH_SUM_WITH_SELF, bf, false);
    let a = w.spawn(s1, VOLE, bf, false);
    let b = w.spawn(s1, STAG, bf, false);

    let armed = gx_alloc::check::arm();
    w.destroy_all(&[a, b]).expect("wipe non-watcher");
    let dec = w.put_pending_on_stack();

    let trig_slot = w.stack_top();
    assert_eq!(
        ability_group_word_offset(&w.g.slots, &w.g.choices, usize::from(trig_slot)),
        Some(0)
    );
    assert_eq!(
        stack_word::run(w.g.slots[usize::from(trig_slot)].choice_at)
            .unwrap()
            .1,
        1
    );

    // Exiling the source while on the stack gives the ability its source's
    // `Lki` row; the one-word group run is untouched.
    let exile_watch = Event::zone_move(
        0,
        watch.to_u32(),
        pack_dest(zone::exile(n4::N), Pos::Top),
        Cause::Exile,
    );
    w.act_evs(&[exile_watch]).expect("exile watcher");

    assert_eq!(
        ability_group_word_offset(&w.g.slots, &w.g.choices, usize::from(trig_slot)),
        Some(0)
    );
    assert_eq!(
        stack_word::run(w.g.slots[usize::from(trig_slot)].choice_at)
            .unwrap()
            .1,
        1
    );
    let flags =
        w.g.slots[usize::from(trig_slot)].cast_flags & gx_state::event::push_ability::LKI_MASK;
    let row = flags.checked_sub(1).expect("the ability holds a row");
    assert_eq!(w.g.lki[usize::from(row)].old, watch.to_u32());

    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    // Watcher LKI power = 4 -> 4*100 = 400; group power = 2 + 3 = 5 -> 405 life gained.
    assert_eq!(w.g.seats[usize::from(s0)].life, 20 + 405);
    assert_eq!(w.pools_empty(), (true, true, true));
}

#[test]
fn a_live_batch_trigger_acts_on_entering_members() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<NoJournal, ()>::new(7, &book, ());
    let (s0, _) = w.main1();
    let stay = w.spawn(s0, VOLE, bf, false);
    w.spawn(s0, WATCH_ENTERS, bf, false);
    let a_gy = w.spawn(s0, VOLE, zone::graveyard(usize::from(s0)), false);
    let b_gy = w.spawn(s0, STAG, zone::graveyard(usize::from(s0)), false);

    let armed = gx_alloc::check::arm();
    let evs = [
        Event::zone_move(0, a_gy.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect),
        Event::zone_move(0, b_gy.to_u32(), pack_dest(bf, Pos::Bottom), Cause::Effect),
    ];
    w.act_evs(&evs).expect("batch enter");

    assert_eq!(w.pending_count(), 1);
    let (_, prow) = w.first_pending();
    assert_ne!(prow.group_at, 0);
    assert_eq!(prow.flags & pflag::GROUP_LKI, 0);
    assert!(w.pools_empty().2);

    let dec = w.put_pending_on_stack();
    let _ = w.drain_stack(dec);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(w.g.slots[usize::from(a_gy.slot)].counters_0, 1 | (1 << 8));
    assert_eq!(w.g.slots[usize::from(b_gy.slot)].counters_0, 1 | (1 << 8));
    assert_eq!(w.g.slots[usize::from(stay.slot)].counters_0, 0);
    assert_eq!(w.pools_empty(), (true, true, true));
}

/// Three triggers that ask what their creatures were wait for the same ones, which leave at once (CR 603.2c, 608.2h): each creature
/// is known once for them all, more than the 64 captured before the batch too, each trigger keeps every
/// one of them, and undo gives back every byte. 81 that entered this turn are more than the pool of extra
/// facts holds: a counted stall that writes nothing.
#[test]
fn members_that_leave_at_once_count_once_for_all_triggers() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    for (n, on_stack) in [(64, true), (64, false), (65, true), (80, false), (81, true)] {
        let mut w = World::<Undo, ()>::new(9, &book, ());
        let (s0, _) = w.main1();
        for _ in 0..3 {
            w.spawn(s0, WATCH_ENTERS_ASK, bf, false);
        }
        let yard = zone::graveyard(usize::from(s0));
        let cards: Vec<ObjRef> = (0..n).map(|_| w.spawn(s0, VOLE, yard, false)).collect();
        let to = pack_dest(bf, Pos::Bottom);
        let enter = |o: &ObjRef| Event::zone_move(0, o.to_u32(), to, Cause::Effect);
        w.act_evs(&cards.iter().map(enter).collect::<Vec<_>>())
            .expect("they enter");
        assert_eq!(w.pending_count(), 3);
        if on_stack {
            w.put_pending_on_stack();
        }
        let now = |c: &ObjRef| ObjRef {
            slot: c.slot,
            incarnation: w.g.slots[usize::from(c.slot)].incarnation,
        };
        let there: Vec<ObjRef> = cards.iter().map(now).collect();
        let snap = *w.g;
        let mark = open_mark::<Undo, (), St>(&mut *w.g, &()).unwrap();
        let left = w.destroy_all(&there);
        assert_eq!(left.is_ok(), n <= 80, "{n}: {left:?}");
        if left.is_ok() {
            // The three runs name records now, the same ones: no live creature, `n` in all.
            let used = |i: &usize| !zone::bit(&w.g.targets_free, *i);
            let runs = (0..w.g.targets.len()).filter(used).map(|i| w.g.targets[i]);
            let mut rows: Vec<u16> = runs
                .map(|t| (t.incarnation == 0).then_some(t.slot).unwrap())
                .collect();
            assert_eq!(rows.len(), 3 * n);
            rows.sort_unstable();
            rows.dedup();
            assert_eq!(rows.len(), n);
        }
        let mut keeps = [Event::ZERO; 16];
        rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), mark, &mut keeps, &[]).unwrap();
        assert!(
            *w.g == snap,
            "undo, {n} creatures, on the stack: {on_stack}"
        );
    }
}

/// A group of 32 and larger ones (CR 603.2c, 608.2c): every member is there, and its last
/// known information, and the pools are empty again afterwards.
#[test]
fn a_group_of_32_or_more_is_whole_and_allocates_nothing() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    for n in [32, 33, 47, 48, 80] {
        let mut w = World::<NoJournal, ()>::new(8, &book, ());
        let (s0, s1) = w.main1();
        w.spawn(s0, WATCH_COUNT_SUM, bf, false);
        let mut victims = [ObjRef::NONE; 80];
        for v in victims.iter_mut().take(n) {
            *v = w.spawn(s1, VOLE, bf, false);
        }

        let armed = gx_alloc::check::arm();
        w.destroy_all(&victims[..n]).expect("a wipe");
        assert_eq!(w.pending_count(), 1);
        let dec = w.put_pending_on_stack();
        let _ = w.drain_stack(dec);
        assert_eq!(armed.disarm(), 0);
        // n members (each 2/2): 10 for each and its power.
        let gained = 12 * i32::try_from(n).unwrap();
        assert_eq!(w.g.seats[usize::from(s0)].life, 20 + gained, "{n} members");
        assert_eq!(w.pools_empty(), (true, true, true));
    }
}

/// Two watchers of one wipe of 40: each has a run of its own, a copy of one takes a third
/// (CR 707.10), and undo and a full replay give back every byte.
#[test]
fn groups_of_40_are_copied_undone_and_replayed() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut w = World::<Undo, ()>::new(11, &book, ());
    let (s0, s1) = w.main1();
    w.spawn(s0, WATCH_COUNT_SUM, bf, false);
    w.spawn(s0, WATCH_COUNT_SUM, bf, false);
    let victims: Vec<ObjRef> = (0..40).map(|_| w.spawn(s1, VOLE, bf, false)).collect();
    let snap = *w.g;
    let mark = open_mark::<Undo, (), St>(&mut *w.g, &()).unwrap();
    w.destroy_all(&victims).expect("wipe under undo");
    assert_eq!(w.pending_count(), 2);
    let mut keeps = [Event::ZERO; 16];
    rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), mark, &mut keeps, &[]).unwrap();
    assert!(*w.g == snap, "undo of two groups of 40");

    let mut base = Box::new(St::EMPTY);
    base.set_rng(&Xoshiro256::from_seed(12));
    let mut w = World::<Full, Rec>::new(12, &book, Rec::new(*base));
    let (s0, s1) = w.main1();
    w.spawn(s0, WATCH_COUNT_SUM, bf, false);
    let victims: Vec<ObjRef> = (0..40).map(|_| w.spawn(s1, VOLE, bf, false)).collect();
    w.destroy_all(&victims).expect("wipe under full");
    let dec = w.put_pending_on_stack();
    let top = w.stack_top();
    let orig = ObjRef {
        slot: top,
        incarnation: w.g.slots[usize::from(top)].incarnation,
    };
    let to = (0..w.g.slots.len()).find(|&i| zone::bit(&w.g.free, i));
    let batch = next_batch(&mut *w.g).unwrap();
    let copy = Event::new(K::CopyStack, batch)
        .with_a(to.expect("free slot") as u32)
        .with_b(orig.to_u32())
        .with_seat(s0);
    emit::<Full, Rec, St>(&mut *w.g, &mut *w.d, &mut w.log, &copy, &[]).expect("copy stack");
    let run = |si: usize| {
        let (at, _) = ability_group(&w.g.slots, &w.g.choices, si).unwrap();
        stack_word::run(at).unwrap()
    };
    let (a, b) = (run(usize::from(top)), run(to.unwrap()));
    assert_eq!((a.1, b.1), (40, 40));
    assert!(
        a.0 + 40 <= b.0 || b.0 + 40 <= a.0,
        "each has its own entries"
    );
    let _ = w.drain_stack(dec);
    assert_eq!(w.g.seats[usize::from(s0)].life, 20 + 2 * 480);
    assert_eq!(w.pools_empty(), (true, true, true));
    let mut replayed = Box::new(St::EMPTY);
    let mut rd = Box::new(Dv::ZERO);
    verify_into(&w.log, &*w.g, &mut *replayed, &mut *rd).expect("replay of a group of 40");
}

#[test]
fn grouped_trigger_rollback_and_full_replay_are_byte_equal() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);

    // 1. Undo rollback byte-equality across TriggerPend(GROUP|GROUP_LKI) -> TriggerPut -> Resolve -> PopStack.
    let mut w = World::<Undo, ()>::new(9, &book, ());
    let (s0, s1) = w.main1();
    w.spawn(s0, WATCH_COUNT_SUM, bf, false);
    let a = w.spawn(s1, VOLE, bf, false);
    let b = w.spawn(s1, STAG, bf, false);
    let c = w.spawn(s1, VOLE, bf, false);

    let snap = *w.g;
    let armed = gx_alloc::check::arm();
    let mark = open_mark::<Undo, (), St>(&mut *w.g, &()).unwrap();
    w.destroy_all(&[a, b, c]).expect("wipe under undo");
    let dec = w.put_pending_on_stack();
    let _ = w.drain_stack(dec);
    assert_eq!(w.g.seats[usize::from(s0)].life, 20 + 37);

    let mut keeps = [Event::ZERO; 16];
    rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), mark, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*w.g == snap, "undo rollback must be byte-equal");

    // 2. Full log replay byte-equality across the exact same lifecycle.
    let mut base = Box::new(St::EMPTY);
    base.set_rng(&Xoshiro256::from_seed(9));
    let mut w2 = World::<Full, Rec>::new(9, &book, Rec::new(*base));
    let (s0, s1) = w2.main1();
    w2.spawn(s0, WATCH_COUNT_SUM, bf, false);
    let a = w2.spawn(s1, VOLE, bf, false);
    let b = w2.spawn(s1, STAG, bf, false);
    let c = w2.spawn(s1, VOLE, bf, false);
    w2.destroy_all(&[a, b, c]).expect("wipe under full");
    let dec = w2.put_pending_on_stack();
    let _ = w2.drain_stack(dec);
    assert_eq!(w2.g.seats[usize::from(s0)].life, 20 + 37);

    let mut replayed = Box::new(St::EMPTY);
    let mut rd = Box::new(Dv::ZERO);
    verify_into(&w2.log, &*w2.g, &mut *replayed, &mut *rd)
        .expect("full replay matches live store byte-for-byte");
}

/// CR 603.2c, 701.17a: the cards of a later batch of one event are added to the amount of the trigger that
/// waits, which stays where it is. Undo and the replay of the log restore each byte.
#[test]
fn more_of_an_event_is_added_to_a_waiting_trigger_undone_and_replayed() {
    let book = Book::new();
    let bf = zone::battlefield(n4::N);
    let mut base = Box::new(St::EMPTY);
    base.set_rng(&Xoshiro256::from_seed(9));
    let mut w = World::<Full, Rec>::new(9, &book, Rec::new(*base));
    let (s0, s1) = w.main1();
    w.spawn(s0, WATCH_COUNT_SUM, bf, false);
    let a = w.spawn(s1, VOLE, bf, false);
    w.destroy_all(&[a]).expect("a creature dies");
    let (row, before) = w.first_pending();
    let more = Event::new(K::TriggerPut, before.batch)
        .with_cause(trig_put::MORE)
        .with_b(81)
        .with_c(row as u32);

    let snap = *w.g;
    let mark = open_mark::<Full, Rec, St>(&mut *w.g, &w.log).unwrap();
    emit::<Full, Rec, St>(&mut *w.g, &mut *w.d, &mut w.log, &more, &[]).expect("more");
    let (at, after) = w.first_pending();
    assert_eq!((at, w.pending_count()), (row, 1), "the trigger waits on");
    assert_eq!(after.amount, before.amount + 81);
    let mut keeps = [Event::ZERO; 16];
    rollback::<Full, Rec, St>(&mut *w.g, &mut *w.d, &mut w.log, mark, &mut keeps, &[]).unwrap();
    assert!(*w.g == snap, "undo of the cards added");

    emit::<Full, Rec, St>(&mut *w.g, &mut *w.d, &mut w.log, &more, &[]).expect("more again");
    assert_eq!(w.first_pending().1.amount, before.amount + 81);
    let dec = w.put_pending_on_stack();
    let _ = w.drain_stack(dec);
    let mut replayed = Box::new(St::EMPTY);
    let mut rd = Box::new(Dv::ZERO);
    verify_into(&w.log, &*w.g, &mut *replayed, &mut *rd).expect("replay of the cards added");
}

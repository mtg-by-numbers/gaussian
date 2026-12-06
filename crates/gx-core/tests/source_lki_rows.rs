//! A departed source's last-known information is one shared `Lki` row per
//! departure (CR 113.7a, 602.2a, 608.2h, 400.7): a stack ability whose source
//! leaves its zone takes a reference on the source's row in
//! `cast_flags & LKI_MASK`, so eleven abilities of eleven departures read their
//! own source and four abilities of one departure share one row. The
//! `choices` pool never holds a source image, so activation does not exhaust
//! it.
//!
//! Every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types;
use gx_core::act::{self, ActError};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{self, Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_prog::filter::prop;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell};
use gx_state::event::{Event, EventKind as K, stack_word};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

/// Invented stand-in cards (no card-type words in names).
const CARD_FLINGER: u16 = 1;
const CARD_FILLER: u16 = 2;

const RT_READ_POWER: u16 = 11;

const DECK: [u16; 10] = [CARD_FILLER; 10];

/// The source's activation pays nothing and does nothing by itself; its
/// routine reads the source's own power, so a departed source reads its
/// last-known power.
struct Book {
    ops: [Op; 4],
}

impl Book {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 4];
        let text = format!(
            "GET r0, ctx.self, #{}\nGAIN_LIFE ctx.controller, r0\nRET",
            prop::POWER
        );
        assemble(&text, &mut ops).expect("read-power ops");
        Self { ops }
    }

    fn ab(&self) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            costs: &[],
            identity: 0,
            zone: 0,
            effect: Spell {
                ops: &self.ops,
                routine: RT_READ_POWER,
                regs: 1,
                ..Spell::EMPTY
            },
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            CARD_FLINGER => Face {
                types: types::CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            },
            _ => Face {
                types: types::CREATURE,
                power: 1,
                toughness: 1,
                name: u32::from(card),
                ..Face::default()
            },
        }
    }

    fn statics(&self, _: u16, _: u8) -> &[gx_view::ce::part::Static] {
        &[]
    }

    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == CARD_FLINGER && i == 0).then(|| self.ab())
    }

    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        (routine == RT_READ_POWER).then(|| self.ab())
    }
}

struct World<'a> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: &'a Book,
}

impl<'a> World<'a> {
    fn new(seed: u64, book: &'a Book) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .expect("start");
        Self { g, d, x, book }
    }

    fn apply_zero(&mut self, tag: u32) -> Decision {
        match apply::<NoJournal, (), St, StoreRng>(
            &mut *self.g,
            &mut *self.d,
            &mut (),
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

    fn drive_to(&mut self, cursor: u8) -> (u8, u8) {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, self.book, &mut *self.x);
        let Outcome::Decision(mut d) =
            step::<NoJournal, (), St, StoreRng>(&mut *self.g, &mut *self.d, &mut (), &mut env)
                .expect("step")
        else {
            panic!("expected decision");
        };
        for _ in 0..20_000 {
            if d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == cursor {
                let s0 = self.g.turn_plan.active;
                return (s0, (s0 + 1) % 4);
            }
            d = self.apply_zero(d.tag);
        }
        panic!("drive limit reached");
    }

    fn act_evs(&mut self, evs: &[Event]) -> Result<(), ActError> {
        let mut pcx = PullCx::new(self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut *self.g, &mut *self.d, &mut (), &mut pcx, evs, &[], &[])
            .map(|_| ())
    }

    fn spawn_bf(&mut self, owner: u8, card: u16) -> ObjRef {
        let bf = zone::battlefield(n4::N);
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let ev = Event::zone_move(0, slot as u32, pack_dest(bf, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | (u32::from(owner) << 24));
        self.act_evs(&[ev]).expect("spawn");
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }

    fn stack_len(&self) -> usize {
        zone::segment(
            &self.g.order,
            &self.g.zones,
            &n4::ZONE_HEADER_IDX,
            zone::stack(n4::N),
        )
        .len()
    }

    /// Activates `src`'s ability 0 at the next priority of the main phase it
    /// is offered, answering anything else with action 0.
    fn activate(&mut self, src: ObjRef) -> Decision {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, self.book, &mut *self.x);
        let Outcome::Decision(mut d) =
            step::<NoJournal, (), St, StoreRng>(&mut *self.g, &mut *self.d, &mut (), &mut env)
                .expect("step")
        else {
            panic!("expected decision");
        };
        for _ in 0..20_000 {
            if d.kind == DecisionKind::Priority && self.g.turn_plan.cursor == id::MAIN1 {
                let want = code(class::ACTIVATE, control::activate::operand(src.slot, 0));
                if let Some(idx) = env.legal[..usize::from(d.count)]
                    .iter()
                    .position(|&c| c == want)
                {
                    return match apply::<NoJournal, (), St, StoreRng>(
                        &mut *self.g,
                        &mut *self.d,
                        &mut (),
                        &mut env,
                        d.tag,
                        idx as u16,
                    )
                    .expect("apply activate")
                    {
                        Outcome::Decision(next) => next,
                        other => panic!("unexpected outcome {other:?}"),
                    };
                }
            }
            let Outcome::Decision(next) = apply::<NoJournal, (), St, StoreRng>(
                &mut *self.g,
                &mut *self.d,
                &mut (),
                &mut env,
                d.tag,
                0,
            )
            .expect("apply") else {
                panic!("expected decision");
            };
            d = next;
        }
        panic!("activation never offered");
    }

    /// Moves `objs` to their owners' graveyards in one batch.
    fn destroy_all(&mut self, objs: &[ObjRef]) -> Result<(), ActError> {
        let mut evs = [Event::ZERO; 16];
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

    fn drain_stack(&mut self, mut dec: Decision) {
        for _ in 0..4_000 {
            if self.stack_len() == 0 {
                return;
            }
            dec = self.apply_zero(dec.tag);
        }
        panic!("stack did not drain");
    }

    /// Rows of the `Lki` pool in use, ascending, into `out`: a cold read that
    /// allocates nothing (the guard is armed around it).
    fn used_lki_rows(&self, out: &mut [usize; 16]) -> usize {
        let mut n = 0;
        for i in 0..self.g.lki.len() {
            if !zone::bit(&self.g.lki_free, i) {
                if let Some(dst) = out.get_mut(n) {
                    *dst = i;
                }
                n += 1;
            }
        }
        n
    }

    /// Stack objects whose `choices` run has a word count in `counts`.
    fn choice_runs_of(&self, counts: &[usize]) -> usize {
        (0..self.g.slots.len())
            .filter_map(|si| stack_word::run(self.g.slots[si].choice_at))
            .filter(|&(_, n)| counts.contains(&n))
            .count()
    }

    fn life(&self, seat: u8) -> i32 {
        self.g.seats[usize::from(seat)].life
    }

    /// Writes a `choices` run of `words` on the top stack object (the run a
    /// divided ability's shares or a modal ability's mode words form,
    /// CR 601.2d, 700.2c).
    fn write_choice_run(&mut self, words: &[u32]) {
        let top = *zone::segment(
            &self.g.order,
            &self.g.zones,
            &n4::ZONE_HEADER_IDX,
            zone::stack(n4::N),
        )
        .first()
        .expect("stack top");
        let obj = ObjRef {
            slot: top,
            incarnation: self.g.slots[usize::from(top)].incarnation,
        }
        .to_u32();
        let batch = 0;
        let mut evs = [Event::ZERO; 8];
        for (i, &w) in words.iter().enumerate() {
            evs[i] = Event::new(K::StackWord, batch)
                .with_a(obj)
                .with_b(w)
                .with_c(stack_word::c(
                    stack_word::CHOICES,
                    i as u8,
                    words.len() as u8,
                ));
        }
        self.act_evs(&evs[..words.len()]).expect("choice run");
    }
}

/// (a) CR 113.7a, 602.2a, 117.3c, 608.2h: eleven activated abilities of one
/// seat whose sources all leave in one batch each resolve reading their own
/// source's last-known power.
#[test]
fn eleven_abilities_from_departed_sources_all_keep_their_lki() {
    let book = Book::new();
    let mut w = World::new(1, &book);
    let (s0, _) = w.drive_to(id::MAIN1);
    let mut srcs = [ObjRef::NONE; 11];
    for s in srcs.iter_mut() {
        *s = w.spawn_bf(s0, CARD_FLINGER);
    }

    let armed = gx_alloc::check::arm();
    let mut dec = w.activate(srcs[0]);
    for &src in &srcs[1..] {
        dec = w.activate(src);
    }
    assert_eq!(w.stack_len(), 11, "eleven abilities are on the stack");

    w.destroy_all(&srcs)
        .expect("every source leaves in one batch");
    let mut rows = [0usize; 16];
    assert_eq!(w.used_lki_rows(&mut rows), 11, "one row per departure");

    w.drain_stack(dec);
    assert_eq!(
        w.life(s0),
        20 + 22,
        "each ability read its source's power 2"
    );
    assert_eq!(armed.disarm(), 0);
}

/// (b) CR 113.7a, 608.2h, 400.7: four abilities of one source, then the
/// source leaves: one `Lki` row holds the departure, with four references,
/// and no `choices` run holds a 15- or 16-word source image.
#[test]
fn abilities_of_one_departure_share_one_row() {
    let book = Book::new();
    let mut w = World::new(2, &book);
    let (s0, _) = w.drive_to(id::MAIN1);
    let src = w.spawn_bf(s0, CARD_FLINGER);

    let armed = gx_alloc::check::arm();
    let mut dec = w.activate(src);
    for _ in 0..3 {
        dec = w.activate(src);
    }
    assert_eq!(w.stack_len(), 4, "four abilities of one source");

    w.destroy_all(&[src]).expect("source leaves");
    let mut used = [0usize; 16];
    assert_eq!(
        w.used_lki_rows(&mut used),
        1,
        "one row for the one departure"
    );
    let row = used[0];
    assert_eq!(w.g.lki[row].refs, 4, "four holders of the row");
    assert_eq!(
        w.g.lki[row].old,
        src.to_u32(),
        "the row is the departure of the source"
    );
    assert_eq!(
        w.choice_runs_of(&[15, 16]),
        0,
        "no source image in the choices pool"
    );

    w.drain_stack(dec);
    assert_eq!(w.life(s0), 20 + 8, "four reads of power 2");
    assert_eq!(armed.disarm(), 0);
}

/// (c) CR 113.7a, 601.2d, 608.2h, 700.2c: an activated ability whose `choices`
/// run already holds a mode word and divided shares (a run past
/// `MAX_TAG_WORDS`) still reads its departed source's last-known power.
#[test]
fn a_modal_activated_ability_reads_its_departed_source() {
    use gx_state::event::emit::MODE_TAG;
    let book = Book::new();
    let mut w = World::new(3, &book);
    let (s0, _) = w.drive_to(id::MAIN1);
    let src = w.spawn_bf(s0, CARD_FLINGER);

    let armed = gx_alloc::check::arm();
    let dec = w.activate(src);
    assert_eq!(w.stack_len(), 1);
    w.write_choice_run(&[MODE_TAG | 1, 1, 0]);
    assert_eq!(
        w.choice_runs_of(&[3]),
        1,
        "the run is a mode word and two share words"
    );

    w.destroy_all(&[src]).expect("source leaves");
    assert_eq!(w.choice_runs_of(&[3]), 1, "the run is left alone");

    w.drain_stack(dec);
    assert_eq!(
        w.life(s0),
        20 + 2,
        "the ability read its source's last-known power 2"
    );
    assert_eq!(armed.disarm(), 0);
}

/// (d) CR 113.7a, 608.2h, 400.7: the row is freed when its last holder
/// resolves, and not before.
#[test]
fn the_row_is_freed_when_the_last_holder_resolves() {
    let book = Book::new();
    let mut w = World::new(4, &book);
    let (s0, _) = w.drive_to(id::MAIN1);
    let src = w.spawn_bf(s0, CARD_FLINGER);

    let armed = gx_alloc::check::arm();
    let mut dec = w.activate(src);
    for _ in 0..3 {
        dec = w.activate(src);
    }
    w.destroy_all(&[src]).expect("source leaves");
    let mut used = [0usize; 16];
    assert_eq!(w.used_lki_rows(&mut used), 1);
    let row = used[0];
    assert_eq!(w.g.lki[row].refs, 4);

    for want in 1..=3usize {
        while w.stack_len() > 4 - want {
            dec = w.apply_zero(dec.tag);
        }
        assert_eq!(w.g.lki[row].refs, 4 - want as u8, "one holder resolved");
        assert!(
            !zone::bit(&w.g.lki_free, row),
            "the row lives while a holder does"
        );
    }
    w.drain_stack(dec);
    assert_eq!(w.life(s0), 20 + 8);
    assert!(
        zone::bit(&w.g.lki_free, row),
        "the last holder freed the row"
    );
    assert_eq!(w.used_lki_rows(&mut used), 0);
    assert_eq!(w.g.lki_spill_pool.used, 0, "no facts entry is left");
    assert_eq!(armed.disarm(), 0);
}

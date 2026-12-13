//! One batch of more event rows than the in-place match list holds: a
//! wipe of 360 creatures read by a batch watcher (CR 603.10a look-back,
//! 603.3b; #4865). The batch is one simultaneous step and cannot be cut, so
//! its lists are sized by `trigger::MAX_MATCHES`, apart from the store's
//! pending rows. Invented cards only.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::act;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, Outcome, StoreRng, step};
use gx_prog::filter::{Filter, MAX_WORDS};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{On, Spell, Trigger, seat, this};
use gx_state::event::emit::CREATE_TOKEN;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

const FILL: u16 = 1;
const VOLE: u16 = 10;
const WATCH: u16 = 20;
const RT: u16 = 101;
/// More rows than the in-place list (`MATCHES_INLINE`) holds.
const ROWS: usize = 360;

struct Book {
    ops: [Instr; 6],
    consts: [u32; MAX_WORDS],
    consts_len: usize,
}

impl Book {
    fn new() -> Self {
        let mut ops = [Instr::ZERO; 6];
        assemble("COUNT r0, #0\nGAIN_LIFE ctx.controller, r0\nRET", &mut ops).expect("ops");
        let mut consts = [0u32; MAX_WORDS];
        let consts_len = Filter::EVENT_GROUP.encode(&mut consts);
        Self {
            ops,
            consts,
            consts_len,
        }
    }

    fn trig(&self) -> Trigger<'_> {
        Trigger {
            on: On::Die,
            seat: seat::ANY,
            this: this::ANY | this::BATCH | this::GROUP,
            filter: Filter::ANY,
            effect: Spell {
                ops: &self.ops,
                consts: &self.consts[..self.consts_len],
                routine: RT,
                regs: 1,
                ..Spell::EMPTY
            },
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power) = match card {
            VOLE => (CREATURE, 2),
            WATCH => (ENCHANTMENT, 0),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness: power,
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
        (card == WATCH && i == 0).then(|| self.trig())
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        (routine == RT).then(|| self.trig())
    }
    fn trigger_batch(&self, routine: u16) -> bool {
        routine == RT
    }
}

fn spawn(g: &mut St, d: &mut Dv, x: &mut Scratch, book: &Book, owner: u8, card: u16) -> ObjRef {
    let slot = (0..g.slots.len())
        .find(|&i| zone::bit(&g.free, i))
        .expect("free slot");
    let b = u32::from(card) | (u32::from(owner) << 24);
    let ev = Event::zone_move(
        0,
        slot as u32,
        pack_dest(zone::battlefield(n4::N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(b)
    .with_flags(CREATE_TOKEN);
    let mut pcx = PullCx::new(book, x);
    act::act::<NoJournal, (), St>(g, d, &mut (), &mut pcx, &[ev], &[], &[]).expect("spawn");
    ObjRef {
        slot: slot as u16,
        incarnation: g.slots[slot].incarnation,
    }
}

#[test]
fn a_batch_of_more_rows_than_the_inline_list_holds_is_watched() {
    let book = Book::new();
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(4865));
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let deck = [FILL; 30];
    let decks: [&[u16]; 4] = [&deck, &deck, &deck, &deck];
    let mut log = ();
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &book, &mut *x);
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
    }
    let Outcome::Decision(_) = step::<NoJournal, (), St, StoreRng>(
        &mut g,
        &mut d,
        &mut (),
        &mut Env::new(&mut StoreRng, &book, &mut *x),
    )
    .expect("step") else {
        panic!("expected decision");
    };
    spawn(&mut g, &mut d, &mut x, &book, 0, WATCH);
    let mut evs = [Event::ZERO; ROWS];
    for ev in &mut evs {
        let o = spawn(&mut g, &mut d, &mut x, &book, 1, VOLE);
        *ev = Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(zone::graveyard(1), Pos::Top),
            Cause::Destroy,
        );
    }
    assert!(evs.iter().all(|e| e.kind == K::ZoneMove as u8));

    let mut pcx = PullCx::new(&book, &mut *x);
    act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &evs, &[], &[])
        .expect("a 360-row batch is one batch, not a stall");
    let r = g.regions();
    let pending = (0..r.pending.len())
        .filter(|&i| !zone::bit(r.pending_free, i))
        .count();
    assert_eq!(pending, 1, "one grouped trigger for the one batch");
}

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
use gx_prog::filter::{Atom, Filter, MAX_WORDS, atom, cmp};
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
/// A watcher that pends one trigger per creature, not one for the batch.
const EACH: u16 = 21;
const RT_EACH: u16 = 102;
/// The same two watchers of creatures that enter (phase 4's matches).
const WATCH_IN: u16 = 22;
const EACH_IN: u16 = 23;
const RT_IN: u16 = 103;
const RT_EACH_IN: u16 = 104;
const RT: u16 = 101;
/// A batch watcher that keeps no group: one trigger for the batch, its effect a fixed gain.
const WATCH_ONCE: u16 = 24;
const RT_ONCE: u16 = 105;
/// More rows than the in-place list (`MATCHES_INLINE`) holds.
const ROWS: usize = 360;

/// Only creatures: the watchers themselves entering fire nothing.
const CREATURES: Filter = Filter {
    atoms: [
        Atom {
            kind: atom::TYPE_ANY,
            cmp: cmp::EQ,
            value: CREATURE as i16,
            clauses: 0,
        },
        ZERO_ATOM,
        ZERO_ATOM,
        ZERO_ATOM,
    ],
    atoms_n: 1,
    ..Filter::ANY
};
const ZERO_ATOM: Atom = Atom {
    kind: 0,
    cmp: 0,
    value: 0,
    clauses: 0,
};

struct Book {
    ops: [Instr; 6],
    once: [Instr; 6],
    consts: [u32; MAX_WORDS],
    consts_len: usize,
}

impl Book {
    fn new() -> Self {
        let mut ops = [Instr::ZERO; 6];
        assemble("COUNT r0, #0\nGAIN_LIFE ctx.controller, r0\nRET", &mut ops).expect("ops");
        let mut once = [Instr::ZERO; 6];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut once).expect("ops");
        let mut consts = [0u32; MAX_WORDS];
        let consts_len = Filter::EVENT_GROUP.encode(&mut consts);
        Self {
            ops,
            once,
            consts,
            consts_len,
        }
    }

    fn trig(&self, routine: u16) -> Trigger<'_> {
        let each = matches!(routine, RT_EACH | RT_EACH_IN);
        let enter = matches!(routine, RT_IN | RT_EACH_IN);
        Trigger {
            on: if enter { On::Enter } else { On::Die },
            seat: seat::ANY,
            this: match routine {
                _ if each => this::ANY,
                RT_ONCE => this::ANY | this::BATCH,
                _ => this::ANY | this::BATCH | this::GROUP,
            },
            filter: CREATURES,
            effect: Spell {
                ops: if routine == RT_ONCE { &self.once } else { &self.ops },
                consts: &self.consts[..self.consts_len],
                routine,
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
            WATCH | EACH | WATCH_IN | EACH_IN | WATCH_ONCE => (ENCHANTMENT, 0),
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
        let routine = match card {
            WATCH => RT,
            EACH => RT_EACH,
            WATCH_IN => RT_IN,
            EACH_IN => RT_EACH_IN,
            WATCH_ONCE => RT_ONCE,
            _ => return None,
        };
        (i == 0).then(|| self.trig(routine))
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        matches!(routine, RT | RT_EACH | RT_IN | RT_EACH_IN | RT_ONCE).then(|| self.trig(routine))
    }
    fn trigger_batch(&self, routine: u16) -> bool {
        matches!(routine, RT | RT_IN | RT_ONCE)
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

fn table(book: &Book) -> (Box<St>, Box<Dv>, Box<Scratch>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(4865));
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(Scratch::ZERO);
    let deck = [FILL; 30];
    let decks: [&[u16]; 4] = [&deck, &deck, &deck, &deck];
    let mut log = ();
    {
        let mut src = StoreRng;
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
    }
    let Outcome::Decision(_) = step::<NoJournal, (), St, StoreRng>(
        &mut g,
        &mut d,
        &mut (),
        &mut Env::new(&mut StoreRng, book, &mut *x),
    )
    .expect("step") else {
        panic!("expected decision");
    };
    (g, d, x)
}

/// The watcher keeps no group, so nothing but the lists of the batch grows with its rows. (One
/// that keeps its group stalls past 32: `trigger_group_fixes`.)
#[test]
fn a_batch_of_more_rows_than_the_inline_list_holds_is_watched() {
    let book = Book::new();
    let (mut g, mut d, mut x) = table(&book);
    spawn(&mut g, &mut d, &mut x, &book, 0, WATCH_ONCE);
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
    assert_eq!(pending, 1, "one trigger for the one batch");
}

/// Rows that fit the in-place list, but more matches than it holds: a grouped watcher
/// matches every row, as members of its one group (at most 32, `MAX_RUN`), and a
/// per-creature watcher matches every row on its own. Seven grouped and four per-creature
/// watchers over 32 rows make 224 + 128 = 352 matches and pend 7 + 128 = 135 triggers (the
/// store holds 160). (Grouped watchers alone cannot get there: their members share the
/// 320-slot targets pool, so ten of them fill it at 320 matches.)
fn many_matches(watchers: [u16; 11], enter: bool) {
    let book = Book::new();
    let (mut g, mut d, mut x) = table(&book);
    let mut evs = [Event::ZERO; 32];
    for card in watchers {
        spawn(&mut g, &mut d, &mut x, &book, 0, card);
    }
    if enter {
        for (i, ev) in evs.iter_mut().enumerate() {
            let slot = (0..g.slots.len())
                .filter(|&k| zone::bit(&g.free, k))
                .nth(i)
                .expect("free slot");
            *ev = Event::zone_move(
                0,
                slot as u32,
                pack_dest(zone::battlefield(n4::N), Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(VOLE) | (1 << 24))
            .with_flags(CREATE_TOKEN);
        }
    } else {
        for ev in &mut evs {
            let o = spawn(&mut g, &mut d, &mut x, &book, 1, VOLE);
            *ev = Event::zone_move(
                0,
                o.to_u32(),
                pack_dest(zone::graveyard(1), Pos::Top),
                Cause::Destroy,
            );
        }
    }
    let mut pcx = PullCx::new(&book, &mut *x);
    act::act::<NoJournal, (), St>(&mut g, &mut d, &mut (), &mut pcx, &evs, &[], &[])
        .expect("352 matches of 32 rows are one batch, not a stall");
    let r = g.regions();
    let pending = (0..r.pending.len())
        .filter(|&i| !zone::bit(r.pending_free, i))
        .count();
    assert_eq!(pending, 7 + 4 * 32, "one trigger per grouped watcher, one per row for the others");
}

#[test]
fn a_batch_with_more_matches_than_the_inline_list_holds_is_watched() {
    let mut w = [WATCH; 11];
    w[7..].fill(EACH);
    many_matches(w, false);
}

/// The same count of matches in phase 4 (the creatures enter).
#[test]
fn matches_past_the_inline_list_after_the_write_are_watched() {
    let mut w = [WATCH_IN; 11];
    w[7..].fill(EACH_IN);
    many_matches(w, true);
}

/// A stall names the list that was full.
#[test]
fn a_full_match_list_names_its_own_limit() {
    use gx_core::trigger::{MATCHES_INLINE, MAX_MATCHES, TrigError, step_error};
    use gx_core::control::StepError;
    for cap in [MATCHES_INLINE, MAX_MATCHES] {
        let StepError::Stall(c) = step_error(TrigError::Matches(cap as u32)) else {
            panic!("a full match list is a stall");
        };
        assert_eq!((c.need, c.free), (cap as u32 + 1, cap as u32));
    }
}

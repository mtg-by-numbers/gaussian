// The benches' world at one layout, included by `transition.rs` once per
// layout with `lay` (the store module) and `Scratch` in scope. It holds the
// public-API helpers gx-core's tests keep privately (start, drive, mana,
// cards on the battlefield) that the benches need.

use gx_core::act::{self, Acted};
use gx_core::control::game::{self, Setup};
use gx_core::control::replace as rframe;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StepError, StoreRng, apply, step,
};
// Used by the real-card files only; the two-seat layout includes none.
#[allow(unused_imports)]
use gx_core::control::Topic;
use gx_state::event::{EmitStore, Event, EventKind as K, emit, mana, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::PullCx;
use gx_view::repl_index::{self, stub as rstub};
use gx_view::trig_index::stub as tstub;

use crate::prog::Book;
use crate::suite::{Error, Run};

/// This layout's store.
pub type St = lay::Store;
/// This layout's `derived`.
pub type Dv = lay::Derived;
/// Seats of this layout.
pub const N: usize = lay::N;

/// Cards per deck: the design's 100-card deck (01 "Bookkeeping worst cases").
const DECK: [u16; 100] = [1; 100];

/// One game: store, `derived`, the caller's `Scratch` and the program.
pub struct World {
    /// The store.
    pub g: Box<St>,
    /// `derived`.
    pub d: Box<Dv>,
    /// The thread's `Scratch`.
    pub x: Box<Scratch>,
    /// The program.
    pub book: Book,
}

fn decision(o: Outcome, at: &'static str) -> Result<Decision, Error> {
    match o {
        Outcome::Decision(d) => Ok(d),
        other => Err(Error::at(at, other)),
    }
}

impl World {
    /// An empty store of `seats` seats at `life`, with no frame.
    pub fn blank(seats: u8, active: u8) -> Result<Self, Error> {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(3));
        g.header.seat_fields[0] = seats;
        g.header.seat_fields[2] = active;
        for s in g.seats.iter_mut().take(usize::from(seats)) {
            s.life = 20;
        }
        Ok(Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new()?,
        })
    }

    /// A started game of N seats with 100-card decks at 20 life, stepped
    /// to its first decision.
    pub fn started() -> Result<(Self, Decision), Error> {
        let mut w = Self::blank(0, 0)?;
        let decks: [&[u16]; N] = [&DECK; N];
        w.with::<NoJournal, _>(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
        })
        .map_err(Error::of("start"))?;
        let o = w.step::<NoJournal>().map_err(Error::of("first step"))?;
        let d = decision(o, "first step")?;
        Ok((w, d))
    }

    /// Runs `f` over a context of this world.
    pub fn with<J: Journal, R>(
        &mut self,
        f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        f(&mut cx)
    }

    /// `step` to the next decision.
    pub fn step<J: Journal>(&mut self) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env)
    }

    /// `apply` entry `i` of decision `d` (it runs to the next decision).
    pub fn apply<J: Journal>(&mut self, d: &Decision, i: u16) -> Result<Outcome, StepError> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
    }

    /// `apply` expecting a decision back.
    pub fn answer<J: Journal>(&mut self, d: &Decision, i: u16) -> Result<Decision, Error> {
        let o = self.apply::<J>(d, i).map_err(Error::of("apply"))?;
        decision(o, "apply")
    }

    /// Copies `from`'s store and `derived` into this world (a fork): the
    /// store's live bytes only (`gx_state::fork::copy_store`), as a restore
    /// of a snapshot costs its live bytes, not its capacity.
    pub fn copy_from(&mut self, from: &World) {
        fk::copy_store(&from.g, &mut self.g);
        *self.d = *from.d;
        // A copied state may be a sibling at this list's tag (04 "Flow").
        gx_core::legal::clear_tag(&mut self.x.legal_tag);
    }

    /// Makes this world a fork of `from` that copies live bytes only
    /// (`gx_state::fork`, 14 "Store slab fork").
    pub fn fork_from(&mut self, from: &World) {
        fk::fork(&from.g, &from.d, &mut self.g, &mut self.d);
        gx_core::legal::clear_tag(&mut self.x.legal_tag);
    }

    /// Adds `{R}` and two generic units to `seat`'s pool.
    pub fn add_mana(&mut self, seat: u8) -> Result<(), Error> {
        self.with::<NoJournal, _>(|cx| {
            let b = cx.batch().map_err(Error::of("batch"))?;
            for (ty, n) in [(3u8, 1u8), (5, 2)] {
                let key = mana::key(0, ty, mana::GENERIC);
                let ev = Event::new(K::AddMana, b)
                    .with_seat(seat)
                    .with_c(mana::word(key, n));
                cx.emit_with(&ev, &[]).map_err(Error::of("AddMana"))?;
            }
            Ok(())
        })
    }

    /// Objects on the stack.
    pub fn stack_len(&self) -> usize {
        self.g
            .zones
            .get(usize::from(zone::stack(N)))
            .map_or(0, |z| z.len as usize)
    }

    /// A started game driven by passes to the first priority decision that
    /// lists a cast, every seat's pool filled at each priority.
    pub fn at_cast() -> Result<(Self, Decision), Error> {
        let (mut w, mut d) = Self::started()?;
        for _ in 0..20_000 {
            if d.kind == DecisionKind::Priority {
                if d.count > 1 {
                    return Ok((w, d));
                }
                for s in 0..N as u8 {
                    w.add_mana(s)?;
                }
            }
            d = w.answer::<NoJournal>(&d, 0)?;
        }
        Err(Error::at("at_cast", "no cast offered"))
    }

    /// Card `card` of `owner` onto the battlefield through `act` (`Create`).
    pub fn create(&mut self, owner: u8, card: u16) -> Result<ObjRef, Error> {
        self.create_in(owner, card, zone::battlefield(N))
    }

    /// Card `card` of `owner` into zone `to` through `act` (`Create`).
    pub fn create_in(&mut self, owner: u8, card: u16, to: u8) -> Result<ObjRef, Error> {
        let slot = {
            let r = EmitStore::regions(&mut *self.g);
            (0..r.slots.len())
                .find(|&i| zone::bit(r.free, i))
                .ok_or_else(|| Error::at("create", "no free slot"))?
        };
        let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | u32::from(owner) << 24);
        self.act::<NoJournal>(&[ev])?;
        let s = self
            .g
            .slots
            .get(slot)
            .ok_or_else(|| Error::at("create", slot))?;
        Ok(ObjRef {
            slot: slot as u16,
            incarnation: s.incarnation,
        })
    }

    /// `act` over `evs`.
    pub fn act<J: Journal>(&mut self, evs: &[Event]) -> Result<Acted, Error> {
        let mut pcx = PullCx::new(&self.book, &mut *self.x);
        act::act::<J, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, evs, &[], &[])
            .map_err(Error::of("act"))
    }
}

/// Runs `body` armed and returns its allocation count.
fn armed(body: impl FnOnce() -> Result<u64, Error>) -> Result<Run, Error> {
    let a = gx_alloc::check::arm();
    let r = body();
    let allocs = a.disarm();
    r.map(|work| Run {
        allocs,
        bytes: 0,
        work,
    })
}

// The `statics_dirty1` bench at one layout, included by `transition.rs` after
// `scale.rs` (`St`, `Dv`, `N`, `Scratch`, `PER_SEAT`, `Event`, `K`, `emit`,
// `armed`, `Error`, `Run` in scope). Its measured step changes the host's
// power and toughness with a +1/+1 counter, so the pull walks the layers
// (anthem, lord, attached pump, layer 7c counters) instead of taking the
// status-only path a Tap or Untap takes (CR 613.4c, 122.1a).

use crate::scale_prog::SHIELD;
use crate::statics_prog::{ANTHEM, BANNER, GrantedBook, HUSH, LORD, PUMP, StaticsBook, VANILLA};
use gx_view::sba_cand::counter::PLUS_ONE;

/// A world over a program (default [`StaticsBook`]): store, `derived`,
/// `Scratch` and the program.
pub struct StaticsWorld<B = StaticsBook> {
    /// The store.
    pub g: Box<St>,
    /// `derived`.
    pub d: Box<Dv>,
    /// The thread's `Scratch`.
    pub x: Box<Scratch>,
    /// The program.
    pub book: B,
}

impl StaticsWorld {
    /// An empty store of `N` seats at 20 life with no frame.
    pub fn blank() -> Result<Self, Error> {
        Self::blank_with(StaticsBook::new()?)
    }
}

impl<B: gx_view::ce::part::Program> StaticsWorld<B> {
    /// An empty store of `N` seats at 20 life with no frame, over `book`.
    pub fn blank_with(book: B) -> Result<Self, Error> {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(3));
        g.header.seat_fields[0] = N as u8;
        for s in g.seats.iter_mut().take(N) {
            s.life = 20;
        }
        Ok(Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
        })
    }

    /// Runs `f` over a context of this world.
    pub fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Ctx<'_, '_, NoJournal, (), St, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        f(&mut cx)
    }

    /// `act` over `evs`.
    pub fn act(&mut self, evs: &[Event]) -> Result<Acted, Error> {
        let mut pcx = PullCx::new(&self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, evs, &[], &[])
            .map_err(Error::of("act"))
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
        self.act(&[ev])?;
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
}

/// The board built for `statics_dirty1`: 10 vanilla creatures per seat, plus
/// seat 0's anthem, lord and attached pump, with `chars` built once.
pub struct StaticsBoard {
    /// The world.
    pub w: StaticsWorld,
    /// Seat 0's first creature (host of `pump`).
    pub host: ObjRef,
    /// Seat 0's second creature (unattached).
    pub unattached: ObjRef,
    /// Seat 1's first creature.
    pub opp: ObjRef,
    /// Seat 0's anthem permanent.
    pub anthem: ObjRef,
    /// Seat 0's lord permanent.
    pub lord: ObjRef,
    /// Seat 0's pump permanent, attached to `host`.
    pub pump: ObjRef,
}

/// Builds the `statics_dirty1` board and pulls `chars` once (unarmed setup).
pub fn world() -> Result<StaticsBoard, Error> {
    let mut w = StaticsWorld::blank()?;
    let bf = zone::battlefield(N);
    let mut host = None;
    let mut unattached = None;
    let mut opp = None;
    for seat in 0..N as u8 {
        for idx in 0..PER_SEAT {
            let o = w.create_in(seat, VANILLA, bf)?;
            if seat == 0 && idx == 0 {
                host = Some(o);
            } else if seat == 0 && idx == 1 {
                unattached = Some(o);
            } else if seat == 1 && idx == 0 {
                opp = Some(o);
            }
        }
    }
    let host = host.ok_or_else(|| Error::at("world", "missing host"))?;
    let unattached = unattached.ok_or_else(|| Error::at("world", "missing unattached"))?;
    let opp = opp.ok_or_else(|| Error::at("world", "missing opp"))?;
    let anthem = w.create_in(0, ANTHEM, bf)?;
    let lord = w.create_in(0, LORD, bf)?;
    let pump = w.create_in(0, PUMP, bf)?;
    let attach = Event::new(K::Attach, 0)
        .with_a(pump.to_u32())
        .with_b(host.to_u32());
    emit::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &attach, &[])
        .map_err(Error::of("attach"))?;
    gx_view::chars::pull(&*w.g, &mut *w.d, &w.book, &mut *w.x).map_err(Error::of("pull"))?;
    Ok(StaticsBoard {
        w,
        host,
        unattached,
        opp,
        anthem,
        lord,
        pump,
    })
}

/// One measured step: add one +1/+1 counter to the host when `i` is even,
/// remove one when it is odd, then pull `chars`. The counter changes the
/// host's power and toughness, so the pull walks the layers (anthem, lord,
/// attached pump and layer 7c's counters) instead of taking the status-only
/// path (CR 613.4c, 122.1a).
pub fn statics_dirty1_step(b: &mut StaticsBoard, i: u64) -> Result<(), Error> {
    counter_step(b, b.host, i)
}

/// One measured step of `statics_dirty2`: [`statics_dirty1_step`] with the
/// counter on the anthem's permanent, a static's source, so a counter event
/// on a source decides whether `ce` rebuilds (CR 122.1a, 122.1j).
pub fn statics_dirty2_step(b: &mut StaticsBoard, i: u64) -> Result<(), Error> {
    counter_step(b, b.anthem, i)
}

/// Adds (`i` even) or removes (`i` odd) one +1/+1 counter on `target`, then
/// pulls `chars`.
fn counter_step(b: &mut StaticsBoard, target: ObjRef, i: u64) -> Result<(), Error> {
    let kind = if i.is_multiple_of(2) {
        K::AddCounters
    } else {
        K::RemoveCounters
    };
    let one_plus_one = u32::from(PLUS_ONE) | 1 << 8;
    emit::<NoJournal, (), St>(
        &mut b.w.g,
        &mut b.w.d,
        &mut (),
        &Event::new(kind, 0)
            .with_a(target.to_u32())
            .with_c(one_plus_one),
        &[],
    )
    .map_err(Error::of("emit"))?;
    gx_view::chars::pull(&*b.w.g, &mut *b.w.d, &b.w.book, &mut *b.w.x)
        .map_err(Error::of("pull"))?;
    Ok(())
}

/// `statics_dirty1`: one +1/+1 counter on and off the host dirties its
/// `COUNTERS` facet under an anthem, a lord and an attached pump, so every
/// pull re-runs the layer walk, then `chars` is pulled.
pub fn statics_dirty1(n: u64) -> Result<Run, Error> {
    let mut b = world()?;
    armed(|| {
        let work = 0u64;
        for i in 0..n {
            statics_dirty1_step(&mut b, i)?;
        }
        Ok(work)
    })
}

/// `statics_dirty2`: one +1/+1 counter on and off the anthem's permanent, a
/// static's source, under the same board, then `chars` is pulled: the counter
/// is no input of `ce`, so the effect list stays.
pub fn statics_dirty2(n: u64) -> Result<Run, Error> {
    let mut b = world()?;
    armed(|| {
        let work = 0u64;
        for i in 0..n {
            statics_dirty2_step(&mut b, i)?;
        }
        Ok(work)
    })
}

/// The `statics_dirty` board plus seat 0's replacement permanent (`SHIELD`,
/// "if a creature would die, exile it instead"), with `repl_index` built once.
pub fn repl_world() -> Result<(StaticsBoard, ObjRef), Error> {
    let mut b = world()?;
    let shield = b.w.create_in(0, SHIELD, zone::battlefield(N))?;
    gx_view::repl_index::refresh_only(&*b.w.g, &mut *b.w.d, &b.w.book, &mut *b.w.x)
        .map_err(Error::of("repl pull"))?;
    Ok((b, shield))
}

/// One measured step of `repl_counter_source`: a +1/+1 counter on (`i` even)
/// or off (`i` odd) the permanent holding the replacement entry, then
/// `repl_index` is pulled (CR 122.1a, 614.1a).
pub fn repl_counter_step(b: &mut StaticsBoard, shield: ObjRef, i: u64) -> Result<(), Error> {
    let kind = if i.is_multiple_of(2) {
        K::AddCounters
    } else {
        K::RemoveCounters
    };
    let one_plus_one = u32::from(PLUS_ONE) | 1 << 8;
    emit::<NoJournal, (), St>(
        &mut b.w.g,
        &mut b.w.d,
        &mut (),
        &Event::new(kind, 0)
            .with_a(shield.to_u32())
            .with_c(one_plus_one),
        &[],
    )
    .map_err(Error::of("emit"))?;
    gx_view::repl_index::refresh_only(&*b.w.g, &mut *b.w.d, &b.w.book, &mut *b.w.x)
        .map_err(Error::of("repl pull"))?;
    Ok(())
}

/// `repl_counter_source`: one +1/+1 counter on and off a permanent that holds
/// a replacement entry, then `repl_index` is pulled: the counter is no input
/// of the entry, so the pull must not re-list the source.
pub fn repl_counter_source(n: u64) -> Result<Run, Error> {
    let (mut b, shield) = repl_world()?;
    armed(|| {
        let work = 0u64;
        for i in 0..n {
            repl_counter_step(&mut b, shield, i)?;
        }
        Ok(work)
    })
}

/// The board of `granted_marks`: twenty creatures (five per seat) under a hush
/// (all abilities lost, CR 113.10b) and, newer, a banner that grants each two
/// triggered abilities (113.10c, 613.1f), with `chars` built once, so the pool
/// holds forty routines in twenty chains. A removal reaches every creature, so
/// each walk covers all twenty and the walk records all forty grants again.
pub struct GrantedBoard {
    /// The world over [`GrantedBook`].
    pub w: StaticsWorld<GrantedBook>,
    /// The first creature of seat 0, the one the counter lands on.
    pub host: ObjRef,
}

/// Creatures a seat holds on the `granted_marks` board.
pub const GRANTED_PER_SEAT: usize = 5;

/// Builds the `granted_marks` board and pulls `chars` once (unarmed setup).
pub fn granted_world() -> Result<GrantedBoard, Error> {
    let mut w = StaticsWorld::blank_with(GrantedBook::new()?)?;
    let bf = zone::battlefield(N);
    let mut host = None;
    for seat in 0..N as u8 {
        for _ in 0..GRANTED_PER_SEAT {
            let o = w.create_in(seat, VANILLA, bf)?;
            host = host.or(Some(o));
        }
    }
    let host = host.ok_or_else(|| Error::at("granted_world", "no creature"))?;
    w.create_in(0, HUSH, bf)?;
    w.create_in(0, BANNER, bf)?;
    gx_view::chars::pull(&*w.g, &mut *w.d, &w.book, &mut *w.x).map_err(Error::of("pull"))?;
    Ok(GrantedBoard { w, host })
}

/// One measured step of `granted_marks`: a +1/+1 counter on (`i` even) or off
/// (`i` odd) the host, then `chars` is pulled. The hush widens the walk to all
/// twenty creatures, which are granted their two routines again; the grants
/// are the same ones, so the pool check finds nothing changed.
pub fn granted_marks_step(b: &mut GrantedBoard, i: u64) -> Result<(), Error> {
    let kind = if i.is_multiple_of(2) {
        K::AddCounters
    } else {
        K::RemoveCounters
    };
    let one_plus_one = u32::from(PLUS_ONE) | 1 << 8;
    emit::<NoJournal, (), St>(
        &mut b.w.g,
        &mut b.w.d,
        &mut (),
        &Event::new(kind, 0)
            .with_a(b.host.to_u32())
            .with_c(one_plus_one),
        &[],
    )
    .map_err(Error::of("emit"))?;
    gx_view::chars::pull(&*b.w.g, &mut *b.w.d, &b.w.book, &mut *b.w.x)
        .map_err(Error::of("pull"))?;
    Ok(())
}

/// `granted_marks`: twenty creatures with two granted abilities each under a
/// hush, one +1/+1 counter on and off one of them, then `chars` is pulled: the
/// walk records forty grants and the pool check finds each chain as it was.
pub fn granted_marks(n: u64) -> Result<Run, Error> {
    let mut b = granted_world()?;
    armed(|| {
        let work = 0u64;
        for i in 0..n {
            granted_marks_step(&mut b, i)?;
        }
        Ok(work)
    })
}

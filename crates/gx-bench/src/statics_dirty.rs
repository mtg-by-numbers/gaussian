// The `statics_dirty1` bench at one layout, included by `transition.rs` after
// `scale.rs` (`St`, `Dv`, `N`, `Scratch`, `PER_SEAT`, `Event`, `K`, `emit`,
// `armed`, `Error`, `Run` in scope).

use crate::statics_prog::{ANTHEM, LORD, PUMP, StaticsBook, VANILLA};

/// A world over [`StaticsBook`]: store, `derived`, `Scratch` and program.
pub struct StaticsWorld {
    /// The store.
    pub g: Box<St>,
    /// `derived`.
    pub d: Box<Dv>,
    /// The thread's `Scratch`.
    pub x: Box<Scratch>,
    /// The statics program.
    pub book: StaticsBook,
}

impl StaticsWorld {
    /// An empty store of `N` seats at 20 life with no frame.
    pub fn blank() -> Result<Self, Error> {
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
            book: StaticsBook::new()?,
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

/// `statics_dirty1`: one Tap or Untap dirties the host slot under an anthem,
/// a lord and an attached pump, then `chars` is pulled.
pub fn statics_dirty1(n: u64) -> Result<Run, Error> {
    let mut b = world()?;
    let host = b.host.to_u32();
    armed(|| {
        let work = 0u64;
        for i in 0..n {
            let kind = if i % 2 == 0 { K::Tap } else { K::Untap };
            emit::<NoJournal, (), St>(
                &mut b.w.g,
                &mut b.w.d,
                &mut (),
                &Event::new(kind, 0).with_a(host),
                &[],
            )
            .map_err(Error::of("emit"))?;
            gx_view::chars::pull(&*b.w.g, &mut *b.w.d, &b.w.book, &mut *b.w.x)
                .map_err(Error::of("pull"))?;
        }
        Ok(work)
    })
}

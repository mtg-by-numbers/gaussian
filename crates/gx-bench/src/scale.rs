// The scaling benches at one layout, included by `transition.rs` after
// `benches.rs` (St, Dv, N, Scratch, World's imports in scope). Each builds
// one board of a sweep (`crate::scale_prog::Point`) in a started pass-only
// game, then runs one op `n` times armed (docs/bench/scaling.md).

use crate::scale_prog::{self as sp, Point, ScaleBook, ScaleOp};

/// Library cards per seat: enough that a 1,000-decision walk ends no game.
const SCALE_LIB: usize = 60;
/// Passes walked from the first decision before the board is built.
const SCALE_DRIVE: usize = 120;

/// A world over the scaling program.
pub struct ScaleWorld {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: ScaleBook,
}

impl ScaleWorld {
    fn blank() -> Result<Self, Error> {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(3));
        Ok(Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: ScaleBook::new()?,
        })
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, NoJournal, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn step(&mut self) -> Result<Decision, Error> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let o = step::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env)
            .map_err(Error::of("step"))?;
        decision(o, "step")
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Result<Outcome, Error> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .map_err(Error::of("apply"))
    }

    fn copy_from(&mut self, from: &ScaleWorld) {
        *self.g = *from.g;
        *self.d = *from.d;
    }

    fn act(&mut self, evs: &[Event]) -> Result<Acted, Error> {
        let mut pcx = PullCx::new(&self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, evs, &[], &[])
            .map_err(Error::of("act"))
    }

    fn create_in(&mut self, owner: u8, card: u16, to: u8) -> Result<u32, Error> {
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
        }
        .to_u32())
    }

    /// The pass-only answer to `d`: "done" at a declare-attackers or
    /// declare-blockers decision (no creature attacks or blocks), else
    /// entry 0 (keep, pass, the first discard).
    fn pass_answer(&mut self, d: &Decision) -> u16 {
        if !matches!(d.kind, DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers) {
            return 0;
        }
        let mut codes = [0u32; 512];
        let n = usize::from(d.count).min(codes.len());
        self.with(|cx| {
            let Some(f) = cx.frame(d.frame) else { return 0 };
            let Some(out) = codes.get_mut(..n) else { return 0 };
            let mut sink = gx_core::legal::Sink::all(out);
            gx_core::legal::enumerate(cx, f, d.kind, &mut sink);
            codes
                .iter()
                .take(n)
                .position(|&x| gx_core::legal::class_of(x) == gx_core::legal::class::DONE)
                .map_or(0, |i| i as u16)
        })
    }

    fn enumerate(&mut self, d: &Decision) -> Result<u32, Error> {
        self.with(|cx| {
            let f = cx.frame(d.frame)?;
            Some(gx_core::legal::fill(cx, f, d.kind))
        })
        .ok_or_else(|| Error::at("legal", "no posing frame"))
    }
}

/// The position of point `p`: a pass-only game of `p.seats` seats walked
/// [`SCALE_DRIVE`] decisions, then on to the active seat's first priority of
/// a precombat main phase, then `p`'s board created, then
/// the decision re-posed. Returns the world, the decision and one creature
/// of the seat with priority (the tap target).
pub fn scale_position(p: &Point) -> Result<(ScaleWorld, Decision, u32), Error> {
    let seats = usize::from(p.seats);
    if !(2..=N).contains(&seats) {
        return Err(Error::at("scale: seats", p.seats));
    }
    let mut w = ScaleWorld::blank()?;
    let lib = [sp::VANILLA; SCALE_LIB];
    let decks: [&[u16]; N] = [&lib; N];
    let decks = decks.get(..seats).unwrap_or(&[]);
    w.with(|cx| {
        game::start(
            cx,
            &Setup {
                decks,
                life: 20,
                format: 0,
            },
        )
    })
    .map_err(Error::of("start"))?;
    let mut d = w.step()?;
    let mut walked = 0;
    // The active seat's first priority of a precombat main phase, as the
    // dirac sweep's position is: its pass hands priority on, never ends a step.
    let at_main = |w: &mut ScaleWorld, d: &Decision| {
        d.kind == DecisionKind::Priority
            && d.seat == w.g.header.seat_fields[2]
            && EmitStore::regions(&mut *w.g).turn_plan.cursor == gx_core::control::step::id::MAIN1
    };
    while walked < SCALE_DRIVE || !at_main(&mut w, &d) {
        let i = w.pass_answer(&d);
        d = decision(w.apply(&d, i)?, "drive")?;
        walked += 1;
    }
    let seat = d.seat;
    let mut tap = 0;
    for s in 0..p.seats {
        for _ in 0..p.perms {
            let o = w.create_in(s, sp::VANILLA, zone::battlefield(N))?;
            if s == seat && tap == 0 {
                tap = o;
            }
        }
    }
    let round = |i: u16| (i % u16::from(p.seats)) as u8;
    for (count, card) in [
        (p.effects, sp::ANTHEM),
        (p.triggers, sp::WATCHER),
        (p.replacements, sp::SHIELD),
    ] {
        for i in 0..count {
            w.create_in(round(i), card, zone::battlefield(N))?;
        }
    }
    for i in 0..p.yard {
        let s = round(i);
        let to = if i % 2 == 0 {
            zone::graveyard(usize::from(s))
        } else {
            zone::exile(N)
        };
        w.create_in(s, sp::VANILLA, to)?;
    }
    let d = w.step()?;
    if d.kind != DecisionKind::Priority {
        return Err(Error::at("scale: re-pose", d.kind));
    }
    Ok((w, d, tap))
}

/// Runs op `op` `n` times at point `p`'s position.
pub fn scale_run(op: ScaleOp, p: &Point, n: u64) -> Result<Run, Error> {
    let (mut w, d, tap) = scale_position(p)?;
    let mut snap = ScaleWorld::blank()?;
    snap.copy_from(&w);
    let seat = d.seat;
    armed(|| {
        let mut work = 0u64;
        let mut cur = d;
        for _ in 0..n {
            if op.restores() {
                w.copy_from(&snap);
            }
            match op {
                ScaleOp::Restore => {}
                ScaleOp::Pass => {
                    decision(w.apply(&d, 0)?, "pass")?;
                }
                ScaleOp::Turn => {
                    let i = w.pass_answer(&cur);
                    match w.apply(&cur, i)? {
                        Outcome::Decision(next) => cur = next,
                        _ => {
                            w.copy_from(&snap);
                            cur = d;
                            work += 1;
                        }
                    }
                }
                ScaleOp::Tap => {
                    w.act(&[Event::new(K::Tap, 0).with_a(tap)])?;
                    w.step()?;
                }
                ScaleOp::Anthem => {
                    w.create_in(seat, sp::ANTHEM, zone::battlefield(N))?;
                    w.step()?;
                }
                ScaleOp::Enter => {
                    w.create_in(seat, sp::VANILLA, zone::battlefield(N))?;
                    w.with(gx_core::control::trigger::hook)
                        .map_err(Error::of("trigger hook"))?;
                    w.step()?;
                }
                ScaleOp::Legal => {
                    work = u64::from(black_box(w.enumerate(&d)?));
                }
            }
        }
        Ok(work)
    })
}

/// The point [`sp::BASE`] at this layout's seat count.
const SCALE_BASE: Point = Point {
    seats: N as u8,
    ..sp::BASE
};

/// `scale_restore` at the base point.
pub fn scale_restore(n: u64) -> Result<Run, Error> {
    scale_run(ScaleOp::Restore, &SCALE_BASE, n)
}
/// `scale_pass` at the base point.
pub fn scale_pass(n: u64) -> Result<Run, Error> {
    scale_run(ScaleOp::Pass, &SCALE_BASE, n)
}
/// `scale_turn` at the base point.
pub fn scale_turn(n: u64) -> Result<Run, Error> {
    scale_run(ScaleOp::Turn, &SCALE_BASE, n)
}
/// `scale_tap` at the base point.
pub fn scale_tap(n: u64) -> Result<Run, Error> {
    scale_run(ScaleOp::Tap, &SCALE_BASE, n)
}
/// `scale_anthem` at the base point.
pub fn scale_anthem(n: u64) -> Result<Run, Error> {
    scale_run(ScaleOp::Anthem, &SCALE_BASE, n)
}
/// `scale_enter` at the base point.
pub fn scale_enter(n: u64) -> Result<Run, Error> {
    scale_run(ScaleOp::Enter, &SCALE_BASE, n)
}
/// `scale_legal` at the base point.
pub fn scale_legal(n: u64) -> Result<Run, Error> {
    scale_run(ScaleOp::Legal, &SCALE_BASE, n)
}

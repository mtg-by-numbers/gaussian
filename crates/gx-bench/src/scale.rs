// The scaling benches at one layout, included by `transition.rs` after
// `benches.rs` (St, Dv, N, Scratch, World's imports in scope). Each builds
// one board of a sweep (`crate::scale_prog::Point`) in a started pass-only
// game, then runs one op `n` times armed (docs/bench/scaling.md).

use crate::scale_prog::{self as sp, Point, ScaleBook, ScaleOp};

/// Library cards per seat: enough that a 1,000-decision walk ends no game.
const SCALE_LIB: usize = 60;
/// Passes walked from the first decision before the board is built.
const SCALE_DRIVE: usize = 120;
/// Alternating clear Tap/Untap events per `act_clear` / `emit_clear` unit (even so the state is unchanged).
const CLEAR_EVENTS: u32 = 64;
/// Attackers and blockers paired in `scale_combat` (10 against 10).
const COMBAT_PAIR: u32 = 10;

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
        // A copied state may be a sibling at this list's tag (04 "Flow").
        gx_core::legal::clear_tag(&mut self.x.legal_tag);
    }

    fn act(&mut self, evs: &[Event]) -> Result<Acted, Error> {
        let mut pcx = PullCx::new(&self.book, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, evs, &[], &[])
            .map_err(Error::of("act"))
    }

    /// Rows of the links pool in use.
    pub fn used_link_rows(&self) -> usize {
        let r = &self.g;
        gx_core::marks::used_rows(&r.links_free, r.links.len()).count()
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

    fn find_legal(
        &mut self,
        d: &Decision,
        pred: impl Fn(u32) -> bool,
    ) -> Result<Option<u16>, Error> {
        self.with(|cx| {
            let f = cx.frame(d.frame)?;
            let n = gx_core::legal::fill(cx, f, d.kind) as usize;
            let list = cx.env.legal.get(..n.min(cx.env.legal.len()))?;
            Some(list.iter().position(|&c| pred(c)).map(|i| i as u16))
        })
        .ok_or_else(|| Error::at("scale_combat: legal", d.kind))
    }

    fn run_layers(&mut self, seat: u8) -> Result<(), Error> {
        for _ in 0..8 {
            self.create_in(seat, sp::ANTHEM, zone::battlefield(N))?;
        }
        self.create_in(seat, sp::SETTER, zone::battlefield(N))?;
        self.step()?;
        Ok(())
    }

    fn run_act_clear(&mut self, tap: u32) -> Result<(), Error> {
        for i in 0..CLEAR_EVENTS {
            let kind = if i % 2 == 0 { K::Tap } else { K::Untap };
            self.act(&[Event::new(kind, 0).with_a(tap)])?;
        }
        Ok(())
    }

    fn run_emit_clear(&mut self, tap: u32) -> Result<(), Error> {
        for i in 0..CLEAR_EVENTS {
            let kind = if i % 2 == 0 { K::Tap } else { K::Untap };
            emit::<NoJournal, (), St>(
                &mut self.g,
                &mut self.d,
                &mut (),
                &Event::new(kind, 0).with_a(tap),
                &[],
            )
            .map_err(Error::of("emit"))?;
        }
        Ok(())
    }

    /// Walks pass-only turns from `seat`'s precombat main phase until `seat`'s
    /// next precombat main phase priority so creatures lose summoning sickness.
    fn advance_full_turn(&mut self, mut d: Decision, seat: u8) -> Result<Decision, Error> {
        let mut left_main = false;
        for _ in 0..10_000 {
            let i = self.pass_answer(&d);
            d = decision(self.apply(&d, i)?, "scale_combat: turn")?;
            let active = self.g.header.seat_fields[2];
            let cursor = EmitStore::regions(&mut *self.g).turn_plan.cursor;
            if active != seat || cursor != gx_core::control::step::id::MAIN1 {
                left_main = true;
            }
            if left_main
                && d.kind == DecisionKind::Priority
                && d.seat == seat
                && active == seat
                && cursor == gx_core::control::step::id::MAIN1
            {
                return Ok(d);
            }
        }
        Err(Error::at("scale_combat: turn", "no next main1"))
    }

    fn combat_pass_until(
        &mut self,
        mut d: Decision,
        want: DecisionKind,
        at: &'static str,
    ) -> Result<Decision, Error> {
        for _ in 0..64 {
            if d.kind == want {
                return Ok(d);
            }
            if d.kind != DecisionKind::Priority {
                return Err(Error::at(at, d.kind));
            }
            d = decision(self.apply(&d, 0)?, at)?;
        }
        Err(Error::at(at, d.kind))
    }

    fn combat_declare_attackers(
        &mut self,
        mut d: Decision,
        def: u8,
    ) -> Result<(Decision, u32), Error> {
        use gx_core::control::combat::split;
        use gx_core::legal::{arg_of, class, class_of};
        let target = u32::from(def);
        let mut attacked = 0u32;
        while d.kind == DecisionKind::DeclareAttackers && attacked < COMBAT_PAIR {
            let Some(idx) = self.find_legal(&d, |c| {
                class_of(c) == class::ATTACK && split(arg_of(c)).1 == target
            })?
            else {
                break;
            };
            d = decision(self.apply(&d, idx)?, "scale_combat: attack")?;
            attacked += 1;
        }
        if d.kind == DecisionKind::DeclareAttackers {
            let done = self
                .find_legal(&d, |c| class_of(c) == class::DONE)?
                .ok_or_else(|| Error::at("scale_combat: attack done", d.kind))?;
            d = decision(self.apply(&d, done)?, "scale_combat: attack done")?;
        }
        if attacked == 0 {
            return Err(Error::at("scale_combat: no attackers", d.kind));
        }
        Ok((d, attacked))
    }

    fn combat_declare_blockers(
        &mut self,
        mut d: Decision,
        attacked: u32,
    ) -> Result<(Decision, u32), Error> {
        use gx_core::control::combat::split;
        use gx_core::legal::{arg_of, class, class_of};
        let mut blocked = 0u32;
        for row in 0..attacked {
            if d.kind != DecisionKind::DeclareBlockers {
                break;
            }
            let Some(idx) = self.find_legal(&d, |c| {
                class_of(c) == class::BLOCK && split(arg_of(c)).1 == row
            })?
            else {
                break;
            };
            d = decision(self.apply(&d, idx)?, "scale_combat: block")?;
            blocked += 1;
        }
        if d.kind == DecisionKind::DeclareBlockers {
            let done = self
                .find_legal(&d, |c| class_of(c) == class::DONE)?
                .ok_or_else(|| Error::at("scale_combat: block done", d.kind))?;
            d = decision(self.apply(&d, done)?, "scale_combat: block done")?;
        }
        Ok((d, blocked))
    }

    fn combat_to_damage(&mut self, mut d: Decision) -> Result<Decision, Error> {
        for _ in 0..64 {
            if d.kind != DecisionKind::Priority {
                return Err(Error::at("scale_combat: damage", d.kind));
            }
            if EmitStore::regions(&mut *self.g).turn_plan.cursor
                == gx_core::control::step::id::DAMAGE
            {
                return Ok(d);
            }
            d = decision(self.apply(&d, 0)?, "scale_combat: damage")?;
        }
        Err(Error::at("scale_combat: no damage step", d.kind))
    }

    fn run_combat(&mut self, d: Decision, seat: u8, seats: u8) -> Result<u64, Error> {
        let def = (seat + 1) % seats;
        let d = self.combat_pass_until(
            d,
            DecisionKind::DeclareAttackers,
            "scale_combat: to attack",
        )?;
        let (d, attacked) = self.combat_declare_attackers(d, def)?;
        let d = self.combat_pass_until(
            d,
            DecisionKind::DeclareBlockers,
            "scale_combat: to block",
        )?;
        let (d, blocked) = self.combat_declare_blockers(d, attacked)?;
        if blocked != attacked {
            return Err(Error::at("scale_combat: blocked", blocked));
        }
        self.combat_to_damage(d)?;
        Ok(u64::from(attacked))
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
    // One used row per (value): `LINK_BY_VALUE` keeps each its own row.
    for i in 0..p.links {
        let ev = Event::new(K::LinkSet, 0)
            .with_a(tap)
            .with_b(u32::from(gx_core::marks::link::SPENT_WU) | (u32::from(i) + 1) << 16)
            .with_cause(gx_state::event::emit::LINK_BY_VALUE);
        w.act(&[ev])?;
    }
    let d = w.step()?;
    if d.kind != DecisionKind::Priority {
        return Err(Error::at("scale: re-pose", d.kind));
    }
    Ok((w, d, tap))
}

/// Runs op `op` `n` times at point `p`'s position.
pub fn scale_run(op: ScaleOp, p: &Point, n: u64) -> Result<Run, Error> {
    let (mut w, mut d, tap) = scale_position(p)?;
    let seat = d.seat;
    match op {
        ScaleOp::Combat => {
            if p.triggers > 0 || p.replacements > 0 {
                return Err(Error::at(
                    "scale_combat: point",
                    "triggers or replacements present",
                ));
            }
            d = w.advance_full_turn(d, seat)?;
        }
        ScaleOp::Restore
        | ScaleOp::Pass
        | ScaleOp::Turn
        | ScaleOp::Tap
        | ScaleOp::Anthem
        | ScaleOp::Enter
        | ScaleOp::Legal
        | ScaleOp::Layers
        | ScaleOp::ActClear
        | ScaleOp::EmitClear => {}
    }
    let mut snap = ScaleWorld::blank()?;
    snap.copy_from(&w);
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
                ScaleOp::Layers => w.run_layers(seat)?,
                ScaleOp::ActClear => w.run_act_clear(tap)?,
                ScaleOp::EmitClear => w.run_emit_clear(tap)?,
                ScaleOp::Combat => {
                    work = w.run_combat(d, seat, p.seats)?;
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
/// `scale_layers` at the base point.
pub fn scale_layers(n: u64) -> Result<Run, Error> {
    scale_run(ScaleOp::Layers, &SCALE_BASE, n)
}
/// `scale_act_clear` at the base point.
pub fn scale_act_clear(n: u64) -> Result<Run, Error> {
    scale_run(ScaleOp::ActClear, &SCALE_BASE, n)
}
/// `scale_emit_clear` at the base point.
pub fn scale_emit_clear(n: u64) -> Result<Run, Error> {
    scale_run(ScaleOp::EmitClear, &SCALE_BASE, n)
}
/// `scale_combat` at the base point.
pub fn scale_combat(n: u64) -> Result<Run, Error> {
    scale_run(ScaleOp::Combat, &SCALE_BASE, n)
}

// The `leave` bench at one layout, included by `transition.rs` after
// `statics_dirty.rs` (`St`, `Dv`, `N`, `Scratch`, `lay`, `fk`, `Event`, `K`,
// `emit`, `armed`, `Error`, `Run`, `NoJournal`, `Xoshiro256`, `ObjRef`, `zone`,
// `Cause`, `Pos`, `pack_dest`, `Ctx`, `Env`, `StoreRng`, `step`, `apply`,
// `game`, `Setup`, `Outcome`, `DecisionKind` in scope). The board is case (b) of
// `gx-core`'s `tests/leave_rows.rs` (#466, CR 800.4a): seat 1 owns a creature,
// controls seat 2's through a layer-2 control effect and is lent seat 3's.
// Its measured body restores that board (a store copy) and has seat 1 concede
// through `control::game::leave` (CR 104.3a), so each iteration concedes once.

use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::store::d06_layers::CeRecord;
use gx_view::ce::part as cpart;

/// The leave bench's creature card.
const LEAVE_BEAR: u16 = 101;
/// Routine of a layer-2 "gain control of it" to the effect's controller.
const LEAVE_STEAL: u16 = 7;
/// The conceding seat.
const LEAVER: u8 = 1;

/// Invented cards: a 2/2; routine [`LEAVE_STEAL`] gives control to its controller.
struct LeaveCards;

impl cpart::Program for LeaveCards {
    /// No part of the program is rare (`gx_prog::rare`): no dungeon, Saga, state trigger and the like.
    fn rare(&self) -> u32 {
        0
    }
    fn face(&self, card: u16, _face: u8) -> cpart::Face {
        if card != LEAVE_BEAR {
            return cpart::Face::default();
        }
        cpart::Face {
            types: 1 << 3,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..cpart::Face::default()
        }
    }
    fn statics(&self, _card: u16, _face: u8) -> &[cpart::Static] {
        &[]
    }
    fn part(&self, routine: u16, i: u8) -> Option<cpart::Part> {
        (routine == LEAVE_STEAL && i == 0).then_some(cpart::Part {
            ext: 0,
            layer: cpart::layer::L2,
            op: cpart::Op::Control,
            arg: cpart::Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: cpart::Filter::SELF,
        })
    }
}

static LEAVE_PROG: LeaveCards = LeaveCards;

/// A four-seat game and the case (b) board on it.
struct LeaveWorld {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
}

impl LeaveWorld {
    fn step(&mut self) -> Result<Outcome, Error> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &LEAVE_PROG, &mut *self.x);
        step::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env)
            .map_err(Error::of("step"))
    }

    fn create(&mut self, next: &mut u16, owner: u8, ctl: u8) -> Result<ObjRef, Error> {
        let slot = *next;
        *next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(LEAVE_BEAR) | u32::from(owner) << 24);
        let r = emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[])
            .map_err(Error::of("create"))?;
        self.g.slots[usize::from(r.slot)].set_controller(ctl);
        Ok(r)
    }

    /// A resolved "gain control of `o`" effect controlled by `ctl` (613.1b).
    fn steal(&mut self, o: ObjRef, ctl: u8) -> Result<(), Error> {
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine: LEAVE_STEAL,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut p = [0u16; RECORD_WORDS];
        if !record_to_words(&r, &mut p) {
            return Err(Error::at("steal", "record"));
        }
        let ev = Event::new(K::CeAdd, 0).with_c(0);
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &p)
            .map_err(Error::of("steal"))?;
        Ok(())
    }

    /// Seats `mask` concede (CR 104.3a) through `control::game::leave`.
    fn leave(&mut self, mask: u8) -> Result<bool, Error> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &LEAVE_PROG, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        game::leave(&mut cx, mask).map_err(Error::of("leave"))
    }
}

/// Builds the board at the first priority decision (unarmed setup).
fn leave_world() -> Result<LeaveWorld, Error> {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(11));
    let mut w = LeaveWorld {
        g,
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
    };
    let deck: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
    let decks: [&[u16]; N] = [&deck; N];
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &LEAVE_PROG, &mut *w.x);
        let mut log = ();
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .map_err(Error::of("start"))?;
    }
    let mut o = w.step()?;
    for _ in 0..200 {
        match o {
            Outcome::Decision(d) if d.kind != DecisionKind::Priority => {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &LEAVE_PROG, &mut *w.x);
                o = apply::<NoJournal, (), St, StoreRng>(
                    &mut w.g, &mut w.d, &mut (), &mut env, d.tag, 0,
                )
                .map_err(Error::of("apply"))?;
            }
            _ => break,
        }
    }
    let mut next = 500u16;
    w.create(&mut next, LEAVER, LEAVER)?;
    let stolen = w.create(&mut next, 2, 2)?;
    w.steal(stolen, LEAVER)?;
    let lent = w.create(&mut next, 3, LEAVER)?;
    // Settle the store controller with layer 2 (the SBA hook's sync).
    let mut out = w.step()?;
    for _ in 0..8 {
        if w.g.slots[usize::from(stolen.slot)].controller() == LEAVER {
            break;
        }
        let Outcome::Decision(d) = out else { break };
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &LEAVE_PROG, &mut *w.x);
        out = apply::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env, d.tag, 0)
            .map_err(Error::of("settle"))?;
    }
    if w.g.slots[usize::from(stolen.slot)].controller() != LEAVER
        || w.g.slots[usize::from(lent.slot)].controller() != LEAVER
    {
        return Err(Error::at("leave_world", "board not settled"));
    }
    Ok(w)
}

/// `leave`: restore the case (b) board (a store copy), then seat 1 concedes
/// (its stolen permanent returns, its lent one is exiled, CR 800.4a).
pub fn leave(n: u64) -> Result<Run, Error> {
    let snap = leave_world()?;
    let mut w = leave_world()?;
    armed(|| {
        let mut work = 0u64;
        for _ in 0..n {
            fk::copy_store(&snap.g, &mut w.g);
            *w.d = *snap.d;
            if w.leave(1 << LEAVER)? {
                work += 1;
            }
        }
        Ok(work)
    })
}

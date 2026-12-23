//! `commander::start_choosing` (W11, issue 688): the twin of
//! `game::start_choosing` for a Commander game. The winner of the random
//! result chooses the starting seat (CR 103.1) through one `Choose` listing
//! every live seat, nothing is dealt before the answer (CR 103.5), and the
//! commanders are created in the command zone and designated exactly as
//! `commander::start_with` does (CR 903.6, 408.3).

gx_alloc::install!();

use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, apply, commander, step};
use gx_state::event::{EmitStore, Event, EventKind as K, Purpose, SourceFlag, designation};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone;
use gx_view::derive::NoProgram;

type St = n4::Store;
type Dv = n4::Derived;

const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

/// A tape-like source: `seat` wins the random result, shuffles keep order.
struct Fixed {
    seat: u32,
}

impl ChanceSource for Fixed {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _p: Purpose, bound: u32) -> Result<u32, ChanceError> {
        Ok(self.seat % bound)
    }
    fn shuffle(&mut self, order: &mut [u16]) -> Result<(), ChanceError> {
        for (i, o) in order.iter_mut().enumerate() {
            *o = i as u16;
        }
        Ok(())
    }
}

struct Log {
    ev: Box<[Event]>,
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

/// What a start leaves: the command zone's (card, owner, designation bits)
/// per seat, the number of `Designate` events, and the first decision.
struct Started {
    command: Vec<Vec<(u16, u8, u8)>>,
    designates: usize,
    first: Decision,
    g: Box<St>,
    d: Box<Dv>,
    log: Log,
}

fn start(choosing: bool) -> (Started, Fixed) {
    let mut src = Fixed { seat: 2 };
    let mut x = Box::new(Scratch::ZERO);
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(5));
    let mut d = Box::new(Dv::ZERO);
    let mut log = Log {
        ev: vec![Event::new(K::GameSetup, 0); 4096].into_boxed_slice(),
        n: 0,
    };
    let decks: [&[u16]; 4] = [&DECK; 4];
    let cmdrs: [&[u16]; 4] = [&[401], &[402, 403], &[404], &[405]];
    let setup = Setup {
        decks: &decks,
        life: 40,
        format: 0,
    };
    let first = {
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        let armed = gx_alloc::check::arm();
        {
            let mut cx = Ctx::<Full, dyn FullLog, St, Fixed>::new(&mut g, &mut d, &mut log, &mut env);
            if choosing {
                commander::start_choosing(&mut cx, &setup, &cmdrs, Options::DEFAULT).unwrap();
            } else {
                commander::start_with(&mut cx, &setup, &cmdrs, Options::DEFAULT).unwrap();
            }
        }
        let o = step::<Full, dyn FullLog, St, Fixed>(&mut g, &mut d, &mut log, &mut env).unwrap();
        assert_eq!(armed.disarm(), 0, "no allocation");
        match o {
            Outcome::Decision(dec) => dec,
            other => panic!("expected a decision, got {other:?}"),
        }
    };
    let command = (0..4)
        .map(|s| {
            let r = (*g).regions();
            zone::segment(r.order, r.zones, r.index, zone::command(4))
                .iter()
                .map(|&i| {
                    let x = &r.slots[i as usize];
                    (x.card, x.owner(), x.cmdr & 3)
                })
                .filter(|&(_, owner, _)| usize::from(owner) == s)
                .collect()
        })
        .collect();
    let designates = log
        .ev
        .iter()
        .take(log.n)
        .filter(|e| {
            e.event_kind() == Some(K::Designate) && (e.c() & 0xff) as u8 == designation::COMMANDER
        })
        .count();
    (
        Started {
            command,
            designates,
            first,
            g,
            d,
            log,
        },
        src,
    )
}

/// CR 103.1, 903.6, 408.3: `start_choosing` poses the toss winner (seat 2)
/// one `Choose` over the four seats before any hand is dealt, and the
/// commanders are in the command zone as after `start_with`, whose first
/// decision is the first mulligan.
#[test]
fn the_choice_is_posed_and_the_commanders_are_created_as_start_with_does() {
    let (plain, _) = start(false);
    let (asked, mut src) = start(true);
    assert_eq!(plain.first.kind, DecisionKind::Mulligan);
    let d = asked.first;
    assert_eq!((d.kind, d.seat, d.answerer), (DecisionKind::Choose, 2, 2));
    assert_eq!(d.count, 4, "every live seat is listed");
    assert_eq!(asked.command, plain.command, "the same command zones");
    assert_eq!(asked.designates, plain.designates);
    assert_eq!(asked.designates, 5, "five commanders designated");
    assert_eq!(asked.g.zone_slots(zone::hand(0)).len(), 0, "nothing dealt");
    let mut g = asked.g;
    let mut dv = asked.d;
    let mut log = asked.log;
    let mut x = Box::new(Scratch::ZERO);
    let mut env = Env::new(&mut src, &NoProgram, &mut *x);
    let o = apply::<Full, dyn FullLog, St, Fixed>(&mut g, &mut dv, &mut log, &mut env, d.tag, 1).unwrap();
    let Outcome::Decision(m) = o else {
        panic!("expected the first mulligan")
    };
    assert_eq!(
        (m.kind, m.seat),
        (DecisionKind::Mulligan, 1),
        "seat 1 starts"
    );
    assert_eq!(g.zone_slots(zone::hand(0)).len(), 7, "103.5: hands dealt");
}

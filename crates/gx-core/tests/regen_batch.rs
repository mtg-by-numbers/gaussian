//! Two regeneration shields on one attacker in one batch (CR 701.19a,
//! 614.8; docs/hld/07-replacement.md "Shields"): each shield replaces its own
//! `Destroy` row, so the first taps the creature, clears its damage and removes
//! it from combat, and the second — the creature is out of combat by then —
//! stages no second `RemoveFromCombat` (the fold rejects a non-combatant) and
//! the batch commits. Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act::{self, Acted, Proposal, observe::NoObserve};
use gx_core::control::game::{self, Setup};
use gx_core::control::replace as rframe;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::replace::{self, result};
use gx_state::event::emit::{SHIELD_WORDS, combat_at, shield_flag};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::repl_index;

type St = n4::Store;
type Dv = n4::Derived;

const UNIT: u16 = 101;
const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];

struct Cards;

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card == UNIT {
            return Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            };
        }
        Face::default()
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _part: u8) -> Option<Part> {
        None
    }
}

static PROG: Cards = Cards;

struct Log {
    ev: [Event; 8192],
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

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

impl W {
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let o = w.step();
        let mut o = o;
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else { break };
            if d.kind == DecisionKind::Priority {
                break;
            }
            o = w.apply(&d, 0);
        }
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    fn create(&mut self, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(n4::N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(UNIT) | u32::from(owner) << 24);
        let r = self.em(ev);
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        r
    }

    fn add_shield(&mut self, sh: Shield) -> usize {
        let mut words = [0u16; SHIELD_WORDS];
        let add = replace::add_event(&*self.g, &sh, &mut words, 0, 0).expect("free shield row");
        let row = add.c() as usize;
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        let out = act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            &[add],
            &[],
            &words,
        )
        .expect("act ShieldAdd");
        assert!(matches!(out, Acted::Done { emitted: 1, .. }));
        row
    }

    /// The batch driven to its end, each replacement choice answered with its
    /// first candidate (the two shields are interchangeable), as a `Result`:
    /// the two-destroy batch must commit, so a fold that rejects a row is
    /// reported rather than panicking in the harness.
    fn act_batch(&mut self, rows: &[Event]) -> Result<Acted, act::ActError> {
        let p = Proposal {
            events: rows,
            own: &[],
            payload: &[],
        };
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        let mut out = act::act_observed::<Full, dyn FullLog, St, _>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            p,
            &mut NoObserve,
        )?;
        for _ in 0..8 {
            if !matches!(out, Acted::Suspended { .. }) {
                return Ok(out);
            }
            let entry = self.first_candidate();
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &PROG, &mut *self.x);
            out = rframe::answer::<Full, dyn FullLog, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut *self.log,
                &mut env,
                entry,
            )?;
        }
        unreachable!("a two-row batch answers at most two choices")
    }

    /// The open `Replace` frame's first candidate entry (07 "Replace frame
    /// step").
    fn first_candidate(&mut self) -> u16 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        let mut cx =
            Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut self.g, &mut self.d, &mut *self.log, &mut env);
        let f = cx.top().expect("a Replace frame");
        assert_eq!(f.kind, gx_core::control::FrameKind::Replace);
        let mut m = rframe::choices(&mut *self.g, f);
        let i = repl_index::first(&m).expect("at least one candidate");
        repl_index::remove(&mut m, i);
        i as u16
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[usize::from(o.slot)].zone
    }

    fn shield_free(&self, row: usize) -> bool {
        self.g.shields_free[row / 32] & (1 << (row % 32)) != 0
    }

    fn in_combat(&self, o: ObjRef) -> bool {
        let n = usize::from(u16::from_le_bytes([
            self.g.combat[combat_at::N_COMBATANTS],
            self.g.combat[combat_at::N_COMBATANTS + 1],
        ]));
        self.g.combatants[..n.min(self.g.combatants.len())]
            .iter()
            .any(|c| c.obj != 0 && ObjRef::from_u32(c.obj).slot == o.slot)
    }

    fn kinds_since(&self, from: usize) -> Vec<K> {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .filter_map(Event::event_kind)
            .collect()
    }
}

fn regen_shield(recipient: ObjRef, source: ObjRef, controller: u8) -> Shield {
    Shield {
        recipient: recipient.to_u32(),
        source: source.to_u32(),
        remaining: 1,
        bits_controller: controller,
        flags: shield_flag::REGENERATION | shield_flag::ONCE,
        ..Shield::ZERO
    }
}

fn destroy(o: ObjRef, owner: usize) -> Event {
    Event::zone_move(
        0,
        o.to_u32(),
        pack_dest(zone::graveyard(owner), Pos::Top),
        Cause::Destroy,
    )
}

/// CR 701.19a: an attacking creature with two regeneration shields and one
/// batch of two `Destroy` rows regenerates twice: the batch commits (no
/// `BadOperand` from a second `RemoveFromCombat`), the creature stays on the
/// battlefield tapped with no damage, out of combat, and both shields are
/// spent.
#[test]
fn two_shields_replace_two_destroys_of_an_attacker_in_one_batch() {
    let mut w = W::new(7);
    let unit = w.create(0);
    w.em(Event::new(K::DeclareAttacker, 0)
        .with_a(unit.to_u32())
        .with_b(1));
    assert!(w.in_combat(unit));
    let a = w.add_shield(regen_shield(unit, unit, 0));
    let b = w.add_shield(regen_shield(unit, unit, 0));

    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let out = w.act_batch(&[destroy(unit, 0), destroy(unit, 0)]);
    assert_eq!(armed.disarm(), 0, "the batch allocated");
    let out = out.unwrap_or_else(|e| panic!("the two-destroy batch must commit: {e:?}"));

    assert!(
        matches!(out, Acted::Done { result: r, .. } if r & result::INSTEAD != 0 && r & result::PREVENTED == 0),
        "expected Done with INSTEAD only, got {out:?}"
    );
    let slot = &w.g.slots[usize::from(unit.slot)];
    assert_eq!(
        w.zone(unit),
        zone::battlefield(n4::N),
        "stays on battlefield"
    );
    assert_ne!(slot.status & status::TAPPED, 0, "tapped by regeneration");
    assert_eq!(slot.damage, 0, "all damage cleared");
    assert!(!w.in_combat(unit), "removed from combat table");
    assert!(w.shield_free(a) && w.shield_free(b), "both shields spent");

    let kinds = w.kinds_since(from);
    assert_eq!(
        kinds.iter().filter(|&&k| k == K::ShieldUse).count(),
        2,
        "both shields used: {kinds:?}"
    );
    assert_eq!(
        kinds.iter().filter(|&&k| k == K::RemoveFromCombat).count(),
        1,
        "one leave-combat row, the second destroy stages none: {kinds:?}"
    );
    assert_eq!(
        kinds.iter().filter(|&&k| k == K::Tap).count(),
        1,
        "the first regeneration taps, the second does not tap again: {kinds:?}"
    );
    assert!(
        !kinds.contains(&K::ZoneMove),
        "both destructions were replaced: {kinds:?}"
    );
}

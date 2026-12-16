//! Replacements a resolving spell creates over one object, for the turn
//! (CR 614.1a, 614.6, 615.1a, 400.7, 514.2): "if it would die this turn, exile
//! it instead" and "prevent all combat damage that would be dealt to it this
//! turn" are body shield rows served by the definitions `gx-compile` builds for
//! the spell (`Row::created`), so the program here serves exactly those.
//! Every engine call that is measured runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::{self, types::CREATURE};
use gx_compile::replace as c;
use gx_core::act::{self, Acted, Proposal, observe::NoObserve};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::replace::{self, result};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, ObjRef as IrRef, ObjSet};
use gx_ir::shield::PreventToObject;
use gx_prog::op::{Instr, Opcode};
use gx_state::event::emit::{DEALT_COMBAT, SHIELD_WORDS, shield_flag};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::repl_index::ReplDef;

type St = n4::Store;
type Dv = n4::Derived;

const UNIT: u16 = 101;
const DECK: [u16; 12] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
/// The spell routine ids the program serves (a spell's is its card id).
const R_EXILE: u16 = 201;
const R_PREVENT_COMBAT: u16 = 202;
const R_LEAVE_EXILE: u16 = 203;

/// The row a one-effect instant compiles to.
fn compiled(e: Effect) -> layout::Row {
    let card = Card {
        types: vec![CardType::Instant],
        abilities: vec![Ability::Spell(Body {
            targets: Vec::new(),
            effects: vec![e],
            ..Default::default()
        })],
        ..Card::default()
    };
    layout::compile(&card, &Subtypes::default()).expect("the spell compiles")
}

/// The one definition the compiled spell serves, as the view reads it.
fn def_of(e: Effect) -> ReplDef {
    let row = compiled(e);
    // The routine stages one SHIELD row per object (D-M1S-3).
    let ops: Vec<Opcode> = row
        .ops
        .iter()
        .map(|o| Instr::decode(*o).expect("valid op").op)
        .collect();
    assert!(ops.contains(&Opcode::Shield), "{ops:?}");
    let [d] = row.created.as_slice() else {
        panic!("one created definition")
    };
    ReplDef {
        kind: match d.kind {
            c::kind::DAMAGE_DEALT => K::DamageDealt,
            c::kind::ZONE_MOVE => K::ZoneMove,
            k => panic!("kind {k}"),
        },
        zq: d.zq,
        qualifier: d.qualifier,
        class: d.class,
        flags: d.flags,
        routine: d.routine,
        affected: d.affected,
        source: d.source,
    }
}

fn this() -> ObjSet {
    ObjSet::One(IrRef::Source)
}

struct Cards {
    exile: ReplDef,
    prevent_combat: ReplDef,
    leave_exile: ReplDef,
}

impl Cards {
    fn new() -> Cards {
        Cards {
            exile: def_of(Effect::DieExileThisTurn(this())),
            prevent_combat: def_of(Effect::PreventToObject(Box::new(PreventToObject {
                set: this(),
                combat_only: true,
            }))),
            leave_exile: def_of(Effect::LeaveExileNext(this())),
        }
    }
}

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        if card == UNIT {
            return Face {
                types: CREATURE,
                power: 2,
                toughness: 3,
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
    fn has_repl_routines(&self) -> bool {
        true
    }
    fn repl_routine(&self, r: u16) -> Option<ReplDef> {
        match r {
            R_EXILE => Some(self.exile),
            R_PREVENT_COMBAT => Some(self.prevent_combat),
            R_LEAVE_EXILE => Some(self.leave_exile),
            _ => None,
        }
    }
}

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
    prog: Cards,
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
    /// The option taken at a CR 616.1 choice among replacements.
    pick: u16,
    /// The counts of the options each such choice offered.
    offered: Vec<u16>,
}

impl W {
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            prog: Cards::new(),
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
            pick: 0,
            offered: Vec::new(),
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &w.prog, &mut *w.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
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
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
        w
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        apply::<Full, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            let i = if self.posing(&d) == Some(FrameKind::Replace) {
                self.offered.push(d.count);
                self.pick
            } else {
                0
            };
            o = self.apply(&d, i);
        }
        panic!("no stop");
    }

    /// Runs to the state-based action check.
    fn next_check(&mut self) -> Outcome {
        let Outcome::Decision(d) = self.step() else {
            panic!("no decision");
        };
        let first = self.log.n;
        let o = self.apply(&d, 0);
        self.until(o, |w, d| {
            w.posing(d) == Some(FrameKind::Sba)
                || (d.kind == DecisionKind::Priority && w.log.n > first && w.ran_step(first))
        })
    }

    fn ran_step(&self, from: usize) -> bool {
        self.log.ev[from..self.log.n.min(8192)]
            .iter()
            .any(|e| e.event_kind() == Some(K::StepBegin))
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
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

    /// The row a spell's `SHIELD obj, #ALL` stages (D-M1S-3): a body row whose
    /// rider is the routine id.
    fn add_body(&mut self, recipient: ObjRef, rider: u16) -> usize {
        self.add_shield(Shield {
            recipient: recipient.to_u32(),
            source: recipient.to_u32(),
            remaining: 0xFFFF,
            rider,
            flags: shield_flag::BODY,
            ..Shield::ZERO
        })
    }

    fn add_shield(&mut self, sh: Shield) -> usize {
        let mut words = [0u16; SHIELD_WORDS];
        let add = replace::add_event(&*self.g, &sh, &mut words, 0, 0).expect("free shield row");
        let row = add.c() as usize;
        let mut pcx = PullCx::new(&self.prog, &mut *self.x);
        let out = act::act::<Full, Log, St>(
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

    fn act_batch(&mut self, rows: &[Event]) -> Acted {
        let p = Proposal {
            events: rows,
            own: &[],
            payload: &[],
        };
        let mut pcx = PullCx::new(&self.prog, &mut *self.x);
        act::act_observed::<Full, Log, St, _>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut pcx,
            p,
            &mut NoObserve,
        )
        .expect("act batch")
    }

    fn zone(&self, o: ObjRef) -> u8 {
        self.g.slots[usize::from(o.slot)].zone
    }

    fn shield_free(&self, row: usize) -> bool {
        self.g.shields_free[row / 32] & (1 << (row % 32)) != 0
    }

    fn turn(&self) -> u32 {
        self.g.turn_plan.turn_no
    }

    /// Plays on, passing, until the turn number is `t`.
    fn play_to_turn(&mut self, t: u32) {
        let mut o = self.step();
        for _ in 0..20000 {
            if self.turn() >= t
                && let Outcome::Decision(d) = &o
                && d.kind == DecisionKind::Priority
            {
                return;
            }
            let Outcome::Decision(d) = o else {
                panic!("game ended")
            };
            o = self.apply(&d, 0);
        }
        panic!("turn {t} not reached");
    }
}

fn damage(o: ObjRef, n: u32) -> Event {
    Event::new(K::MarkDamage, 0).with_a(o.to_u32()).with_c(n)
}

/// CR 614.1a, 614.6: lethal damage after the spell resolves destroys the
/// creature through state-based actions (CR 704.5g); the recorded replacement
/// changes the destination of that move, so it is exiled, not put into the
/// graveyard.
#[test]
fn a_creature_that_would_die_is_exiled() {
    let mut w = W::new(1);
    let unit = w.create(0);
    w.add_body(unit, R_EXILE);
    w.em(damage(unit, 3));

    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);

    assert_eq!(w.zone(unit), zone::exile(n4::N), "exiled instead of dying");
}

/// The same lethal damage without the replacement: the graveyard (the setup
/// of the test above is not what exiles it).
#[test]
fn without_the_row_it_dies_to_the_graveyard() {
    let mut w = W::new(2);
    let unit = w.create(0);
    w.em(damage(unit, 3));
    w.next_check();
    assert_eq!(w.zone(unit), zone::graveyard(0));
}

/// CR 614.6: a replacement changes only the event it names. A creature with
/// less than lethal damage stays, and another creature that dies the same pass
/// goes to the graveyard (the row names its recipient only).
#[test]
fn only_the_named_creature_is_exiled() {
    let mut w = W::new(3);
    let unit = w.create(0);
    let other = w.create(0);
    w.add_body(unit, R_EXILE);
    w.em(damage(unit, 3));
    w.em(damage(other, 3));
    w.next_check();
    assert_eq!(w.zone(unit), zone::exile(n4::N));
    assert_eq!(w.zone(other), zone::graveyard(0));
}

/// CR 514.2, 400.7: the record ends at cleanup, so on a later turn the same
/// creature dies to the graveyard.
#[test]
fn next_turn_it_dies_normally() {
    let mut w = W::new(4);
    let unit = w.create(0);
    let row = w.add_body(unit, R_EXILE);
    assert!(!w.shield_free(row));
    let t = w.turn() + 1;
    w.play_to_turn(t);
    assert!(w.shield_free(row), "the row ended at cleanup");
    w.em(damage(unit, 3));
    w.next_check();
    assert_eq!(w.zone(unit), zone::graveyard(0), "dies normally later");
}

/// CR 400.7: a creature that left the battlefield and came back is a new
/// object; the record keyed to the old one does not touch it.
#[test]
fn a_new_incarnation_is_not_replaced() {
    let mut w = W::new(5);
    let unit = w.create(0);
    w.add_body(unit, R_EXILE);
    // To the hand (not a death), then back: a new object.
    let hand = pack_dest(zone::hand(0), Pos::Top);
    let in_hand = w.em(Event::zone_move(0, unit.to_u32(), hand, Cause::Effect));
    let bf = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let back = w.em(Event::zone_move(0, in_hand.to_u32(), bf, Cause::Effect));
    assert_ne!(back, unit, "a new incarnation");
    w.g.slots[usize::from(back.slot)].set_controller(0);
    w.em(damage(back, 3));
    w.next_check();
    assert_eq!(w.zone(back), zone::graveyard(0));
}

/// CR 616.1: the exile row and a regeneration shield replace the same
/// destruction. Which applies first is the affected object's controller's
/// choice; returns where the creature ended, whether the regeneration shield
/// was used up, and the options each choice offered.
fn regen_vs_exile(pick: u16) -> (u8, bool, Vec<u16>) {
    let mut w = W::new(6);
    w.pick = pick;
    let unit = w.create(0);
    w.add_body(unit, R_EXILE);
    let regen = w.add_shield(Shield {
        recipient: unit.to_u32(),
        source: unit.to_u32(),
        remaining: 1,
        flags: shield_flag::REGENERATION | shield_flag::ONCE,
        ..Shield::ZERO
    });
    w.em(damage(unit, 3));
    w.next_check();
    (w.zone(unit), w.shield_free(regen), w.offered.clone())
}

/// CR 616.1: the engine offers both replacements, and the creature's
/// controller chooses. Regeneration first saves the creature, so the exile row
/// never sees a death; the exile row first exiles it, and the regeneration
/// shield (it replaces a destruction that no longer happens) is not used.
#[test]
fn the_controller_chooses_between_exile_and_regeneration() {
    let (zone_a, regen_used_a, offered) = regen_vs_exile(0);
    assert_eq!(offered, [2], "both replacements are offered");
    assert_eq!(zone_a, zone::exile(n4::N), "exile chosen first");
    assert!(!regen_used_a, "the regeneration shield is kept");

    let (zone_b, regen_used_b, _) = regen_vs_exile(1);
    assert_eq!(
        zone_b,
        zone::battlefield(n4::N),
        "regeneration chosen first"
    );
    assert!(regen_used_b, "the regeneration shield was used");
}

fn combat_hit(src: ObjRef, to: ObjRef, n: u32, combat: bool) -> Event {
    let e = Event::new(K::DamageDealt, 0)
        .with_a(src.to_u32())
        .with_b(to.to_u32())
        .with_c(n);
    if combat {
        e.with_flags(DEALT_COMBAT)
    } else {
        e
    }
}

/// CR 615.1a, 510.2: combat damage to the creature is prevented this turn;
/// noncombat damage to it is not.
#[test]
fn combat_damage_to_it_is_prevented_and_noncombat_is_not() {
    let mut w = W::new(7);
    let unit = w.create(0);
    let attacker = w.create(1);
    w.add_body(unit, R_PREVENT_COMBAT);

    let armed = gx_alloc::check::arm();
    let out = w.act_batch(&[combat_hit(attacker, unit, 2, true)]);
    assert_eq!(armed.disarm(), 0);
    assert!(matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED != 0));
    assert_eq!(w.g.slots[usize::from(unit.slot)].damage, 0, "prevented");

    let out = w.act_batch(&[combat_hit(attacker, unit, 2, false)]);
    assert!(matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED == 0));
    assert_eq!(w.g.slots[usize::from(unit.slot)].damage, 2, "dealt");
}

/// CR 615.1a: the prevention names its recipient only: combat damage to
/// another creature is dealt.
#[test]
fn the_prevention_serves_only_its_recipient() {
    let mut w = W::new(8);
    let unit = w.create(0);
    let other = w.create(0);
    let attacker = w.create(1);
    w.add_body(unit, R_PREVENT_COMBAT);
    w.act_batch(&[combat_hit(attacker, other, 2, true)]);
    assert_eq!(w.g.slots[usize::from(other.slot)].damage, 2);
}

/// CR 614.1, 614.3, 614.5, 614.6: `Effect::LeaveExileNext` redirects die,
/// hand, and library departures to exile and spends its one-shot shield row;
/// an already-exile departure leaves the move untouched; choosing regeneration
/// leaves the shield unspent for a later departure that turn.
#[test]
fn leave_exile_next_redirects_departures_and_spends_shield() {
    let add_once = |w: &mut W, unit: ObjRef| {
        w.add_shield(Shield {
            recipient: unit.to_u32(),
            source: unit.to_u32(),
            remaining: 1,
            rider: R_LEAVE_EXILE,
            flags: shield_flag::BODY,
            ..Shield::ZERO
        })
    };

    // Bounce to hand, tuck to library, and death all redirect to exile and free the shield row.
    for (seed, dest, cause) in [
        (11, zone::hand(0), Cause::Effect),
        (12, zone::library(0), Cause::Effect),
        (13, zone::graveyard(0), Cause::Destroy),
    ] {
        let mut w = W::new(seed);
        let unit = w.create(0);
        let sh = add_once(&mut w, unit);
        assert!(!w.shield_free(sh), "shield live before departure");
        let mv = Event::zone_move(0, unit.to_u32(), pack_dest(dest, Pos::Top), cause);
        let armed = gx_alloc::check::arm();
        let out = w.act_batch(&[mv]);
        assert_eq!(armed.disarm(), 0);
        assert!(matches!(out, Acted::Done { result: r, .. } if r & result::MODIFIED != 0));
        assert_eq!(w.zone(unit), zone::exile(n4::N), "redirected to exile (seed {seed})");
        assert!(w.shield_free(sh), "one-shot shield spent on apply (seed {seed})");
    }

    // Already moving to exile does not trigger the replacement.
    let mut w = W::new(14);
    let unit = w.create(0);
    let sh = add_once(&mut w, unit);
    let ex = Event::zone_move(0, unit.to_u32(), pack_dest(zone::exile(n4::N), Pos::Top), Cause::Effect);
    let out = w.act_batch(&[ex]);
    assert!(matches!(out, Acted::Done { result: 0, .. }), "no rewrite on exile move");
    assert_eq!(w.zone(unit), zone::exile(n4::N));
    assert!(!w.shield_free(sh), "shield not spent when not applied");

    // CR 616.1e + 614.3: choosing regeneration keeps the permanent and leaves
    // the one-shot leave-exile shield unspent for a subsequent bounce.
    let mut w = W::new(15);
    w.pick = 1; // pick regeneration over LeaveExileNext
    let unit = w.create(0);
    let sh = add_once(&mut w, unit);
    let regen = w.add_shield(Shield {
        recipient: unit.to_u32(),
        source: unit.to_u32(),
        remaining: 1,
        flags: shield_flag::REGENERATION | shield_flag::ONCE,
        ..Shield::ZERO
    });
    w.em(damage(unit, 3));
    w.next_check();
    assert_eq!(w.zone(unit), zone::battlefield(n4::N), "regenerated");
    assert!(w.shield_free(regen), "regeneration spent");
    assert!(!w.shield_free(sh), "leave-exile shield kept when regeneration won");

    let bounce = Event::zone_move(0, unit.to_u32(), pack_dest(zone::hand(0), Pos::Top), Cause::Effect);
    w.act_batch(&[bounce]);
    assert_eq!(w.zone(unit), zone::exile(n4::N), "second departure exiled");
    assert!(w.shield_free(sh), "leave-exile shield now spent");
}

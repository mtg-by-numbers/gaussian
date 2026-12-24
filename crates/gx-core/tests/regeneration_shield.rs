//! Regeneration shields (CR 614.8, 701.19; docs/hld/07-replacement.md "Shields"):
//! a shield row with `shield_flag::REGENERATION` replaces destruction (`ZoneMove`
//! cause `Destroy`) of its recipient with `Tap`, `ClearDamage`, `RemoveFromCombat`
//! (when in combat) and `ShieldUse`, spending the once-shield. Every engine call
//! runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act::{self, Acted, Proposal, observe::NoObserve};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, frame_at, step,
};
use gx_core::replace::{self, result};
use gx_state::event::emit::{SHIELD_WORDS, combat_at, shield_flag};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{self, PullCx, ViewId};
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
        w.until(o, |_, d| d.kind == DecisionKind::Priority);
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

    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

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

    fn act_batch(&mut self, rows: &[Event]) -> Acted {
        let p = Proposal {
            events: rows,
            own: &[],
            payload: &[],
        };
        let mut pcx = PullCx::new(&PROG, &mut *self.x);
        act::act_observed::<Full, dyn FullLog, St, _>(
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

fn damage(o: ObjRef, n: u32) -> Event {
    Event::new(K::MarkDamage, 0).with_a(o.to_u32()).with_c(n)
}

fn destroy(o: ObjRef, owner: usize) -> Event {
    Event::zone_move(
        0,
        o.to_u32(),
        pack_dest(zone::graveyard(owner), Pos::Top),
        Cause::Destroy,
    )
}

/// CR 614.8, 701.19a: lethal damage destroys via SBA; a regeneration shield
/// replaces destruction with tapping, clearing all marked damage, removing the
/// creature from combat, and spending the shield row.
#[test]
fn regeneration_shield_replaces_destroy_with_tap_clear_damage_and_leave_combat() {
    let mut w = W::new(1);
    let unit = w.create(0);
    w.em(Event::new(K::DeclareAttacker, 0)
        .with_a(unit.to_u32())
        .with_b(1));
    assert!(w.in_combat(unit));
    assert_ne!(
        w.g.slots[usize::from(unit.slot)].status & status::ATTACKING,
        0
    );
    assert_eq!(w.g.slots[usize::from(unit.slot)].status & status::TAPPED, 0);

    let row = w.add_shield(regen_shield(unit, unit, 0));
    w.em(damage(unit, 2));
    let from = w.log.n;

    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);

    let slot = &w.g.slots[usize::from(unit.slot)];
    assert_eq!(slot.zone, zone::battlefield(n4::N), "stays on battlefield");
    assert_ne!(slot.status & status::TAPPED, 0, "tapped by regeneration");
    assert_eq!(slot.damage, 0, "all damage cleared");
    assert_eq!(
        slot.status & (status::ATTACKING | status::BLOCKING),
        0,
        "no longer attacking or blocking"
    );
    assert!(!w.in_combat(unit), "removed from combat table");
    assert!(w.shield_free(row), "regeneration shield row freed");
    assert!(w.g.shields[row] == Shield::ZERO, "freed row zeroed");

    let kinds = w.kinds_since(from);
    let tap = kinds.iter().position(|&k| k == K::Tap).expect("Tap");
    let clear = kinds
        .iter()
        .position(|&k| k == K::ClearDamage)
        .expect("ClearDamage");
    let leave = kinds
        .iter()
        .position(|&k| k == K::RemoveFromCombat)
        .expect("RemoveFromCombat");
    let use_sh = kinds
        .iter()
        .position(|&k| k == K::ShieldUse)
        .expect("ShieldUse");
    assert!(
        tap < clear && clear < leave && leave < use_sh,
        "order Tap, ClearDamage, RemoveFromCombat, ShieldUse: {kinds:?}"
    );
    assert!(
        !kinds.contains(&K::ZoneMove),
        "destroy was replaced: {kinds:?}"
    );
}

/// CR 701.19a: a regeneration shield applies once; two `Destroy` rows of the
/// same object in one batch regenerate the first and destroy on the second.
#[test]
fn regeneration_shield_is_used_once() {
    let mut w = W::new(2);
    let unit = w.create(0);
    let row = w.add_shield(regen_shield(unit, unit, 0));
    let from = w.log.n;

    let armed = gx_alloc::check::arm();
    let out = w.act_batch(&[destroy(unit, 0), destroy(unit, 0)]);
    assert_eq!(armed.disarm(), 0);

    assert!(
        matches!(out, Acted::Done { result: r, .. } if r & result::INSTEAD != 0 && r & result::PREVENTED == 0),
        "expected Done with INSTEAD only, got {out:?}"
    );
    assert_eq!(
        w.zone(unit),
        zone::graveyard(0),
        "second destroy in batch destroys the object"
    );
    assert!(w.shield_free(row), "shield row freed");

    let kinds = w.kinds_since(from);
    assert_eq!(
        kinds.iter().filter(|&&k| k == K::ShieldUse).count(),
        1,
        "one ShieldUse: {kinds:?}"
    );
    assert_eq!(
        kinds.iter().filter(|&&k| k == K::ZoneMove).count(),
        1,
        "second destroy survived: {kinds:?}"
    );
    assert!(
        !kinds.contains(&K::RemoveFromCombat),
        "not in combat: {kinds:?}"
    );
}

/// CR 701.19a: a regeneration shield protects only its recipient; another
/// creature with lethal damage in the same SBA pass still dies.
#[test]
fn regeneration_shield_serves_only_its_recipient() {
    let mut w = W::new(3);
    let protected = w.create(0);
    let bystander = w.create(0);
    let row = w.add_shield(regen_shield(protected, protected, 0));
    w.em(damage(protected, 2));
    w.em(damage(bystander, 2));

    let armed = gx_alloc::check::arm();
    w.next_check();
    assert_eq!(armed.disarm(), 0);

    assert_eq!(
        w.zone(protected),
        zone::battlefield(n4::N),
        "recipient regenerates"
    );
    assert_ne!(
        w.g.slots[usize::from(protected.slot)].status & status::TAPPED,
        0
    );
    assert_eq!(w.g.slots[usize::from(protected.slot)].damage, 0);
    assert!(w.shield_free(row));
    assert_eq!(
        w.zone(bystander),
        zone::graveyard(0),
        "other creature still dies"
    );
}

/// CR 615.7: a shield row with `shield_flag::REGENERATION` clear stays a
/// damage-prevention shield and does not replace destruction.
#[test]
fn regeneration_flag_clear_row_is_still_a_prevention_shield() {
    let mut w = W::new(4);
    let unit = w.create(0);
    let src = w.create(1);
    let row = w.add_shield(Shield {
        recipient: unit.to_u32(),
        source: src.to_u32(),
        remaining: 3,
        bits_controller: 0,
        flags: 0,
        ..Shield::ZERO
    });

    let hit = Event::new(K::DamageDealt, 0)
        .with_a(src.to_u32())
        .with_b(unit.to_u32())
        .with_c(3);
    let armed = gx_alloc::check::arm();
    let out = w.act_batch(&[hit]);
    assert_eq!(armed.disarm(), 0);

    assert!(matches!(out, Acted::Done { result: r, .. } if r & result::PREVENTED != 0));
    assert_eq!(w.g.slots[usize::from(unit.slot)].damage, 0);
    assert!(w.shield_free(row));

    // A prevention shield without REGENERATION does not replace Destroy.
    let row2 = w.add_shield(Shield {
        recipient: unit.to_u32(),
        source: src.to_u32(),
        remaining: 3,
        bits_controller: 0,
        flags: 0,
        ..Shield::ZERO
    });
    let armed = gx_alloc::check::arm();
    let out = w.act_batch(&[destroy(unit, 0)]);
    assert_eq!(armed.disarm(), 0);
    assert!(matches!(out, Acted::Done { .. }));
    assert_eq!(w.zone(unit), zone::graveyard(0));
    assert!(!w.shield_free(row2), "prevention shield was not spent");
}

/// A regeneration shield never is weighed with the prevention shields (`replace::contest`), even when a
/// `DamageDealt` row follows in the same batch: it applies without asking and
/// does not prevent the damage.
#[test]
fn regeneration_shield_is_never_contested() {
    let mut w = W::new(5);
    let unit = w.create(0);
    let src = w.create(1);
    let row = w.add_shield(regen_shield(unit, unit, 0));

    let hit = Event::new(K::DamageDealt, 0)
        .with_a(src.to_u32())
        .with_b(unit.to_u32())
        .with_c(1);
    let armed = gx_alloc::check::arm();
    let out = w.act_batch(&[destroy(unit, 0), hit]);
    assert_eq!(armed.disarm(), 0);

    assert!(
        matches!(out, Acted::Done { result: r, .. } if r & result::INSTEAD != 0 && r & result::PREVENTED == 0),
        "must not suspend for a shield contest and must not prevent damage: {out:?}"
    );
    assert_eq!(w.zone(unit), zone::battlefield(n4::N));
    assert_eq!(w.g.slots[usize::from(unit.slot)].damage, 1);
    assert!(w.shield_free(row));
}

/// Incremental `repl_index` shield rebuilds with a regeneration shield equal a
/// full rebuild from zero byte for byte, both when added and after freed.
#[test]
fn regeneration_shield_incremental_rebuild_matches_full() {
    let mut w = W::new(6);
    let unit = w.create(0);

    // Pull once before any shield so the next pull takes the incremental shields path.
    derive::pull(&*w.g, &mut *w.d, &PROG, &mut *w.x, ViewId::ReplIndex).unwrap();

    let row = w.add_shield(regen_shield(unit, unit, 0));
    let mut full = Box::new(Dv::ZERO);
    let armed = gx_alloc::check::arm();
    derive::pull(&*w.g, &mut *w.d, &PROG, &mut *w.x, ViewId::ReplIndex).unwrap();
    derive::pull(&*w.g, &mut *full, &PROG, &mut *w.x, ViewId::ReplIndex).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(w.d.repl_index == full.repl_index, "added: inc != full");
    assert!(replace::numbering_ok(&*w.g, &*w.d, &PROG));
    assert!(repl_index::numbering_in_order(&*w.g, &*w.d, &PROG));

    // Free the regeneration shield and verify incremental shields rebuild clears zq too.
    let end = Event::new(K::ShieldEnd, 0).with_c(row as u32);
    emit::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &end, &[]).unwrap();
    let mut full2 = Box::new(Dv::ZERO);
    let armed = gx_alloc::check::arm();
    derive::pull(&*w.g, &mut *w.d, &PROG, &mut *w.x, ViewId::ReplIndex).unwrap();
    derive::pull(&*w.g, &mut *full2, &PROG, &mut *w.x, ViewId::ReplIndex).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(w.d.repl_index == full2.repl_index, "removed: inc != full");

    // With a ZoneMove slot entry on the battlefield, adding and freeing a
    // regeneration shield keeps the slot entry's zq bits intact.
    let slot = w.next;
    w.next += 1;
    let stub_ev = Event::zone_move(
        0,
        u32::from(slot),
        pack_dest(zone::battlefield(n4::N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(repl_index::stub::DIE_TO_EXILE));
    w.em(stub_ev);
    derive::pull(&*w.g, &mut *w.d, &PROG, &mut *w.x, ViewId::ReplIndex).unwrap();
    let row2 = w.add_shield(regen_shield(unit, unit, 0));
    derive::pull(&*w.g, &mut *w.d, &PROG, &mut *w.x, ViewId::ReplIndex).unwrap();
    let end2 = Event::new(K::ShieldEnd, 0).with_c(row2 as u32);
    emit::<NoJournal, (), St>(&mut w.g, &mut w.d, &mut (), &end2, &[]).unwrap();
    let mut full3 = Box::new(Dv::ZERO);
    let armed = gx_alloc::check::arm();
    derive::pull(&*w.g, &mut *w.d, &PROG, &mut *w.x, ViewId::ReplIndex).unwrap();
    derive::pull(&*w.g, &mut *full3, &PROG, &mut *w.x, ViewId::ReplIndex).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(
        w.d.repl_index == full3.repl_index,
        "slot zq kept after regen shield freed: inc != full"
    );
}

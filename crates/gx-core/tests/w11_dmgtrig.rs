//! "Whenever this deals combat damage to a player" and its relatives as a program
//! trigger row `On::Damage` (CR 603.2, 603.2g, 510.2, 120.3; docs/hld/08-triggers.md
//! "Algorithms"). Each case puts a batch of `DamageDealt` rows through `act` at four
//! seats, the shape combat and effects stage them in, and counts the pending
//! triggers. Every engine call is armed with zero allocations.
//!
//! The row's `seat` byte carries the recipient class, the combat bit and the object
//! the row's tests are about (`gx_compile::dmgtrig::bits`; the values are repeated
//! here because this crate does not depend on the compiler).

gx_alloc::install!();

use gx_core::act;
use gx_core::control::{self, Ctx, DecisionKind, Env, Outcome, StoreRng};
use gx_core::exec::damage;
use gx_state::event::{Event, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

use gx_compile::layout::types::CREATURE;
/// Combat damage only (the row's `seat` byte).
const COMBAT: u8 = 1 << 4;
/// An object recipient class.
const OBJECT: u8 = 1 << 2;
/// The row's tests are about the recipient.
const ON_RECIPIENT: u8 = 1 << 5;
const SEAT_OPPONENT: u8 = 2;
const THIS_SOURCE: u8 = 1;

/// "Whenever this deals combat damage to a player, draw a card."
const RAIDER: u16 = 701;
/// "Whenever this deals damage to an opponent" (any damage).
const NEEDLER: u16 = 702;
/// "Whenever this is dealt combat damage" (a creature recipient).
const WARDEN: u16 = 703;
/// A vanilla 2/2.
const BEAR: u16 = 704;
/// "Whenever a creature you control deals damage to an opponent": a source filter.
const WATCHER: u16 = 705;
/// The battlefield, one-hot in the signature's zone field.
const BATTLEFIELD: u128 = 1 << 2;

/// "A creature you control" on the battlefield, as the compiler writes it.
fn creature_you_control() -> gx_prog::filter::Filter {
    use gx_prog::filter::{Clause, Filter, patch, sig};
    let lit = u128::from(CREATURE) << sig::TYPES | BATTLEFIELD << sig::ZONE;
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: lit,
        want: lit,
        patch: patch::CTRL_EQ,
    };
    f.n = 1;
    f.with_reads()
}

struct Cards;

impl Cards {
    fn row(card: u16) -> Option<(u8, u8)> {
        match card {
            RAIDER => Some((COMBAT, THIS_SOURCE)),
            NEEDLER => Some((SEAT_OPPONENT, THIS_SOURCE)),
            WARDEN => Some((COMBAT | OBJECT | ON_RECIPIENT, THIS_SOURCE)),
            WATCHER => Some((SEAT_OPPONENT, 0)),
            _ => None,
        }
    }
}

impl Program for Cards {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn has_triggers(&self) -> bool {
        true
    }
    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<gx_prog::spell::Trigger<'_>> {
        let (seat, this) = Self::row(card)?;
        (i == 0).then_some(gx_prog::spell::Trigger {
            on: gx_prog::spell::On::Damage,
            seat,
            this,
            filter: if card == WATCHER {
                creature_you_control()
            } else {
                gx_prog::filter::Filter::ANY
            },
            effect: gx_prog::spell::Spell {
                routine: card - 600,
                ..gx_prog::spell::Spell::EMPTY
            },
        })
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Trigger<'_>> {
        self.trigger(routine + 600, 0, 0)
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: (),
}

fn world(active: u8) -> World {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    g.header.seat_fields[2] = active;
    World {
        g,
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
        log: (),
    }
}

impl World {
    /// A card for `owner` onto the battlefield.
    fn create(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = {
            let r = gx_state::event::EmitStore::regions(&mut *self.g);
            (0..r.slots.len())
                .find(|&i| zone::bit(r.free, i))
                .expect("a free slot")
        };
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        self.act(&[ev]);
        ObjRef {
            slot: slot as u16,
            incarnation: self.g.slots[slot].incarnation,
        }
    }

    fn act(&mut self, evs: &[Event]) {
        let mut pcx = PullCx::new(&Cards, &mut *self.x);
        act::act::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &mut pcx, evs, &[], &[])
            .expect("act");
    }

    fn pending(&self) -> Vec<Pending> {
        (0..self.g.pending.len())
            .filter(|&i| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .map(|i| self.g.pending[i])
            .collect()
    }

    /// The pending triggers after `evs`, with the engine armed.
    fn deal(&mut self, evs: &[Event]) -> Vec<Pending> {
        let armed = gx_alloc::check::arm();
        self.act(evs);
        assert_eq!(armed.disarm(), 0, "the engine allocates nothing");
        self.pending()
    }
}

/// CR 603.2, 510.2: damage the source deals to a player, as combat damage, triggers it
/// once, with the amount.
#[test]
fn combat_damage_to_a_player_triggers_once() {
    let mut w = world(0);
    let raider = w.create(0, RAIDER);
    let p = w.deal(&[damage(raider.to_u32(), 1, 2, true)]);
    assert_eq!(p.len(), 1);
    assert_eq!((p[0].controller, p[0].amount), (0, 2));
    assert_eq!(p[0].source, raider.to_u32());
}

/// CR 120.3, 510.2: a blocked attacker's damage goes to a creature, so a "to a player"
/// trigger does not fire; neither does another creature's damage to a player.
#[test]
fn damage_to_a_creature_or_by_another_source_does_not_trigger() {
    let mut w = world(0);
    let raider = w.create(0, RAIDER);
    let bear = w.create(1, BEAR);
    let other = w.create(0, BEAR);
    assert!(
        w.deal(&[damage(raider.to_u32(), bear.to_u32(), 2, true)])
            .is_empty()
    );
    assert!(w.deal(&[damage(other.to_u32(), 1, 2, true)]).is_empty());
}

/// CR 603.2: "combat damage" is combat only; damage of any kind is not required to be
/// combat damage ("deals damage to an opponent"), and an opponent is not you.
#[test]
fn noncombat_damage_and_the_combat_bit() {
    let mut w = world(0);
    let raider = w.create(0, RAIDER);
    let needler = w.create(0, NEEDLER);
    assert!(
        w.deal(&[damage(raider.to_u32(), 1, 3, false)]).is_empty(),
        "an effect's damage is not combat damage"
    );
    let p = w.deal(&[damage(needler.to_u32(), 1, 3, false)]);
    assert_eq!(p.len(), 1, "any damage to an opponent");
    assert_eq!(p[0].amount, 3);
    let mut w = world(0);
    let needler = w.create(0, NEEDLER);
    assert!(
        w.deal(&[damage(needler.to_u32(), 0, 3, false)]).is_empty(),
        "damage to its own controller is not damage to an opponent"
    );
}

/// CR 603.2g, 120.8: damage prevented to nothing is not dealt, so it triggers nothing.
#[test]
fn prevented_damage_triggers_nothing() {
    let mut w = world(0);
    let raider = w.create(0, RAIDER);
    assert!(w.deal(&[damage(raider.to_u32(), 1, 0, true)]).is_empty());
}

/// CR 510.2: two raiders hit two players in one damage step: one trigger each, and the
/// stack puts the active seat's at the bottom (CR 603.3b, APNAP).
#[test]
fn two_raiders_two_players_two_triggers_in_apnap_order() {
    let mut w = world(0);
    let a = w.create(0, RAIDER);
    let b = w.create(1, RAIDER);
    let p = w.deal(&[
        damage(a.to_u32(), 2, 2, true),
        damage(b.to_u32(), 3, 2, true),
    ]);
    assert_eq!(p.len(), 2);
    let armed = gx_alloc::check::arm();
    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Cards, &mut *w.x);
        {
            let mut cx =
                Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
            assert!(control::trigger::hook(&mut cx).unwrap().is_some());
        }
        let _ = control::step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env);
    }
    assert_eq!(armed.disarm(), 0);
    let stack = zone::segment(&w.g.order, &w.g.zones, &n4::ZONE_HEADER_IDX, zone::stack(4));
    let ctl: Vec<u8> = stack
        .iter()
        .map(|&s| w.g.slots[s as usize].controller())
        .collect();
    assert_eq!(ctl, [1, 0], "the top is the last seat in turn order");
}

/// CR 603.3b: one seat's two triggers from one damage step: it orders them.
#[test]
fn one_seat_with_two_triggers_orders_them() {
    let mut w = world(0);
    let a = w.create(0, RAIDER);
    let b = w.create(0, RAIDER);
    let p = w.deal(&[
        damage(a.to_u32(), 1, 2, true),
        damage(b.to_u32(), 2, 2, true),
    ]);
    assert_eq!(p.len(), 2);
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &Cards, &mut *w.x);
    {
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut w.log, &mut env);
        control::trigger::hook(&mut cx).unwrap();
    }
    let out = control::step::<NoJournal, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut env);
    match out {
        Ok(Outcome::Decision(d)) => {
            assert_eq!((d.kind, d.seat), (DecisionKind::TriggerOrder, 0));
        }
        o => panic!("no order decision: {o:?}"),
    }
}

/// CR 702.19b, 510.2: a trampler's damage to its blocker and its excess to the player is
/// one batch; the player's share triggers once.
#[test]
fn a_trampler_triggers_once_for_the_excess() {
    let mut w = world(0);
    let raider = w.create(0, RAIDER);
    let blocker = w.create(1, BEAR);
    let p = w.deal(&[
        damage(raider.to_u32(), blocker.to_u32(), 2, true),
        damage(raider.to_u32(), 1, 3, true),
    ]);
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].amount, 3, "the excess, not the blocker's share");
}

/// CR 120.3: "whenever this is dealt combat damage" tests the recipient: damage to it
/// triggers; damage to another creature or to a player does not.
#[test]
fn the_recipient_form_tests_the_recipient() {
    let mut w = world(0);
    let warden = w.create(0, WARDEN);
    let bear = w.create(1, BEAR);
    assert!(
        w.deal(&[damage(bear.to_u32(), warden.to_u32(), 2, false)])
            .is_empty(),
        "not combat damage"
    );
    let p = w.deal(&[damage(bear.to_u32(), warden.to_u32(), 2, true)]);
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].source, warden.to_u32());
    let mut w = world(0);
    let _warden = w.create(0, WARDEN);
    let bear = w.create(1, BEAR);
    assert!(
        w.deal(&[damage(bear.to_u32(), bear.to_u32(), 2, true)])
            .is_empty()
    );
    assert!(w.deal(&[damage(bear.to_u32(), 0, 2, true)]).is_empty());
}

/// CR 113.7a, 608.2h: a source that left the battlefield before the damage ("when this
/// dies, it deals 1 damage to target player") still deals it, and a trigger that filters
/// on the source tests its last known information, held by the resolving ability: a
/// creature its controller had.
#[test]
fn a_source_that_left_the_battlefield_matches_by_its_last_known_information() {
    use gx_state::event::push_ability::LKI_MASK;
    use gx_state::store::d01_store_identity_zones::Lki;
    use gx_view::derive::{Buffer, ViewId};
    // The source `owner` controls dies, its ability holding the LKI row, then deals damage.
    let deal_from_dead = |owner: u8| {
        let mut w = world(0);
        let _watcher = w.create(0, WATCHER);
        let src = w.create(owner, BEAR);
        let mut pcx = PullCx::new(&Cards, &mut *w.x);
        pcx.pull(&*w.g, &mut *w.d, ViewId::Chars).unwrap();
        let si = src.slot as usize;
        let mut lki = Lki {
            old: src.to_u32(),
            ..Lki::ZERO
        };
        lki.chars_copy
            .copy_from_slice(&w.d.view().chars[48 * si..48 * si + 48]);
        let grave = pack_dest(zone::graveyard(usize::from(owner)), Pos::Top);
        w.act(&[Event::zone_move(0, src.to_u32(), grave, Cause::Destroy)]);
        w.g.lki[0] = lki;
        w.g.lki_free[0] &= !1;
        let ab = w.create(0, BEAR);
        let to = pack_dest(zone::stack(4), Pos::Top);
        w.act(&[Event::zone_move(0, ab.to_u32(), to, Cause::Effect)]);
        let s = &mut w.g.slots[ab.slot as usize];
        s.stack_source = src.to_u32();
        s.cast_flags = 1 & LKI_MASK;
        w.deal(&[damage(src.to_u32(), 1, 1, false)])
    };
    let p = deal_from_dead(0);
    assert_eq!(p.len(), 1, "the departed creature's damage triggers");
    assert_eq!(p[0].controller, 0);
    assert!(
        deal_from_dead(2).is_empty(),
        "a creature another seat controlled is not 'you control'"
    );
}

/// D6, D1: a mark over the damage step and its pending rows rolls back to the same bytes.
#[test]
fn rollback_across_the_damage_step_is_byte_equal() {
    let mut w = world(0);
    let raider = w.create(0, RAIDER);
    let before = *w.g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut w.g, &()).unwrap();
    {
        let mut pcx = PullCx::new(&Cards, &mut *w.x);
        act::act::<Undo, (), St>(
            &mut w.g,
            &mut w.d,
            &mut (),
            &mut pcx,
            &[damage(raider.to_u32(), 1, 2, true)],
            &[],
            &[],
        )
        .unwrap();
    }
    let pended = (0..w.g.pending.len())
        .filter(|&i| w.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
        .count();
    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(pended, 1);
    assert!(*w.g == before, "rollback is byte-equal");
}

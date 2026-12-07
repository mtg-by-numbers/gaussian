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
use gx_view::ce::part::features::Features;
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
/// One trigger per recipient of a batch (the row's `this` byte).
const PER_RECIPIENT: u8 = gx_prog::spell::this::PER_RECIPIENT;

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
/// "Sacrifice this creature: it deals 1 damage to target player." (CR 113.7a, 608.2h).
const FLINGER: u16 = 706;
/// "{T}: this creature deals 1 damage to target player." (source destroyed in response).
const SNIPER: u16 = 707;
/// "Sacrifice this creature: it deals 2 damage to target player", with lifelink (CR 120.3f).
const LEECH: u16 = 708;
/// "Whenever this is dealt damage", grouped by recipient (CR 603.2, 120.3).
const SCARRED: u16 = 709;
/// "Whenever one or more creatures you control deal combat damage to a player".
const SPOTTER: u16 = 710;
/// The battlefield, one-hot in the signature's zone field.
const BATTLEFIELD: u128 = 1 << 2;

/// Target player spec for `FLINGER`, `SNIPER`, `LEECH`.
const TGT_PLAYER: [gx_prog::spell::Target; 1] = [gx_prog::spell::Target::plain(0, 0, true)];

/// `Sacrifice this` cost leg.
const SAC_SELF: [gx_prog::spell::Leg; 1] = [gx_prog::spell::Leg {
    kind: gx_prog::spell::leg::SACRIFICE_SELF,
    n: 1,
    filter: gx_prog::filter::Filter::ANY,
}];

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

struct Cards {
    deal1: [gx_prog::op::d02_ir_program_filters::Op; 2],
    deal2: [gx_prog::op::d02_ir_program_filters::Op; 2],
    gain3: [gx_prog::op::d02_ir_program_filters::Op; 2],
}

impl Cards {
    fn new() -> Self {
        use gx_prog::op::d02_ir_program_filters::Op;
        let mut deal1 = [Op::ZERO; 2];
        let mut deal2 = [Op::ZERO; 2];
        let mut gain3 = [Op::ZERO; 2];
        gx_prog::op::assemble("DEAL_DAMAGE ctx.self, r0, #1\nRET", &mut deal1).unwrap();
        gx_prog::op::assemble("DEAL_DAMAGE ctx.self, r0, #2\nRET", &mut deal2).unwrap();
        gx_prog::op::assemble("GAIN_LIFE ctx.controller, #3\nRET", &mut gain3).unwrap();
        Self {
            deal1,
            deal2,
            gain3,
        }
    }
    fn row(card: u16) -> Option<(u8, u8)> {
        match card {
            RAIDER => Some((COMBAT, THIS_SOURCE)),
            NEEDLER => Some((SEAT_OPPONENT, THIS_SOURCE)),
            WARDEN => Some((COMBAT | OBJECT | ON_RECIPIENT, THIS_SOURCE)),
            WATCHER => Some((SEAT_OPPONENT, 0)),
            SCARRED => Some((OBJECT | ON_RECIPIENT, THIS_SOURCE | PER_RECIPIENT)),
            SPOTTER => Some((COMBAT, PER_RECIPIENT)),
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
            keywords: if card == LEECH {
                gx_view::chars::kw::LIFELINK
            } else {
                0
            },
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn features(&self) -> Features {
        Features {
            triggers: true,
            ..Features::NONE
        }
    }
    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<gx_prog::spell::Ability<'_>> {
        if i != 0 {
            return None;
        }
        let (tap, costs, ops): (
            bool,
            &[gx_prog::spell::Leg],
            &[gx_prog::op::d02_ir_program_filters::Op],
        ) = match card {
            FLINGER => (false, &SAC_SELF, &self.deal1),
            SNIPER => (true, &[], &self.deal1),
            LEECH => (false, &SAC_SELF, &self.deal2),
            _ => return None,
        };
        Some(gx_prog::spell::Ability {
            any_player: false,
            cost: [0; 8],
            tap,
            mana: false,
            costs,
            identity: 0,
            zone: 0,
            effect: gx_prog::spell::Spell {
                targets: &TGT_PLAYER,
                ops,
                routine: card - 500,
                ..gx_prog::spell::Spell::EMPTY
            },
        })
    }
    fn ability_by_routine(&self, routine: u16) -> Option<gx_prog::spell::Ability<'_>> {
        self.ability(routine + 500, 0, 0)
    }
    fn trigger(&self, card: u16, _face: u8, i: u8) -> Option<gx_prog::spell::Trigger<'_>> {
        let (seat, this) = Self::row(card)?;
        (i == 0).then_some(gx_prog::spell::Trigger {
            on: gx_prog::spell::On::Damage,
            seat,
            this,
            filter: if card == WATCHER || card == SPOTTER {
                creature_you_control()
            } else {
                gx_prog::filter::Filter::ANY
            },
            effect: gx_prog::spell::Spell {
                ops: if card == WATCHER { &self.gain3 } else { &[] },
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
    cards: Cards,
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
        cards: Cards::new(),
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
        let mut pcx = PullCx::new(&self.cards, &mut *self.x);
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
        let mut env = Env::new(&mut src, &w.cards, &mut *w.x);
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
    let mut env = Env::new(&mut src, &w.cards, &mut *w.x);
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

/// CR 603.2, 510.2, 120.3: damage grouped by recipient triggers once for the
/// recipient of a batch, however many sources dealt it, and its amount is their sum;
/// another batch is another event, and a 0 occurrence (CR 120.8) adds nothing.
#[test]
fn damage_grouped_by_recipient_triggers_once_with_the_sum() {
    let mut w = world(0);
    let scarred = w.create(0, SCARRED);
    let (a, b) = (w.create(1, BEAR), w.create(1, BEAR));
    let s = scarred.to_u32();
    let p = w.deal(&[
        damage(a.to_u32(), s, 1, true),
        damage(b.to_u32(), s, 0, true),
        damage(b.to_u32(), s, 2, true),
    ]);
    assert_eq!(p.len(), 1);
    assert_eq!((p[0].source, p[0].amount), (s, 3));
    let p = w.deal(&[damage(a.to_u32(), s, 4, false)]);
    assert_eq!(p.len(), 2, "a second batch triggers again");
    assert_eq!(p[1].amount, 4);
}

/// CR 510.2, 603.2: "one or more creatures you control deal combat damage to a player"
/// triggers once per player hit, for the sources its filter accepts.
#[test]
fn grouped_by_player_triggers_once_per_player() {
    let mut w = world(0);
    let _spotter = w.create(0, SPOTTER);
    let (a, b, c) = (w.create(0, BEAR), w.create(0, BEAR), w.create(0, BEAR));
    let foe = w.create(1, BEAR);
    let p = w.deal(&[
        damage(a.to_u32(), 1, 1, true),
        damage(b.to_u32(), 2, 2, true),
        damage(c.to_u32(), 1, 2, true),
        damage(foe.to_u32(), 3, 2, true),
    ]);
    let got: Vec<u16> = p.iter().map(|x| x.amount).collect();
    assert_eq!(
        got,
        [3, 2],
        "seat 1 dealt 1 + 2, seat 2 dealt 2, seat 3 none of ours"
    );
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
        let mut pcx = PullCx::new(&w.cards, &mut *w.x);
        pcx.pull(&*w.g, &mut *w.d, ViewId::Chars).unwrap();
        let si = src.slot as usize;
        let mut lki = Lki {
            old: src.to_u32(),
            ..Lki::ZERO
        };
        lki.chars_copy.copy_from_slice(
            &w.d.view().chars[gx_state::store::d06_layers::ChEntry::SIZE * si
                ..gx_state::store::d06_layers::ChEntry::SIZE * (si + 1)],
        );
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
        let mut pcx = PullCx::new(&w.cards, &mut *w.x);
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

impl World {
    /// Drives `control::step` and `control::apply` with priority starting at
    /// `seat`: activates `src`'s ability 0 targeting player `target`, optionally
    /// runs `mid` while the ability is on the stack, then passes every seat
    /// until priority returns with an empty stack. Returns `(seat0_life, target_life)`.
    fn activate_and_resolve<J: gx_state::journal::Journal>(
        &mut self,
        seat: u8,
        src: ObjRef,
        target: u8,
        mid: Option<&dyn Fn(&mut Self)>,
    ) -> (i32, i32) {
        use gx_core::control::{FrameKind, apply, step};
        use gx_core::legal::{class, code};
        for s in &mut self.g.seats {
            s.life = 20;
        }
        self.g.header.seat_fields[3] = seat;
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &self.cards, &mut *self.x);
        {
            let mut cx =
                Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
            cx.push(FrameKind::Priority, 0, &[seat, 0, 0, 0]).unwrap();
        }
        let act_code = code(class::ACTIVATE, control::activate::operand(src.slot, 0));
        let tgt_code = code(class::CHOOSE, u32::from(target));
        let pass_code = code(class::PASS, 0);
        let mut activated = false;
        let mut mid_ran = false;
        let mut out =
            step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap();
        for _ in 0..32 {
            let Outcome::Decision(d) = out else {
                break;
            };
            let action = match d.kind {
                DecisionKind::Priority if !activated && d.seat == seat => {
                    activated = true;
                    act_code
                }
                DecisionKind::Choose => tgt_code,
                DecisionKind::Priority => {
                    if activated && !mid_ran {
                        mid_ran = true;
                        if let Some(f) = mid {
                            let _ = env;
                            f(self);
                            env = Env::new(&mut rng, &self.cards, &mut *self.x);
                        }
                    }
                    let stack = zone::segment(
                        &self.g.order,
                        &self.g.zones,
                        &n4::ZONE_HEADER_IDX,
                        zone::stack(4),
                    );
                    if activated && stack.is_empty() {
                        break;
                    }
                    pass_code
                }
                k => panic!("unexpected decision {k:?}"),
            };
            let idx = env.legal[..usize::from(d.count)]
                .iter()
                .position(|&c| c == action)
                .unwrap_or_else(|| panic!("action {action:#x} not offered"));
            out = apply::<J, (), St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut self.log,
                &mut env,
                d.tag,
                idx as u16,
            )
            .unwrap();
        }
        (self.g.seats[0].life, self.g.seats[usize::from(target)].life)
    }
}

/// CR 113.7a, 608.2h, 603.2, 120.3: seat 0 activates "Sacrifice this creature:
/// it deals 1 damage to target player" targeting seat 1. The source leaves the
/// battlefield in the activation cost batch; when the ability resolves in a later
/// batch, seat 0's "whenever a creature you control deals damage to an opponent"
/// watcher matches the source's last known information and triggers (+3 life).
/// Another player's sacrificed creature does not match "you control".
#[test]
fn activated_ability_sacrificing_source_triggers_filtered_damage_watcher() {
    let mut w = world(0);
    let _watcher = w.create(0, WATCHER);
    let flinger = w.create(0, FLINGER);
    let armed = gx_alloc::check::arm();
    let (s0, s1) = w.activate_and_resolve::<NoJournal>(0, flinger, 1, None);
    assert_eq!(armed.disarm(), 0, "the engine allocates nothing");
    assert_eq!(s1, 19, "opponent took 1 damage from the sacrificed source");
    assert_eq!(s0, 23, "watcher triggered from sacrificed creature's LKI");

    let mut w = world(2);
    let _watcher = w.create(0, WATCHER);
    let other_flinger = w.create(2, FLINGER);
    let (s0, s1) = w.activate_and_resolve::<NoJournal>(2, other_flinger, 1, None);
    assert_eq!(s1, 19, "opponent still took 1 damage");
    assert_eq!(
        s0, 20,
        "another seat's sacrificed creature is not 'you control'"
    );
}

/// CR 113.7a, 608.2h: a creature's `{T}` damage ability is put on the stack,
/// then the creature is destroyed before resolution. The ability still resolves
/// using its source's LKI and triggers the filtered damage watcher.
#[test]
fn activated_ability_source_destroyed_in_response_triggers_filtered_damage_watcher() {
    let mut w = world(0);
    let _watcher = w.create(0, WATCHER);
    let sniper = w.create(0, SNIPER);
    let grave = pack_dest(zone::graveyard(0), Pos::Top);
    let destroy = |w: &mut World| {
        w.act(&[Event::zone_move(0, sniper.to_u32(), grave, Cause::Destroy)]);
    };
    let (s0, s1) = w.activate_and_resolve::<NoJournal>(0, sniper, 1, Some(&destroy));
    assert_eq!(s1, 19, "opponent took 1 damage");
    assert_eq!(s0, 23, "watcher triggered from destroyed source's LKI");
}

/// CR 113.7a, 608.2h, 120.3f: a creature with lifelink sacrificed to pay its
/// own damage ability still gains its controller life when the ability resolves.
#[test]
fn sacrificed_source_keeps_lifelink_on_resolution() {
    let mut w = world(0);
    let leech = w.create(0, LEECH);
    let (s0, s1) = w.activate_and_resolve::<NoJournal>(0, leech, 1, None);
    assert_eq!(s1, 18, "opponent took 2 damage");
    assert_eq!(s0, 22, "lifelink read from sacrificed source's LKI");
}

/// D6, D1, CR 113.7a: an Undo mark across activation (sacrificing the source),
/// resolution, and watcher trigger rolls back to the exact prior store bytes.
#[test]
fn sacrificed_source_activation_and_resolution_rollback_byte_equal() {
    let mut w = world(0);
    let _watcher = w.create(0, WATCHER);
    let flinger = w.create(0, FLINGER);
    for s in &mut w.g.seats {
        s.life = 20;
    }
    let before = *w.g;
    let armed = gx_alloc::check::arm();
    let m = open_mark::<Undo, (), St>(&mut w.g, &()).unwrap();
    let (s0, s1) = w.activate_and_resolve::<Undo>(0, flinger, 1, None);
    assert_eq!((s0, s1), (23, 19));
    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0, "the engine allocates nothing");
    assert!(*w.g == before, "rollback across ability LKI is byte-equal");
}

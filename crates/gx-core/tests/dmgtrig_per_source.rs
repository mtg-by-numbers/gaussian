//! Damage grouped by source (`this::PER_SOURCE`, CR 603.2c, 120.3, 510.2):
//! one occurrence per source per simultaneous damage batch, with `EventAmount`
//! equal to the sum of matching damage that source dealt in the batch.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_core::act;
use gx_core::control::{Ctx, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, step};
use gx_core::exec::damage;
use gx_core::legal::{class, code};
use gx_prog::filter::{Clause, Filter, MAX_WORDS, patch, sig};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{On, Spell, Trigger, this};
use gx_state::event::{Event, open_mark, rollback};
use gx_state::journal::{NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d08_triggers::Pending;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::sba_cand::{counter::PLUS_ONE, counters_in};

type St = n4::Store;
type Dv = n4::Derived;

const COMBAT: u8 = 1 << 4;
const EITHER: u8 = 2 << 2;
const SEAT_OPPONENT: u8 = 2;
const BATTLEFIELD: u128 = 1 << 2;

const SWEEPER: u16 = 801;
const TRAMPLER: u16 = 802;
const WATCHER: u16 = 803;
const GROUP_WATCHER: u16 = 804;
const OPP_SWEEPER: u16 = 805;
const RECIP_WATCHER: u16 = 806;
const BEAR: u16 = 807;

fn creature_you_control() -> Filter {
    let lit = u128::from(CREATURE) << sig::TYPES | BATTLEFIELD << sig::ZONE;
    let mut f = Filter::ANY;
    f.clauses[0] = Clause { mask: lit, want: lit, patch: patch::CTRL_EQ };
    f.n = 1;
    f.with_reads()
}

struct Cards {
    gain_event_n: [Op; 2],
    counter_group: [Op; 4],
    group_consts: [u32; MAX_WORDS],
    group_consts_len: usize,
}

impl Cards {
    fn new() -> Self {
        let (mut gain_event_n, mut counter_group) = ([Op::ZERO; 2], [Op::ZERO; 4]);
        gx_prog::op::assemble("GAIN_LIFE ctx.controller, ctx.event_n\nRET", &mut gain_event_n)
            .unwrap();
        let add = format!("FOR_EACH_OBJ r0, #0, #3\nADD_COUNTERS r0, #{PLUS_ONE}, #1\nNEXT #0\nRET");
        gx_prog::op::assemble(&add, &mut counter_group).unwrap();
        let mut group_consts = [0u32; MAX_WORDS];
        let group_consts_len = Filter::EVENT_GROUP.encode(&mut group_consts);
        Self { gain_event_n, counter_group, group_consts, group_consts_len }
    }

    fn row(card: u16) -> Option<(u8, u8)> {
        match card {
            SWEEPER => Some((EITHER, this::SOURCE | this::PER_SOURCE)),
            TRAMPLER => Some((EITHER | COMBAT, this::SOURCE | this::PER_SOURCE)),
            WATCHER => Some((EITHER, this::PER_SOURCE)),
            GROUP_WATCHER => Some((EITHER, this::PER_SOURCE | this::GROUP)),
            OPP_SWEEPER => Some((SEAT_OPPONENT, this::SOURCE | this::PER_SOURCE)),
            RECIP_WATCHER => Some((COMBAT, this::PER_RECIPIENT)),
            _ => None,
        }
    }
}

impl Program for Cards {
    fn face(&self, card: u16, _: u8) -> Face {
        Face { types: CREATURE, power: 2, toughness: 2, name: u32::from(card), ..Face::default() }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
    fn features(&self) -> Features { Features { triggers: true, ..Features::NONE } }
    fn trigger(&self, card: u16, _: u8, i: u8) -> Option<Trigger<'_>> {
        let (seat, this_bits) = Self::row(card)?;
        let (ops, consts, regs): (&[Op], &[u32], u8) = match card {
            GROUP_WATCHER => (&self.counter_group, &self.group_consts[..self.group_consts_len], 1),
            RECIP_WATCHER => (&[], &[], 0),
            _ => (&self.gain_event_n, &[], 0),
        };
        let filter = if matches!(card, WATCHER | GROUP_WATCHER | RECIP_WATCHER) {
            creature_you_control()
        } else {
            Filter::ANY
        };
        (i == 0).then_some(Trigger {
            on: On::Damage,
            seat,
            this: this_bits,
            filter,
            effect: Spell { ops, consts, regs, routine: card - 700, ..Spell::EMPTY },
        })
    }
    fn trigger_by_routine(&self, routine: u16) -> Option<Trigger<'_>> {
        self.trigger(routine + 700, 0, 0)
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
    for s in &mut g.seats {
        s.life = 20;
    }
    World { g, d: Box::new(Dv::ZERO), x: Box::new(Scratch::ZERO), cards: Cards::new(), log: () }
}

impl World {
    fn create(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = {
            let r = gx_state::event::EmitStore::regions(&mut *self.g);
            (0..r.slots.len()).find(|&i| zone::bit(r.free, i)).expect("free slot")
        };
        let ev = Event::zone_move(
            0,
            slot as u32,
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        self.act(&[ev]);
        ObjRef { slot: slot as u16, incarnation: self.g.slots[slot].incarnation }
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

    fn deal(&mut self, evs: &[Event]) -> Vec<Pending> {
        let armed = gx_alloc::check::arm();
        self.act(evs);
        assert_eq!(armed.disarm(), 0, "engine allocates nothing");
        self.pending()
    }

    fn resolve_all(&mut self) {
        self.g.header.seat_fields[3] = 0;
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &self.cards, &mut *self.x);
        {
            let mut cx =
                Ctx::<NoJournal, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
            cx.push(FrameKind::Priority, 0, &[0, 0, 0, 0]).unwrap();
        }
        let pass = code(class::PASS, 0);
        let mut out =
            step::<NoJournal, (), St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
                .unwrap();
        for _ in 0..64 {
            let Outcome::Decision(d) = out else { break };
            let idx = match d.kind {
                DecisionKind::TriggerOrder => 0,
                DecisionKind::Priority => {
                    let stack =
                        zone::segment(&self.g.order, &self.g.zones, &n4::ZONE_HEADER_IDX, zone::stack(4));
                    let has_p = (0..self.g.pending.len())
                        .any(|i| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0);
                    if stack.is_empty() && !has_p {
                        break;
                    }
                    env.legal[..usize::from(d.count)]
                        .iter()
                        .position(|&c| c == pass)
                        .expect("pass offered") as u16
                }
                k => panic!("unexpected decision {k:?}"),
            };
            out = apply::<NoJournal, (), St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut self.log,
                &mut env,
                d.tag,
                idx,
            )
            .unwrap();
        }
    }
}

/// CR 603.2c, 120.3, 120.8: one source dealing simultaneous damage to multiple
/// recipients triggers once with the sum (ignoring 0-damage rows) and resolves with it.
#[test]
fn single_source_multiple_recipients_triggers_once_with_summed_amount() {
    let mut w = world(0);
    let s = w.create(0, SWEEPER).to_u32();
    let (b1, b2) = (w.create(1, BEAR).to_u32(), w.create(2, BEAR).to_u32());
    let p = w.deal(&[
        damage(s, b1, 2, false),
        damage(s, 1, 3, false),
        damage(s, 2, 0, false),
        damage(s, b2, 1, false),
    ]);
    assert_eq!(p.len(), 1, "one trigger for the source's batch");
    assert_eq!((p[0].source, p[0].amount), (s, 6));
    w.resolve_all();
    assert_eq!(w.g.seats[0].life, 26, "resolved trigger gained summed damage");
    let p2 = w.deal(&[damage(s, 1, 4, false)]);
    assert_eq!((p2.len(), p2[0].amount), (1, 4));
}

/// CR 510.2, 603.2c: combat-only `PER_SOURCE` ignores noncombat damage and sums
/// combat damage across blockers and trample excess to the defending player.
#[test]
fn combat_only_per_source_groups_combat_and_ignores_noncombat() {
    let mut w = world(0);
    let s = w.create(0, TRAMPLER).to_u32();
    let (b1, b2) = (w.create(1, BEAR).to_u32(), w.create(1, BEAR).to_u32());
    assert!(w.deal(&[damage(s, b1, 2, false), damage(s, 1, 3, false)]).is_empty());
    let p = w.deal(&[damage(s, b1, 2, true), damage(s, b2, 2, true), damage(s, 1, 3, true)]);
    assert_eq!(p.len(), 1);
    assert_eq!((p[0].source, p[0].amount), (s, 7));
}

/// CR 603.2c, 120.3: two matching sources each dealing damage to several
/// recipients in one interleaved batch trigger once per source with each sum.
#[test]
fn two_sources_each_hitting_multiple_recipients_trigger_once_per_source() {
    let mut w = world(0);
    w.create(0, WATCHER);
    let (a, b) = (w.create(0, BEAR).to_u32(), w.create(0, BEAR).to_u32());
    let (foe, tgt) = (w.create(1, BEAR).to_u32(), w.create(2, BEAR).to_u32());
    let p = w.deal(&[
        damage(a, 1, 1, false),
        damage(b, 1, 3, false),
        damage(foe, 2, 5, false),
        damage(a, tgt, 2, false),
        damage(b, 2, 4, false),
    ]);
    let got: Vec<u16> = p.iter().map(|x| x.amount).collect();
    assert_eq!(got, [3, 7], "source A dealt 1 + 2, source B dealt 3 + 4");
}

/// CR 603.2c, 120.3: a `PER_SOURCE | GROUP` trigger keeps each source's event
/// group separate when two sources each hit multiple recipients in one batch.
#[test]
fn per_source_with_event_group_keeps_each_sources_group_separate() {
    let mut w = world(0);
    w.create(0, GROUP_WATCHER);
    let (a, b) = (w.create(0, BEAR), w.create(0, BEAR));
    let p = w.deal(&[
        damage(a.to_u32(), 1, 1, false),
        damage(b.to_u32(), 1, 3, false),
        damage(a.to_u32(), 2, 2, false),
        damage(b.to_u32(), 2, 4, false),
    ]);
    let got: Vec<(u32, u16)> = p.iter().map(|x| (x.subject, x.amount)).collect();
    assert_eq!(got, [(a.to_u32(), 3), (b.to_u32(), 7)]);
    w.resolve_all();
    assert_eq!(counters_in(&w.g.counter_spill, &w.g.slots[usize::from(a.slot)], PLUS_ONE), 1);
    assert_eq!(counters_in(&w.g.counter_spill, &w.g.slots[usize::from(b.slot)], PLUS_ONE), 1);
}

/// CR 603.2c, 120.3: a `PER_SOURCE` trigger restricted to opponents sums only
/// damage dealt to opponents, ignoring damage to self or creatures.
#[test]
fn per_source_player_recipients_sums_only_matching_recipients() {
    let mut w = world(0);
    let s = w.create(0, OPP_SWEEPER).to_u32();
    let bear = w.create(1, BEAR).to_u32();
    let p = w.deal(&[
        damage(s, bear, 5, false),
        damage(s, 1, 2, false),
        damage(s, 0, 4, false),
        damage(s, 2, 3, false),
    ]);
    assert_eq!((p.len(), p[0].amount), (1, 5));
}

/// CR 603.2c, 510.2, D6: `PER_SOURCE` and `PER_RECIPIENT` entries coexist in
/// the same interleaved batch and Undo rollback is byte-equal with 0 allocs.
#[test]
fn per_source_and_per_recipient_coexist_and_rollback_byte_equal() {
    let mut w = world(0);
    let (src_w, rec_w) = (w.create(0, WATCHER).to_u32(), w.create(0, RECIP_WATCHER).to_u32());
    let (a, b) = (w.create(0, BEAR).to_u32(), w.create(0, BEAR).to_u32());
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
            &[damage(a, 1, 1, true), damage(b, 2, 2, true), damage(a, 2, 4, true), damage(b, 1, 8, true)],
            &[],
            &[],
        )
        .unwrap();
    }
    assert_eq!(armed.disarm(), 0);
    let p = w.pending();
    let src_amts: Vec<u16> = p.iter().filter(|x| x.source == src_w).map(|x| x.amount).collect();
    let rec_amts: Vec<u16> = p.iter().filter(|x| x.source == rec_w).map(|x| x.amount).collect();
    let armed = gx_alloc::check::arm();
    rollback::<Undo, (), St>(&mut w.g, &mut w.d, &mut (), m, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(src_amts, [5, 10], "by source: A=1+4, B=2+8");
    assert_eq!(rec_amts, [9, 6], "by recipient: seat 1=1+8, seat 2=2+4");
    assert!(*w.g == before, "rollback is byte-equal");
}

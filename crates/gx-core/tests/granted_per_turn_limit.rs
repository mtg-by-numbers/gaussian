//! Granted per-turn activated ability use limits (`ONCE_PER_TURN`, fixed
//! `MAX_PER_TURN`, and counted `MAX_PER_TURN`) are tracked per granting effect
//! (CR 113.2c, 400.7, 602.5b, 602.5c, 613.7a, 613.7d). Invented cards on a
//! hand-built program (scenario stubs cannot grant an activated ability).

gx_alloc::install!();

use gx_compile::filter::{self as cf, Site, Subtypes};
use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, LAND};
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, code};
use gx_ir::filter::{CardType, Filter as IrFilter, Relation};
use gx_prog::filter as pf;
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_prog::spell_legs::{MAX_PER_COUNT, MAX_PER_TURN};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op as PartOp, Part, Program, Rel, Static, layer};

const DECK: [u16; 20] = [FILLER; 20];

const FILLER: u16 = 1;
/// Vanilla creature that receives granted abilities (no printed abilities).
const HOLDER: u16 = 2;
/// Creature with a printed `ONCE_PER_TURN` ability (same routine as `GIVER_ONCE`).
const PRINTED_ONCE_HOLDER: u16 = 3;
/// Creature with a printed `MAX_PER_TURN 2` ability (same routine as `GIVER_MAX2`).
const PRINTED_MAX2_HOLDER: u16 = 4;
/// Artifact whose static grants `R_ONCE` (`ONCE_PER_TURN`) to creatures you control.
const GIVER_ONCE: u16 = 5;
/// Artifact whose static grants `R_MAX2` (`MAX_PER_TURN 2`) to creatures you control.
const GIVER_MAX2: u16 = 6;
/// Artifact whose static grants `R_MAX_LANDS` (`MAX_PER_TURN | MAX_PER_COUNT`) to creatures you control.
const GIVER_MAX_LANDS: u16 = 7;
/// Enchantment whose static removes all abilities from artifacts (layer 6).
const SUPPRESSOR: u16 = 8;
/// Basic land counted by `R_MAX_LANDS`.
const BASIC_LAND: u16 = 9;
/// Creature that has all activated abilities of all creature cards in graveyards.
const GATHERER: u16 = 10;
/// Creature planeswalker card with a `+2` and a `-2` loyalty ability.
const SEER: u16 = 11;
/// Creature planeswalker card with a `+1` loyalty ability.
const SAGE: u16 = 12;

const R_STAT_ONCE: u16 = 50;
const R_STAT_MAX2: u16 = 51;
const R_STAT_MAX_LANDS: u16 = 52;
const R_STAT_SUPPRESS: u16 = 53;

const R_STAT_GATHER: u16 = 54;

const R_ONCE: u16 = 100;
const R_MAX2: u16 = 101;
const R_MAX_LANDS: u16 = 102;
const R_PLUS2: u16 = 103;
const R_MINUS2: u16 = 104;
const R_PLUS1: u16 = 105;

const STAT_ONCE: [Static; 1] = [Static {
    routine: R_STAT_ONCE,
    parts: 1,
    zones: 0,
}];
const STAT_MAX2: [Static; 1] = [Static {
    routine: R_STAT_MAX2,
    parts: 1,
    zones: 0,
}];
const STAT_MAX_LANDS: [Static; 1] = [Static {
    routine: R_STAT_MAX_LANDS,
    parts: 1,
    zones: 0,
}];
const STAT_SUPPRESS: [Static; 1] = [Static {
    routine: R_STAT_SUPPRESS,
    parts: 1,
    zones: 0,
}];

const STAT_GATHER: [Static; 1] = [Static {
    routine: R_STAT_GATHER,
    parts: 1,
    zones: 0,
}];

const LEG_PLUS2: [Leg; 1] = [Leg {
    kind: leg::LOYALTY_ADD,
    n: 2,
    filter: pf::Filter::ANY,
}];
const LEG_MINUS2: [Leg; 1] = [Leg {
    kind: leg::LOYALTY_REMOVE,
    n: 2,
    filter: pf::Filter::ANY,
}];
const LEG_PLUS1: [Leg; 1] = [Leg {
    kind: leg::LOYALTY_ADD,
    n: 1,
    filter: pf::Filter::ANY,
}];
const LEG_ONCE: [Leg; 1] = [Leg {
    kind: leg::ONCE_PER_TURN,
    n: 1,
    filter: pf::Filter::ANY,
}];
const LEG_MAX2: [Leg; 1] = [Leg {
    kind: MAX_PER_TURN,
    n: 2,
    filter: pf::Filter::ANY,
}];

struct Book {
    gain1: [Op; 3],
    leg_max_lands: [Leg; 1],
}

impl Book {
    fn new() -> Self {
        let mut gain1 = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut gain1).unwrap();
        let lands_ir = IrFilter::AllOf(vec![
            IrFilter::Type(CardType::Land),
            IrFilter::Controller(Relation::You),
        ]);
        let lands_filter = cf::compile(&lands_ir, Site::Cost, &Subtypes::default()).unwrap();
        let leg_max_lands = [Leg {
            kind: MAX_PER_TURN,
            n: MAX_PER_COUNT,
            filter: lands_filter,
        }];
        Self {
            gain1,
            leg_max_lands,
        }
    }

    fn mk_ability<'a>(&'a self, routine: u16, costs: &'a [Leg]) -> Ability<'a> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.gain1,
                timing: Timing::Instant,
                routine,
                regs: 1,
                ..Spell::EMPTY
            },
            costs,
            zone: 0,
            identity: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let z = Face::default();
        match c {
            HOLDER | PRINTED_ONCE_HOLDER | PRINTED_MAX2_HOLDER => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                ..z
            },
            GATHERER | SEER | SAGE => Face {
                types: CREATURE,
                power: 1,
                toughness: 1,
                ..z
            },
            GIVER_ONCE | GIVER_MAX2 | GIVER_MAX_LANDS => Face {
                types: ARTIFACT,
                ..z
            },
            SUPPRESSOR => Face {
                types: ENCHANTMENT,
                ..z
            },
            BASIC_LAND => Face { types: LAND, ..z },
            _ => z,
        }
    }

    fn statics(&self, c: u16, _: u8) -> &[Static] {
        match c {
            GIVER_ONCE => &STAT_ONCE,
            GIVER_MAX2 => &STAT_MAX2,
            GIVER_MAX_LANDS => &STAT_MAX_LANDS,
            SUPPRESSOR => &STAT_SUPPRESS,
            GATHERER => &STAT_GATHER,
            _ => &[],
        }
    }

    fn part(&self, r: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        let creatures_you = Filter {
            types_any: CREATURE,
            ctl: Rel::You,
            ..Filter::default()
        };
        let artifacts = Filter {
            types_any: ARTIFACT,
            ctl: Rel::Any,
            ..Filter::default()
        };
        match r {
            R_STAT_ONCE => Some(Part {
                ext: 0,
                layer: layer::L6,
                op: PartOp::GrantActivated,
                arg: u64::from(R_ONCE),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: creatures_you,
            }),
            R_STAT_MAX2 => Some(Part {
                ext: 0,
                layer: layer::L6,
                op: PartOp::GrantActivated,
                arg: u64::from(R_MAX2),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: creatures_you,
            }),
            R_STAT_MAX_LANDS => Some(Part {
                ext: 0,
                layer: layer::L6,
                op: PartOp::GrantActivated,
                arg: u64::from(R_MAX_LANDS),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: creatures_you,
            }),
            R_STAT_GATHER => Some(Part {
                ext: 0,
                layer: layer::L6,
                op: PartOp::GrantActivatedOf,
                arg: gx_prog::count::COUNT_YARD | u64::from(CREATURE),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter::SELF,
            }),
            R_STAT_SUPPRESS => Some(Part {
                ext: 0,
                layer: layer::L6,
                op: PartOp::RemoveAll,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: artifacts,
            }),
            _ => None,
        }
    }

    fn ability(&self, c: u16, f: u8, i: u8) -> Option<Ability<'_>> {
        if f != 0 {
            return None;
        }
        match (c, i) {
            (PRINTED_ONCE_HOLDER, 0) => self.ability_by_routine(R_ONCE),
            (PRINTED_MAX2_HOLDER, 0) => self.ability_by_routine(R_MAX2),
            (SEER, 0) => self.ability_by_routine(R_PLUS2),
            (SEER, 1) => self.ability_by_routine(R_MINUS2),
            (SAGE, 0) => self.ability_by_routine(R_PLUS1),
            _ => None,
        }
    }

    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            R_ONCE => Some(self.mk_ability(R_ONCE, &LEG_ONCE)),
            R_MAX2 => Some(self.mk_ability(R_MAX2, &LEG_MAX2)),
            R_MAX_LANDS => Some(self.mk_ability(R_MAX_LANDS, &self.leg_max_lands)),
            R_PLUS2 => Some(self.mk_ability(R_PLUS2, &LEG_PLUS2)),
            R_MINUS2 => Some(self.mk_ability(R_MINUS2, &LEG_MINUS2)),
            R_PLUS1 => Some(self.mk_ability(R_PLUS1, &LEG_PLUS1)),
            _ => None,
        }
    }
}

struct W {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: Book,
    next: u32,
}

impl W {
    fn setup() -> (Self, Decision) {
        let mut w = Self {
            g: Box::new(n4::Store::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            next: 300,
        };
        w.g.set_rng(&Xoshiro256::from_seed(17));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap()
        });
        let Outcome::Decision(mut d) = step::<NoJournal, (), n4::Store, StoreRng>(
            &mut w.g,
            &mut w.d,
            &mut (),
            &mut Env::new(&mut StoreRng, &w.book, &mut *w.x),
        )
        .unwrap() else {
            panic!("expected decision");
        };
        // Advance to seat 0's first main phase.
        while !(d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == 3) {
            d = w.apply(d, 0);
        }
        (w, d)
    }

    fn with<T>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, NoJournal, (), n4::Store, StoreRng>) -> T) -> T {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &self.book, &mut *self.x);
        f(&mut Ctx::new(&mut *self.g, &mut *self.d, &mut (), &mut env))
    }

    fn apply(&mut self, d: Decision, i: u16) -> Decision {
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &self.book, &mut *self.x);
        let Outcome::Decision(n) =
            apply::<NoJournal, (), n4::Store, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
                .unwrap()
        else {
            panic!("expected decision");
        };
        n
    }

    fn codes(&mut self, d: Decision) -> Vec<u32> {
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            gx_core::legal::fill(cx, f, d.kind)
        });
        self.x.legal[..n as usize].to_vec()
    }

    fn put_bf(&mut self, card: u16, owner: u8) -> ObjRef {
        self.put(card, owner, zone::battlefield(4))
    }

    fn put(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let id = self.next;
        self.next += 1;
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(
                &Event::zone_move(b, id, pack_dest(to, Pos::Bottom), Cause::Create)
                    .with_b(u32::from(card) | (u32::from(owner) << 24)),
                &[],
            )
            .unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(owner);
        o
    }

    fn exile(&mut self, o: ObjRef) -> ObjRef {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(
                &Event::zone_move(b, o.to_u32(), pack_dest(zone::exile(4), Pos::Top), Cause::Exile),
                &[],
            )
            .unwrap()
        })
    }

    /// Moves an object from exile back to the battlefield under `owner` (CR 400.7).
    fn return_to_bf(&mut self, o: ObjRef, owner: u8) -> ObjRef {
        let ret = self.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(
                &Event::zone_move(
                    b,
                    o.to_u32(),
                    pack_dest(zone::battlefield(4), Pos::Bottom),
                    Cause::Effect,
                ),
                &[],
            )
            .unwrap()
        });
        self.g.slots[usize::from(ret.slot)].set_controller(owner);
        ret
    }

    fn life(&self, seat: u8) -> i32 {
        self.g.seats[usize::from(seat)].life
    }

    fn turn_no(&self) -> u32 {
        self.g.turn_plan.turn_no
    }

    fn offered(&mut self, d: Decision, o: ObjRef, idx: u8) -> bool {
        let want = act(o, idx);
        let listed = self.codes(d).contains(&want);
        let prepared = self.with(|cx| activate::prepare(cx, d.seat, o.slot, idx).is_ok());
        assert_eq!(
            listed, prepared,
            "listing and prepare must agree for slot {} ability {idx}",
            o.slot
        );
        listed
    }

    /// Activates ability `idx` of `o` and passes all 4 seats so it resolves,
    /// returning to `d.seat`'s priority.
    fn activate_and_resolve(&mut self, d: Decision, o: ObjRef, idx: u8) -> Decision {
        let want = act(o, idx);
        let cs = self.codes(d);
        assert!(
            cs.contains(&want),
            "ability {idx} on slot {} not offered in {cs:?}",
            o.slot
        );
        self.with(|cx| {
            cx.answer(d.frame, 0).unwrap();
            activate::begin(cx, d.seat, o.slot, idx).unwrap();
        });
        let mut rng = StoreRng;
        let mut env = Env::new(&mut rng, &self.book, &mut *self.x);
        let Outcome::Decision(mut cur) = step::<NoJournal, (), n4::Store, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut env,
        )
        .unwrap() else {
            panic!("expected decision after begin");
        };
        // Pass all 4 seats so the ability on the stack resolves.
        for _ in 0..4 {
            assert_eq!(cur.kind, DecisionKind::Priority);
            cur = self.apply(cur, 0);
        }
        assert_eq!(cur.kind, DecisionKind::Priority);
        assert_eq!(cur.seat, d.seat);
        cur
    }

    /// Passes priority until a later turn where `seat` is the active player and
    /// holds priority (so resolving an ability returns priority to `seat`, CR 117.3b).
    fn advance_to_next_turn_priority(&mut self, mut d: Decision, seat: u8) -> Decision {
        let start_turn = self.turn_no();
        for _ in 0..400 {
            if self.turn_no() > start_turn
                && self.g.turn_plan.active == seat
                && d.kind == DecisionKind::Priority
                && d.seat == seat
            {
                return d;
            }
            d = self.apply(d, 0);
        }
        panic!("did not reach next turn priority for seat {seat}");
    }

    /// Removes `o` cleanly using `Op::MoveZone`? No: `exile` already does `zone_move` via `emit`.
    fn active_links_for(&self, o: ObjRef) -> Vec<(u16, u16)> {
        let owner = o.to_u32();
        gx_core::marks::used_rows(&self.g.links_free, self.g.links.len())
            .filter_map(|i| self.g.links.get(i))
            .filter(|rec| rec.owner == owner)
            .map(|rec| (rec.link, rec.value))
            .collect()
    }

    fn clear_noop(&mut self) {
        let _ = K::LinkClear;
    }
}

fn act(o: ObjRef, idx: u8) -> u32 {
    code(class::ACTIVATE, activate::operand(o.slot, idx))
}

#[test]
fn second_giver_grants_fresh_once_per_turn_use_while_first_stays_spent() {
    // CR 602.5c, 113.2c: a restriction on an acquired activated ability applies
    // only to that ability as acquired from that object, not to another instance
    // granted by a different object.
    let (mut w, mut d) = W::setup();
    let s = d.seat;
    w.clear_noop();
    let holder = w.put_bf(HOLDER, s);
    let giver1 = w.put_bf(GIVER_ONCE, s);

    assert!(w.offered(d, holder, 0));
    d = w.activate_and_resolve(d, holder, 0);
    assert_eq!(w.life(s), 21);
    // First giver stays: its use stays spent.
    assert!(!w.offered(d, holder, 0));

    // A second giver enters while the first is still present: the first stays
    // spent (index 0) and the second has its own fresh use (index 1).
    let giver2 = w.put_bf(GIVER_ONCE, s);
    assert!(!w.offered(d, holder, 0), "first giver stays spent while present");
    assert!(w.offered(d, holder, 1), "second giver has its own use");
    d = w.activate_and_resolve(d, holder, 1);
    assert_eq!(w.life(s), 22);
    assert!(!w.offered(d, holder, 0));
    assert!(!w.offered(d, holder, 1));

    // Both leave and a third giver enters in the same turn: the third giver's
    // ability is at index 0 and has a fresh use of its own.
    w.exile(giver1);
    w.exile(giver2);
    assert!(!w.offered(d, holder, 0));
    let _giver3 = w.put_bf(GIVER_ONCE, s);
    assert!(
        w.offered(d, holder, 0),
        "new giver in the same turn grants a fresh use (CR 602.5c, 113.2c)"
    );
    d = w.activate_and_resolve(d, holder, 0);
    assert_eq!(w.life(s), 23);
    assert!(!w.offered(d, holder, 0));
}

#[test]
fn second_giver_grants_fresh_max_per_turn_uses_fixed_and_counted() {
    // CR 602.5c, 113.2c: "no more than N times each turn" (fixed N and counted N)
    // tracks uses per granting effect.
    let (mut w, mut d) = W::setup();
    let s = d.seat;
    let holder = w.put_bf(HOLDER, s);

    // Fixed MAX_PER_TURN 2.
    let g1 = w.put_bf(GIVER_MAX2, s);
    assert!(w.offered(d, holder, 0));
    d = w.activate_and_resolve(d, holder, 0);
    assert!(w.offered(d, holder, 0), "second of 2 uses");
    d = w.activate_and_resolve(d, holder, 0);
    assert_eq!(w.life(s), 22);
    assert!(!w.offered(d, holder, 0), "spent while giver 1 stays");

    w.exile(g1);
    let g2 = w.put_bf(GIVER_MAX2, s);
    assert!(w.offered(d, holder, 0), "giver 2 has fresh 2 uses");
    d = w.activate_and_resolve(d, holder, 0);
    assert!(w.offered(d, holder, 0), "giver 2 second use");
    d = w.activate_and_resolve(d, holder, 0);
    assert_eq!(w.life(s), 24);
    assert!(!w.offered(d, holder, 0));
    w.exile(g2);

    // Counted MAX_PER_TURN (equal to lands you control = 2).
    let _l1 = w.put_bf(BASIC_LAND, s);
    let _l2 = w.put_bf(BASIC_LAND, s);
    let c1 = w.put_bf(GIVER_MAX_LANDS, s);
    assert!(w.offered(d, holder, 0));
    d = w.activate_and_resolve(d, holder, 0);
    assert!(w.offered(d, holder, 0));
    d = w.activate_and_resolve(d, holder, 0);
    assert_eq!(w.life(s), 26);
    assert!(!w.offered(d, holder, 0), "counted giver 1 spent");

    w.exile(c1);
    let _c2 = w.put_bf(GIVER_MAX_LANDS, s);
    assert!(w.offered(d, holder, 0), "counted giver 2 has fresh 2 uses");
    d = w.activate_and_resolve(d, holder, 0);
    assert!(w.offered(d, holder, 0));
    d = w.activate_and_resolve(d, holder, 0);
    assert_eq!(w.life(s), 28);
    assert!(!w.offered(d, holder, 0));
}

#[test]
fn giver_blink_refreshes_while_losing_and_regaining_abilities_stays_spent() {
    // CR 400.7, 613.7d: a giver that leaves the battlefield and returns is a new
    // object with a fresh timestamp and grants a fresh use.
    // CR 400.7, 613.7a: a giver that loses and regains its abilities without
    // leaving the battlefield is the same object, so its use stays spent.
    let (mut w, mut d) = W::setup();
    let s = d.seat;
    let holder = w.put_bf(HOLDER, s);
    let giver = w.put_bf(GIVER_ONCE, s);

    d = w.activate_and_resolve(d, holder, 0);
    assert_eq!(w.life(s), 21);
    assert!(!w.offered(d, holder, 0));

    // Giver loses its abilities via Suppressor, then regains them in the same turn.
    let sup = w.put_bf(SUPPRESSOR, s);
    assert!(!w.offered(d, holder, 0), "no granted ability while suppressed");
    w.exile(sup);
    assert!(
        !w.offered(d, holder, 0),
        "same giver regaining abilities keeps its use spent (CR 400.7, 613.7a)"
    );

    // Now giver leaves and returns in the same turn (CR 400.7): fresh use.
    let exiled = w.exile(giver);
    assert!(!w.offered(d, holder, 0));
    let _returned = w.return_to_bf(exiled, s);
    assert!(
        w.offered(d, holder, 0),
        "returned giver is a new object with a fresh use (CR 400.7, 613.7d)"
    );
    d = w.activate_and_resolve(d, holder, 0);
    assert_eq!(w.life(s), 22);
    assert!(!w.offered(d, holder, 0));

    // Same lose-and-regain check for MAX_PER_TURN 2: spend 1 of 2, suppress and
    // unsuppress -> still 1 left, not 2.
    let holder2 = w.put_bf(HOLDER, s);
    let m_giver = w.put_bf(GIVER_MAX2, s);
    // Index 0 is GIVER_ONCE (returned), index 1 is GIVER_MAX2.
    assert!(w.offered(d, holder2, 1));
    d = w.activate_and_resolve(d, holder2, 1);
    assert_eq!(w.life(s), 23);
    let sup2 = w.put_bf(SUPPRESSOR, s);
    assert!(!w.offered(d, holder2, 1));
    w.exile(sup2);
    assert!(w.offered(d, holder2, 1), "one of two uses remains");
    d = w.activate_and_resolve(d, holder2, 1);
    assert_eq!(w.life(s), 24);
    assert!(
        !w.offered(d, holder2, 1),
        "second use spent: losing/regaining abilities did not reset the count"
    );
    let m_exiled = w.exile(m_giver);
    let _m_back = w.return_to_bf(m_exiled, s);
    assert!(w.offered(d, holder2, 1), "returned MAX_PER_TURN giver is fresh");
    d = w.activate_and_resolve(d, holder2, 1);
    d = w.activate_and_resolve(d, holder2, 1);
    assert_eq!(w.life(s), 26);
    assert!(!w.offered(d, holder2, 1));
}

#[test]
fn printed_per_turn_abilities_are_untouched_by_grants() {
    // CR 602.5b, 602.5c, 113.2c: a printed once-each-turn (or max-per-turn)
    // ability keeps its own per-object use independent of any granted instance
    // (even of the exact same routine).
    let (mut w, mut d) = W::setup();
    let s = d.seat;
    let printed_once = w.put_bf(PRINTED_ONCE_HOLDER, s);
    let giver1 = w.put_bf(GIVER_ONCE, s);

    // Index 0 = printed ONCE_PER_TURN, index 1 = granted ONCE_PER_TURN (same routine).
    assert!(w.offered(d, printed_once, 0));
    assert!(w.offered(d, printed_once, 1));

    // Spend the printed ability: granted stays ready.
    d = w.activate_and_resolve(d, printed_once, 0);
    assert_eq!(w.life(s), 21);
    assert!(!w.offered(d, printed_once, 0), "printed spent");
    assert!(w.offered(d, printed_once, 1), "granted still ready");

    // Spend the granted ability too.
    d = w.activate_and_resolve(d, printed_once, 1);
    assert_eq!(w.life(s), 22);
    assert!(!w.offered(d, printed_once, 0));
    assert!(!w.offered(d, printed_once, 1));

    // Replace giver 1 with giver 2: printed stays spent, giver 2 is fresh.
    w.exile(giver1);
    let _giver2 = w.put_bf(GIVER_ONCE, s);
    assert!(!w.offered(d, printed_once, 0), "printed stays spent");
    assert!(w.offered(d, printed_once, 1), "new giver is fresh");
    d = w.activate_and_resolve(d, printed_once, 1);
    assert_eq!(w.life(s), 23);
    assert!(!w.offered(d, printed_once, 1));

    // Printed MAX_PER_TURN 2 beside a granted MAX_PER_TURN 2 of the same routine.
    let printed_max2 = w.put_bf(PRINTED_MAX2_HOLDER, s);
    let mg1 = w.put_bf(GIVER_MAX2, s);
    // Index 0 = printed R_MAX2, index 1 = GIVER_ONCE (_giver2), index 2 = GIVER_MAX2 (mg1).
    d = w.activate_and_resolve(d, printed_max2, 2);
    d = w.activate_and_resolve(d, printed_max2, 2);
    assert!(!w.offered(d, printed_max2, 2), "granted max2 spent");
    assert!(w.offered(d, printed_max2, 0), "printed max2 untouched");
    d = w.activate_and_resolve(d, printed_max2, 0);
    d = w.activate_and_resolve(d, printed_max2, 0);
    assert!(!w.offered(d, printed_max2, 0), "printed max2 now spent");
    w.exile(mg1);
    let _mg2 = w.put_bf(GIVER_MAX2, s);
    assert!(!w.offered(d, printed_max2, 0), "printed max2 stays spent");
    assert!(w.offered(d, printed_max2, 2), "new max2 giver is fresh");
}

#[test]
fn granted_per_turn_uses_reset_on_the_next_turn() {
    // CR 602.5b, 602.5c: per-turn marks for granted abilities are cleared when
    // the next turn begins.
    let (mut w, mut d) = W::setup();
    let s = d.seat;
    let holder = w.put_bf(HOLDER, s);
    let _land = w.put_bf(BASIC_LAND, s);
    let _g_once = w.put_bf(GIVER_ONCE, s);
    let _g_max2 = w.put_bf(GIVER_MAX2, s);
    let _g_lands = w.put_bf(GIVER_MAX_LANDS, s);

    // Spend all three on turn 1.
    d = w.activate_and_resolve(d, holder, 0);
    d = w.activate_and_resolve(d, holder, 1);
    d = w.activate_and_resolve(d, holder, 1);
    d = w.activate_and_resolve(d, holder, 2);
    assert_eq!(w.life(s), 24);
    assert!(!w.offered(d, holder, 0));
    assert!(!w.offered(d, holder, 1));
    assert!(!w.offered(d, holder, 2));
    assert!(!w.active_links_for(holder).is_empty());

    // Advance to the next turn where `s` gets priority.
    d = w.advance_to_next_turn_priority(d, s);
    assert!(
        w.active_links_for(holder).is_empty(),
        "next turn sweep cleared all per-turn grant marks"
    );
    assert!(w.offered(d, holder, 0), "once-each-turn fresh next turn");
    assert!(w.offered(d, holder, 1), "max-per-turn fresh next turn");
    assert!(w.offered(d, holder, 2), "counted max-per-turn fresh next turn");

    // Spend each again on the next turn.
    d = w.activate_and_resolve(d, holder, 0);
    assert!(!w.offered(d, holder, 0));
    d = w.activate_and_resolve(d, holder, 1);
    assert!(w.offered(d, holder, 1));
    d = w.activate_and_resolve(d, holder, 1);
    assert!(!w.offered(d, holder, 1));
    d = w.activate_and_resolve(d, holder, 2);
    assert!(!w.offered(d, holder, 2));
    assert_eq!(w.life(s), 28);
}

/// CR 606.3, 606.6: a creature that has the loyalty abilities of two cards is no planeswalker but a
/// permanent, so it activates one of them each turn, whichever card it is from, and none that takes
/// more loyalty counters than it has. A second creature like it has a use of its own.
#[test]
fn loyalty_abilities_of_a_set_of_cards_share_one_use_of_the_permanent() {
    let (mut w, d) = W::setup();
    let s = d.seat;
    w.put(SEER, 0, zone::graveyard(0));
    w.put(SAGE, 1, zone::graveyard(1));
    let one = w.put_bf(GATHERER, s);
    let two = w.put_bf(GATHERER, s);
    let offers = |w: &mut W, d, o| [0, 1, 2].map(|i| w.offered(d, o, i));
    assert_eq!(offers(&mut w, d, one), [true, false, true]);
    let life = w.life(s);
    let d = w.activate_and_resolve(d, one, 0);
    assert_eq!(w.life(s), life + 1);
    assert_eq!(offers(&mut w, d, one), [false; 3], "one use a turn");
    assert_eq!(offers(&mut w, d, two), [true, false, true]);
    let mut d = d;
    let turn = w.turn_no();
    while !(d.kind == DecisionKind::Priority
        && d.seat == s
        && w.turn_no() == turn + 4
        && w.g.turn_plan.cursor == 3)
    {
        d = w.apply(d, 0);
    }
    assert_eq!(offers(&mut w, d, one), [true; 3], "two counters pay for -2");
}

/// How many rows of the table of link rows are free.
fn free_links(w: &W) -> usize {
    let used = gx_core::marks::used_rows(&w.g.links_free, w.g.links.len()).count();
    w.g.links.len() - used
}

#[test]
fn seventeen_givers_of_one_counted_ability_count_apart() {
    // CR 602.5b, 602.5c: each of seventeen equal given abilities has its own three uses.
    let (mut w, mut d) = W::setup();
    let s = d.seat;
    let holder = w.put_bf(HOLDER, s);
    for _ in 0..3 {
        w.put_bf(BASIC_LAND, s);
    }
    for _ in 0..17 {
        w.put_bf(GIVER_MAX_LANDS, s);
    }
    let before = free_links(&w);
    for used in 1..=3 {
        for k in 0..17 {
            assert!(w.offered(d, holder, k), "use {used} of ability {k}");
            d = w.activate_and_resolve(d, holder, k);
        }
    }
    assert_eq!(w.life(s), 20 + 51);
    assert!((0..17).all(|k| !w.offered(d, holder, k)));
    // Three uses are two bits: two rows for each ability.
    assert_eq!(before - free_links(&w), 34);
    println!(
        "free link rows: {before} before, {} at the peak",
        free_links(&w)
    );
    let d = w.advance_to_next_turn_priority(d, s);
    assert_eq!(free_links(&w), before, "the turn frees them");
    assert!((0..17).all(|k| w.offered(d, holder, k)));
}

#[test]
fn a_counted_ability_with_no_room_for_its_count_is_not_offered() {
    // CR 602.5b: the table of link rows is shared, so it can be full; the ability is refused before it is offered.
    let (mut w, mut d) = W::setup();
    let s = d.seat;
    let holder = w.put_bf(HOLDER, s);
    for _ in 0..5 {
        w.put_bf(BASIC_LAND, s);
    }
    w.put_bf(GIVER_MAX_LANDS, s);
    let fill = |w: &mut W, to: usize| {
        for v in 0..free_links(w).saturating_sub(to) {
            let ev = Event::new(K::LinkSet, 0)
                .with_a(holder.to_u32())
                .with_b(0x10 | (v as u32) << 16)
                .with_cause(gx_state::event::emit::LINK_BY_VALUE);
            w.with(|cx| cx.emit_with(&ev, &[]).unwrap());
        }
        assert_eq!(free_links(w), to);
    };
    fill(&mut w, 3);
    assert!(w.offered(d, holder, 0));
    d = w.activate_and_resolve(d, holder, 0);
    assert_eq!((w.life(s), free_links(&w)), (21, 2));
    // Two are free: the second use needs none more, as it gives one back.
    assert!(w.offered(d, holder, 0));
    d = w.activate_and_resolve(d, holder, 0);
    assert_eq!((w.life(s), free_links(&w)), (22, 2));
    d = w.activate_and_resolve(d, holder, 0);
    assert_eq!((w.life(s), free_links(&w)), (23, 1));
    assert!(!w.offered(d, holder, 0), "no room is known to be left");
}

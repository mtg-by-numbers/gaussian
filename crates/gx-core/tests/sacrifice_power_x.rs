//! The power of a permanent an activation's cost sacrifices becomes the
//! ability's X (`leg::SACRIFICE_OTHER_POWER`, CR 602.2b, 400.7j) through the
//! public activation path: a negative power is 0 (CR 107.1b) rather than a
//! wrapped amount, and a cost stage that rolls the activation back leaves
//! neither the stack object nor the X it wrote (D6, CR 734). A four-seat
//! Commander scenario cannot put a creature at a negative power or leave a
//! cost leg short, so those cases live here.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::activate;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::filter::{Atom, Clause, Filter, atom, cmp};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Timing, leg};
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    Face, Filter as PartFilter, Op as PartOp, Part, Program, Rel, Static, layer,
};
use gx_view::chars;
use gx_view::derive::{Buffer, ViewId};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// An artifact whose ability 0 gains X life: the cost sacrifices one other
/// creature and its power is the X. Ability 1 pays that leg, then a second
/// one that a sacrifice can leave short, so the cost stage rolls the
/// activation back (CR 602.2b, 734.1).
const ALTAR: u16 = 1;
/// A 1/3 creature: a -1 power creature under the chill (CR 107.1b).
const PEST: u16 = 2;
/// A 4/4 creature.
const BEAST: u16 = 3;
/// A 1/3 creature.
const CUB: u16 = 4;
/// An artifact whose static gives its controller's creatures -2/-0.
const CHILL: u16 = 5;
/// Library filler.
const FILLER: u16 = 6;

const R_X_LIFE: u16 = 100;
const R_ONE_LIFE: u16 = 101;
const R_CHILL: u16 = 102;
const R_TWO_POWER: u16 = 103;
const R_MANA_X: u16 = 104;

const DECK: [u16; 20] = [FILLER; 20];

/// The creatures the chill reaches: card type CREATURE, its controller's.
fn creatures() -> PartFilter {
    PartFilter {
        types_any: CREATURE,
        ctl: Rel::You,
        ..PartFilter::default()
    }
}

/// A creature filter: card type CREATURE, and power 4 or greater when `big`.
fn creature(big: bool) -> Filter {
    let mut f = Filter::ANY;
    let ty = u128::from(CREATURE) << gx_prog::filter::sig::TYPES;
    f.clauses[0] = Clause {
        mask: ty,
        want: ty,
        ..Clause::default()
    };
    f.n = 1;
    if big {
        f.atoms[0] = Atom {
            kind: atom::POWER,
            cmp: cmp::GE,
            value: 4,
            clauses: 1,
        };
        f.atoms_n = 1;
    }
    f.with_reads()
}

/// The cost leg this test crate exercises: sacrifice another creature, whose
/// power as it is sacrificed is the ability's X (CR 400.7j).
fn power_leg(filter: Filter) -> Leg {
    Leg {
        kind: leg::SACRIFICE_OTHER_POWER,
        n: 1,
        filter,
    }
}

struct Book {
    x_life: [Op; 3],
    one_life: [Op; 3],
    mana_x: [Op; 4],
    one: [Leg; 1],
    two: [Leg; 2],
    bad: [Leg; 1],
    chill: [Static; 1],
}

impl Book {
    fn new() -> Self {
        let mut x_life = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, ctx.x\nRET", &mut x_life).unwrap();
        let mut one_life = [Op::ZERO; 3];
        assemble("GAIN_LIFE ctx.controller, #1\nRET", &mut one_life).unwrap();
        // A mana word's count rides in bits 16 to 23 (05 "Mana units"), so
        // the amount is `ctx.x` shifted there, one 8-bit shift at a time: the
        // assembler's immediates are 16 bits.
        let mut mana_x = [Op::ZERO; 4];
        assemble(
            "MUL r0, ctx.x, #256\nMUL r0, r0, #256\nADD_MANA ctx.controller, r0\nRET",
            &mut mana_x,
        )
        .unwrap();
        Self {
            x_life,
            one_life,
            mana_x,
            one: [power_leg(creature(false))],
            two: [
                power_leg(creature(false)),
                Leg {
                    kind: leg::SACRIFICE,
                    n: 1,
                    filter: creature(true),
                },
            ],
            // A leg of this kind takes exactly one object: any other count
            // is a program error, so the ability is never offered.
            bad: [Leg {
                kind: leg::SACRIFICE_OTHER_POWER,
                n: 2,
                filter: creature(false),
            }],
            chill: [Static {
                routine: R_CHILL,
                parts: 1,
                zones: 0,
            }],
        }
    }

    fn mk<'a>(&'a self, ops: &'a [Op], costs: &'a [Leg], routine: u16) -> Ability<'a> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops,
                consts: &[],
                timing: Timing::Instant,
                routine,
                regs: 1,
                ..Spell::EMPTY
            },
            costs,
            identity: 0,
            zone: 0,
        }
    }

    fn by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        match routine {
            R_X_LIFE => Some(self.mk(&self.x_life, &self.one, routine)),
            R_ONE_LIFE => Some(self.mk(&self.one_life, &self.two, routine)),
            R_TWO_POWER => Some(self.mk(&self.one_life, &self.bad, routine)),
            // The same leg on a mana ability (CR 605.1a): the compile-time bit
            // is this row's, set here rather than derived.
            R_MANA_X => {
                let mut ab = self.mk(&self.mana_x, &self.one, routine);
                ab.mana = true;
                Some(ab)
            }
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, power, toughness) = match card {
            ALTAR | CHILL => (ARTIFACT, 0, 0),
            PEST => (CREATURE, 1, 3),
            BEAST => (CREATURE, 4, 4),
            CUB => (CREATURE, 1, 3),
            _ => (0, 0, 0),
        };
        Face {
            types,
            power,
            toughness,
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == CHILL { &self.chill } else { &[] }
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == R_CHILL && part == 0).then_some(Part {
            ext: 0,
            layer: layer::L7C,
            op: PartOp::ModPt,
            arg: 0,
            p: -2,
            t: 0,
            from_regs: false,
            cda: false,
            filter: creatures(),
        })
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        None
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (ALTAR, 0) => self.by_routine(R_X_LIFE),
            (ALTAR, 1) => self.by_routine(R_ONE_LIFE),
            (ALTAR, 2) => self.by_routine(R_TWO_POWER),
            (ALTAR, 3) => self.by_routine(R_MANA_X),
            _ => None,
        }
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        self.by_routine(routine)
    }
}

struct NoLog;
impl FullLog for NoLog {
    fn append(&mut self, _: &Event) {}
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(7));
        let decks: [&[u16]; 2] = [&DECK; 2];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = NoLog;
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    /// Puts a new `card` owned by `seat` on the battlefield.
    fn put(&mut self, seat: u8, card: u16) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .unwrap() as u16;
        let ev = Event::new(K::ZoneMove, 0)
            .with_a(u32::from(slot))
            .with_b(u32::from(card) | (u32::from(seat) << 24))
            .with_c(pack_dest(zone::battlefield(4), Pos::Top))
            .with_cause(Cause::Create as u8);
        gx_state::event::emit::<J, _, _>(&mut *self.g, &mut *self.d, &mut NoLog, &ev, &[]).unwrap()
    }

    fn step(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut NoLog, &mut env)
            .unwrap()
        {
            Outcome::Decision(dec) => dec,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn apply_idx(&mut self, dec: &Decision, idx: u16) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        match apply::<J, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut NoLog,
            &mut env,
            dec.tag,
            idx,
        )
        .unwrap()
        {
            Outcome::Decision(next) => next,
            other => panic!("expected decision, got {other:?}"),
        }
    }

    fn find_code(&mut self, dec: &Decision, want: u32) -> Option<u16> {
        let (posing, kind) = (dec.frame, dec.kind);
        (0..dec.count).find(|&i| {
            self.with(|cx| {
                let f = cx.frame(posing).unwrap();
                legal::nth(cx, f, kind, u32::from(i)).unwrap()
            }) == want
        })
    }

    fn has(&mut self, dec: &Decision, o: ObjRef, i: u8) -> bool {
        self.find_code(dec, act(o, i)).is_some()
    }

    fn apply_code(&mut self, dec: &Decision, want: u32) -> Decision {
        let idx = self
            .find_code(dec, want)
            .unwrap_or_else(|| panic!("action {want:#x} not offered"));
        self.apply_idx(dec, idx)
    }

    fn pass_both(&mut self, dec: Decision) -> Decision {
        let d1 = self.apply_code(&dec, code(class::PASS, 0));
        self.apply_code(&d1, code(class::PASS, 0))
    }

    fn main1(&mut self) -> Decision {
        let mut dec = self.step();
        for _ in 0..400 {
            if dec.kind == DecisionKind::Priority
                && dec.seat == 0
                && self.g.turn_plan.active == 0
                && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1
            {
                return dec;
            }
            let idx = if matches!(
                dec.kind,
                DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers
            ) {
                self.find_code(&dec, code(class::DONE, 0))
                    .expect("declaring none is offered")
            } else {
                0
            };
            dec = self.apply_idx(&dec, idx);
        }
        panic!("never reached seat 0's main phase");
    }

    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }

    /// The mana units in `seat`'s pool (05 "Mana units").
    fn pool(&mut self, seat: u8) -> u32 {
        let cells = gx_core::mana::pool(&mut *self.g, seat);
        cells
            .iter()
            .map(|&c| u32::from(gx_state::event::mana::count(c)))
            .sum()
    }

    /// The power of the object in slot `slot` after layer 7 (CR 613.4).
    fn power(&mut self, slot: u16) -> Option<i16> {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        env.derive
            .pull(&*self.g, &mut *self.d, ViewId::Chars)
            .unwrap();
        chars::power(&self.d.view(), usize::from(slot))
    }
}

fn act(o: ObjRef, i: u8) -> u32 {
    code(class::ACTIVATE, activate::operand(o.slot, i))
}

/// The action code of a mana ability's activation (CR 605.3a: the listing's
/// `MANA` class, not `ACTIVATE`).
fn mana_act(o: ObjRef, i: u8) -> u32 {
    code(class::MANA, activate::operand(o.slot, i))
}

/// A world with `cards` (owner, card) on the battlefield, at seat 0's first
/// main phase.
fn at_main(cards: &[(u8, u16)]) -> (World, [ObjRef; 4], Decision) {
    let mut w = World::new();
    let mut objs = [ObjRef::from_u32(0); 4];
    for (o, &(seat, card)) in objs.iter_mut().zip(cards) {
        *o = w.put(seat, card);
    }
    let dec = w.main1();
    (w, objs, dec)
}

/// CR 107.1b: a negative power is 0, not a wrapped amount. The 0/3 Pest
/// under a -2/-0 effect is a -1 power creature, so the ability's X is 0 and
/// the activation gains no life; the sacrifice still happens.
#[test]
fn a_negative_power_pays_zero() {
    let (mut w, [chill, altar, pest, ..], dec) = at_main(&[(0, CHILL), (0, ALTAR), (0, PEST)]);
    let _ = chill;
    assert_eq!(
        w.power(pest.slot),
        Some(-1),
        "the pest is a -1 power creature"
    );
    let armed = gx_alloc::check::arm();
    assert!(w.has(&dec, altar, 0), "the sacrifice leg has a candidate");
    let life = w.life(0);
    let dec = w.apply_code(&dec, act(altar, 0));
    assert_eq!(dec.kind, DecisionKind::Choose, "the sacrifice leg's choice");
    let dec = w.apply_code(&dec, code(class::CHOOSE, u32::from(pest.slot) + 16));
    assert_eq!(dec.kind, DecisionKind::Priority, "activated, not refused");
    assert_eq!(
        w.g.slots[usize::from(pest.slot)].zone,
        zone::graveyard(0),
        "sacrificed"
    );
    w.pass_both(dec);
    assert_eq!(w.life(0), life, "a -1 power is X = 0 (CR 107.1b)");
    assert_eq!(armed.disarm(), 0);
}

/// CR 605.3b, 400.7j, 608.2h: a mana ability never becomes a stack object,
/// so it has no `cast_x` to carry its X; the activation frame carries it to
/// the effect instead, which runs at once and adds the 4/4's power as mana.
#[test]
fn a_mana_abilitys_x_is_the_sacrificed_power() {
    let (mut w, [altar, beast, ..], dec) = at_main(&[(0, ALTAR), (0, BEAST)]);
    let armed = gx_alloc::check::arm();
    assert!(
        w.find_code(&dec, mana_act(altar, 3)).is_some(),
        "the mana ability has a candidate"
    );
    let dec = w.apply_code(&dec, mana_act(altar, 3));
    assert_eq!(dec.kind, DecisionKind::Choose, "the sacrifice leg's choice");
    let dec = w.apply_code(&dec, code(class::CHOOSE, u32::from(beast.slot) + 16));
    assert_eq!(
        dec.kind,
        DecisionKind::Priority,
        "a mana ability resolves at once (CR 605.3b)"
    );
    assert_eq!(
        w.g.slots[usize::from(beast.slot)].zone,
        zone::graveyard(0),
        "sacrificed"
    );
    assert_eq!(w.pool(0), 4, "the 4/4's power is the mana added");
    assert_eq!(armed.disarm(), 0);
}

/// CR 400.7j: the leg records exactly one object's power, so a leg of any
/// other count is a program error and the ability is never offered, even
/// with enough creatures to feed it.
#[test]
fn a_power_leg_of_two_objects_is_never_payable() {
    let (mut w, [altar, ..], dec) = at_main(&[(0, ALTAR), (0, BEAST), (0, CUB)]);
    let armed = gx_alloc::check::arm();
    assert!(w.has(&dec, altar, 0), "the one-object leg is offered");
    assert!(
        !w.has(&dec, altar, 2),
        "a two-object power leg is a program error"
    );
    assert_eq!(armed.disarm(), 0);
}

/// D6, CR 602.2b, 734.1: the cost stage writes the sacrificed power onto the
/// activation's own stack object before the move; when a later leg finds no
/// candidate the whole activation rolls back to its mark, so the store is
/// byte-equal to the state before it began: no stack object, no X, the
/// creature still on the battlefield.
#[test]
fn a_rolled_back_activation_records_nothing() {
    let (mut w, [altar, beast, cub, ..], dec) = at_main(&[(0, ALTAR), (0, BEAST), (0, CUB)]);
    let _ = cub;
    assert!(
        w.has(&dec, altar, 1),
        "one creature of any size and one 4/4 pays both legs"
    );
    // The snapshot allocates; the engine run below is armed.
    let snap = w.g.clone();
    let armed = gx_alloc::check::arm();
    let dec = w.apply_code(&dec, act(altar, 1));
    assert_eq!(dec.kind, DecisionKind::Choose, "the power leg's choice");
    // Eating the only 4/4 leaves the second leg no candidate: the activation
    // rolls back, and the X written for the first leg goes with it.
    let dec = w.apply_code(&dec, code(class::CHOOSE, u32::from(beast.slot) + 16));
    assert_eq!(
        dec.kind,
        DecisionKind::Priority,
        "rolled back, not activated"
    );
    assert!(*w.g == *snap, "store differs after the rollback");
    assert_eq!(
        w.g.slots[usize::from(beast.slot)].zone,
        zone::battlefield(4),
        "the sacrifice was undone"
    );
    assert_eq!(w.life(0), 20, "the ability never resolved");
    assert_eq!(armed.disarm(), 0);
}

/// The links pool can be full. The payment then takes the row of a paid object whose ability is gone, or
/// one of a token that is gone (CR 609.7a), never another record's, not even a dead one's; with no such row it goes on without its own and the
/// ability still resolves (CR 400.7j).
#[test]
fn a_full_links_pool_never_stops_the_payment() {
    use gx_core::marks::link::{CONVOKED, GONE_CARD, GONE_LOOKS, PAID_OBJECT, tag};
    for spare in [None, Some(PAID_OBJECT), Some(GONE_CARD), Some(GONE_LOOKS)] {
        let (mut w, [altar, beast, ..], dec) = at_main(&[(0, ALTAR), (0, BEAST)]);
        let life = w.life(0);
        let gone = beast.to_u32() + (1 << 16);
        for i in 0..w.g.links.len() {
            let l = &mut w.g.links[i];
            // Every row is of an object that is gone.
            (l.owner, l.link, l.value) = (gone, CONVOKED, i as u16);
        }
        w.g.links_free.fill(0);
        if let Some(link) = spare {
            w.g.links[7].link = link;
        }
        let before = w.g.links;
        let dec = w.apply_code(&dec, act(altar, 0));
        let dec = w.apply_code(&dec, code(class::CHOOSE, u32::from(beast.slot) + 16));
        let changed = (0..before.len()).filter(|&i| w.g.links[i] != before[i]);
        assert_eq!(changed.collect::<Vec<_>>(), if spare.is_some() { vec![7] } else { vec![] });
        if spare.is_some() {
            assert_eq!(w.g.links[7].value, tag(beast.to_u32()));
        }
        w.pass_both(dec);
        assert_eq!(w.life(0), life + 4, "the 4/4's power, spare row: {spare:?}");
    }
}

/// CR 400.7j, 609.7a: while the ability is on the stack one row names the creature it reads; the
/// ability that never is there writes none (CR 605.3b). A game saved by an engine that wrote no such
/// row has the ability alone, and it resolves the same.
#[test]
fn the_ability_names_the_creature_it_reads_while_it_waits() {
    use gx_core::marks::link::{PAID_OBJECT, tag};
    let rows = |w: &World| {
        let named = |l: &&_| matches!(l, gx_state::store::d05_cast_resolve::LinkedAbilityRecord { link: PAID_OBJECT, .. });
        w.g.links.iter().filter(named).map(|l| l.value).collect::<Vec<_>>()
    };
    for old in [false, true] {
        let (mut w, [altar, beast, ..], dec) = at_main(&[(0, ALTAR), (0, BEAST)]);
        let life = w.life(0);
        let dec = w.apply_code(&dec, act(altar, 0));
        let dec = w.apply_code(&dec, code(class::CHOOSE, u32::from(beast.slot) + 16));
        assert_eq!(rows(&w), [tag(beast.to_u32())]);
        if old {
            let at = w.g.links.iter().position(|l| l.link == PAID_OBJECT).unwrap();
            w.g.links[at] = gx_state::store::d05_cast_resolve::LinkedAbilityRecord::ZERO;
            w.g.links_free[at / 32] |= 1 << (at % 32);
        }
        w.pass_both(dec);
        assert_eq!(w.life(0), life + 4, "the 4/4's power, old save: {old}");
    }
    let (mut w, [altar, beast, ..], dec) = at_main(&[(0, ALTAR), (0, BEAST)]);
    let dec = w.apply_code(&dec, mana_act(altar, 3));
    w.apply_code(&dec, code(class::CHOOSE, u32::from(beast.slot) + 16));
    assert_eq!(rows(&w), [0u16; 0]);
}

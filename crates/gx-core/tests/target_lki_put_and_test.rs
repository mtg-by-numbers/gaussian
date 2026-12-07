//! Target LKI for `PUT_ONTO_BATTLEFIELD` register follow and `TEST` (`Cond::Is`)
//! (issue #1429 items 31 & 32; CR 400.7, 608.2h):
//!
//! 1. Reanimating a graveyard target via `PUT_ONTO_BATTLEFIELD` follows the
//!    moved permanent in `r0` (both directly and across a replacement
//!    suspension), so a trailing `GET` reads its live battlefield power (with
//!    battlefield anthems), not stale graveyard LKI.
//! 2. `Cond::Is(Target(0), filter)` (`TEST`) after destroying or bouncing the
//!    target reads its saved pre-move `TargetLki` copy (`r1`), seeing tapped
//!    state and battlefield-only granted types.
//!
//! Every test drives a real cast through `step`/`apply` with invented cards
//! and a `{0}` cost, and every run is armed: zero allocations.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT, SORCERY};
use gx_compile::routine::compile;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{arg_of, operand::OBJECT_BASE};
use gx_core::replace::DECLINE;
use gx_ir::effect::{Body, Destination, Effect, Players, Target as IrTarget, TargetKind};
use gx_ir::filter::{
    CardType, Filter as IrFilter, ObjRef as IrObjRef, ObjSet, PlayerRef, PlayerSet, Zone,
};
use gx_ir::flow::Cond;
use gx_ir::value::Value;
use gx_log::log::FullRing;
use gx_prog::filter::prop;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Target, Timing};
use gx_state::event::{Event, facet};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{
    Face, Filter as CeFilter, Op as CeOp, Part, Program, Rel, Static, layer, zone_bit,
};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;

const ROUTINE: u16 = 7;
const ANTHEM_ROUTINE: u16 = 8;
const ANIMATE_ROUTINE: u16 = 9;

/// The castable sorcery every deck holds.
const VERDICT: u16 = 1;
/// A 2/2 creature card.
const BEAR: u16 = 2;
/// An enchantment giving creatures +2/+2.
const BANNER: u16 = 3;
/// A noncreature artifact card.
const IDOL: u16 = 4;
/// An enchantment that animates artifacts into creatures on the battlefield.
const SPARK: u16 = 5;

const ONE_BF_OBJECT: [Target; 1] = [Target::plain(zone_bit::BATTLEFIELD, 0, false)];
const ONE_GY_CREATURE: [Target; 1] = [Target::plain(zone_bit::GRAVEYARD, CREATURE, false)];

const ANTHEM_STATICS: [Static; 1] = [Static {
    routine: ANTHEM_ROUTINE,
    parts: 1,
    zones: 0,
}];

const ANIMATE_STATICS: [Static; 1] = [Static {
    routine: ANIMATE_ROUTINE,
    parts: 2,
    zones: 0,
}];

struct Book {
    ops: Vec<Op>,
    consts: Vec<u32>,
    targets: &'static [Target],
    regs: u8,
}

impl Book {
    fn from_asm(text: &str, targets: &'static [Target], regs: u8) -> Self {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(text, &mut ops).expect("assembles") + 1;
        Self {
            ops: ops[..n].to_vec(),
            consts: Vec::new(),
            targets,
            regs,
        }
    }

    fn from_body(b: &Body, targets: &'static [Target]) -> Self {
        let c = compile(b, &Subtypes::default()).expect("body compiles");
        Self {
            ops: c.ops,
            consts: c.words,
            targets,
            regs: c.regs,
        }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            targets: self.targets,
            timing: Timing::Instant,
            ops: &self.ops,
            consts: &self.consts,
            regs: self.regs,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            VERDICT => Face {
                types: SORCERY,
                ..Face::default()
            },
            BEAR => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                ..Face::default()
            },
            BANNER | SPARK => Face {
                types: ENCHANTMENT,
                ..Face::default()
            },
            IDOL => Face {
                types: ARTIFACT,
                ..Face::default()
            },
            stub::MAY_EXILE_ENTERING => Face {
                types: ENCHANTMENT,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            BANNER => &ANTHEM_STATICS,
            SPARK => &ANIMATE_STATICS,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        match (routine, part) {
            (ANTHEM_ROUTINE, 0) => Some(Part {
                ext: 0,
                layer: layer::L7C,
                op: CeOp::ModPt,
                arg: 0,
                p: 2,
                t: 2,
                from_regs: false,
                cda: false,
                filter: CeFilter {
                    self_only: false,
                    types_any: CREATURE,
                    ctl: Rel::Any,
                    other: false,
                    attached: false,
                },
            }),
            (ANIMATE_ROUTINE, 0) => Some(Part {
                ext: 0,
                layer: layer::L4,
                op: CeOp::AddTypes,
                arg: u64::from(CREATURE),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: CeFilter {
                    self_only: false,
                    types_any: ARTIFACT,
                    ctl: Rel::Any,
                    other: false,
                    attached: false,
                },
            }),
            (ANIMATE_ROUTINE, 1) => Some(Part {
                ext: 0,
                layer: layer::L7B,
                op: CeOp::SetPt,
                arg: 0,
                p: 2,
                t: 2,
                from_regs: false,
                cda: false,
                filter: CeFilter {
                    self_only: false,
                    types_any: ARTIFACT,
                    ctl: Rel::Any,
                    other: false,
                    attached: false,
                },
            }),
            _ => None,
        }
    }

    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == VERDICT).then(|| self.spell())
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
}

const DECK: [u16; 20] = [VERDICT; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    log: FullRing,
}

impl World {
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            log: FullRing::default(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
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
            .unwrap();
        });
        w
    }

    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Ctx<'_, '_, Full, FullRing, St, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<Full, FullRing, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<Full, FullRing, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
            .unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<Full, FullRing, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }

    fn put_in(&mut self, card: u16, seat: u8, dest_zone: u8) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                slot as u32,
                pack_dest(dest_zone, Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        let s = &mut self.g.slots[usize::from(o.slot)];
        s.set_owner(seat);
        s.set_controller(seat);
        gx_state::event::EmitDerived::regions(&mut *self.d)
            .set_dirty_slot(usize::from(o.slot), facet::CONTROLLER);
        o
    }

    fn tap(&mut self, o: ObjRef) {
        let s = &mut self.g.slots[usize::from(o.slot)];
        s.status |= status::TAPPED;
        gx_state::event::EmitDerived::regions(&mut *self.d)
            .set_dirty_slot(usize::from(o.slot), facet::TAPPED);
    }

    fn life(&self, seat: usize) -> i32 {
        self.g.seats[seat].life
    }

    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }

    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}");
            };
            if d.kind == DecisionKind::Priority && d.count > 1 {
                return d;
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }

    fn choose(&mut self, t: &Decision, want: u32) -> u16 {
        (0..t.count)
            .find(|&i| arg_of(self.code(t, i)) == want)
            .unwrap_or_else(|| panic!("no candidate {want}"))
    }

    fn cast_and_resolve(&mut self, target: ObjRef, decline_replace: bool) -> (u8, bool) {
        let d = self.until_cast();
        let caster = d.seat;
        self.g.slots[usize::from(target.slot)].set_owner(caster);
        gx_state::event::EmitDerived::regions(&mut *self.d)
            .set_dirty_slot(usize::from(target.slot), facet::CONTROLLER);
        let t = decision(self.apply(&d, 1));
        let i = self.choose(&t, OBJECT_BASE + u32::from(target.slot));
        let mut p = decision(self.apply(&t, i));
        let mut saw_choice = false;
        for _ in 0..64 {
            if p.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return (caster, saw_choice);
            }
            let pick = if p.kind == DecisionKind::Choose {
                saw_choice = true;
                if decline_replace {
                    (0..p.count)
                        .find(|&k| arg_of(self.code(&p, k)) & u32::from(DECLINE) != 0)
                        .expect("decline candidate")
                } else {
                    0
                }
            } else {
                0
            };
            p = decision(self.apply(&p, pick));
        }
        panic!("the resolution never ended");
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// Issue #1429 item 31 (CR 400.7, 608.2h): reanimating a 2/2 creature from the
/// graveyard while a +2/+2 anthem is on the battlefield updates `r0` to the
/// entered battlefield permanent, so `GET r1, r0, #POWER` reads 4 (not 2).
#[test]
fn reanimate_from_graveyard_then_read_power_reads_battlefield_chars() {
    let asm = format!(
        "PUT_ONTO_BATTLEFIELD r0, ctx.controller, #0\nGET r1, r0, #{}\nGAIN_LIFE ctx.controller, r1\nRET",
        prop::POWER
    );
    let book = Book::from_asm(&asm, &ONE_GY_CREATURE, 2);
    let mut w = World::new(book);
    let bf = zone::battlefield(4);
    let _anthem = w.put_in(BANNER, 0, bf);
    let dead_bear = w.put_in(BEAR, 0, zone::graveyard(0));

    let armed = gx_alloc::check::arm();
    let (caster, _) = w.cast_and_resolve(dead_bear, false);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.life(usize::from(caster)),
        24,
        "reanimated bear with +2/+2 anthem must read battlefield power 4"
    );
}

/// Issue #1429 item 31 (CR 400.7, 616.1): when `PUT_ONTO_BATTLEFIELD` suspends
/// for an entry replacement choice and resumes (`restart`), `r0` still follows
/// the entered battlefield permanent so `GET` reads 4 (not 2).
#[test]
fn reanimate_across_replacement_suspension_follows_battlefield_permanent() {
    let asm = format!(
        "PUT_ONTO_BATTLEFIELD r0, ctx.controller, #0\nGET r1, r0, #{}\nGAIN_LIFE ctx.controller, r1\nRET",
        prop::POWER
    );
    let book = Book::from_asm(&asm, &ONE_GY_CREATURE, 2);
    let mut w = World::new(book);
    let bf = zone::battlefield(4);
    let _anthem = w.put_in(BANNER, 0, bf);
    let _repl = w.put_in(stub::MAY_EXILE_ENTERING, 0, bf);
    let dead_bear = w.put_in(BEAR, 0, zone::graveyard(0));

    let armed = gx_alloc::check::arm();
    let (caster, saw_replace) = w.cast_and_resolve(dead_bear, true);
    assert_eq!(armed.disarm(), 0);
    assert!(saw_replace, "expected entry replacement suspension");
    assert_eq!(
        w.life(usize::from(caster)),
        24,
        "resumed PUT_ONTO_BATTLEFIELD must follow r0 and read battlefield power 4"
    );
}

/// Issue #1429 item 32 (CR 608.2h): `Destroy(Target(0))` followed by
/// `If { cond: Cond::Is(Target(0), Filter::Tapped), then: [GainLife(You, 3)] }`
/// reads the destroyed target's pre-move `TargetLki` (tapped -> +3 life;
/// untapped -> +0 life).
#[test]
fn destroy_then_test_tapped_reads_target_lki() {
    let body = Body {
        targets: vec![IrTarget {
            kind: TargetKind::Object(Zone::Battlefield),
            players: Players::All,
            filter: IrFilter::Type(CardType::Creature),
        }],
        effects: vec![
            Effect::Destroy(ObjSet::One(IrObjRef::Target(0))),
            Effect::If {
                cond: Cond::Is(IrObjRef::Target(0), IrFilter::Tapped),
                then: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(3),
                )],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    };

    for tapped in [true, false] {
        let book = Book::from_body(&body, &ONE_BF_OBJECT);
        let mut w = World::new(book);
        let bear = w.put_in(BEAR, 0, zone::battlefield(4));
        if tapped {
            w.tap(bear);
        }
        let armed = gx_alloc::check::arm();
        let (caster, _) = w.cast_and_resolve(bear, false);
        assert_eq!(armed.disarm(), 0);
        let want = if tapped { 23 } else { 20 };
        assert_eq!(
            w.life(usize::from(caster)),
            want,
            "tapped={tapped}: TEST after Destroy must read pre-move TargetLki"
        );
    }
}

/// Issue #1429 item 32 (CR 608.2h): bouncing a permanent animated only on the
/// battlefield (an artifact made into a creature by a battlefield static) and
/// then testing `Cond::Is(Target(0), Filter::Type(CardType::Creature))`
/// succeeds via `TargetLki` even though the card in hand is not a creature.
#[test]
fn bounce_animated_permanent_then_test_creature_reads_target_lki() {
    let body = Body {
        targets: vec![IrTarget {
            kind: TargetKind::Object(Zone::Battlefield),
            players: Players::All,
            filter: IrFilter::Permanent,
        }],
        effects: vec![
            Effect::Move(ObjSet::One(IrObjRef::Target(0)), Destination::Hand),
            Effect::If {
                cond: Cond::Is(IrObjRef::Target(0), IrFilter::Type(CardType::Creature)),
                then: vec![Effect::GainLife(
                    PlayerSet::One(PlayerRef::You),
                    Value::Fixed(3),
                )],
                otherwise: Vec::new(),
            },
        ],
        ..Default::default()
    };

    let book = Book::from_body(&body, &ONE_BF_OBJECT);
    let mut w = World::new(book);
    let bf = zone::battlefield(4);
    let _animator = w.put_in(SPARK, 0, bf);
    let idol = w.put_in(IDOL, 0, bf);

    let armed = gx_alloc::check::arm();
    let (caster, _) = w.cast_and_resolve(idol, false);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(
        w.life(usize::from(caster)),
        23,
        "TEST after bounce to hand must see battlefield-granted Creature type via TargetLki"
    );
}

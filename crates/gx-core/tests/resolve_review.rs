//! Resolution fixes (05 "Resolve"; CR 702.16b, 608.2b,
//! 608.3c, 603.6a, 111.1): protection stops an ability at its resolution,
//! an Aura spell enters attached in the entering batch, and two tokens made
//! in one open batch take two slots. Every run armed: zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{arg_of, class, class_of};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Ir;
use gx_prog::spell::{Ability, Spell, Target, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::{FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, attach, layer};

type St = n4::Store;
type Dv = n4::Derived;
type J = gx_state::journal::Full;

const SPELL: u16 = 7;
const ABILITY: u16 = 30;
use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
const RED: u8 = 1 << 3;
/// "Ember Rod": a red artifact, `{T}`: destroy target creature.
const ROD: u16 = 2;
/// "Field Hound": a 2/2 creature.
const HOUND: u16 = 3;
/// "Ash Banner": creatures have protection from red (layer 6, 702.16a).
const BANNER: u16 = 4;
const BANNER_STATIC: [Static; 1] = [Static {
    routine: 40,
    parts: 1,
    zones: 0,
}];
const CREATURE_TARGET: [Target; 1] = [Target {
    zones: 1 << 2,
    types: CREATURE,
    players: false,
    filter: gx_prog::filter::Filter::ANY,
    gift_only: false,
    kicked_only: false,
    unkicked_only: false,
}];

/// Card 1 (every library card) is one spell; `ROD`, `HOUND` and `BANNER`
/// are the permanents the tests create.
struct Book {
    ops: [Ir; 8],
    n: usize,
    targets: &'static [Target],
    /// Card 1's types and attachment kind (an Aura spell, 303.4a).
    types: u16,
    aura: bool,
    rod: [Ir; 2],
}

impl Book {
    fn new(text: &str, targets: &'static [Target]) -> Self {
        let mut ops = [Ir::ZERO; 8];
        let n = assemble(text, &mut ops).unwrap() + 1;
        let mut rod = [Ir::ZERO; 2];
        assemble("DESTROY r0\nRET", &mut rod).unwrap();
        Self {
            ops,
            n,
            targets,
            types: 0,
            aura: false,
            rod,
        }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 1],
            additional: [0; 8],
            targets: self.targets,
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &[],
            regs: 1,
            routine: SPELL,
            ..Spell::EMPTY
        }
    }
    fn rod(&self) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: true,
            mana: false,
            effect: Spell {
                ops: &self.rod,
                targets: &CREATURE_TARGET,
                regs: 1,
                routine: ABILITY,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, colours) = match card {
            1 => (self.types, 0),
            ROD => (ARTIFACT, RED),
            BANNER => (ENCHANTMENT, 0),
            _ => (CREATURE, 0),
        };
        Face {
            types,
            colours,
            power: 2,
            toughness: 2,
            attach: if card == 1 && self.aura {
                attach::AURA
            } else {
                0
            },
            enchant: if card == 1 && self.aura { CREATURE } else { 0 },
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        if card == BANNER { &BANNER_STATIC } else { &[] }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let arg = gx_view::chars::kw::PROTECTION | u64::from(RED) << gx_view::chars::PROTECTION_ARG;
        (routine == 40 && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L6,
            op: Op::AddKeywords,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any: CREATURE,
                ctl: Rel::Any,
                other: false,
                attached: false,
            },
        })
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == 1).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL).then(|| self.spell())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == ROD && i == 0).then(|| self.rod())
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == ABILITY).then(|| self.rod())
    }
}

/// The full log's rows as (kind, batch, a), in a fixed array.
struct Rec {
    rows: [(u8, u16, u32); 1024],
    n: usize,
}

impl FullLog for Rec {
    fn append(&mut self, e: &Event) {
        if let Some(r) = self.rows.get_mut(self.n) {
            *r = (e.event_kind().map_or(0, |k| k as u8), e.batch, e.a);
            self.n += 1;
        }
    }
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

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Rec>,
    book: Book,
}

impl World {
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Rec {
                rows: [(0, 0, 0); 1024],
                n: 0,
            }),
            book,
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
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, dyn FullLog, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut *self.log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env, d.tag, i)
            .unwrap()
    }
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        self.with(|cx| {
            let f = cx.frame(posing).unwrap();
            gx_core::legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
        })
    }
    fn find(&mut self, d: &Decision, cls: u8, arg: Option<u32>) -> Option<u16> {
        (0..d.count).find(|&i| {
            let c = self.code(d, i);
            class_of(c) == cls && arg.is_none_or(|a| arg_of(c) == a)
        })
    }
    fn add_mana(&mut self, seat: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            for (ty, n) in [(3u8, 1u8), (5, 2)] {
                let key = mana::key(0, ty, mana::GENERIC);
                let ev = Event::new(K::AddMana, b)
                    .with_seat(seat)
                    .with_c(mana::word(key, n));
                cx.emit_with(&ev, &[]).unwrap();
            }
        });
    }
    /// Creates `card` on the battlefield in `slot` under `seat`.
    fn create(&mut self, slot: u32, card: u16, seat: u8) -> ObjRef {
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(seat);
        o
    }
    fn stack_len(&self) -> usize {
        self.g.zones[zone::stack(4) as usize].len as usize
    }
    /// Passes (entry 0), adding mana at each priority, until a priority
    /// decision lists more than a pass.
    fn until_action(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let d = decision(o);
            if d.kind == DecisionKind::Priority {
                if d.count > 1 {
                    return d;
                }
                for s in 0..4 {
                    self.add_mana(s);
                }
            }
            o = self.apply(&d, 0);
        }
        panic!("no action offered");
    }
    /// Everyone passes until the stack is empty again.
    fn resolve(&mut self, p: Decision) -> Decision {
        let mut d = p;
        for _ in 0..16 {
            d = decision(self.apply(&d, 0));
            if self.stack_len() == 0 && d.kind == DecisionKind::Priority {
                return d;
            }
        }
        panic!("the stack never emptied");
    }
    fn live(&self, o: ObjRef) -> bool {
        let s = &self.g.slots[o.slot as usize];
        s.incarnation == o.incarnation && s.zone == zone::battlefield(4)
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// F1, CR 702.16b, 608.2b, 113.7a: the target of a red artifact's ability
/// gains protection from red while the ability is on the stack (a banner
/// enters). At resolution the target is illegal, read against the
/// ability's source's colours, not the colourless stack object's: the
/// ability does nothing. Failed before: the creature was destroyed.
#[test]
fn protection_stops_an_ability_at_its_resolution() {
    let mut w = World::new(Book::new("RET", &[]));
    for s in 0..4u8 {
        w.create(300 + u32::from(s), ROD, s);
    }
    let hound = w.create(310, HOUND, 0);
    let armed = gx_alloc::check::arm();
    let d = w.until_action();
    let at = w.find(&d, class::ACTIVATE, None).expect("the rod");
    let t = decision(w.apply(&d, at));
    assert_eq!(t.kind, DecisionKind::Choose, "the target (602.2b)");
    let pick = w
        .find(&t, class::CHOOSE, Some(u32::from(hound.slot) + 16))
        .expect("the hound is a legal target now");
    let p = decision(w.apply(&t, pick));
    assert_eq!(w.stack_len(), 1);
    w.create(311, BANNER, 0);
    let _ = w.resolve(p);
    assert_eq!(armed.disarm(), 0);
    assert!(
        w.live(hound),
        "protection from red: the ability did nothing"
    );
}

/// F5, CR 608.3c, 603.6a: an Aura spell's `Attach` is in the batch of its
/// entering `ZoneMove`, so the triggers collected after that batch see it
/// attached. Failed before: `Attach` came in a batch of its own.
#[test]
fn an_aura_spell_attaches_in_its_entering_batch() {
    let mut book = Book::new("RET", &CREATURE_TARGET);
    book.types = ENCHANTMENT;
    book.aura = true;
    let mut w = World::new(book);
    let hound = w.create(310, HOUND, 0);
    let armed = gx_alloc::check::arm();
    let d = w.until_action();
    let at = w.find(&d, class::CAST, None).expect("the Aura");
    let t = decision(w.apply(&d, at));
    let pick = w
        .find(&t, class::CHOOSE, Some(u32::from(hound.slot) + 16))
        .expect("the hound");
    let p = decision(w.apply(&t, pick));
    let aura = w.g.zone_slots(zone::stack(4))[0];
    let from = w.log.n;
    let _ = w.resolve(p);
    assert_eq!(armed.disarm(), 0);
    let s = w.g.slots[aura as usize];
    assert_eq!(s.zone, zone::battlefield(4), "608.3");
    assert_eq!(s.attached, hound.to_u32(), "608.3c");
    let rows = &w.log.rows[from..w.log.n];
    let slot_of = |a: u32| ObjRef::from_u32(a).slot;
    let mv = rows
        .iter()
        .find(|r| r.0 == K::ZoneMove as u8 && slot_of(r.2) == aura)
        .expect("the entering move");
    let at = rows
        .iter()
        .find(|r| r.0 == K::Attach as u8 && slot_of(r.2) == aura)
        .expect("the attach");
    assert_eq!(mv.1, at.1, "one batch: the Aura enters attached");
}

/// F7, CR 111.1: two token creations in one open batch are two new
/// objects in two slots. Failed before: both chose the same free slot and
/// the batch was refused (`NotFree`).
#[test]
fn two_tokens_in_one_batch_take_two_slots() {
    let text = "BATCH_OPEN\nCREATE_TOKEN r1, #3, ctx.controller\n\
                CREATE_TOKEN r2, #3, ctx.controller\nBATCH_CLOSE\nRET";
    let mut w = World::new(Book::new(text, &[]));
    let tokens = |w: &World| {
        w.g.zone_slots(zone::battlefield(4))
            .iter()
            .filter(|&&s| w.g.slots[s as usize].status & status::TOKEN != 0)
            .count()
    };
    let armed = gx_alloc::check::arm();
    let d = w.until_action();
    let at = w.find(&d, class::CAST, None).expect("the spell");
    let p = decision(w.apply(&d, at));
    let _ = w.resolve(p);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(tokens(&w), 2);
}

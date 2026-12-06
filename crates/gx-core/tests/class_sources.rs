//! Class level gating covers every ability source (CR 717.2a, 717.2d, 400.7):
//! cost modifiers, characteristic-defining abilities, casting records, entry
//! modifiers and hand abilities function only at or above the level their
//! record names. Each test pairs a gated card with an ungated twin. Every
//! engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::act::{self, Acted};
use gx_core::control::activate::list as activations;
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{Sink, class, class_of, code};
use gx_prog::casting::{Casting, flag};
use gx_prog::costmod::{CostMod, flag as mflag};
use gx_prog::enter::{Entry, flags};
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, GENERIC, Pips, Spell, Timing};
use gx_state::event::emit::face_change;
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static, layout, level_src};
use gx_view::chars;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
/// A Class card whose cost modifier works from level 2, and its ungated twin.
const PATRON_G: u16 = 2;
const PATRON_O: u16 = 3;
/// An instant costing {2}.
const SPELL: u16 = 4;
/// An instant costing {3} whose own reduction is gated, and its twin.
const CHEAP_G: u16 = 5;
const CHEAP_O: u16 = 6;
/// An instant with a gated flashback record, and its twin.
const ECHO_G: u16 = 7;
const ECHO_O: u16 = 8;
/// A permanent that enters tapped only from level 2, and its twin.
const MARSH_G: u16 = 9;
const MARSH_O: u16 = 10;
/// A card with a hand ability that needs level 2, and its twin.
const DRIFT_G: u16 = 11;
const DRIFT_O: u16 = 12;
/// A card whose hand ability is a Class level bar.
const DRIFT_B: u16 = 13;
/// The hand abilities' routines.
const RT_DRIFT_G: u16 = 200;
const RT_DRIFT_O: u16 = 201;
const RT_DRIFT_B: u16 = 202;
/// `gx_compile::cycling::HAND`.
const HAND: u8 = 1;

const TWO: Pips = [0, 0, 0, 0, 0, 0, 0, 2];
const THREE: Pips = [0, 0, 0, 0, 0, 0, 0, 3];

struct Book {
    ret: [Op; 2],
    patron: [CostMod; 1],
    reduce: [Casting; 1],
    flash: [Casting; 1],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut one: Pips = [0; 8];
        one[GENERIC] = 1;
        Self {
            ret,
            patron: [CostMod {
                flags: mflag::YOU,
                pips: one,
                filter: Filter::ANY,
                ..CostMod::NONE
            }],
            reduce: [Casting {
                flags: flag::REDUCE,
                pips: TWO,
                ..Default::default()
            }],
            flash: [Casting {
                flags: flag::FLASHBACK,
                pips: TWO,
                ..Default::default()
            }],
        }
    }
    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        let cost = match card {
            SPELL | ECHO_G | ECHO_O => TWO,
            CHEAP_G | CHEAP_O => THREE,
            _ => return None,
        };
        Some(Spell {
            cost,
            timing: Timing::Instant,
            ops: &self.ret,
            regs: 1,
            routine: 100 + card,
            ..Spell::EMPTY
        })
    }
    fn drift(&self, routine: u16) -> Ability<'_> {
        Ability {
            any_player: false,
            cost: [0; 8],
            tap: false,
            mana: false,
            effect: Spell {
                ops: &self.ret,
                regs: 1,
                routine,
                timing: Timing::Instant,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: HAND,
        }
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        self.spell_of(card)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.spell_of(r.checked_sub(100)?)
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (DRIFT_G, 0) => Some(self.drift(RT_DRIFT_G)),
            (DRIFT_O, 0) => Some(self.drift(RT_DRIFT_O)),
            (DRIFT_B, 0) => Some(self.drift(RT_DRIFT_B)),
            _ => None,
        }
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        match r {
            RT_DRIFT_G => Some(self.drift(RT_DRIFT_G)),
            RT_DRIFT_O => Some(self.drift(RT_DRIFT_O)),
            RT_DRIFT_B => Some(self.drift(RT_DRIFT_B)),
            _ => None,
        }
    }
    fn layout(&self, card: u16) -> u8 {
        if card == PATRON_G || card == PATRON_O {
            layout::CLASS
        } else {
            layout::NORMAL
        }
    }
    fn has_class_levels(&self) -> bool {
        true
    }
    fn ability_level_req(&self, routine: u16) -> (u8, u8) {
        match routine {
            RT_DRIFT_G => (2, 0),
            RT_DRIFT_B => (0, 2),
            _ => (0, 0),
        }
    }
    fn record_min_level(&self, card: u16, _: u8, source: u8, _: u8) -> u8 {
        let gated = matches!(card, PATRON_G | CHEAP_G | ECHO_G | MARSH_G);
        let own = match source {
            level_src::COST_MOD => card == PATRON_G,
            level_src::CASTING => card == CHEAP_G || card == ECHO_G,
            level_src::ENTRY => card == MARSH_G,
            _ => false,
        };
        if gated && own { 2 } else { 0 }
    }
    fn has_cost_mods(&self) -> bool {
        true
    }
    fn cost_mods(&self, card: u16, _: u8) -> &[CostMod] {
        if card == PATRON_G || card == PATRON_O {
            &self.patron
        } else {
            &[]
        }
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        match card {
            CHEAP_G | CHEAP_O => &self.reduce,
            ECHO_G | ECHO_O => &self.flash,
            _ => &[],
        }
    }
    fn has_entries(&self) -> bool {
        true
    }
    fn entry(&self, card: u16, _: u8) -> Entry {
        if card == MARSH_G || card == MARSH_O {
            Entry {
                flags: flags::TAPPED,
                ..Entry::NONE
            }
        } else {
            Entry::NONE
        }
    }
    fn has_hand_abilities(&self) -> bool {
        true
    }
    fn hand_abilities(&self, card: u16, _: u8) -> u8 {
        u8::from(matches!(card, DRIFT_G | DRIFT_O | DRIFT_B))
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next: u32,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            next: 300,
        };
        w.g.set_rng(&Xoshiro256::from_seed(9));
        let decks: [&[u16]; 4] = [&[FILL; 20]; 4];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start_with(cx, &setup, Options { autopay: false }).unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    /// `card` of `seat`, created in zone `z`, under its control.
    fn put(&mut self, card: u16, seat: u8, z: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(z, Pos::Bottom);
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }
    fn pool(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 5, mana::GENERIC);
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, n));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }
    /// Gives the Class permanent `o` level `level` (CR 717.2a).
    fn level(&mut self, o: ObjRef, level: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::SetFace, b)
                .with_a(o.to_u32())
                .with_c(u32::from(level))
                .with_cause(face_change::CLASS_LEVEL);
            cx.emit_with(&ev, &[]).unwrap();
        });
    }
    /// `seat`'s cast codes from the priority listing, armed.
    fn casts(&mut self, seat: u8) -> Vec<u32> {
        let mut out = [0u32; 16];
        let armed = gx_alloc::check::arm();
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            cast::list(cx, seat, &mut sink);
            sink.count() as usize
        });
        assert_eq!(armed.disarm(), 0);
        out[..n.min(16)].to_vec()
    }
    /// Answers entry 0 until the active seat has priority in its first main
    /// phase with an empty stack, where a sorcery-speed bar is timely; the seat.
    fn reach_main(&mut self) -> u8 {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut o =
            step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}");
            };
            let seat = gx_core::control::step::active(&mut *self.g);
            if d.kind == DecisionKind::Priority
                && d.seat == seat
                && self.g.turn_plan.cursor == gx_core::control::step::id::MAIN1
            {
                return seat;
            }
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            o = apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, 0)
                .unwrap();
        }
        panic!("no main phase");
    }
    /// `seat`'s activation codes, armed.
    fn acts(&mut self, seat: u8) -> Vec<u32> {
        let mut out = [0u32; 16];
        let armed = gx_alloc::check::arm();
        let n = self.with(|cx| {
            let mut sink = Sink::all(&mut out);
            activations(cx, seat, class::ACTIVATE, &mut sink);
            sink.count() as usize
        });
        assert_eq!(armed.disarm(), 0);
        out[..n.min(16)]
            .iter()
            .copied()
            .filter(|&c| class_of(c) == class::ACTIVATE)
            .collect()
    }
}

fn cast_code(slot: u16) -> u32 {
    code(class::CAST, cast::operand(slot, 0, 0))
}

/// CR 717.2a: a cost modifier on a Class permanent works from the level its
/// record names. {1} less makes a {2} spell payable from one mana only once
/// the Class is level 2; its ungated twin does at level 1.
#[test]
fn a_class_cost_modifier_works_from_its_level() {
    let mut w = World::new();
    let spell = w.put(SPELL, 1, zone::hand(1));
    w.pool(1, 1);
    let bf = zone::battlefield(4);
    w.put(PATRON_O, 2, bf);
    let gated = w.put(PATRON_G, 1, bf);
    assert!(
        w.casts(1).is_empty(),
        "the gated modifier is off at level 1"
    );
    w.level(gated, 2);
    assert_eq!(w.casts(1), [cast_code(spell.slot)], "on at level 2");
    // The twin, for seat 2: level 1 is enough.
    let spell2 = w.put(SPELL, 2, zone::hand(2));
    w.pool(2, 1);
    assert_eq!(w.casts(2), [cast_code(spell2.slot)], "ungated twin");
}

/// CR 717.2a, 400.7: casting records work from the level they name, and a
/// card off the battlefield is at no level above 1. The gated reduction does
/// not make a {3} spell payable from one mana; its twin does. The gated
/// flashback is not offered from the graveyard; its twin is.
#[test]
fn a_gated_casting_record_does_not_function_off_the_battlefield() {
    let mut w = World::new();
    w.put(CHEAP_G, 1, zone::hand(1));
    let o = w.put(CHEAP_O, 1, zone::hand(1));
    w.pool(1, 1);
    assert_eq!(
        w.casts(1),
        [cast_code(o.slot)],
        "only the ungated reduction"
    );
    let mut v = World::new();
    v.put(ECHO_G, 2, zone::graveyard(2));
    let echo = v.put(ECHO_O, 2, zone::graveyard(2));
    v.pool(2, 2);
    let flashback = code(class::CAST, cast::operand(echo.slot, 0, 8));
    assert_eq!(v.casts(2), [flashback], "only the ungated flashback");
}

/// CR 717.2a, 400.7: an entry modifier with a level requirement does not
/// apply to an object entering the battlefield, which is at level 1.
#[test]
fn a_gated_entry_modifier_does_not_apply_on_entering() {
    let mut w = World::new();
    let open = w.put(MARSH_O, 1, zone::hand(1));
    let gated = w.put(MARSH_G, 1, zone::hand(1));
    let to = pack_dest(zone::battlefield(4), Pos::Top);
    for o in [open, gated] {
        let mv = Event::zone_move(0, o.to_u32(), to, Cause::Effect);
        let armed = gx_alloc::check::arm();
        let acted = w.with(|cx| {
            let env = &mut *cx.env;
            act::act::<J, (), St>(cx.g, cx.d, cx.log, &mut env.derive, &[mv], &[], &[])
        });
        assert_eq!(armed.disarm(), 0);
        assert!(matches!(acted, Ok(Acted::Done { .. })));
    }
    let tapped = |o: ObjRef| w.g.slots[usize::from(o.slot)].status & status::TAPPED != 0;
    assert!(tapped(open), "the ungated entry applies");
    assert!(!tapped(gated), "the gated entry does not");
}

/// CR 717.2a: a hand ability that needs a Class level is not offered from a
/// hand, where there is no level, and a Class level bar is not either (a
/// card in a hand is no Class permanent to level up); the ungated twin is.
#[test]
fn a_gated_hand_ability_is_not_offered_from_a_hand() {
    let mut w = World::new();
    let seat = w.reach_main();
    w.put(DRIFT_G, seat, zone::hand(usize::from(seat)));
    w.put(DRIFT_B, seat, zone::hand(usize::from(seat)));
    let open = w.put(DRIFT_O, seat, zone::hand(usize::from(seat)));
    let want = code(
        class::ACTIVATE,
        gx_core::control::activate::operand(open.slot, 0),
    );
    assert_eq!(w.acts(seat), [want]);
}

/// CR 717.2a: characteristic-defining abilities are kept by their level.
#[test]
fn a_cda_record_is_kept_by_its_level() {
    struct P;
    impl Program for P {
        fn face(&self, _: u16, _: u8) -> Face {
            Face::default()
        }
        fn statics(&self, _: u16, _: u8) -> &[Static] {
            &[]
        }
        fn part(&self, _: u16, _: u8) -> Option<Part> {
            None
        }
        fn has_class_levels(&self) -> bool {
            true
        }
        fn has_cda(&self) -> bool {
            true
        }
        fn cda(&self, _: u16, _: u8) -> &[gx_prog::cda::Cda] {
            &[
                gx_prog::cda::Cda { flags: 1 },
                gx_prog::cda::Cda { flags: 2 },
            ]
        }
        fn record_min_level(&self, _: u16, _: u8, source: u8, i: u8) -> u8 {
            if source == level_src::CDA && i == 1 {
                3
            } else {
                0
            }
        }
    }
    let kept = |level| {
        chars::cda_active(&P, level, (1, 0))
            .map(|c| c.flags)
            .collect::<Vec<_>>()
    };
    assert_eq!(kept(1), [1]);
    assert_eq!(kept(2), [1]);
    assert_eq!(kept(3), [1, 2]);
    assert_eq!(chars::level_of(&P, 0), 1);
}

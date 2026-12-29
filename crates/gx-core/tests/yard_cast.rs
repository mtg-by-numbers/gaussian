//! A permission to cast a card from its owner's graveyard at its own mana
//! cost, held while its controller controls a permanent with a subtype
//! (CR 601.3, 113.6, 604.1), at four seats (docs/hld/05-cast-resolve.md
//! "Algorithms"; CR 109.1, 702.25a). Invented cards:
//!
//! - "Stub Grave Shambler": a 2/1 creature with flash costing `{1}`, with a
//!   graveyard cast permission held while its controller controls subtype 7.
//! - "Stub Old Zombie": a 2/2 creature with subtype 7.
//! - "Stub Old Soldier": a 2/2 creature with subtype 8, which is not 7.
//! - "Stub Plain Bear": a 2/2 creature with no casting record at all.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Flow, FrameKind, Outcome, StoreRng, apply, step,
};
use gx_core::legal::{Sink, class, code};
use gx_prog::casting::Casting;
use gx_prog::filter::{
    Atom, Clause, Filter, MAX_WORDS, SUBTYPE_CELLS, Subtypes, atom, cmp, needs, patch, sig,
};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::side::{self, CastExtra};
use gx_prog::spell::{CountRead, FlexPip, Pips, Spell, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static, zone_bit};
use gx_view::chars::kw;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const SHAMBLER: u16 = 2;
const ZOMBIE: u16 = 3;
const SOLDIER: u16 = 4;
const BEAR: u16 = 5;
const HYBRID_SHAMBLER: u16 = 6;
const DUAL_SHAMBLER: u16 = 7;
const SHAMBLER_ROUTINE: u16 = 102;
const HYBRID_ROUTINE: u16 = 106;
const DUAL_ROUTINE: u16 = 107;

const FLEX_BG: [FlexPip; 1] = [FlexPip::hybrid(2, 4)];

use gx_compile::layout::types::CREATURE;

/// The creature subtype the permission names, and one it does not.
const ZOMBIE_TYPE: u16 = 7;
const SOLDIER_TYPE: u16 = 8;

/// `{1}`.
const ONE: Pips = [0, 0, 0, 0, 0, 0, 0, 1];

/// The cast-as mode of a graveyard cast by a permission at its own cost
/// (`cast::origin::YARD`).
const YARD: u8 = 9;

/// "A permanent with subtype `sub` that you control".
const fn controls(sub: u16) -> Filter {
    let mut filter = Filter {
        atoms_n: 1,
        n: 1,
        needs: needs::SUBTYPES,
        ..Filter::ANY
    };
    let board = (zone_bit::BATTLEFIELD as u128) << sig::ZONE;
    filter.clauses[0] = Clause {
        mask: board,
        want: board,
        patch: patch::CTRL_EQ,
    };
    filter.atoms[0] = Atom {
        kind: atom::SUBTYPE,
        cmp: cmp::EQ,
        value: sub as i16,
        clauses: 1,
    };
    filter
}

struct Guide {
    /// The routine, and behind its end how many Zombies and how many Soldiers "you" control: the numbers
    /// beside the records, which hold while they are not 0 (CR 601.3).
    ops: [Op; 4],
    words: [u32; 2 * MAX_WORDS],
    held: [CastExtra; 2],
    yard: [Casting; 1],
    dual_yard: [Casting; 2],
}

impl Guide {
    fn new() -> Self {
        let mut words = [0; 2 * MAX_WORDS];
        let at = controls(ZOMBIE_TYPE).encode(&mut words);
        controls(SOLDIER_TYPE).encode(&mut words[at..]);
        let mut ops = [Op::ZERO; 4];
        let text = format!("RET\nCOUNT r1, #0\nCOUNT r2, #{at}\nRET");
        assemble(&text, &mut ops).unwrap();
        let held = [1, 2].map(|k| CastExtra {
            number: Some(CountRead {
                from: k,
                to: k + 1,
                reg: k as u8,
                ..Default::default()
            }),
            parts: [None; side::CAST_PARTS],
        });
        Self {
            ops,
            words,
            held,
            yard: [Casting {
                // CR 601.3, 113.6: the card's own cost, held while the
                // number beside the record is not 0.
                yard_own: true,
                ..Default::default()
            }],
            dual_yard: [
                Casting {
                    yard_own: true,
                    ..Default::default()
                },
                Casting {
                    yard_own: true,
                    ..Default::default()
                },
            ],
        }
    }

    fn shambler(&self) -> Spell<'_> {
        Spell {
            cost: ONE,
            timing: Timing::Sorcery,
            ops: &self.ops,
            consts: &self.words,
            regs: 3,
            routine: SHAMBLER_ROUTINE,
            ..Spell::EMPTY
        }
    }

    fn hybrid_shambler(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            timing: Timing::Sorcery,
            ops: &self.ops,
            consts: &self.words,
            regs: 3,
            routine: HYBRID_ROUTINE,
            ..Spell::EMPTY
        }
    }

    fn dual_shambler(&self) -> Spell<'_> {
        Spell {
            cost: ONE,
            timing: Timing::Sorcery,
            ops: &self.ops,
            consts: &self.words,
            regs: 3,
            routine: DUAL_ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Guide {
    fn face(&self, card: u16, _: u8) -> Face {
        let (types, keywords) = match card {
            SHAMBLER | HYBRID_SHAMBLER | DUAL_SHAMBLER => (CREATURE, kw::FLASH),
            ZOMBIE | SOLDIER | BEAR => (CREATURE, 0),
            _ => (0, 0),
        };
        Face {
            types,
            keywords,
            power: 2,
            toughness: 2,
            name: u32::from(card) + 1,
            ..Face::default()
        }
    }
    fn subtypes(&self, card: u16, _: u8) -> Subtypes {
        match card {
            ZOMBIE => [ZOMBIE_TYPE, 0, 0, 0, 0, 0],
            SOLDIER => [SOLDIER_TYPE, 0, 0, 0, 0, 0],
            _ => [0; SUBTYPE_CELLS],
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        match card {
            SHAMBLER => Some(self.shambler()),
            HYBRID_SHAMBLER => Some(self.hybrid_shambler()),
            DUAL_SHAMBLER => Some(self.dual_shambler()),
            _ => None,
        }
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        match r {
            SHAMBLER_ROUTINE => Some(self.shambler()),
            HYBRID_ROUTINE => Some(self.hybrid_shambler()),
            DUAL_ROUTINE => Some(self.dual_shambler()),
            _ => None,
        }
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, _: u8) -> &[Casting] {
        match card {
            SHAMBLER | HYBRID_SHAMBLER => &self.yard,
            DUAL_SHAMBLER => &self.dual_yard,
            _ => &[],
        }
    }
    fn side_flags(&self) -> u32 {
        side::flag(side::CAST_EXTRA)
    }
    fn cast_extra(&self, card: u16, _: u8, record: u8) -> Option<&CastExtra> {
        matches!(card, SHAMBLER | HYBRID_SHAMBLER | DUAL_SHAMBLER)
            .then(|| self.held.get(usize::from(record)))?
    }
    fn has_flex_pips(&self) -> bool {
        true
    }
    fn flex_pips(&self, card: u16, _: u8) -> &[FlexPip] {
        if card == HYBRID_SHAMBLER {
            &FLEX_BG
        } else {
            &[]
        }
    }
}

const DECK: [u16; 20] = [FILL; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    guide: Guide,
    placed: [u32; 4],
}

/// The slot of the `k`th graveyard card placed for `seat`.
fn in_grave(seat: u8, k: u32) -> u32 {
    400 + 10 * u32::from(seat) + k
}

/// The slot of the `k`th permanent placed for `seat`.
fn at(seat: u8, k: u32) -> u32 {
    300 + 20 * u32::from(seat) + k
}

fn yard_code(slot: u32) -> u32 {
    code(class::CAST, cast::operand(slot as u16, 0, YARD))
}

impl World {
    /// A four-seat game at its first priority decision.
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            guide: Guide::new(),
            placed: [0; 4],
        };
        w.g.set_rng(&Xoshiro256::from_seed(5));
        let decks: [&[u16]; 4] = [&DECK; 4];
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
        let mut env = Env::new(&mut src, &self.guide, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }

    fn emit(&mut self, ev: Event) -> ObjRef {
        self.with(|cx| cx.emit_with(&ev, &[]).unwrap())
    }

    fn put(&mut self, slot: u32, card: u16, seat: u8, z: u8) -> ObjRef {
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

    fn board(&mut self, seat: u8, card: u16) -> ObjRef {
        let k = self.placed[usize::from(seat)];
        self.placed[usize::from(seat)] += 1;
        let bf = zone::battlefield(4);
        self.put(at(seat, k), card, seat, bf)
    }

    /// `card` in `seat`'s graveyard, the `k`th; its slot.
    fn grave(&mut self, seat: u8, k: u32, card: u16) -> u32 {
        let z = zone::graveyard(usize::from(seat));
        u32::from(self.put(in_grave(seat, k), card, seat, z).slot)
    }

    fn pool(&mut self, seat: u8) {
        self.pool_ty(seat, 5);
    }

    fn pool_ty(&mut self, seat: u8, ty: u8) {
        let key = mana::key(0, ty, mana::GENERIC);
        let b = self.with(|cx| cx.batch().unwrap());
        self.emit(
            Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, 1)),
        );
    }

    fn priority(&mut self) -> Decision {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.guide, &mut *self.x);
        let mut o =
            step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("expected decision, got {o:?}");
            };
            if d.kind == DecisionKind::Priority {
                return d;
            }
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &self.guide, &mut *self.x);
            o = apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, 0)
                .unwrap();
        }
        panic!("no priority");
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

    fn phase_out(&mut self, o: ObjRef) {
        self.g.slots[usize::from(o.slot)].status |= zone::status::PHASED_OUT;
    }

    fn phase_in(&mut self, o: ObjRef) {
        self.g.slots[usize::from(o.slot)].status &= !zone::status::PHASED_OUT;
    }

    /// Moves `o` to `seat`'s graveyard (CR 400.7: a new object).
    fn moves_to_grave(&mut self, o: ObjRef, seat: u8) -> ObjRef {
        let to = pack_dest(zone::graveyard(usize::from(seat)), Pos::Top);
        self.emit(Event::zone_move(
            0,
            o.to_u32(),
            to,
            gx_state::zone::Cause::Effect,
        ));
        ObjRef {
            slot: o.slot,
            incarnation: self.g.slots[usize::from(o.slot)].incarnation,
        }
    }
}

/// CR 601.3, 113.6: the permission is offered from its owner's graveyard at
/// mode 9 only to the seat that controls a permanent of the subtype it names:
/// not to a seat with a permanent of another subtype, not to a seat with an
/// empty board, and not for a graveyard card with no record.
#[test]
fn a_yard_permission_is_offered_only_under_the_subtype_it_names() {
    let mut w = World::new();
    let mine = w.grave(1, 0, SHAMBLER);
    w.grave(1, 1, BEAR);
    w.board(1, ZOMBIE);
    w.pool(1);
    let other = w.grave(2, 0, SHAMBLER);
    w.board(2, SOLDIER);
    w.pool(2);
    let lonely = w.grave(3, 0, SHAMBLER);
    w.pool(3);
    assert_eq!(w.casts(1), [yard_code(mine)], "a Zombie holds it");
    assert!(
        w.casts(2).is_empty(),
        "a Soldier is not the subtype it names"
    );
    assert!(w.casts(3).is_empty(), "nothing on the battlefield");
    assert!(w.casts(4).is_empty(), "no graveyard card of its own");
    assert!(other != mine && lonely != mine);
}

/// CR 702.25a, 400.7: a phased-out permanent and a permanent that has left the
/// battlefield do not hold the permission; phasing back in does.
#[test]
fn a_phased_out_or_departed_subtype_does_not_hold_the_permission() {
    let mut w = World::new();
    let mine = w.grave(1, 0, SHAMBLER);
    let zombie = w.board(1, ZOMBIE);
    w.pool(1);
    assert_eq!(w.casts(1), [yard_code(mine)], "phased in");
    w.phase_out(zombie);
    assert!(w.casts(1).is_empty(), "phased out");
    w.phase_in(zombie);
    assert_eq!(w.casts(1), [yard_code(mine)], "phased in again");
    w.moves_to_grave(zombie, 1);
    assert!(w.casts(1).is_empty(), "it left the battlefield");
}

/// CR 107.4e, 601.2b, 601.3: a graveyard-castable spell whose cost is purely
/// hybrid (`Spell.cost == [0; 8]`, `flex_pips == [Hybrid(B, G)]`) is not
/// listed with 0 mana when `has_cost_mods() == false`, and is listed with `{G}`.
#[test]
fn yard_cast_hybrid_cost_is_not_listed_without_mana_when_no_cost_mods() {
    let mut w = World::new();
    let slot = w.grave(0, 0, HYBRID_SHAMBLER);
    w.board(0, ZOMBIE);
    assert!(
        w.casts(0).is_empty(),
        "hybrid yard spell must not be listed with 0 mana"
    );
    w.pool_ty(0, 4);
    assert_eq!(
        w.casts(0),
        [yard_code(slot)],
        "hybrid yard spell must be listed with {{G}}"
    );
}

/// CR 601.3: when a face carries multiple `yard` casting records, controlling
/// only the second record's subtype permits listing and casting the spell.
#[test]
fn second_yard_cast_record_on_face_permits_cast() {
    let mut w = World::new();
    let d = w.priority();
    let seat = d.seat;
    let slot = w.grave(seat, 0, DUAL_SHAMBLER);
    w.board(seat, SOLDIER);
    w.pool(seat);
    let want = yard_code(slot);
    assert_eq!(
        w.casts(seat),
        [want],
        "second yard casting record must permit listing"
    );
    let arg = cast::operand(slot as u16, 0, YARD);
    w.with(|cx| {
        cast::begin(cx, seat, arg).unwrap();
        while let Some(top) = cx.top().filter(|f| f.kind == FrameKind::Cast) {
            assert!(matches!(cast::run(cx, top).unwrap(), Flow::Continue));
        }
    });
    assert_eq!(
        w.g.zones[zone::stack(4) as usize].len,
        1,
        "spell must land on the stack"
    );
}

//! Shared fixture (`Book` and `W`) for `entry_choice_copy_remove_all.rs`.

use gx_compile::layout::types as ty_bits;
use gx_core::act::{self, Acted};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal;
use gx_log::log::FullRing;
use gx_prog::chosen::kind;
use gx_prog::enter::{Entry, Grant, flags};
use gx_prog::filter::{self as pf, Atom, Clause, Filter as ProgFilter, Subtypes};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as ProgOp;
use gx_prog::spell::{Cond, Spell, Timing, cond};
use gx_prog::subtype_kinds::ty as sub_ty;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op as CeOp, Part, Program, Rel, Static, layer, layout};
use gx_view::chars::kw;
use gx_view::derive::PullCx;
use gx_view::sba_cand::{counter, counters_in};

pub type St = n4::Store;
pub type Dv = n4::Derived;
pub type J = Full;

/// Filler deck card: a plain 2/2 creature.
pub const FILLER: u16 = 301;
/// Stand-in creature whose entry chooses a creature type.
pub const TYPE_BEAST: u16 = 310;
/// Stand-in creature whose entry chooses a colour.
pub const TINT_BEAST: u16 = 311;
/// Stand-in non-creature artifact whose entry chooses a creature type.
pub const TYPE_RELIC: u16 = 312;
/// Stand-in creature that enters tapped with a +1/+1 counter.
pub const SLEEPY_BEAST: u16 = 313;
/// Stand-in creature that enters tapped unless its controller controls an artifact.
pub const CHECK_BEAST: u16 = 314;
/// Stand-in plain artifact (no entry modifiers).
pub const PLAIN_RELIC: u16 = 315;
/// Stand-in prototype card: printed face 0 enters tapped with two +1/+1 counters;
/// prototype face 1 carries no `Entry` of its own (CR 719.3b).
pub const PROTO_WALKER: u16 = 316;
/// Stand-in enchantment: "Creatures lose all abilities."
pub const HUSH_AURA: u16 = 320;
/// Stand-in enchantment: "Creatures your opponents control lose all abilities."
pub const FOE_HUSH: u16 = 321;
/// Stand-in enchantment that grants +1/+1 counters to entering creatures.
pub const GRANTER_FLAG: u16 = 322;
/// Stand-in `{0}` instant that executes `CREATE_TOKEN_COPY` of `consts[0]`.
pub const CLONE_SPELL: u16 = 330;
/// Stand-in enchantment: "Goblin creatures lose all abilities." (uses part_filter)
pub const GOBLIN_HUSH: u16 = 331;
/// Stand-in enchantment: "Enchantments lose all abilities." (silences HUSH_AURA)
pub const ENCH_HUSH: u16 = 332;
/// Stand-in Goblin creature with `CHOOSE_TYPE`.
pub const GOBLIN_TYPE_BEAST: u16 = 333;
/// Stand-in Changeling creature with `CHOOSE_TYPE`.
pub const SHIFT_TYPE_BEAST: u16 = 334;

pub const HUSH_ROUTINE: u16 = 40;
const FOE_HUSH_ROUTINE: u16 = 41;
const CLONE_ROUTINE: u16 = 42;
const GOBLIN_HUSH_ROUTINE: u16 = 43;
const ENCH_HUSH_ROUTINE: u16 = 44;

pub const GOBLIN: u16 = 1;
pub const MERFOLK: u16 = 2;
const SUBTYPES_END: u16 = 3;

const HUSH_STATICS: [Static; 1] = [Static {
    routine: HUSH_ROUTINE,
    parts: 1,
    zones: 0,
}];
const FOE_HUSH_STATICS: [Static; 1] = [Static {
    routine: FOE_HUSH_ROUTINE,
    parts: 1,
    zones: 0,
}];
const GOBLIN_HUSH_STATICS: [Static; 1] = [Static {
    routine: GOBLIN_HUSH_ROUTINE,
    parts: 1,
    zones: 0,
}];
const ENCH_HUSH_STATICS: [Static; 1] = [Static {
    routine: ENCH_HUSH_ROUTINE,
    parts: 1,
    zones: 0,
}];
const ZERO_ATOM: Atom = Atom {
    kind: 0,
    cmp: 0,
    value: 0,
    clauses: 0,
};
const GOBLIN_FILTER: ProgFilter = ProgFilter {
    atoms: [
        Atom {
            kind: pf::atom::SUBTYPE,
            cmp: pf::cmp::EQ,
            value: GOBLIN as i16,
            clauses: 0xff,
        },
        ZERO_ATOM,
        ZERO_ATOM,
        ZERO_ATOM,
    ],
    atoms_n: 1,
    ..ProgFilter::ANY
}
.with_needs();
const GRANTS: [Grant; 1] = [Grant {
    types_any: ty_bits::CREATURE,
    subtype: 0,
    counter: counter::PLUS_ONE,
    n: 2,
    per_types: 0,
    per_subtype: 0,
    flags: 0,
    ..Grant::NONE
}];

fn bf_artifacts_you_control() -> ProgFilter {
    let lit = u128::from(ty_bits::ARTIFACT) << pf::sig::TYPES | (1u128 << 2) << pf::sig::ZONE;
    let mut f = ProgFilter::ANY;
    f.clauses[0] = Clause {
        mask: lit,
        want: lit,
        patch: pf::patch::CTRL_EQ,
    };
    f.n = 1;
    f.with_reads()
}

pub struct Book {
    ops: [ProgOp; 8],
    n: usize,
    consts: [u32; 1],
    grants: bool,
}

impl Book {
    pub fn new(copy_src: u32, grants: bool) -> Self {
        let mut ops = [ProgOp::ZERO; 8];
        let n = assemble(
            "LOAD r0, k0\nCREATE_TOKEN_COPY r1, r0, ctx.controller\nRET",
            &mut ops,
        )
        .unwrap()
            + 1;
        Self {
            ops,
            n,
            consts: [copy_src],
            grants,
        }
    }

    fn clone_spell(&self) -> Spell<'_> {
        Spell {
            cost: [0; 8],
            additional: [0; 8],
            targets: &[],
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &self.consts,
            regs: 2,
            routine: CLONE_ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn layout(&self, card: u16) -> u8 {
        if card == PROTO_WALKER {
            layout::PROTOTYPE
        } else {
            layout::NORMAL
        }
    }

    fn face(&self, card: u16, face: u8) -> Face {
        let (types, pt, keywords) = match card {
            TYPE_RELIC | PLAIN_RELIC => (ty_bits::ARTIFACT, 0, 0),
            HUSH_AURA | FOE_HUSH | GRANTER_FLAG | GOBLIN_HUSH | ENCH_HUSH => {
                (ty_bits::ENCHANTMENT, 0, 0)
            }
            CLONE_SPELL => (ty_bits::INSTANT, 0, 0),
            SHIFT_TYPE_BEAST => (ty_bits::CREATURE, 2, kw::CHANGELING),
            PROTO_WALKER => (
                ty_bits::ARTIFACT | ty_bits::CREATURE,
                if face == 1 { 2 } else { 5 },
                0,
            ),
            _ => (ty_bits::CREATURE, 2, 0),
        };
        Face {
            types,
            power: pt,
            toughness: pt,
            keywords,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn subtypes(&self, card: u16, _face: u8) -> Subtypes {
        match card {
            GOBLIN_TYPE_BEAST => [GOBLIN, 0, 0, 0, 0, 0],
            TYPE_BEAST => [MERFOLK, 0, 0, 0, 0, 0],
            _ => [0; gx_prog::filter::SUBTYPE_CELLS],
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            HUSH_AURA => &HUSH_STATICS,
            FOE_HUSH => &FOE_HUSH_STATICS,
            GOBLIN_HUSH => &GOBLIN_HUSH_STATICS,
            ENCH_HUSH => &ENCH_HUSH_STATICS,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if part != 0 {
            return None;
        }
        let (types_any, ctl) = match routine {
            HUSH_ROUTINE | GOBLIN_HUSH_ROUTINE => (ty_bits::CREATURE, Rel::Any),
            FOE_HUSH_ROUTINE => (ty_bits::CREATURE, Rel::Opponent),
            ENCH_HUSH_ROUTINE => (ty_bits::ENCHANTMENT, Rel::Any),
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer: layer::L6,
            op: CeOp::RemoveAll,
            arg: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any,
                ctl,
                other: false,
                attached: false,
            },
        })
    }

    fn has_part_filters(&self) -> bool {
        true
    }

    fn part_filter(&self, routine: u16, part: u8) -> Option<&ProgFilter> {
        (routine == GOBLIN_HUSH_ROUTINE && part == 0).then_some(&GOBLIN_FILTER)
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        (card == CLONE_SPELL).then(|| self.clone_spell())
    }

    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == CLONE_ROUTINE).then(|| self.clone_spell())
    }

    fn has_entries(&self) -> bool {
        true
    }

    fn entry(&self, card: u16, face: u8) -> Entry {
        match card {
            TYPE_BEAST | TYPE_RELIC | GOBLIN_TYPE_BEAST | SHIFT_TYPE_BEAST => Entry {
                choose: [kind::TYPE, 0],
                ..Entry::NONE
            },
            TINT_BEAST => Entry {
                choose: [kind::COLOUR, 0],
                ..Entry::NONE
            },
            SLEEPY_BEAST => Entry {
                flags: flags::TAPPED,
                counters: [(counter::PLUS_ONE, 1), (0, 0)],
                ..Entry::NONE
            },
            CHECK_BEAST => Entry {
                flags: flags::TAPPED_IF,
                conds: [
                    Cond {
                        kind: cond::COUNT,
                        filter: bf_artifacts_you_control(),
                        cmp: pf::cmp::LT,
                        value: 1,
                    },
                    Cond::NONE,
                ],
                ..Entry::NONE
            },
            PROTO_WALKER if face == 0 => Entry {
                flags: flags::TAPPED,
                counters: [(counter::PLUS_ONE, 2), (0, 0)],
                ..Entry::NONE
            },
            _ => Entry::NONE,
        }
    }

    fn has_entry_grants(&self) -> bool {
        self.grants
    }

    fn entry_grants(&self, card: u16, _face: u8) -> &[Grant] {
        if self.grants && card == GRANTER_FLAG {
            &GRANTS
        } else {
            &[]
        }
    }

    fn subtype_types(&self, id: u16) -> u16 {
        match id {
            GOBLIN | MERFOLK => sub_ty::CREATURE | sub_ty::KINDRED,
            _ => 0,
        }
    }

    fn subtype_id_end(&self) -> u16 {
        SUBTYPES_END
    }
}

const DECK: [u16; 12] = [FILLER; 12];

pub struct W {
    pub g: Box<St>,
    pub d: Box<Dv>,
    pub x: Box<Scratch>,
    pub log: FullRing,
    pub book: Book,
    pub next: u16,
}

pub fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

impl W {
    pub fn new(seed: u64, book: Book) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: FullRing::new(),
            book,
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }

    pub fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Ctx<'_, '_, J, FullRing, St, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<J, FullRing, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    pub fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, FullRing, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
            .unwrap()
    }

    pub fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<J, FullRing, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        );
        assert_eq!(armed.disarm(), 0, "apply allocated");
        o.unwrap()
    }

    pub fn card(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        self.card_face(card, 0, owner, to)
    }

    pub fn card_face(&mut self, card: u16, face: u8, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        self.with(|cx| {
            let ev = Event::zone_move(
                0,
                u32::from(slot),
                pack_dest(to, Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card) | u32::from(face) << 16 | u32::from(owner) << 24);
            cx.emit(&ev).unwrap()
        })
    }

    pub fn move_to_bf(&mut self, o: ObjRef) -> Acted {
        let bf = zone::battlefield(self.g.regions().n);
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
        let mut pcx = PullCx::new(&self.book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = act::act::<J, FullRing, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            &[ev],
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "act allocated");
        r
    }

    pub fn index_where(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Option<u16> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| legal::nth(cx, f, kind, i).is_some_and(&want))
                .map(|i| i as u16)
        })
    }

    pub fn counters(&mut self, si: usize, kind: u8) -> u32 {
        let r = self.g.regions();
        counters_in(r.counter_spill, &r.slots[si], kind)
    }

    /// Advances until seat `caster` has a cast action in priority, casts it,
    /// then passes all priority until either a `Choose` decision appears or the
    /// stack empties. Returns `Some(Decision)` if a `Choose` decision was posed.
    pub fn cast_and_resolve_until_choose(&mut self, caster: u8) -> Option<Decision> {
        let mut d = decision(self.step());
        // Pass until `caster` gets priority and can cast.
        for _ in 0..200 {
            if d.kind == DecisionKind::Priority && d.seat == caster && d.count > 1 {
                d = decision(self.apply(&d, 1));
                break;
            }
            d = decision(self.apply(&d, 0));
        }
        // Now pass priority until either Choose appears or the stack drains.
        for _ in 0..200 {
            if d.kind == DecisionKind::Choose {
                return Some(d);
            }
            let stack_empty = self.g.zones[zone::stack(4) as usize].len == 0;
            if d.kind == DecisionKind::Priority && stack_empty {
                return None;
            }
            d = decision(self.apply(&d, 0));
        }
        panic!("did not finish resolving spell")
    }

    /// Finds the single token slot on the battlefield controlled by `seat`.
    pub fn token_slot(&mut self, seat: u8) -> usize {
        let r = self.g.regions();
        let bf = zone::battlefield(r.n);
        let seg = zone::segment(r.order, r.zones, r.index, bf);
        let mut found = None;
        for &raw in seg {
            let si = usize::from(raw);
            let s = &r.slots[si];
            if s.status & status::TOKEN != 0 && s.controller() == seat {
                assert!(found.is_none(), "expected one token for seat {seat}");
                found = Some(si);
            }
        }
        found.expect("expected a token on the battlefield")
    }
}

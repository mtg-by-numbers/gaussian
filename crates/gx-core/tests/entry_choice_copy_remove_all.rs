//! Static ability removal (`CeOp::RemoveAll`) on entering permanents and
//! token-copy (`Cause::Create`) entry staging (#1427 items 20, 21; CR 614.1c,
//! 614.12, 707.2, 708.2a):
//!
//! 1. An active battlefield static with `Op::RemoveAll` suppresses an entering
//!    matching permanent's own `Entry` modifiers (`CHOOSE_TYPE`,
//!    `CHOOSE_COLOUR`, `TAPPED`, own counters), while leaving non-matching
//!    permanents and entry grants from other permanents intact.
//! 2. `CREATE_TOKEN_COPY` copying a permanent whose face has `CHOOSE_TYPE` or
//!    `CHOOSE_COLOUR` stages its entry choice, prompts the token's controller
//!    (tested with Seat 1 != Seat 0), and records the choice; copying a
//!    face-down permanent (`copy_val::PROFILE`) poses no choice.
//!
//! Four seats; every engine call runs armed and allocates nothing.

gx_alloc::install!();

use gx_compile::layout::types as ty_bits;
use gx_core::act::{self, Acted};
use gx_core::chosen::{chosen_colour, chosen_type, colour};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_log::log::FullRing;
use gx_prog::enter::{Entry, Grant, flags};
use gx_prog::filter::{self as pf, Atom, Filter as ProgFilter, Subtypes};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as ProgOp;
use gx_prog::spell::{Spell, Timing};
use gx_prog::subtype_kinds::ty as sub_ty;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op as CeOp, Part, Program, Rel, Static, face_down, layer};
use gx_view::chars::kw;
use gx_view::derive::PullCx;
use gx_view::sba_cand::{counter, counters_in};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

/// Filler deck card: a plain 2/2 creature.
const FILLER: u16 = 301;
/// Stand-in creature whose entry chooses a creature type.
const TYPE_BEAST: u16 = 310;
/// Stand-in creature whose entry chooses a colour.
const TINT_BEAST: u16 = 311;
/// Stand-in non-creature artifact whose entry chooses a creature type.
const TYPE_RELIC: u16 = 312;
/// Stand-in creature that enters tapped with a +1/+1 counter.
const SLEEPY_BEAST: u16 = 313;
/// Stand-in enchantment: "Creatures lose all abilities."
const HUSH_AURA: u16 = 320;
/// Stand-in enchantment: "Creatures your opponents control lose all abilities."
const FOE_HUSH: u16 = 321;
/// Stand-in enchantment that grants +1/+1 counters to entering creatures.
const GRANTER_FLAG: u16 = 322;
/// Stand-in `{0}` instant that executes `CREATE_TOKEN_COPY` of `consts[0]`.
const CLONE_SPELL: u16 = 330;
/// Stand-in enchantment: "Goblin creatures lose all abilities." (uses part_filter)
const GOBLIN_HUSH: u16 = 331;
/// Stand-in enchantment: "Enchantments lose all abilities." (silences HUSH_AURA)
const ENCH_HUSH: u16 = 332;
/// Stand-in Goblin creature with `CHOOSE_TYPE`.
const GOBLIN_TYPE_BEAST: u16 = 333;
/// Stand-in Changeling creature with `CHOOSE_TYPE`.
const SHIFT_TYPE_BEAST: u16 = 334;

const HUSH_ROUTINE: u16 = 40;
const FOE_HUSH_ROUTINE: u16 = 41;
const CLONE_ROUTINE: u16 = 42;
const GOBLIN_HUSH_ROUTINE: u16 = 43;
const ENCH_HUSH_ROUTINE: u16 = 44;

const GOBLIN: u16 = 1;
const MERFOLK: u16 = 2;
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
};
const GRANTS: [Grant; 1] = [Grant {
    types_any: ty_bits::CREATURE,
    subtype: 0,
    counter: counter::PLUS_ONE,
    n: 2,
    per_types: 0,
    per_subtype: 0,
}];

struct Book {
    ops: [ProgOp; 8],
    n: usize,
    consts: [u32; 1],
    grants: bool,
}

impl Book {
    fn new(copy_src: u32, grants: bool) -> Self {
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
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, pt, keywords) = match card {
            TYPE_RELIC => (ty_bits::ARTIFACT, 0, 0),
            HUSH_AURA | FOE_HUSH | GRANTER_FLAG | GOBLIN_HUSH | ENCH_HUSH => {
                (ty_bits::ENCHANTMENT, 0, 0)
            }
            CLONE_SPELL => (ty_bits::INSTANT, 0, 0),
            SHIFT_TYPE_BEAST => (ty_bits::CREATURE, 2, kw::CHANGELING),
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
            GOBLIN_TYPE_BEAST => [GOBLIN, 0, 0, 0],
            TYPE_BEAST => [MERFOLK, 0, 0, 0],
            _ => [0; 4],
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

    fn entry(&self, card: u16, _face: u8) -> Entry {
        match card {
            TYPE_BEAST | TYPE_RELIC | GOBLIN_TYPE_BEAST | SHIFT_TYPE_BEAST => Entry {
                flags: flags::CHOOSE_TYPE,
                ..Entry::NONE
            },
            TINT_BEAST => Entry {
                flags: flags::CHOOSE_COLOUR,
                ..Entry::NONE
            },
            SLEEPY_BEAST => Entry {
                flags: flags::TAPPED,
                counters: [(counter::PLUS_ONE, 1), (0, 0)],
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

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: FullRing,
    book: Book,
    next: u16,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

impl W {
    fn new(seed: u64, book: Book) -> Self {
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

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, FullRing, St, StoreRng>) -> R) -> R {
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

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, FullRing, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
            .unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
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

    fn card(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        self.with(|cx| {
            let ev = Event::zone_move(
                0,
                u32::from(slot),
                pack_dest(to, Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card) | u32::from(owner) << 24);
            cx.emit(&ev).unwrap()
        })
    }

    fn move_to_bf(&mut self, o: ObjRef) -> Acted {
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

    fn index_where(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Option<u16> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| legal::nth(cx, f, kind, i).is_some_and(&want))
                .map(|i| i as u16)
        })
    }

    fn counters(&mut self, si: usize, kind: u8) -> u32 {
        let r = self.g.regions();
        counters_in(r.counter_spill, &r.slots[si], kind)
    }

    /// Advances until seat `caster` has a cast action in priority, casts it,
    /// then passes all priority until either a `Choose` decision appears or the
    /// stack empties. Returns `Some(Decision)` if a `Choose` decision was posed.
    fn cast_and_resolve_until_choose(&mut self, caster: u8) -> Option<Decision> {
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
    fn token_slot(&mut self, seat: u8) -> usize {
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

/// #1427 item 20 (CR 614.12): an active battlefield static with `Op::RemoveAll`
/// scoped to creatures suppresses entering creatures' `CHOOSE_TYPE` and
/// `CHOOSE_COLOUR` entry choices, while a non-creature artifact still poses its
/// choice.
#[test]
fn static_remove_all_suppresses_entering_creature_choice() {
    let mut w = W::new(7, Book::new(0, false));
    let bf = zone::battlefield(4);
    let lib = zone::library(0);
    let _hush = w.card(HUSH_AURA, 0, bf);

    // Creature with CHOOSE_TYPE enters under "creatures lose all abilities":
    // no Choose decision is posed and chosen_type is None.
    let type_c = w.card(TYPE_BEAST, 0, lib);
    let acted = w.move_to_bf(type_c);
    assert!(
        matches!(acted, Acted::Done { .. }),
        "RemoveAll must suppress entering creature CHOOSE_TYPE (got {acted:?})"
    );
    assert_eq!(w.g.slots[type_c.slot as usize].zone, bf);
    assert_eq!(chosen_type(&mut *w.g, type_c.slot as usize), None);

    // Creature with CHOOSE_COLOUR enters under "creatures lose all abilities":
    // no Choose decision is posed and chosen_colour is None.
    let tint_c = w.card(TINT_BEAST, 0, lib);
    let acted = w.move_to_bf(tint_c);
    assert!(
        matches!(acted, Acted::Done { .. }),
        "RemoveAll must suppress entering creature CHOOSE_COLOUR (got {acted:?})"
    );
    assert_eq!(w.g.slots[tint_c.slot as usize].zone, bf);
    assert_eq!(chosen_colour(&mut *w.g, tint_c.slot as usize), None);

    // Negative guard: a non-creature artifact with CHOOSE_TYPE entering under
    // "creatures lose all abilities" STILL poses Choose(TYPE).
    let relic = w.card(TYPE_RELIC, 0, lib);
    let acted = w.move_to_bf(relic);
    assert!(
        matches!(acted, Acted::Suspended { .. }),
        "non-creature artifact must still prompt under creature RemoveAll"
    );
    let d = decision(w.step());
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 0));
    let i = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(GOBLIN)))
        .expect("Goblin offered");
    let _ = w.apply(&d, i);
    assert_eq!(chosen_type(&mut *w.g, relic.slot as usize), Some(GOBLIN));
}

/// #1427 item 20 (CR 614.12): `RemoveAll` also suppresses entering tapped and
/// own entry counters while preserving entry grants from other permanents, and
/// respects controller relation and phased-out static sources.
#[test]
fn static_remove_all_suppresses_tapped_and_own_counters_keeps_grants() {
    let mut w = W::new(11, Book::new(0, true));
    let bf = zone::battlefield(4);
    let lib0 = zone::library(0);
    let lib1 = zone::library(1);
    let foe_hush = w.card(FOE_HUSH, 0, bf);
    let _granter = w.card(GRANTER_FLAG, 1, bf);

    // Seat 1 is an opponent of Seat 0 (FOE_HUSH controller): Seat 1's entering
    // SLEEPY_BEAST loses its own TAPPED and +1/+1 counter, but keeps the 2
    // granted +1/+1 counters from Seat 1's GRANTER_FLAG.
    let c1 = w.card(SLEEPY_BEAST, 1, lib1);
    assert!(matches!(w.move_to_bf(c1), Acted::Done { .. }));
    let s1 = &w.g.slots[c1.slot as usize];
    assert_eq!(s1.zone, bf);
    assert_eq!(s1.status & status::TAPPED, 0, "own TAPPED suppressed");
    assert_eq!(
        w.counters(c1.slot as usize, counter::PLUS_ONE),
        2,
        "own counter suppressed, grant of 2 kept"
    );

    // Seat 0's own entering creature is NOT affected by FOE_HUSH ("opponents").
    let c0 = w.card(TYPE_BEAST, 0, lib0);
    assert!(
        matches!(w.move_to_bf(c0), Acted::Suspended { .. }),
        "controller's own creature unaffected by opponent-only RemoveAll"
    );
    let d = decision(w.step());
    let i = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(MERFOLK)))
        .unwrap();
    let _ = w.apply(&d, i);
    assert_eq!(chosen_type(&mut *w.g, c0.slot as usize), Some(MERFOLK));

    // Phasing out FOE_HUSH restores Seat 1's entering creature's own entry choice.
    w.with(|cx| {
        cx.emit(&Event::new(K::PhaseOut, 0).with_a(foe_hush.to_u32()))
            .unwrap()
    });
    let c1b = w.card(TYPE_BEAST, 1, lib1);
    assert!(
        matches!(w.move_to_bf(c1b), Acted::Suspended { .. }),
        "phased-out RemoveAll static must not suppress entry"
    );
}

/// #1427 item 21 (CR 707.2, 614.1c, 614.12): Seat 1 executing
/// `CREATE_TOKEN_COPY` on a battlefield creature with `CHOOSE_TYPE` prompts
/// Seat 1 (not Seat 0, and not skipped) and records Seat 1's choice on the
/// entering token.
#[test]
fn token_copy_of_choose_type_permanent_prompts_its_controller_and_records_choice() {
    let mut w = W::new(19, Book::new(0, false));
    let bf = zone::battlefield(4);
    let src = w.card(TYPE_BEAST, 0, bf);
    w.book = Book::new(src.to_u32(), false);
    let _spell = w.card(CLONE_SPELL, 1, zone::hand(1));

    let d = w
        .cast_and_resolve_until_choose(1)
        .expect("token copy of CHOOSE_TYPE permanent must pose Choose(TYPE)");
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.seat, 1, "token's controller (Seat 1) must choose");
    assert_eq!(d.count, 2, "two creature subtypes offered");
    let i = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(GOBLIN)))
        .expect("Goblin offered");
    let _ = w.apply(&d, i);

    let tok = w.token_slot(1);
    assert_eq!(
        chosen_type(&mut *w.g, tok),
        Some(GOBLIN),
        "token records Seat 1's chosen creature type"
    );
}

/// #1427 item 21 (CR 707.2, 614.1c, 614.12, 105.1): Seat 1 executing
/// `CREATE_TOKEN_COPY` on a battlefield creature with `CHOOSE_COLOUR` prompts
/// Seat 1 with the five colours and records Seat 1's choice on the token.
#[test]
fn token_copy_of_choose_colour_permanent_prompts_its_controller_and_records_choice() {
    let mut w = W::new(23, Book::new(0, false));
    let bf = zone::battlefield(4);
    let src = w.card(TINT_BEAST, 0, bf);
    w.book = Book::new(src.to_u32(), false);
    let _spell = w.card(CLONE_SPELL, 1, zone::hand(1));

    let d = w
        .cast_and_resolve_until_choose(1)
        .expect("token copy of CHOOSE_COLOUR permanent must pose Choose(COLOUR)");
    assert_eq!(d.kind, DecisionKind::Choose);
    assert_eq!(d.seat, 1, "token's controller (Seat 1) must choose");
    assert_eq!(d.count, 5, "W U B R G");
    let i = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(colour::BLUE)))
        .expect("Blue offered");
    let _ = w.apply(&d, i);

    let tok = w.token_slot(1);
    assert_eq!(
        chosen_colour(&mut *w.g, tok),
        Some(colour::BLUE),
        "token records Seat 1's chosen colour"
    );
}

/// #1427 item 21 negative guard (CR 707.2, 708.2a): copying a face-down
/// permanent (`copy_val::PROFILE`) poses no entry choice and records none.
#[test]
fn token_copy_of_face_down_permanent_poses_no_choice() {
    let mut w = W::new(29, Book::new(0, false));
    let bf = zone::battlefield(4);
    let src = w.card(TYPE_BEAST, 0, bf);
    w.with(|cx| {
        cx.emit(
            &Event::new(K::TurnFaceDown, 0)
                .with_a(src.to_u32())
                .with_cause(face_down::PLAIN),
        )
        .unwrap()
    });
    w.book = Book::new(src.to_u32(), false);
    let _spell = w.card(CLONE_SPELL, 1, zone::hand(1));

    let got = w.cast_and_resolve_until_choose(1);
    assert!(
        got.is_none(),
        "copying a face-down permanent must pose no choice (got {got:?})"
    );
    let tok = w.token_slot(1);
    assert_eq!(chosen_type(&mut *w.g, tok), None);
}

/// #1427 items 20 + 21 (CR 614.12, 707.2): a token copy of a creature with
/// `CHOOSE_TYPE` entering under an active "creatures lose all abilities" static
/// poses no entry choice.
#[test]
fn token_copy_under_static_remove_all_poses_no_choice() {
    let mut w = W::new(31, Book::new(0, false));
    let bf = zone::battlefield(4);
    let _hush = w.card(HUSH_AURA, 0, bf);
    let src = w.card(TYPE_BEAST, 0, bf);
    w.book = Book::new(src.to_u32(), false);
    let _spell = w.card(CLONE_SPELL, 1, zone::hand(1));

    let got = w.cast_and_resolve_until_choose(1);
    assert!(
        got.is_none(),
        "RemoveAll must also suppress token-copy entry choice (got {got:?})"
    );
    let tok = w.token_slot(1);
    assert_eq!(chosen_type(&mut *w.g, tok), None);
}

/// #1427 item 20 (CR 614.12, 702.73a, 613.6): a `RemoveAll` static with a
/// subtype `part_filter` suppresses Goblins and Changelings but not Merfolk,
/// and a `RemoveAll` static whose own source lost all abilities does nothing.
#[test]
fn static_remove_all_respects_part_filter_and_lost_all_source() {
    let mut w = W::new(37, Book::new(0, false));
    let bf = zone::battlefield(4);
    let lib = zone::library(0);
    let _goblin_hush = w.card(GOBLIN_HUSH, 0, bf);

    // Goblin creature is suppressed by GOBLIN_HUSH.
    let g = w.card(GOBLIN_TYPE_BEAST, 0, lib);
    assert!(matches!(w.move_to_bf(g), Acted::Done { .. }));
    assert_eq!(chosen_type(&mut *w.g, g.slot as usize), None);

    // Changeling creature is every creature type -> also suppressed.
    let ch = w.card(SHIFT_TYPE_BEAST, 0, lib);
    assert!(matches!(w.move_to_bf(ch), Acted::Done { .. }));
    assert_eq!(chosen_type(&mut *w.g, ch.slot as usize), None);

    // Merfolk creature is NOT a Goblin -> still prompts.
    let m = w.card(TYPE_BEAST, 0, lib);
    assert!(matches!(w.move_to_bf(m), Acted::Suspended { .. }));
    let d = decision(w.step());
    let i = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(MERFOLK)))
        .unwrap();
    let _ = w.apply(&d, i);
    assert_eq!(chosen_type(&mut *w.g, m.slot as usize), Some(MERFOLK));

    // ENCH_HUSH removes all abilities from enchantments, silencing GOBLIN_HUSH:
    // a Goblin entering now still prompts.
    let _ench_hush = w.card(ENCH_HUSH, 0, bf);
    let g2 = w.card(GOBLIN_TYPE_BEAST, 0, lib);
    assert!(
        matches!(w.move_to_bf(g2), Acted::Suspended { .. }),
        "silenced RemoveAll source must not suppress entering permanent"
    );
}

/// #1427 item 21 (CR 707.2, 614.1c): `CREATE_TOKEN_COPY` of a permanent with
/// `flags::TAPPED` and an own entry counter stages the counter without
/// corrupting `ev.b`'s packed `(card, face, owner)`.
#[test]
fn token_copy_stages_own_counters_without_corrupting_create_b() {
    let mut w = W::new(41, Book::new(0, false));
    let bf = zone::battlefield(4);
    let src = w.card(SLEEPY_BEAST, 0, bf);
    w.book = Book::new(src.to_u32(), false);
    let _spell = w.card(CLONE_SPELL, 1, zone::hand(1));

    assert!(w.cast_and_resolve_until_choose(1).is_none());
    let tok = w.token_slot(1);
    assert_eq!(w.g.slots[tok].card, SLEEPY_BEAST, "card id not corrupted");
    assert_eq!(w.counters(tok, counter::PLUS_ONE), 1, "own counter staged");
}

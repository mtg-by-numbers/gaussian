//! Edge-case tests for #1397 items 3, 7, 8, 9, and 10:
//! - Item 3 (CR 708.2a): face-down casts ignore face-up convoke and `own_reduction`
//!   both in cast listing (`costmods::pays`) and at `stage::TOTAL` (`costmods::at_total`).
//! - Item 7 (CR 903.3, 601.2f): commander-filtered cost modifiers (`active.commanders`)
//!   apply to commander slots in `face_candidate` and do not poison `memo.paid` for
//!   non-commander slots sharing `(card, face)`.
//! - Item 8 (CR 601.2b): `modes::several::done` rejects `Action::Done` once mode
//!   selection has advanced (`PART >= 2`, e.g. `X` stage) or in `stage::DIVIDE`.
//! - Item 9 (CR 601.2d, 700.2c): modal `stage::DIVIDE` walks only chosen modes' targets
//!   and enforces cumulative target count `<= spell.divide` in feasibility and listing.
//! - Item 10 (CR 115.9a-c, 700.2c): `exec/query.rs::query_targets` returns only chosen
//!   modes' target slots.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_core::control::cast;
use gx_core::control::game::{self, Options, Setup};
use gx_core::control::step::id as step_id;
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, Flow, FrameKind, Outcome, StepError, StoreRng, apply, step,
};
use gx_core::exec::{Context, Exec, Routine, Work, zone_code};
use gx_core::legal::operand::OBJECT_BASE;
use gx_core::legal::{self, class, code};
use gx_prog::casting::{Casting, flag as cast_flag};
use gx_prog::costmod::{CostMod, flag as cm_flag};
use gx_prog::filter::{Atom, Clause, Filter, MAX_WORDS, atom, cmp, patch, sig};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode, assemble};
use gx_prog::spell::{GENERIC, ModePick, Pips, Spell, Target, Timing};
use gx_state::event::emit::cast_as;
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const FILL: u16 = 1;
const SHELL_BEAST: u16 = 2;
const CMDR_PATRON: u16 = 3;
const TITAN: u16 = 4;
const BEAR: u16 = 5;
const RELIC: u16 = 6;
const MODAL_PROBE: u16 = 7;
const DIV_DUO: u16 = 8;
const DIV_UNCASTABLE: u16 = 9;
const COST_PILLAR: u16 = 10;

const CMDR_MARK: u8 = 1;

const fn routine_of(card: u16) -> u16 {
    200 + card
}

const TARGET_CREA: Target = Target::plain(1 << zone_code::BATTLEFIELD, CREATURE, false);
const TARGET_ARTI: Target = Target::plain(1 << zone_code::BATTLEFIELD, ARTIFACT, false);
const TARGET_PLAYER: Target = Target::plain(0, 0, true);

const PROBE_TARGETS: [Target; 2] = [TARGET_CREA, TARGET_ARTI];
const PROBE_OFFSETS: [u8; 3] = [0, 1, 2];

const DIV_DUO_TARGETS: [Target; 2] = [TARGET_CREA, TARGET_PLAYER];
const DIV_DUO_OFFSETS: [u8; 3] = [0, 1, 2];

/// Two modes each requiring 2 targets (`divide = 2`, `min = 2`): no pair fits.
const UNCASTABLE_TARGETS: [Target; 4] = [TARGET_CREA, TARGET_CREA, TARGET_PLAYER, TARGET_PLAYER];
const UNCASTABLE_OFFSETS: [u8; 3] = [0, 2, 4];

const TWO_MODES: ModePick = ModePick {
    min: 2,
    max: 2,
    by: gx_prog::spell::PickBy::Choice,
    surcharge: [0; 8],
    budget: 0,
};

const DECK: [u16; 20] = [FILL; 20];

fn generic_pips(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

fn filter_type(t: u16) -> Filter {
    let mut f = Filter::ANY;
    let m = u128::from(t) << sig::TYPES;
    f.clauses[0] = Clause {
        mask: m,
        want: m,
        patch: patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

fn filter_commander() -> Filter {
    let mut f = filter_type(CREATURE);
    f.atoms[0] = Atom {
        kind: atom::COMMANDER,
        cmp: cmp::EQ,
        value: 1,
        clauses: 1,
    };
    f.atoms_n = 1;
    f.with_reads()
}

fn encode_filter(f: &Filter) -> Vec<u32> {
    let mut buf = [0u32; MAX_WORDS];
    let n = f.encode(&mut buf);
    buf[..n].to_vec()
}

struct Book {
    ret: [Op; 2],
    /// Reads the share of each target: a target of a modal spell whose share no line reads has none.
    div_duo: [Op; 4],
    shell_cast: [Casting; 2],
    cmdr_mod: [CostMod; 1],
    pillar_mod: [CostMod; 1],
}

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        assemble("RET", &mut ret).unwrap();
        let mut div_duo = [Op::ZERO; 4];
        assemble(
            "TARGET_SHARE r0, #0\nTARGET_SHARE r1, #1\nRET",
            &mut div_duo,
        )
        .unwrap();
        let mut convoke_pips = [0u8; 8];
        convoke_pips[GENERIC] = 1;
        Self {
            ret,
            div_duo,
            // Both self-reduction ({2} less) and convoke (tap creatures for generic).
            shell_cast: [
                Casting {
                    flags: cast_flag::REDUCE,
                    pips: generic_pips(2),
                    ..Casting::NONE
                },
                Casting {
                    flags: cast_flag::TAP_PAY,
                    pips: convoke_pips,
                    per_types: CREATURE,
                    ..Casting::NONE
                },
            ],
            // Commander creature spells you cast cost {2} less.
            cmdr_mod: [CostMod {
                flags: cm_flag::YOU,
                pips: generic_pips(2),
                filter: filter_commander(),
                ..CostMod::NONE
            }],
            // Unrelated artifact cost reducer so `MODS == true` is exercised.
            pillar_mod: [CostMod {
                flags: cm_flag::YOU,
                pips: generic_pips(1),
                filter: filter_type(ARTIFACT),
                ..CostMod::NONE
            }],
        }
    }

    fn spell_of(&self, card: u16) -> Option<Spell<'_>> {
        match card {
            SHELL_BEAST => Some(Spell {
                cost: generic_pips(5),
                timing: Timing::Sorcery,
                ops: &self.ret,
                regs: 1,
                routine: routine_of(card),
                ..Spell::EMPTY
            }),
            TITAN => Some(Spell {
                cost: generic_pips(4),
                timing: Timing::Sorcery,
                ops: &self.ret,
                regs: 1,
                routine: routine_of(card),
                ..Spell::EMPTY
            }),
            MODAL_PROBE => Some(Spell {
                cost: [0; 8],
                targets: &PROBE_TARGETS,
                timing: Timing::Instant,
                ops: &self.ret,
                regs: 2,
                routine: routine_of(card),
                modes: 2,
                ..Spell::EMPTY
            }),
            DIV_DUO => Some(Spell {
                cost: [0; 8],
                targets: &DIV_DUO_TARGETS,
                timing: Timing::Instant,
                ops: &self.div_duo,
                regs: 2,
                routine: routine_of(card),
                modes: 2,
                divide: 2,
                ..Spell::EMPTY
            }),
            DIV_UNCASTABLE => Some(Spell {
                cost: [0; 8],
                targets: &UNCASTABLE_TARGETS,
                timing: Timing::Instant,
                ops: &self.ret,
                regs: 4,
                routine: routine_of(card),
                modes: 2,
                divide: 2,
                ..Spell::EMPTY
            }),
            _ => None,
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            SHELL_BEAST | CMDR_PATRON | TITAN | BEAR => CREATURE,
            RELIC | COST_PILLAR => ARTIFACT,
            _ => 0,
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            name: u32::from(card) + 1,
            ..Face::default()
        }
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
        self.spell_of(r.checked_sub(200)?)
    }
    fn features(&self) -> Features {
        Features {
            faces: true,
            ..Features::NONE
        }
    }
    fn has_face_down_cast(&self, card: u16) -> bool {
        card == SHELL_BEAST
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, card: u16, face: u8) -> &[Casting] {
        if card == SHELL_BEAST && face == 0 {
            &self.shell_cast
        } else {
            &[]
        }
    }
    fn has_cost_mods(&self) -> bool {
        true
    }
    fn cost_mods(&self, card: u16, face: u8) -> &[CostMod] {
        match (card, face) {
            (CMDR_PATRON, 0) => &self.cmdr_mod,
            (COST_PILLAR, 0) => &self.pillar_mod,
            _ => &[],
        }
    }
    fn mode_targets(&self, r: u16) -> &[u8] {
        match r {
            x if x == routine_of(MODAL_PROBE) => &PROBE_OFFSETS,
            x if x == routine_of(DIV_DUO) => &DIV_DUO_OFFSETS,
            x if x == routine_of(DIV_UNCASTABLE) => &UNCASTABLE_OFFSETS,
            _ => &[],
        }
    }
    fn mode_pick(&self, r: u16) -> ModePick {
        if r == routine_of(DIV_UNCASTABLE) {
            TWO_MODES
        } else {
            ModePick::ONE
        }
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
    next_slot: u32,
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            next_slot: 300,
        };
        w.g.set_rng(&Xoshiro256::from_seed(17));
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
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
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
        self.next_slot += 1;
        self.put(self.next_slot, card, seat, zone::battlefield(4))
    }

    fn hand_at(&mut self, slot: u32, seat: u8, card: u16) -> ObjRef {
        self.put(slot, card, seat, zone::hand(usize::from(seat)))
    }

    fn command_at(&mut self, slot: u32, seat: u8, card: u16) -> ObjRef {
        let o = self.put(slot, card, seat, zone::command(4));
        self.g.slots[usize::from(o.slot)].cmdr = CMDR_MARK;
        o
    }

    fn mana(&mut self, seat: u8, n: u8) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let key = mana::key(0, 5, mana::GENERIC);
            let ev = Event::new(K::AddMana, b)
                .with_seat(seat)
                .with_c(mana::word(key, n));
            cx.emit_with(&ev, &[]).unwrap();
        });
    }

    fn pool(&self, seat: usize) -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i))))
            .sum()
    }

    fn advance_to_seat0_main(&mut self) -> Decision {
        let mut o = {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &self.book, &mut *self.x);
            step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
        };
        for _ in 0..2000 {
            let d = match o {
                Outcome::Decision(d) => d,
                other => panic!("unexpected outcome: {other:?}"),
            };
            let active = self.g.header.seat_fields[core::mem::offset_of!(SeatHeader, active)];
            if d.kind == DecisionKind::Priority
                && d.seat == 0
                && active == 0
                && self.g.turn_plan.cursor == step_id::MAIN1
            {
                return d;
            }
            o = {
                let mut src = StoreRng;
                let mut env = Env::new(&mut src, &self.book, &mut *self.x);
                apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, 0)
                    .unwrap()
            };
        }
        panic!("never reached seat 0 main phase");
    }

    fn list_casts(&mut self, seat: u8) -> Vec<u32> {
        let armed = gx_alloc::check::arm();
        let mut codes = [0u32; legal::LIST];
        let n = self.with(|cx| {
            let mut sink = legal::Sink::all(&mut codes);
            cast::list(cx, seat, &mut sink);
            sink.count() as usize
        });
        assert_eq!(armed.disarm(), 0, "armed cast::list");
        codes[..n].to_vec()
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let posing = d.frame;
        (0..d.count)
            .map(|i| {
                self.with(|cx| {
                    let f = cx.frame(posing).unwrap();
                    legal::nth(cx, f, d.kind, u32::from(i)).unwrap()
                })
            })
            .collect()
    }

    fn apply_index(&mut self, d: &Decision, i: u16) -> Decision {
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let o = apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i)
            .unwrap();
        assert_eq!(armed.disarm(), 0, "armed apply");
        match o {
            Outcome::Decision(next) => next,
            other => panic!("unexpected outcome: {other:?}"),
        }
    }

    fn answer(&mut self, d: &Decision, want: u32) -> Decision {
        let cs = self.codes(d);
        let i = cs
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("{want:#x} not in {cs:x?}"));
        self.apply_index(d, i as u16)
    }

    fn stack_top(&self) -> ObjRef {
        let z = zone::stack(4) as usize;
        let start = self.g.zones[z].start as usize;
        let len = self.g.zones[z].len as usize;
        assert!(len > 0, "stack is empty");
        let slot = self.g.order[start + len - 1];
        ObjRef {
            slot,
            incarnation: self.g.slots[usize::from(slot)].incarnation,
        }
    }
}

/// #1397 item 3 (CR 708.2a): a face-down cast has no face-up abilities, so
/// neither convoke nor `own_reduction` discounts it in cast listing or at
/// `stage::TOTAL` payment.
#[test]
fn face_down_cast_ignores_convoke_and_own_reduction() {
    let mut w = World::new();
    w.board(0, COST_PILLAR);
    // Untapped creatures that could convoke if face-up convoke leaked.
    w.board(0, BEAR);
    w.board(0, BEAR);
    w.board(0, BEAR);
    let shell = w.hand_at(450, 0, SHELL_BEAST);
    let fd_code = code(
        class::CAST,
        cast::operand(shell.slot, 0, cast_as::FACE_DOWN),
    );
    let _d = w.advance_to_seat0_main();

    // With {2} mana, face-down {3} must NOT be castable via face-up convoke or
    // {2} self-reduction.
    w.mana(0, 2);
    let casts = w.list_casts(0);
    assert!(
        !casts.contains(&fd_code),
        "face-down cast must not use convoke or own_reduction in listing: {casts:x?}"
    );

    // With {3} mana, face-down {3} IS castable, and stage::TOTAL must charge the
    // full {3} (NOT {1} via face-up own_reduction).
    w.mana(0, 1);
    let casts = w.list_casts(0);
    assert!(
        casts.contains(&fd_code),
        "face-down cast must be offered with {{3}}: {casts:x?}"
    );
    let arg = cast::operand(shell.slot, 0, cast_as::FACE_DOWN);
    let armed = gx_alloc::check::arm();
    w.with(|cx| {
        cast::begin(cx, 0, arg).unwrap();
        while let Some(top) = cx.top().filter(|f| f.kind == FrameKind::Cast) {
            assert!(matches!(cast::run(cx, top).unwrap(), Flow::Continue));
        }
    });
    assert_eq!(armed.disarm(), 0, "armed face-down cast");
    assert_eq!(
        w.pool(0),
        0,
        "CR 708.2a: face-down cast must pay full {{3}}, not apply face-up own_reduction"
    );
}

/// #1397 item 7 (CR 903.3, 601.2f): a commander-filtered cost modifier applies
/// to commander slots in `face_candidate` (both from command zone and hand) and
/// does not poison `memo.paid` for a non-commander copy with the same `(card, face)`.
#[test]
fn commander_costmod_applies_to_commander_without_poisoning_memo() {
    // 1. Commander in command zone gets the {2} reduction on {4} -> payable with {2}.
    let mut w = World::new();
    w.board(0, CMDR_PATRON);
    let cmdr = w.command_at(460, 0, TITAN);
    let _ = w.advance_to_seat0_main();
    w.mana(0, 2);
    let casts = w.list_casts(0);
    let cmdr_code = code(class::CAST, cast::operand(cmdr.slot, 0, 0));
    assert!(
        casts.contains(&cmdr_code),
        "commander in command zone should receive commander cost reduction: {casts:x?}"
    );

    // 2. Commander in hand (slot 460) followed by non-commander copy in hand (slot 461):
    //    only the commander is castable with {2}; `memo.paid` must NOT leak `true` to slot 461.
    let mut w = World::new();
    w.board(0, CMDR_PATRON);
    let h_cmdr = w.hand_at(460, 0, TITAN);
    w.g.slots[usize::from(h_cmdr.slot)].cmdr = CMDR_MARK;
    let h_plain = w.hand_at(461, 0, TITAN);
    let _ = w.advance_to_seat0_main();
    w.mana(0, 2);
    let casts = w.list_casts(0);
    let code_cmdr = code(class::CAST, cast::operand(h_cmdr.slot, 0, 0));
    let code_plain = code(class::CAST, cast::operand(h_plain.slot, 0, 0));
    assert!(
        casts.contains(&code_cmdr),
        "commander in hand should be castable with {{2}}: {casts:x?}"
    );
    assert!(
        !casts.contains(&code_plain),
        "non-commander copy in hand must NOT reuse commander's memo.paid=true: {casts:x?}"
    );

    // 3. Reverse slot order: non-commander copy (slot 460) before commander (slot 461):
    //    `memo.paid` must NOT leak `false` to the commander.
    let mut w = World::new();
    w.board(0, CMDR_PATRON);
    let h_plain = w.hand_at(460, 0, TITAN);
    let h_cmdr = w.hand_at(461, 0, TITAN);
    w.g.slots[usize::from(h_cmdr.slot)].cmdr = CMDR_MARK;
    let _ = w.advance_to_seat0_main();
    w.mana(0, 2);
    let casts = w.list_casts(0);
    let code_plain = code(class::CAST, cast::operand(h_plain.slot, 0, 0));
    let code_cmdr = code(class::CAST, cast::operand(h_cmdr.slot, 0, 0));
    assert!(!casts.contains(&code_plain));
    assert!(
        casts.contains(&code_cmdr),
        "commander in hand must NOT reuse non-commander's memo.paid=false: {casts:x?}"
    );
}

/// #1397 item 9 (CR 601.2d, 700.2c): modal `stage::DIVIDE` skips unchosen modes'
/// target indices and assigns the full divided amount to the chosen mode's target;
/// a modal divided spell with no mode combination fitting `divide` is uncastable.
#[test]
fn modal_divide_walks_only_chosen_mode_targets_and_checks_cumulative_feasibility() {
    let mut w = World::new();
    let _bear = w.board(1, BEAR);
    let spell_slot = w.hand_at(470, 0, DIV_DUO);
    let d = w.advance_to_seat0_main();
    let cast_code = code(class::CAST, cast::operand(spell_slot.slot, 0, 0));
    let m = w.answer(&d, cast_code);
    assert_eq!(
        w.codes(&m),
        [code(class::CHOOSE, 0), code(class::CHOOSE, 1)]
    );

    // Choose mode 1 (target index 1 = player), skipping mode 0 (target index 0 = creature).
    let t = w.answer(&m, code(class::CHOOSE, 1));
    // Target player seat 2.
    let s = w.answer(&t, code(class::CHOOSE, 2));
    assert_eq!(s.kind, DecisionKind::Choose);
    assert_eq!(
        w.codes(&s),
        [code(class::CHOOSE, 2)],
        "mode 1 has only 1 chosen target, so DIVIDE must ask only target 1 for share 2"
    );
    let p = w.answer(&s, code(class::CHOOSE, 2));
    assert_eq!(
        (p.kind, p.seat),
        (DecisionKind::Priority, 0),
        "must advance straight to priority without asking unchosen target 0"
    );
    let o = w.stack_top();
    let shares = w.with(|cx| [cast::share_of(cx.g, o, 0), cast::share_of(cx.g, o, 1)]);
    assert_eq!(shares, [0, 2]);

    // Uncastable modal divided spell: choose 2 modes, each has 2 targets, divide = 2.
    let mut w = World::new();
    w.board(1, BEAR);
    let bad = w.hand_at(471, 0, DIV_UNCASTABLE);
    let _ = w.advance_to_seat0_main();
    let casts = w.list_casts(0);
    let bad_code = code(class::CAST, cast::operand(bad.slot, 0, 0));
    assert!(
        !casts.contains(&bad_code),
        "choose-two spell where every pair needs 4 targets > divide=2 must not be castable"
    );
}

/// #1397 item 10 (CR 115.9a-c, 700.2c): `query_targets` returns only the chosen
/// mode's target slots, excluding unchosen modes' empty slots.
#[test]
fn query_targets_filters_out_unchosen_modes_target_slots() {
    let mut w = World::new();
    let _bear = w.board(1, BEAR);
    let relic = w.board(3, RELIC);
    let probe = w.hand_at(472, 0, MODAL_PROBE);
    let d = w.advance_to_seat0_main();
    let m = w.answer(&d, code(class::CAST, cast::operand(probe.slot, 0, 0)));
    // Choose mode 1 (artifact target at index 1; index 0 is unchosen).
    let t = w.answer(&m, code(class::CHOOSE, 1));
    let p = w.answer(&t, code(class::CHOOSE, OBJECT_BASE + u32::from(relic.slot)));
    assert_eq!(p.kind, DecisionKind::Priority);
    let stack_obj = w.stack_top();

    let mut consts = encode_filter(&filter_type(ARTIFACT));
    let crea_off = consts.len() as u16;
    consts.extend(encode_filter(&filter_type(CREATURE)));

    let ops = [
        Instr::new(Opcode::TargetCount, Arg::Reg(1), Arg::Reg(0), Arg::None)
            .encode()
            .unwrap(),
        Instr::new(Opcode::TargetsOnly, Arg::Reg(2), Arg::Reg(0), Arg::Imm(0))
            .encode()
            .unwrap(),
        Instr::new(Opcode::TargetsAny, Arg::Reg(3), Arg::Reg(0), Arg::Imm(0))
            .encode()
            .unwrap(),
        Instr::new(
            Opcode::TargetsAny,
            Arg::Reg(4),
            Arg::Reg(0),
            Arg::Imm(crea_off),
        )
        .encode()
        .unwrap(),
        Instr::new(Opcode::Ret, Arg::None, Arg::None, Arg::None)
            .encode()
            .unwrap(),
    ];
    let routine = Routine {
        ops: &ops,
        consts: &consts,
    };
    let mut staged = [Event::ZERO; 16];
    let mut payload = [0u16; 16];
    let mut rng = StoreRng;
    let armed = gx_alloc::check::arm();
    let mut ex = Exec::new(
        Context::seats(0, 0),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&w.book, &mut *w.x),
        },
    );
    ex.regs.r[0] = stack_obj.to_u32();
    ex.run::<J, (), St, StoreRng>(&mut w.g, &mut w.d, &mut (), &mut rng, &routine, 100)
        .unwrap();
    assert_eq!(armed.disarm(), 0, "armed exec");

    assert_eq!(
        ex.regs.r[1], 1,
        "TARGET_COUNT must count only mode 1's target, not unchosen mode 0's slot"
    );
    assert_eq!(
        ex.regs.r[2], 1,
        "TARGETS_ONLY(artifact) must be true when mode 1 targets an artifact"
    );
    assert_eq!(ex.regs.r[3], 1, "TARGETS_ANY(artifact) must be true");
    assert_eq!(ex.regs.r[4], 0, "TARGETS_ANY(creature) must be false");
}

/// Guard for #1397 item 8: verify `StepError::OutOfRange` is used for invalid
/// `DONE` on a `Cast` frame outside mode-selection (also tested on X-stage in
/// `several_modes.rs`).
#[test]
fn done_action_rejected_in_divide_stage() {
    let mut w = World::new();
    let _bear = w.board(1, BEAR);
    let spell_slot = w.hand_at(473, 0, DIV_DUO);
    let d = w.advance_to_seat0_main();
    let m = w.answer(&d, code(class::CAST, cast::operand(spell_slot.slot, 0, 0)));
    let t = w.answer(&m, code(class::CHOOSE, 1));
    let s = w.answer(&t, code(class::CHOOSE, 2));
    let err = w.with(|cx| {
        let f = cx.frame(s.frame).unwrap();
        assert_eq!(f.kind, FrameKind::Cast);
        assert_eq!(f.pc, cast::stage::DIVIDE);
        cast::resume(cx, f, s, code(class::DONE, 0))
    });
    assert_eq!(err, Err(StepError::OutOfRange));
}

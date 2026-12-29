//! `CHOOSE_VALUE dst, #(OPTION_BASE + n), seat` and `Choose` frame
//! `kind::OPTION` (CR 608.2d, 700.2, 800.4a).
//!
//! 1. It poses `CHOOSE | 0` to `CHOOSE | n - 1` with no `DONE`, so a reader
//!    sees `n` numbered options and the decision count is `n`.
//! 2. Picking `CHOOSE | i` delivers `i` into `dst`, which the routine reads,
//!    and the run replays byte-equal.
//! 3. A choosing seat that has left picks nothing and `dst` stays 0.
//! 4. A count outside `2..=OPTION_MAX` is an operand error.
//!
//! Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, INSTANT, LAND, SORCERY};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_core::legal::{class, code};
use gx_log::replay::{Record, verify_into};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Arg, Instr, Opcode};
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{EmitStore, Event, Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::{ChanceError, ChanceSource, Xoshiro256};
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::{NoProgram, PullCx};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;
type Rec = Record<St>;

const CARD_FILLER: u16 = 1;
const CARD_SPELL: u16 = 2;
const CARD_CREATURE: u16 = 3;
const CARD_LAND: u16 = 4;
const CARD_SORCERY: u16 = 5;
const ROUTINE: u16 = 17;
const DECK: [u16; 16] = [CARD_FILLER; 16];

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

struct Never;
impl ChanceSource for Never {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _: Purpose, _: u32) -> Result<u32, ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
    fn shuffle(&mut self, _: &mut [u16]) -> Result<(), ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
}

struct Book {
    ops: Vec<Op>,
    consts: Vec<u32>,
    regs: u8,
    names: Vec<u32>,
}

impl Book {
    fn new(text: &str, names: &[u32]) -> Self {
        let mut buf = [Op::ZERO; 16];
        let n = assemble(text, &mut buf).expect("routine assembles") + 1;
        Self {
            ops: buf[..n].to_vec(),
            consts: Vec::new(),
            regs: 2,
            names: names.to_vec(),
        }
    }

    fn compiled(row: gx_compile::layout::Row) -> Self {
        Self {
            ops: row.ops,
            consts: row.words,
            regs: row.regs,
            names: Vec::new(),
        }
    }

    fn spell(&self) -> Spell<'_> {
        Spell {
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
        let (types, pt, name) = match card {
            CARD_SPELL => (INSTANT, (0, 0), 100),
            CARD_CREATURE => (CREATURE, (2, 2), u32::from(card)),
            CARD_LAND => (LAND, (0, 0), u32::from(card)),
            CARD_SORCERY => (SORCERY, (0, 0), u32::from(card)),
            _ => (0, (0, 0), u32::from(card)),
        };
        Face {
            types,
            power: pt.0,
            toughness: pt.1,
            name,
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
        (card == CARD_SPELL).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
    fn choosable_names(&self) -> &[u32] {
        &self.names
    }
}

struct World<L> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: L,
    book: Book,
}

impl<L: FullLog> World<L> {
    fn start(book: Book, seed: u64, mut log: L) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK; 4];
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &book, &mut *x);
            let mut cx = Ctx::<J, L, St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
            game::start(
                &mut cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap();
        }
        Self { g, d, x, log, book }
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, L, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx =
            Ctx::<J, L, St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut self.log, &mut env);
        f(&mut cx)
    }

    fn create_in_hand(&mut self, card: u16, seat: u8) -> ObjRef {
        let slot = self
            .g
            .slots
            .iter()
            .position(|s| s.zone == zone::NONE)
            .expect("free slot") as u16;
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                u32::from(slot),
                pack_dest(zone::hand(usize::from(seat)), Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card) | u32::from(seat) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(seat);
        o
    }

    fn step_armed(&mut self) -> Outcome {
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let out =
            step::<J, L, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap();
        assert_eq!(armed.disarm(), 0);
        out
    }

    fn apply_armed(&mut self, d: &Decision, i: u16) -> Outcome {
        let armed = gx_alloc::check::arm();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let out = apply::<J, L, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0);
        out
    }

    fn concede_armed(&mut self, seat: u8) {
        let armed = gx_alloc::check::arm();
        self.with(|cx| {
            assert!(game::leave(cx, 1 << seat).unwrap());
        });
        assert_eq!(armed.disarm(), 0);
    }

    fn find(&self, d: &Decision, want: u32) -> Option<u16> {
        self.x.legal[..d.count as usize]
            .iter()
            .position(|&c| c == want)
            .map(|i| i as u16)
    }

    fn offered(&self, d: &Decision) -> Vec<u32> {
        self.x.legal[..d.count as usize].to_vec()
    }

    fn stack_len(&mut self) -> usize {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::stack(r.n)).len()
    }

    /// Drives entry 0 until seat 0 can cast `spell`, recording each index in `picks`.
    fn until_castable(&mut self, spell: ObjRef, picks: &mut Vec<u16>) -> (Decision, u16) {
        let want = code(
            class::CAST,
            gx_core::control::cast::operand(spell.slot, 0, 0),
        );
        let mut o = self.step_armed();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("unexpected outcome: {o:?}");
            };
            if d.kind == DecisionKind::Priority
                && d.seat == 0
                && let Some(i) = self.find(&d, want)
            {
                return (d, i);
            }
            picks.push(0);
            o = self.apply_armed(&d, 0);
        }
        panic!("spell never castable");
    }

    /// Casts `spell` from seat 0 and passes all live seats until a non-Priority
    /// decision is reached or the stack empties.
    fn cast_and_resolve(&mut self, spell: ObjRef, picks: &mut Vec<u16>) -> Decision {
        let (d, cast_idx) = self.until_castable(spell, picks);
        picks.push(cast_idx);
        let mut o = self.apply_armed(&d, cast_idx);
        for _ in 0..20 {
            let Outcome::Decision(cur) = o else {
                panic!("unexpected outcome: {o:?}");
            };
            if cur.kind != DecisionKind::Priority || self.stack_len() == 0 {
                return cur;
            }
            let pass = self.find(&cur, code(class::PASS, 0)).expect("pass offered");
            picks.push(pass);
            o = self.apply_armed(&cur, pass);
        }
        panic!("spell never resolved");
    }
}

const BASE: u16 = gx_prog::op::OPTION_BASE;

/// Three options pose exactly `CHOOSE | 0..3`, with no `DONE` and no yes or no.
#[test]
fn three_options_pose_three_numbered_actions() {
    let text = format!("CHOOSE_VALUE r0, #{}, ctx.controller\nRET", BASE + 3);
    let mut w = World::start(Book::new(&text, &[]), 11, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let mut picks = Vec::new();
    let ch = w.cast_and_resolve(spell, &mut picks);
    assert_eq!(ch.kind, DecisionKind::Choose);
    assert_eq!(ch.seat, 0);
    assert_eq!(ch.count, 3, "the decision count is the option count");
    assert_eq!(
        w.offered(&ch),
        vec![
            code(class::CHOOSE, 0),
            code(class::CHOOSE, 1),
            code(class::CHOOSE, 2)
        ]
    );
}

/// The chosen index lands in `r0` and the routine reads it; the run replays
/// byte-equal from the decision log.
#[test]
fn the_chosen_index_is_delivered_and_replays() {
    let routine = format!(
        "CHOOSE_VALUE r0, #{}, ctx.controller\nGAIN_LIFE ctx.controller, r0\nRET",
        BASE + 3
    );
    let seed = 19u64;
    let mut base = Box::new(St::EMPTY);
    base.set_rng(&Xoshiro256::from_seed(seed));
    let mut w = World::start(Book::new(&routine, &[]), seed, Rec::new(*base));
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let mut picks = Vec::new();
    let ch = w.cast_and_resolve(spell, &mut picks);
    let i = w
        .find(&ch, code(class::CHOOSE, 2))
        .expect("CHOOSE|2 offered");
    picks.push(i);
    let Outcome::Decision(done) = w.apply_armed(&ch, i) else {
        panic!("expected priority after resolution");
    };
    assert_eq!(done.kind, DecisionKind::Priority);
    assert_eq!(w.g.seats[0].life, 42, "r0 == 2 gained 2 life");

    let mut replayed = Box::new(St::EMPTY);
    let mut rd = Box::new(Dv::ZERO);
    verify_into(&w.log, &*w.g, &mut *replayed, &mut *rd).unwrap();

    let mut base2 = Box::new(St::EMPTY);
    base2.set_rng(&Xoshiro256::from_seed(seed));
    let mut w2 = World::start(Book::new(&routine, &[]), seed, Rec::new(*base2));
    let _ = w2.create_in_hand(CARD_SPELL, 0);
    let mut o = w2.step_armed();
    for &i in &picks {
        let Outcome::Decision(d) = o else {
            panic!("replay stopped early: {o:?}");
        };
        o = w2.apply_armed(&d, i);
    }
    assert!(*w2.g == *w.g, "replay store must be byte-equal");
    assert_eq!(w2.log.log.hash(), w.log.log.hash());
}

/// CR 800.4g: an option choice whose chooser has left is made by a player the
/// resolving spell's controller picks, so the departed seat is asked nothing
/// (CR 800.4a) and the proxy's option is the answer the choice delivers.
#[test]
fn a_departed_choosers_option_choice_passes_to_a_picked_player() {
    let routine = format!(
        "ADD r1, #1, #0\nADD r0, #5, #0\nCHOOSE_VALUE r0, #{}, r1\nGAIN_LIFE ctx.controller, r0\nRET",
        BASE + 2
    );
    let mut w = World::start(Book::new(&routine, &[]), 29, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let mut picks = Vec::new();
    let ch = w.cast_and_resolve(spell, &mut picks);
    assert_eq!((ch.kind, ch.seat), (DecisionKind::Choose, 1));
    w.concede_armed(1);
    let Outcome::Decision(pick) = w.step_armed() else {
        panic!("expected the proxy decision after seat 1 conceded");
    };
    assert_eq!(pick.answerer, 0, "the spell's controller picks the proxy");
    assert_eq!(
        w.offered(&pick),
        vec![code(class::CHOOSE, 2), code(class::CHOOSE, 3)],
        "every live seat but the controller, ascending (CR 800.4g, 102.3)"
    );
    let two = w
        .find(&pick, code(class::CHOOSE, 2))
        .expect("seat 2 offered");
    let Outcome::Decision(option) = w.apply_armed(&pick, two) else {
        panic!("expected the option choice once the proxy is picked");
    };
    assert_eq!(option.answerer, 2, "the picked player makes the choice");
    assert_eq!(
        w.offered(&option),
        vec![code(class::CHOOSE, 0), code(class::CHOOSE, 1)],
        "the same options seat 1 would have seen"
    );
    let last = w
        .find(&option, code(class::CHOOSE, 1))
        .expect("CHOOSE|1 offered");
    let Outcome::Decision(after) = w.apply_armed(&option, last) else {
        panic!("expected priority after the proxy answered");
    };
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.stack_len(), 0);
    assert_eq!(w.g.seats[0].life, 41, "r0 == 1 gained 1 life");
}

/// An option count of 1 or past the maximum (single- or multi-pick) is an operand error.
#[test]
fn a_count_outside_the_range_is_refused() {
    use gx_prog::op::choose_option as cop;
    for imm in [
        BASE + 1,
        BASE + 10,
        cop::pack(1, 1, 1),
        cop::pack(9, 1, 5),
        cop::pack(5, 0, 0),
        cop::pack(5, 3, 2),
        cop::pack(3, 1, 4),
        cop::pack(5, 1, 5) | 0x8000,
    ] {
        let ins = Instr::new(
            Opcode::ChooseValue,
            Arg::Reg(0),
            Arg::Imm(imm),
            Arg::Ctx(gx_prog::op::Ctx::Controller),
        )
        .encode()
        .unwrap();
        let mut g = Box::new(n4::Store::EMPTY);
        g.header.seat_fields[0] = 4;
        let mut d = Box::new(n4::Derived::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let mut staged = [Event::ZERO; 8];
        let mut payload = [0u16; 8];
        let ops = [ins, Op::ZERO];
        let routine = Routine {
            ops: &ops,
            consts: &[],
        };
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&NoProgram, &mut *x),
            },
        );
        let r =
            ex.run::<Full, dyn FullLog, St, Never>(&mut g, &mut d, &mut NoLog, &mut Never, &routine, 16);
        assert_eq!(
            r.map(|_| ()),
            Err(ExecError::Operand {
                pc: 0,
                op: Opcode::ChooseValue
            }),
            "imm {imm:#x}"
        );
    }
}

/// Stand-in sorcery ("Forest Path"): choose creature or land, reveal top 4,
/// put chosen-type cards into hand and the rest into graveyard (CR 608.2d, 701.20a).
#[test]
fn choose_card_type_reveal_splits_hand_and_graveyard() {
    let raw = gx_front::json::parse(concat!(
        r#"{"kind":"Spell","args":{"announcement":{"modes":null,"targets":[]},"body":{"instructions":["#,
        r#"{"kind":"Effect","args":{"result":4294967295,"operation":{"kind":"ChooseValue","args":{"choosers":{"kind":"One","args":{"kind":"AbilityController"}},"kind":"CardType","terms":{"count":{"Exactly":{"kind":"Constant","args":1}},"except":[],"options":[{"kind":"Vocabulary","args":{"family":"CardType","form":"Creature"}},{"kind":"Vocabulary","args":{"family":"CardType","form":"Land"}}],"ordered":false,"random":false,"secret":false,"unchosen":false}}}}},"#,
        r#"{"kind":"Effect","args":{"result":0,"operation":{"kind":"Reveal","args":{"objects":{"kind":"Take","args":{"count":{"kind":"Constant","args":4},"from":"Top","objects":{"kind":"Zone","args":{"filter":{"kind":"Any"},"kind":"Card","scope":{"Players":{"players":{"kind":"One","args":{"kind":"AbilityController"}},"zone":"Library"}}}}}}}}}},"#,
        r#"{"kind":"Effect","args":{"result":1,"operation":{"kind":"Move","args":{"destination":{"OwnersHand":{"counters":[],"states":[]}},"objects":{"kind":"Matching","args":{"filter":{"kind":"Chosen","args":"CardType"},"objects":{"kind":"InZone","args":{"objects":{"kind":"Observed","args":0},"zone":"Library"}}}},"qualifiers":[]}}}},"#,
        r#"{"kind":"Effect","args":{"result":4294967294,"operation":{"kind":"Move","args":{"destination":{"OwnersGraveyard":{"counters":[],"states":[]}},"objects":{"kind":"InZone","args":{"objects":{"kind":"Difference","args":{"excluding":{"kind":"Union","args":[{"kind":"Transition","args":{"phase":"Before","result":1}}]},"objects":{"kind":"Observed","args":0}}},"zone":"Library"}},"qualifiers":[]}}}}]}}}"#,
    ).as_bytes()).expect("json parses");
    let card = gx_ir::card::Card {
        types: vec![gx_ir::filter::CardType::Sorcery],
        cost: Some(gx_ir::cost::ManaCost::default()),
        abilities: vec![gx_front::lower::ability::ability(&raw).expect("Forest Path lowers")],
        ..Default::default()
    };
    let row = gx_compile::layout::compile(&card, &gx_compile::filter::Subtypes::default())
        .expect("compiles");
    let run = |opt: u32| -> (Vec<u16>, Vec<u16>) {
        let mut w = World::start(Book::compiled(row.clone()), 42, NoLog);
        let spell = w.create_in_hand(CARD_SPELL, 0);
        let (d, cast_i) = w.until_castable(spell, &mut Vec::new());
        let top = pack_dest(zone::library(0), Pos::Top);
        for c in [CARD_SORCERY, CARD_CREATURE, CARD_LAND, CARD_CREATURE] {
            let s = w.g.slots.iter().position(|s| s.zone == zone::NONE).unwrap() as u32;
            w.with(|cx| {
                let b = cx.batch().unwrap();
                cx.emit_with(
                    &Event::zone_move(b, s, top, Cause::Create).with_b(u32::from(c)),
                    &[],
                )
                .unwrap()
            });
        }
        let (mut o, mut chose) = (w.apply_armed(&d, cast_i), false);
        while let Outcome::Decision(cur) = o {
            let i = if cur.kind == DecisionKind::Priority {
                if w.stack_len() == 0 {
                    break;
                }
                w.find(&cur, code(class::PASS, 0)).expect("pass")
            } else if cur.kind == DecisionKind::Choose && !chose {
                assert_eq!(cur.count, 2);
                chose = true;
                w.find(&cur, code(class::CHOOSE, opt)).expect("option")
            } else {
                0
            };
            o = w.apply_armed(&cur, i);
        }
        assert!(chose);
        let r = w.g.regions();
        let cards = |z: u8, drop: u16| -> Vec<u16> {
            let mut v: Vec<u16> = zone::segment(r.order, r.zones, r.index, z)
                .iter()
                .map(|&s| r.slots[usize::from(s)].card)
                .filter(|&id| id != drop)
                .collect();
            v.sort_unstable();
            v
        };
        (
            cards(zone::hand(0), CARD_FILLER),
            cards(zone::graveyard(0), CARD_SPELL),
        )
    };
    assert_eq!(
        run(0),
        (
            vec![CARD_CREATURE, CARD_CREATURE],
            vec![CARD_LAND, CARD_SORCERY]
        )
    );
    assert_eq!(
        run(1),
        (
            vec![CARD_LAND],
            vec![CARD_CREATURE, CARD_CREATURE, CARD_SORCERY]
        )
    );
}

/// Multi-pick `OPTION`: choose 1..=5 of 5 numbered options removes each pick,
/// offers `DONE` once `min` is met, reports remaining bounds, delivers the
/// bitmask into `r0`, and replays byte-equal (CR 105.1, 608.2d, 700.2).
#[test]
fn multi_option_removes_picked_offers_done_after_min_and_delivers_mask() {
    let imm = gx_prog::op::choose_option::pack(5, 1, 5);
    let routine =
        format!("CHOOSE_VALUE r0, #{imm}, ctx.controller\nGAIN_LIFE ctx.controller, r0\nRET");
    let seed = 37u64;
    let mut base = Box::new(St::EMPTY);
    base.set_rng(&Xoshiro256::from_seed(seed));
    let mut w = World::start(Book::new(&routine, &[]), seed, Rec::new(*base));
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let mut picks = Vec::new();
    let d0 = w.cast_and_resolve(spell, &mut picks);
    let opts = |ns: &[u32], done: bool| -> Vec<u32> {
        let mut v: Vec<u32> = ns.iter().map(|&i| code(class::CHOOSE, i)).collect();
        if done {
            v.push(code(class::DONE, 0));
        }
        v
    };
    assert_eq!((d0.kind, d0.seat, d0.count), (DecisionKind::Choose, 0, 5));
    assert_eq!(w.offered(&d0), opts(&[0, 1, 2, 3, 4], false));
    let r = w.g.regions();
    assert_eq!(
        gx_core::control::choose::bounds(r.frames, r.control.used, d0.frame, 5),
        Some((1, 5))
    );
    let bad = |w: &mut World<Rec>, d: Decision, act: u32| {
        assert_eq!(
            w.with(|cx| {
                let f = cx.frame(d.frame).unwrap();
                gx_core::control::choose::resume(cx, f, d, act)
            }),
            Err(gx_core::control::StepError::OutOfRange)
        );
    };
    bad(&mut w, d0, code(class::DONE, 0));
    let pick = |w: &mut World<Rec>, d: &Decision, act: u32, picks: &mut Vec<u16>| {
        let i = w.find(d, act).expect("action offered");
        picks.push(i);
        match w.apply_armed(d, i) {
            Outcome::Decision(next) => next,
            other => panic!("expected decision: {other:?}"),
        }
    };
    let d1 = pick(&mut w, &d0, code(class::CHOOSE, 2), &mut picks);
    assert_eq!(w.offered(&d1), opts(&[0, 1, 3, 4], true));
    bad(&mut w, d1, code(class::CHOOSE, 2));
    let r = w.g.regions();
    assert_eq!(
        gx_core::control::choose::bounds(r.frames, r.control.used, d1.frame, 4),
        Some((0, 4))
    );
    let d2 = pick(&mut w, &d1, code(class::CHOOSE, 0), &mut picks);
    assert_eq!(w.offered(&d2), opts(&[1, 3, 4], true));
    let d3 = pick(&mut w, &d2, code(class::CHOOSE, 4), &mut picks);
    assert_eq!(w.offered(&d3), opts(&[1, 3], true));
    let after = pick(&mut w, &d3, code(class::DONE, 0), &mut picks);
    assert_eq!(after.kind, DecisionKind::Priority);
    assert_eq!(w.g.seats[0].life, 40 + 0b10101, "mask 0b10101 = 21 life");

    let mut replayed = Box::new(St::EMPTY);
    let mut rd = Box::new(Dv::ZERO);
    verify_into(&w.log, &*w.g, &mut *replayed, &mut *rd).unwrap();
    let mut base2 = Box::new(St::EMPTY);
    base2.set_rng(&Xoshiro256::from_seed(seed));
    let mut w2 = World::start(Book::new(&routine, &[]), seed, Rec::new(*base2));
    let _ = w2.create_in_hand(CARD_SPELL, 0);
    let mut o = w2.step_armed();
    for &i in &picks {
        let Outcome::Decision(d) = o else {
            panic!("replay stopped early: {o:?}");
        };
        o = w2.apply_armed(&d, i);
    }
    assert!(*w2.g == *w.g, "replay store must be byte-equal");
    assert_eq!(w2.log.log.hash(), w.log.log.hash());
}

/// Multi-pick `OPTION` boundary cases: reaching `max` finishes without `DONE`,
/// `min > 1` withholds `DONE` until `min` picks, `min == 0` allows immediate
/// `DONE` (mask 0), and departed choosers pass on (CR 800.4g) or skip under
/// `OPTION_LIVE` (CR 800.4a).
#[test]
fn multi_option_bounds_stop_at_max_zero_min_and_departed_seat() {
    use gx_prog::op::{OPTION_LIVE, choose_option as cop};
    let take = |w: &mut World<NoLog>, d: &Decision, act: u32| match w
        .apply_armed(d, w.find(d, act).expect("act offered"))
    {
        Outcome::Decision(next) => next,
        other => panic!("expected decision: {other:?}"),
    };
    let drive = |imm: u16, acts: &[u32]| -> i32 {
        let rt =
            format!("CHOOSE_VALUE r0, #{imm}, ctx.controller\nGAIN_LIFE ctx.controller, r0\nRET");
        let mut w = World::start(Book::new(&rt, &[]), 41, NoLog);
        let sp = w.create_in_hand(CARD_SPELL, 0);
        let mut d = w.cast_and_resolve(sp, &mut Vec::new());
        for &act in acts {
            assert_eq!(d.kind, DecisionKind::Choose);
            d = take(&mut w, &d, act);
        }
        assert_eq!(d.kind, DecisionKind::Priority);
        w.g.seats[0].life
    };
    assert_eq!(
        drive(
            cop::pack(3, 1, 3),
            &[
                code(class::CHOOSE, 0),
                code(class::CHOOSE, 1),
                code(class::CHOOSE, 2)
            ]
        ),
        47
    );
    assert_eq!(drive(cop::pack(3, 0, 2), &[code(class::DONE, 0)]), 40);
    // min = 2, max = 3: DONE absent after 1 pick, present after 2.
    let rt = format!(
        "CHOOSE_VALUE r0, #{}, ctx.controller\nGAIN_LIFE ctx.controller, r0\nRET",
        cop::pack(4, 2, 3)
    );
    let mut w = World::start(Book::new(&rt, &[]), 43, NoLog);
    let sp = w.create_in_hand(CARD_SPELL, 0);
    let d0 = w.cast_and_resolve(sp, &mut Vec::new());
    let d1 = take(&mut w, &d0, code(class::CHOOSE, 1));
    assert!(w.find(&d1, code(class::DONE, 0)).is_none());
    let d2 = take(&mut w, &d1, code(class::CHOOSE, 3));
    let after = take(&mut w, &d2, code(class::DONE, 0));
    assert_eq!((after.kind, w.g.seats[0].life), (DecisionKind::Priority, 50));
    // Departed chooser mid-pick passes remaining picks to proxy (CR 800.4g).
    let rt = format!(
        "ADD r1, #1, #0\nCHOOSE_VALUE r0, #{}, r1\nGAIN_LIFE ctx.controller, r0\nRET",
        cop::pack(4, 1, 4)
    );
    let mut w = World::start(Book::new(&rt, &[]), 47, NoLog);
    let sp = w.create_in_hand(CARD_SPELL, 0);
    let d0 = w.cast_and_resolve(sp, &mut Vec::new());
    let d1 = take(&mut w, &d0, code(class::CHOOSE, 1));
    assert_eq!(d1.answerer, 1);
    w.concede_armed(1);
    let Outcome::Decision(proxy) = w.step_armed() else {
        panic!("expected proxy pick");
    };
    let d2 = take(&mut w, &proxy, code(class::CHOOSE, 2));
    assert_eq!(d2.answerer, 2);
    assert_eq!(
        w.offered(&d2),
        vec![
            code(class::CHOOSE, 0),
            code(class::CHOOSE, 2),
            code(class::CHOOSE, 3),
            code(class::DONE, 0)
        ]
    );
    let d3 = take(&mut w, &d2, code(class::CHOOSE, 3));
    let after = take(&mut w, &d3, code(class::DONE, 0));
    assert_eq!((after.kind, w.g.seats[0].life), (DecisionKind::Priority, 50));
    // OPTION_LIVE skips a departed chooser with r0 = 0 (CR 800.4a).
    let rt = format!(
        "ADD r1, #1, #0\nCHOOSE_VALUE r0, #{}, r1\nGAIN_LIFE ctx.controller, r0\nRET",
        cop::pack(4, 1, 4) | OPTION_LIVE
    );
    let mut w = World::start(Book::new(&rt, &[]), 53, NoLog);
    let sp = w.create_in_hand(CARD_SPELL, 0);
    w.concede_armed(1);
    let after = w.cast_and_resolve(sp, &mut Vec::new());
    assert_eq!((after.kind, w.g.seats[0].life), (DecisionKind::Priority, 40));
}

/// The creature `o` with one counter of each of `ids`, put in that order.
fn with_kinds(w: &mut World<NoLog>, o: ObjRef, ids: impl Iterator<Item = u8>) {
    w.with(|cx| {
        for id in ids {
            let b = cx.batch().unwrap();
            let ev = Event::new(gx_state::event::EventKind::AddCounters, b)
                .with_a(o.to_u32())
                .with_c(u32::from(id) | 1 << 8);
            cx.emit_with(&ev, &[]).unwrap();
        }
    });
}

/// A game whose spell asks for a kind among the counters on what `k0` names, and gains that much life.
fn kind_asker(seed: u64) -> World<NoLog> {
    let text = format!(
        "LOAD r1, k0\nCHOOSE_VALUE r0, #{}, ctx.controller\nGAIN_LIFE ctx.controller, r0\nRET",
        gx_prog::op::CHOICE_COUNTER + 1
    );
    let mut book = Book::new(&text, &[]);
    book.consts = vec![0];
    World::start(book, seed, NoLog)
}

/// CR 122.1, 608.2d: forty kinds on one object are forty answers, in the order of their ids
/// however they came, and the last of them is delivered: none past the thirty-second is lost.
#[test]
fn forty_kinds_of_counter_are_all_offered_in_one_order() {
    let mut w = kind_asker(31);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let on = w.create_in_hand(CARD_CREATURE, 1);
    with_kinds(&mut w, on, (0x20..0x48).rev());
    w.book.consts[0] = on.to_u32();
    let ch = w.cast_and_resolve(spell, &mut Vec::new());
    assert_eq!((ch.kind, ch.seat), (DecisionKind::Choose, 0));
    let want: Vec<u32> = (0x20..0x48).map(|id| code(class::CHOOSE, id)).collect();
    assert_eq!(w.offered(&ch), want);
    let last = w.find(&ch, code(class::CHOOSE, 0x47)).expect("the fortieth");
    w.apply_armed(&ch, last);
    assert_eq!(w.g.seats[0].life, 40 + 0x47);
}

/// The object in slot 0 is an object and not the first player (CR 122.1).
#[test]
fn the_object_in_the_first_slot_is_no_player() {
    let mut w = kind_asker(43);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    // The first turn's draw is over, so the card in the slot stays where it is.
    w.until_castable(spell, &mut Vec::new());
    let on = ObjRef {
        slot: 0,
        incarnation: w.g.slots[0].incarnation,
    };
    w.g.seats[0].poison = 1;
    with_kinds(&mut w, on, [0x21, 0x20].into_iter());
    w.book.consts[0] = on.to_u32();
    let ch = w.cast_and_resolve(spell, &mut Vec::new());
    let want = [0x20, 0x21].map(|id| code(class::CHOOSE, id));
    assert_eq!(w.offered(&ch), want);
}

/// CR 122.1, 608.2d: one kind is taken unasked, none leaves 0, and the first player, whose number
/// is 0, is a player and no object.
#[test]
fn one_kind_or_none_is_not_asked_and_the_first_player_is_a_player() {
    for (kinds, life) in [(0x20..0x21, 40 + 0x20), (0x20..0x20, 40)] {
        let mut w = kind_asker(37);
        let spell = w.create_in_hand(CARD_SPELL, 0);
        let on = w.create_in_hand(CARD_CREATURE, 1);
        with_kinds(&mut w, on, kinds);
        w.book.consts[0] = on.to_u32();
        let after = w.cast_and_resolve(spell, &mut Vec::new());
        assert_eq!(after.kind, DecisionKind::Priority);
        assert_eq!(w.g.seats[0].life, life);
    }
    let mut w = kind_asker(41);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    w.g.seats[0].poison = 1;
    w.g.seats[0].energy = 2;
    let ch = w.cast_and_resolve(spell, &mut Vec::new());
    use gx_state::event::counter::{ENERGY, POISON};
    let mut want = [POISON, ENERGY].map(|id| code(class::CHOOSE, u32::from(id)));
    want.sort_unstable();
    assert_eq!(w.offered(&ch), want);
}

/// CR 122.5, 107.1, 608.2d: as many of each kind as the player names move, kind after kind in the order of
/// their ids; of 0 none moves. Rolled back to the first question, it is asked again as it was, and other
/// numbers move other counters. A kind of more than `ANY_MOST` counters is offered to `ANY_MOST`.
#[test]
fn as_many_counters_of_each_kind_as_named_move_again_after_an_undo() {
    use gx_prog::op::{ANY_MOST, CHOICE_NEXT_COUNTER, CHOICE_NUMBER, COUNT_IN, COUNTER_IN};
    use gx_view::sba_cand::counter::counters_in;
    let (next, kind) = (CHOICE_NEXT_COUNTER + 1, COUNTER_IN + 3);
    let word = (COUNT_IN + 4) << 8 | kind;
    let text = format!(
        "LOAD r1, k0\nLOAD r2, k1\nLOAD r3, #0\nCHOOSE_VALUE r3, #{next}, ctx.controller\nJUMP_IF_NOT r3, #11\n\
         COUNT_COUNTERS r4, r1, #{kind}\nMIN r4, r4, #{ANY_MOST}\nMUL r4, r4, #256\n\
         CHOOSE_VALUE r4, #{CHOICE_NUMBER}, ctx.controller\nMOVE_COUNTERS r1, r2, #{word}\nJUMP #3\nRET"
    );
    let mut book = Book::new(&text, &[]);
    (book.consts, book.regs) = (vec![0, 0], 5);
    let mut w = World::start(book, 47, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let [from, to] = [1, 2].map(|seat| {
        let o = w.create_in_hand(CARD_CREATURE, seat);
        let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
        w.with(|cx| {
            let b = cx.batch().unwrap();
            cx.emit_with(&Event::zone_move(b, o.to_u32(), bf, Cause::Effect), &[]).unwrap()
        })
    });
    w.with(|cx| {
        for (id, n) in [(0x21u32, 300u32), (0x20, 3)] {
            let b = cx.batch().unwrap();
            let ev = Event::new(gx_state::event::EventKind::AddCounters, b)
                .with_a(from.to_u32())
                .with_c(id | n << 8);
            cx.emit_with(&ev, &[]).unwrap();
        }
    });
    w.book.consts = vec![from.to_u32(), to.to_u32()];
    let asked = w.cast_and_resolve(spell, &mut Vec::new());
    assert_eq!((asked.kind, asked.seat), (DecisionKind::Choose, 0));
    let upto = |n: u32| (0..=n).map(|i| code(class::CHOOSE, i)).collect::<Vec<_>>();
    let have = |w: &World<NoLog>, o: ObjRef| {
        [0x20, 0x21].map(|id| counters_in(&w.g.counter_spill, &w.g.slots[usize::from(o.slot)], id))
    };
    let mark = gx_state::event::emit::open_mark::<J, _, St>(&mut w.g, &NoLog).expect("mark");
    for (picks, left, there) in [([2u32, 250], [1, 50], [2, 250]), ([0, 1], [3, 299], [0, 1])] {
        let Outcome::Decision(first) = w.step_armed() else {
            panic!("the first kind is asked for");
        };
        // Asked again, the question is listed entry by entry: the i-th entry is the number i.
        let listed = w.with(|cx| {
            let f = cx.frame(first.frame).expect("its frame");
            [0, 1, 2, 3].map(|i| gx_core::legal::nth(cx, f, first.kind, i).expect("an entry"))
        });
        assert_eq!((first.count, &listed[..]), (4, &upto(3)[..]), "the kind with the lower id is first");
        let i = picks[0] as u16;
        let Outcome::Decision(second) = w.apply_armed(&first, i) else {
            panic!("the second kind is asked for");
        };
        assert_eq!(w.offered(&second), upto(u32::from(ANY_MOST)));
        let i = w.find(&second, code(class::CHOOSE, picks[1])).expect("offered");
        let Outcome::Decision(after) = w.apply_armed(&second, i) else {
            panic!("the game goes on");
        };
        assert_eq!(after.kind, DecisionKind::Priority, "no third question");
        assert_eq!((have(&w, from), have(&w, to)), (left, there));
        if picks[0] == 2 {
            let mut keeps = [Event::ZERO; 16];
            gx_state::event::rollback::<J, _, St>(&mut w.g, &mut w.d, &mut NoLog, mark, &mut keeps, &[])
                .expect("rollback");
            assert_eq!((have(&w, from), have(&w, to)), ([3, 300], [0, 0]));
        }
    }
}

/// CR 608.2d: an option that can't be done is not listed and not taken; the others keep their
/// numbers. With one left nothing is asked and it is the answer; with none the answer is 0.
#[test]
fn an_option_that_cannot_be_done_is_not_offered() {
    let routine = |barred: u32| {
        format!(
            "ADD r1, ctx.controller, #{}\nLOAD r0, #7\nCHOOSE_VALUE r0, #{}, r1\n\
             GAIN_LIFE ctx.controller, r0\nRET",
            barred << gx_prog::op::OPTION_BARRED,
            BASE + 3
        )
    };
    let mut w = World::start(Book::new(&routine(0b010), &[]), 31, NoLog);
    let spell = w.create_in_hand(CARD_SPELL, 0);
    let ch = w.cast_and_resolve(spell, &mut Vec::new());
    assert_eq!((ch.kind, ch.seat, ch.count), (DecisionKind::Choose, 0, 2));
    let all = [code(class::CHOOSE, 0), code(class::CHOOSE, 2)];
    assert_eq!(w.offered(&ch), all);
    let refused = w.with(|cx| {
        let f = cx.frame(ch.frame).expect("its frame");
        gx_core::control::choose::resume(cx, f, ch, code(class::CHOOSE, 1))
    });
    assert_eq!(refused, Err(gx_core::control::StepError::OutOfRange));
    let two = w.find(&ch, code(class::CHOOSE, 2)).expect("offered");
    let Outcome::Decision(done) = w.apply_armed(&ch, two) else {
        panic!("priority after the resolution");
    };
    assert_eq!(done.kind, DecisionKind::Priority);
    assert_eq!(w.g.seats[0].life, 42);

    for (barred, life) in [(0b011, 42), (0b101, 41), (0b111, 40)] {
        let mut w = World::start(Book::new(&routine(barred), &[]), 31, NoLog);
        let spell = w.create_in_hand(CARD_SPELL, 0);
        let next = w.cast_and_resolve(spell, &mut Vec::new());
        assert_eq!(next.kind, DecisionKind::Priority, "{barred:#b}: not asked");
        assert_eq!(w.g.seats[0].life, life, "{barred:#b}");
    }
}

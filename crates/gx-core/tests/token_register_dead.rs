//! `CREATE_TOKEN` destination register liveness (issue #435 item 2; CR 111.1,
//! 111.5, 400.7, 608.2b, 614.1a, 616.1): a creation that makes no token
//! (replaced away, dropped without suspending, or refused as an instant or
//! sorcery) leaves its destination register dead so a following op that reads
//! it skips rather than acting on an earlier object or seat 0. Every engine
//! call uses the `Full` journal with `FullRing`, is armed, and allocates
//! nothing.

gx_alloc::install!();

use gx_compile::layout::types::INSTANT;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::arg_of;
use gx_core::replace::DECLINE;
use gx_log::log::FullRing;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const ROUTINE: u16 = 7;
const NON_PERM_CARD: u16 = 9;

/// Every card is the same spell: `{R}{1}` plus an additional `{1}`.
struct Book {
    ops: [Op; 16],
    n: usize,
    consts: [u32; 1],
    regs: u8,
}

impl Book {
    fn new(text: &str, regs: u8) -> Self {
        let mut ops = [Op::ZERO; 16];
        let n = assemble(text, &mut ops).unwrap() + 1;
        Self {
            ops,
            n,
            consts: [0],
            regs,
        }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 1],
            additional: [0, 0, 0, 0, 0, 0, 0, 1],
            targets: &[],
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &self.consts,
            regs: self.regs,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == NON_PERM_CARD {
            return Face {
                types: INSTANT,
                ..Face::default()
            };
        }
        Face {
            power: 1,
            toughness: 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, _: u16, _: u8) -> Option<Spell<'_>> {
        Some(self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell())
    }
}

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: FullRing,
    book: Book,
}

impl World {
    fn new(book: Book) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: FullRing::new(),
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
        apply::<J, FullRing, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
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
    fn stack_len(&self) -> usize {
        let z = &self.g.zones[zone::stack(4) as usize];
        z.len as usize
    }
    fn life_totals(&self) -> [i32; 4] {
        [
            self.g.seats[0].life,
            self.g.seats[1].life,
            self.g.seats[2].life,
            self.g.seats[3].life,
        ]
    }
    /// Passes (entry 0) until a priority decision that lists a cast.
    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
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
        panic!("no cast offered");
    }
    /// The lowest free slot: where the next creation goes (CR 111.1).
    fn first_free(&self) -> u32 {
        (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("a free slot") as u32
    }
    /// Battlefield tokens: (count, tapped count, lowest tapped slot).
    fn tokens(&self) -> (u32, u32, u16) {
        let (mut n, mut tapped, mut low) = (0, 0, u16::MAX);
        for &s in self.g.zone_slots(zone::battlefield(4)) {
            let st = self.g.slots[s as usize].status;
            if st & status::TOKEN != 0 {
                n += 1;
                if st & status::TAPPED != 0 {
                    tapped += 1;
                    low = low.min(s);
                }
            }
        }
        (n, tapped, low)
    }
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// Puts a card with id `card` onto the battlefield in slot `slot`, under `seat`.
fn put_card(w: &mut World, slot: u32, card: u16, seat: u8) -> ObjRef {
    let o = w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(b, slot, to, Cause::Create)
            .with_b(u32::from(card) | u32::from(seat) << 24);
        cx.emit_with(&ev, &[]).unwrap()
    });
    w.g.slots[o.slot as usize].set_controller(seat);
    o
}

/// Answers each `Choose` decision in order from `picks` (`DECLINE` selects the
/// decline entry; any other value selects that legal entry index), and every
/// other decision with 0, until the stack is empty and priority is posed.
fn resolve_with_picks(w: &mut World, p: Decision, picks: &[u16]) -> u32 {
    let (mut d, mut choices) = (p, 0u32);
    for _ in 0..64 {
        let i = if d.kind == DecisionKind::Choose {
            let want = picks[choices as usize];
            choices += 1;
            if want == DECLINE {
                (0..d.count)
                    .find(|&idx| arg_of(w.x.legal[usize::from(idx)]) & u32::from(DECLINE) != 0)
                    .expect("decline entry offered")
            } else {
                assert_eq!(
                    arg_of(w.x.legal[usize::from(want)]) & u32::from(DECLINE),
                    0,
                    "apply entry is not decline"
                );
                want
            }
        } else {
            0
        };
        d = decision(w.apply(&d, i));
        if d.kind == DecisionKind::Priority && w.stack_len() == 0 {
            return choices;
        }
    }
    panic!("the resolution never ended");
}

/// Casts the book's spell with `stub_card` on the battlefield under the caster
/// (when `Some`), and resolves it answering choices with `picks`.
fn run_with_picks(
    w: &mut World,
    stub_card: Option<u16>,
    picks: &[u16],
    prep: impl FnOnce(&mut World, u8),
) -> u32 {
    let d = w.until_cast();
    let caster = d.seat;
    if let Some(card) = stub_card {
        put_card(w, 300, card, caster);
    }
    prep(w, caster);
    let p = decision(w.apply(&d, 1));
    resolve_with_picks(w, p, picks)
}

const TWO_CREATES_TAP: &str =
    "CREATE_TOKEN r0, #8, ctx.controller\nCREATE_TOKEN r0, #8, ctx.controller\nTAP r0\nRET";

/// CR 111.1, 608.2b, 614.1a, 616.1: declining the first replacement makes
/// token 1 in `r0`; accepting the exile on the second creation leaves `r0`
/// dead so `TAP r0` skips instead of tapping token 1.
#[test]
fn a_second_creation_replaced_away_leaves_the_register_dead() {
    let mut w = World::new(Book::new(TWO_CREATES_TAP, 1));
    let armed = gx_alloc::check::arm();
    let choices = run_with_picks(
        &mut w,
        Some(stub::MAY_EXILE_ENTERING),
        &[DECLINE, 0],
        |_, _| {},
    );
    assert_eq!(choices, 2, "both creations waited on a choice");
    let (n, tapped, _) = w.tokens();
    assert_eq!(n, 1, "only the first token exists");
    assert_eq!(
        tapped, 0,
        "TAP r0 skipped because the second creation left r0 dead"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 111.1, 608.2b, 614.1a, 616.1: when a lone creation into a never-written
/// register (which starts as 0 and live) is replaced away, the register is
/// dead so `GAIN_LIFE r0, #3` skips instead of treating 0 as seat 0.
#[test]
fn a_lone_creation_replaced_away_leaves_a_never_written_register_dead() {
    let mut w = World::new(Book::new(
        "CREATE_TOKEN r0, #8, ctx.controller\nGAIN_LIFE r0, #3\nRET",
        1,
    ));
    let armed = gx_alloc::check::arm();
    let mut life_before = [0; 4];
    let choices = run_with_picks(&mut w, Some(stub::MAY_EXILE_ENTERING), &[0], |w, _| {
        life_before = w.life_totals();
    });
    assert_eq!(choices, 1, "the creation waited on one choice");
    assert_eq!(w.tokens(), (0, 0, u16::MAX), "no token created");
    assert_eq!(
        w.life_totals(),
        life_before,
        "no seat's life changed because r0 is dead"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 111.1, 400.7, 614.1a, 616.1: guard — declining both replacements creates
/// both tokens and the second fills `r0`, so `TAP r0` taps the second token.
#[test]
fn a_creation_that_is_made_still_fills_its_register() {
    let mut w = World::new(Book::new(TWO_CREATES_TAP, 1));
    let armed = gx_alloc::check::arm();
    let mut first = 0;
    let choices = run_with_picks(
        &mut w,
        Some(stub::MAY_EXILE_ENTERING),
        &[DECLINE, DECLINE],
        |w, _| first = w.first_free(),
    );
    assert_eq!(choices, 2, "both creations waited on a choice");
    let (n, tapped, low) = w.tokens();
    assert_eq!((n, tapped), (2, 1), "two tokens, one tapped");
    assert_eq!(
        u32::from(low),
        first + 1,
        "the second token filled r0 and was tapped"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 111.5, 608.2b: a creation dropped without suspending (`CANT_ENTER`)
/// leaves a never-written register dead so `GAIN_LIFE r0, #3` skips.
#[test]
fn a_creation_dropped_without_suspension_leaves_the_register_dead() {
    let mut w = World::new(Book::new(
        "CREATE_TOKEN r0, #8, ctx.controller\nGAIN_LIFE r0, #3\nRET",
        1,
    ));
    let armed = gx_alloc::check::arm();
    let mut life_before = [0; 4];
    let choices = run_with_picks(&mut w, Some(stub::CANT_ENTER), &[], |w, _| {
        life_before = w.life_totals();
    });
    assert_eq!(choices, 0, "CANT_ENTER drops without suspending");
    assert_eq!(w.tokens(), (0, 0, u16::MAX), "no token created");
    assert_eq!(
        w.life_totals(),
        life_before,
        "no seat's life changed because r0 is dead"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 111.5, 304.4, 608.2b: a creation refused early because its face is an
/// instant leaves the destination register dead so `TAP r0` skips instead of
/// tapping the earlier token.
#[test]
fn a_spell_type_token_creation_leaves_the_register_dead() {
    let mut w = World::new(Book::new(
        "CREATE_TOKEN r0, #8, ctx.controller\nCREATE_TOKEN r0, #9, ctx.controller\nTAP r0\nRET",
        1,
    ));
    let armed = gx_alloc::check::arm();
    let choices = run_with_picks(&mut w, None, &[], |_, _| {});
    assert_eq!(choices, 0, "no replacement choice");
    let (n, tapped, _) = w.tokens();
    assert_eq!(n, 1, "only the first token exists");
    assert_eq!(
        tapped, 0,
        "TAP r0 skipped because the refused creation left r0 dead"
    );
    assert_eq!(armed.disarm(), 0);
}

/// Takes object `o` out of the game (CR 111.7): its slot is free again,
/// at a later incarnation.
fn cease(w: &mut World, o: ObjRef) {
    w.with(|cx| {
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::NONE, Pos::Top);
        let ev = Event::zone_move(b, o.to_u32(), to, Cause::Cease);
        cx.emit_with(&ev, &[]).unwrap();
    });
}

/// Passes priority from `p` until the first `Choose` decision is posed.
fn until_choose(w: &mut World, p: Decision) -> Decision {
    let mut d = p;
    for _ in 0..64 {
        if d.kind == DecisionKind::Choose {
            return d;
        }
        d = decision(w.apply(&d, 0));
    }
    panic!("no choice posed");
}

const BATCH_TWO_THEN_ONE_TAP: &str = "BATCH_OPEN\nCREATE_TOKEN r0, #8, ctx.controller\nCREATE_TOKEN r1, #8, ctx.controller\nBATCH_CLOSE\nCREATE_TOKEN r2, #8, ctx.controller\nTAP r1\nRET";

/// CR 111.1, 400.7, 608.2b, 614.1a, 616.1 (issue #435 item 1): inside an open
/// batch, `r1` gets the predicted ObjRef before flush. When a replacement drops
/// the second creation at `BATCH_CLOSE`, `r1` must become dead so a subsequent
/// creation reusing that slot (`r2`) is not tapped by `TAP r1`.
#[test]
fn a_creation_dropped_in_a_batch_leaves_its_register_dead() {
    let mut w = World::new(Book::new(BATCH_TWO_THEN_ONE_TAP, 3));
    let armed = gx_alloc::check::arm();
    let choices = run_with_picks(
        &mut w,
        Some(stub::MAY_EXILE_ENTERING),
        &[DECLINE, 0, DECLINE],
        |_, _| {},
    );
    assert_eq!(choices, 3, "two choices in the batch plus one for r2");
    let (n, tapped, _) = w.tokens();
    assert_eq!(n, 2, "r0 and r2 created tokens; r1 was exiled");
    assert_eq!(
        tapped, 0,
        "TAP r1 skipped because the dropped batch creation left r1 dead"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 111.1, 400.7, 608.2b, 616.1, 800.4a (issue #435 item 1): when the second
/// token's controller concedes during the `BATCH_CLOSE` wait and the rebuild
/// drops that creation row, `r1` must become dead so `TAP r1` does not tap the
/// token `r2` later creates in the same slot.
#[test]
fn a_creation_dropped_by_a_concession_in_a_batch_leaves_its_register_dead() {
    let mut w = World::new(Book::new(
        "LOAD r7, k0\nBATCH_OPEN\nCREATE_TOKEN r0, #8, ctx.controller\nCREATE_TOKEN r1, #8, r7\nBATCH_CLOSE\nCREATE_TOKEN r2, #8, ctx.controller\nTAP r1\nRET",
        8,
    ));
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let caster = d.seat;
    // Choose a non-zero victim so seat 0's slots (0, 1) stay below the victim's
    // freed deck slots: r0 takes slot 0, r1 predicts slot 1, and after the
    // victim concedes, r2 reuses slot 1.
    let victim: u8 = if caster == 1 { 2 } else { 1 };
    for slot in [0u16, 1] {
        let inc = w.g.slots[usize::from(slot)].incarnation;
        cease(
            &mut w,
            ObjRef {
                slot,
                incarnation: inc,
            },
        );
    }
    w.book.consts[0] = u32::from(victim);
    put_card(&mut w, 300, stub::MAY_ENTER, caster);
    let p = decision(w.apply(&d, 1));
    let _ch = until_choose(&mut w, p);
    assert_eq!(
        w.with(|cx| game::leave(cx, 1 << victim)),
        Ok(true),
        "victim seat leaves during the BATCH_CLOSE wait"
    );
    let next = decision(w.step());
    let choices = resolve_with_picks(&mut w, next, &[DECLINE, DECLINE]);
    assert_eq!(choices, 2, "one choice for r0 after rebuild and one for r2");
    let (n, tapped, _) = w.tokens();
    assert_eq!(n, 2, "r0 and r2 created tokens; r1 was dropped on leave");
    assert_eq!(
        tapped, 0,
        "TAP r1 skipped because the conceded batch creation left r1 dead"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 111.1, 400.7, 614.1a, 616.1 (issue #435 item 1 guard): declining every
/// choice creates all three tokens and keeps `r1` live, so `TAP r1` taps the
/// second token.
#[test]
fn a_batch_whose_creations_all_happen_fills_every_register() {
    let mut w = World::new(Book::new(BATCH_TWO_THEN_ONE_TAP, 3));
    let armed = gx_alloc::check::arm();
    let mut first = 0;
    let choices = run_with_picks(
        &mut w,
        Some(stub::MAY_EXILE_ENTERING),
        &[DECLINE, DECLINE, DECLINE],
        |w, _| first = w.first_free(),
    );
    assert_eq!(choices, 3, "two choices in the batch plus one for r2");
    let (n, tapped, low) = w.tokens();
    assert_eq!((n, tapped), (3, 1), "three tokens, one tapped");
    assert_eq!(
        u32::from(low),
        first + 1,
        "r1 stayed live and TAP r1 tapped the second token"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 111.1, 400.7, 608.2b, 614.1a (issue #435 item 1): synchronous settle
/// path — when `CANT_ENTER` drops a batched creation without suspending,
/// `BATCH_CLOSE` kills its register immediately so removing `CANT_ENTER` and
/// creating another token in the same slot does not let `TAP r0` tap it.
#[test]
fn a_creation_dropped_without_suspension_in_a_batch_leaves_its_register_dead() {
    let mut w = World::new(Book::new(
        "LOAD r3, k0\nBATCH_OPEN\nCREATE_TOKEN r0, #8, ctx.controller\nBATCH_CLOSE\nEXILE r3\nCREATE_TOKEN r1, #8, ctx.controller\nTAP r0\nRET",
        4,
    ));
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let caster = d.seat;
    let blocker = put_card(&mut w, 300, stub::CANT_ENTER, caster);
    w.book.consts[0] = blocker.to_u32();
    let p = decision(w.apply(&d, 1));
    let choices = resolve_with_picks(&mut w, p, &[]);
    assert_eq!(choices, 0, "CANT_ENTER drops without suspending");
    let (n, tapped, _) = w.tokens();
    assert_eq!(n, 1, "only r1 created a token after CANT_ENTER was exiled");
    assert_eq!(
        tapped, 0,
        "TAP r0 skipped because BATCH_CLOSE settled r0 dead synchronously"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 608.2b (issue #481 item 2): `CREATE_TOKEN_COPY` whose source has
/// departed makes no token and kills its destination register so `TAP r0`
/// skips instead of tapping the earlier token.
#[test]
fn a_copy_of_a_departed_source_makes_nothing_and_kills_its_register() {
    let mut w = World::new(Book::new(
        "CREATE_TOKEN r0, #8, ctx.controller\nLOAD r1, k0\nCREATE_TOKEN_COPY r0, r1, ctx.controller\nTAP r0\nRET",
        2,
    ));
    let armed = gx_alloc::check::arm();
    let choices = run_with_picks(&mut w, None, &[], |w, caster| {
        let src = put_card(w, 300, 8, caster);
        cease(w, src);
        w.book.consts[0] = src.to_u32();
    });
    assert_eq!(choices, 0, "no replacement choice");
    let (n, tapped, _) = w.tokens();
    assert_eq!(n, 1, "only the first token exists");
    assert_eq!(
        tapped, 0,
        "TAP r0 skipped because CREATE_TOKEN_COPY of a departed source left r0 dead"
    );
    assert_eq!(armed.disarm(), 0);
}

/// CR 608.2b (issue #481 item 2): `CREATE_TOKEN` with a dead operand skips
/// creation and kills its destination register so `TAP r0` skips instead of
/// tapping the earlier token.
#[test]
fn a_creation_with_a_dead_operand_kills_its_register() {
    let mut w = World::new(Book::new(
        "CREATE_TOKEN r0, #8, ctx.controller\nCREATE_TOKEN r1, #9, ctx.controller\nCREATE_TOKEN r0, #8, r1\nTAP r0\nRET",
        2,
    ));
    let armed = gx_alloc::check::arm();
    let choices = run_with_picks(&mut w, None, &[], |_, _| {});
    assert_eq!(choices, 0, "no replacement choice");
    let (n, tapped, _) = w.tokens();
    assert_eq!(n, 1, "only the first token exists");
    assert_eq!(
        tapped, 0,
        "TAP r0 skipped because CREATE_TOKEN with a dead operand left r0 dead"
    );
    assert_eq!(armed.disarm(), 0);
}

/// Issue #481 item 1 guard: a view-pool capacity stall surfaced through
/// `ExecError::Act(ActError::Trigger(TrigError::Derive(_)))` is counted as a
/// stall by `control::exec_error`.
#[test]
fn a_stall_in_an_exec_view_pull_is_counted() {
    use gx_core::act::ActError;
    use gx_core::control::{exec_error, is_stall};
    use gx_core::exec::ExecError;
    use gx_core::trigger::TrigError;
    use gx_view::derive::{DeriveError, ViewId};

    let err = ExecError::Act {
        pc: 3,
        err: ActError::Trigger(TrigError::Derive(DeriveError::Capacity(ViewId::Chars))),
    };
    assert!(is_stall(&exec_error(err, 3)));
}

//! Five nested guards under a search's `Undo` mark (03 "Undo marks",
//! "Savepoints"; CR 734.1, 601.2g, 605.3a, 616.1; D6): the search's mark, a
//! `Cast` mark, a replacement choice's answer, a mana ability's `Activate`
//! mark and its batch's guard are all open at once. Only a cast and an
//! activation take a mark level; the answer and the batch are savepoints
//! under the newest open mark, so the buffer's four levels (`MAX_MARKS`) are
//! never exhausted: this used to stall with `Capacity::Marks`
//! (REVIEW-main-c078104 F27 (d)). Rolling the search's mark back then
//! restores the store byte for byte. Every run armed: zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, Topic, apply, step};
use gx_core::legal::{class, class_of};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Spell, Timing, mana_bit};
use gx_state::event::{EmitStore, Event, EventKind, mana, open_mark, rollback};
use gx_state::journal::{MAX_MARKS, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::repl_index::stub;

type St = n4::Store;
type Dv = n4::Derived;
type J = Undo;

const SPELL: u16 = 7;
const CHARM: u16 = 2;
const CHARM_ROUTINE: u16 = 40;
const RED: u32 = mana::word(mana::key(0, 3, mana::GENERIC), 1);
const KR: [u32; 1] = [RED];

/// Every library card is a `{R}` spell; "Ember Charm" is `{T}`: add `{R}`
/// and gain 1 life, a mana ability (605.1a) whose gain meets two "gain that
/// much plus 1" replacements (a choice of order, 616.1).
struct Book {
    spell: [Op; 2],
    charm: [Op; 4],
}

impl Book {
    fn new() -> Self {
        let mut spell = [Op::ZERO; 2];
        assemble("RET", &mut spell).unwrap();
        let mut charm = [Op::ZERO; 4];
        assemble(
            "ADD_MANA ctx.controller, k0\nGAIN_LIFE ctx.controller, #1\nRET",
            &mut charm,
        )
        .unwrap();
        Self { spell, charm }
    }
    fn spell(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 0, 1, 0, 0, 0, 0],
            timing: Timing::Instant,
            ops: &self.spell,
            regs: 1,
            routine: SPELL,
            ..Spell::EMPTY
        }
    }
    fn charm(&self) -> Ability<'_> {
        Ability {
            cost: [0; 8],
            tap: true,
            mana: mana_bit(false, true, false, false),
            effect: Spell {
                ops: &self.charm,
                consts: &KR,
                routine: CHARM_ROUTINE,
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: 0,
        }
    }
}

impl Program for Book {
    fn face(&self, _: u16, _: u8) -> Face {
        Face::default()
    }
    fn subtype_types(&self, _: u16) -> u16 {
        0
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == 1).then(|| self.spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == SPELL).then(|| self.spell())
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        (card == CHARM && i == 0).then(|| self.charm())
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        (r == CHARM_ROUTINE).then(|| self.charm())
    }
}

const DECK: [u16; 20] = [1; 20];

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl World {
    fn new() -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, &w.book, &mut *w.x);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut w.g, &mut w.d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        w
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn code(&mut self, d: &Decision, i: u16) -> u32 {
        let posing = d.frame;
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let f = cx.frame(posing).unwrap();
        gx_core::legal::nth(&mut cx, f, d.kind, u32::from(i)).unwrap()
    }
    fn place(&mut self, slot: u32, card: u16, seat: u8) {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut self.g, &mut self.d, &mut log, &mut env);
        let b = cx.batch().unwrap();
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(card));
        let o: ObjRef = cx.emit_with(&ev, &[]).unwrap();
        cx.g.regions().slots[o.slot as usize].set_controller(seat);
    }
    fn marks(&mut self) -> usize {
        EmitStore::regions(&mut *self.g).mb.open_marks()
    }
}

/// Two outer marks, a cast, a mana ability whose gain meets an ordering
/// choice (five guards, the four mark levels all taken at the peak): nothing stalls, at no point do
/// more than four marks stand open, the spell is cast and paid with the
/// ability's mana, the life gain applied both replacements (1 + 1 + 1), and
/// the search's rollback restores the store byte for byte.
#[test]
fn five_nested_guards_never_exhaust_the_mark_levels() {
    let mut w = World::new();
    // Every seat controls a charm and two "gain that much plus 1" entries
    // before the first decision is posed.
    for seat in 0..4u8 {
        let k = 300 + 3 * u32::from(seat);
        w.place(k, CHARM, seat);
        w.place(k + 1, stub::GAIN_PLUS_ONE, seat);
        w.place(k + 2, stub::GAIN_PLUS_ONE, seat);
    }
    let mut d = decision(w.step());
    for _ in 0..2000 {
        if d.kind == DecisionKind::Priority && d.count > 1 {
            break;
        }
        d = decision(w.apply(&d, 0));
    }
    let seat = d.seat;
    assert_eq!(d.kind, DecisionKind::Priority);
    let mut cast = None;
    for i in 0..d.count {
        if class_of(w.code(&d, i)) == class::CAST {
            cast = Some(i);
        }
    }
    let cast = cast.expect("castable through the charm (601.2g)");
    let snap = w.g.clone();
    let life = w.g.seats[seat as usize].life;
    let armed = gx_alloc::check::arm();
    // The search's mark and one more outer mark: a cast and an activation
    // take the other two of the four levels, so any guard that took a level
    // of its own (the answer, the batch) would stall.
    let h = open_mark::<J, (), St>(&mut w.g, &()).unwrap();
    let _outer = open_mark::<J, (), St>(&mut w.g, &()).unwrap();
    assert_eq!(w.marks(), MAX_MARKS - 2);
    let mut deepest = 0;
    let mut o = w.apply(&d, cast);
    let mut ordering = 0;
    let mut windows = 0;
    for _ in 0..16 {
        let d = decision(o);
        deepest = deepest.max(w.marks());
        assert!(w.marks() <= MAX_MARKS);
        if d.kind == DecisionKind::Priority {
            break;
        }
        match d.topic {
            Topic::Replacement => ordering += 1,
            _ => windows += 1,
        }
        o = w.apply(&d, 0);
    }
    assert_eq!(armed.disarm(), 0, "the cast allocated");
    assert_eq!((windows, ordering), (1, 1), "one mana window, one ordering");
    assert!(
        deepest > MAX_MARKS - 2,
        "the cast's mark was open at a decision"
    );
    assert_eq!(
        w.marks(),
        MAX_MARKS - 2,
        "only the outer marks are left open"
    );
    assert_eq!(w.g.seats[seat as usize].life, life + 3, "1, plus 1, plus 1");
    assert_eq!(w.g.history[seat as usize][3], 1, "cast committed");
    let _ = EventKind::AddMana;
    let armed = gx_alloc::check::arm();
    let mut keeps = [Event::ZERO; 4];
    rollback::<J, (), St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*w.g == *snap, "store differs after rollback");
}

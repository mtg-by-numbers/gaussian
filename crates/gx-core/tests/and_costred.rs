//! Runtime execution of conjunctive conditional cost reductions
//! (`Casting::If(Cond::All(..), ReduceSelf)` via `flag::AND_NEXT`, CR 601.2f, 118.7).

gx_alloc::install!();

use gx_compile::casting::{self, Rows as CastRows};
use gx_compile::filter::Subtypes;
use gx_compile::layout::types::{CREATURE, SORCERY};
use gx_core::control::{Ctx, Env, Outcome, StoreRng, apply, cast, step, turn};
use gx_core::legal::{self, Sink, class, code};
use gx_ir::casting::Casting as IrCasting;
use gx_ir::filter::{CardType, Filter as F, ObjSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value};
use gx_prog::casting::Casting;
use gx_prog::filter::Subtypes as ProgSubtypes;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::Undo;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};

const STUB_HUMAN: u16 = 2;
const STUB_BEAST: u16 = 3;
const STUB_SYNTH: u16 = 4;

struct Book([Op; 2], [Casting; 2], u16, u16);

impl Book {
    fn new() -> Self {
        let mut ret = [Op::ZERO; 2];
        gx_prog::op::assemble("RET", &mut ret).unwrap();
        let st = Subtypes::default();
        let bf = |sub| {
            let filter = F::AllOf(vec![
                F::Controller(Relation::You),
                F::Type(CardType::Creature),
                sub,
            ]);
            let set = ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            };
            Cond::Compare(Value::Count(Box::new(set)), Cmp::Ge, Value::Fixed(1))
        };
        let h = F::Subtype("Human".into());
        let c = Cond::All(vec![bf(h.clone()), bf(F::Not(Box::new(h)))]);
        let red = IrCasting::If(
            Box::new(c),
            Box::new(IrCasting::ReduceSelf(vec![(None, 2)])),
        );
        let mut rows = CastRows::default();
        casting::row(&red, &st, &mut rows).unwrap();
        let (hid, bid) = (st.id("Human").unwrap(), st.id("Beast").unwrap());
        Self(ret, [rows.records[0], rows.records[1]], hid, bid)
    }
}

impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        Face {
            types: if c == STUB_SYNTH { SORCERY } else { CREATURE },
            power: 2,
            toughness: 2,
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn subtypes(&self, c: u16, _: u8) -> ProgSubtypes {
        match c {
            STUB_HUMAN => [self.2, 0, 0, 0],
            STUB_BEAST => [self.3, 0, 0, 0],
            _ => [0; 4],
        }
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        (c == STUB_SYNTH).then_some(Spell {
            cost: [0, 1, 0, 0, 0, 0, 0, 2],
            timing: Timing::Sorcery,
            ops: &self.0,
            regs: 1,
            routine: 104,
            ..Spell::EMPTY
        })
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == 104).then(|| self.spell(STUB_SYNTH, 0).unwrap())
    }
    fn has_casting(&self) -> bool {
        true
    }
    fn casting(&self, c: u16, _: u8) -> &[Casting] {
        if c == STUB_SYNTH { &self.1 } else { &[] }
    }
}

fn check(book: &Book, cards: &[u16], generic: u8, do_cast: bool) -> bool {
    let mut g = Box::new(St::EMPTY);
    let (mut d, mut x) = (Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
    g.set_rng(&Xoshiro256::from_seed(11));
    (g.turn_plan.cursor, g.turn_plan.turn_no) = (gx_core::control::step::id::MAIN1, 1);
    g.header.seat_fields[0] = 4;
    g.seats.iter_mut().for_each(|s| s.life = 20);
    let (mut src, mut log, mut next) = (StoreRng, (), 100u32);
    let mut env = Env::new(&mut src, book, &mut *x);
    let hand = {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let mut put = |c: u16, z: u8| -> usize {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, next, pack_dest(z, Pos::Bottom), Cause::Create)
                .with_b(u32::from(c));
            next += 1;
            let s = usize::from(cx.emit_with(&ev, &[]).unwrap().slot);
            cx.g.slots[s].set_controller(0);
            s
        };
        for &c in cards {
            put(c, zone::battlefield(4));
        }
        let h = put(STUB_SYNTH, zone::hand(0));
        for &(col, n) in &[(1u8, 1u8), (5, generic)] {
            if n > 0 {
                let (b, w) = (
                    cx.batch().unwrap(),
                    mana::word(mana::key(0, col, mana::GENERIC), n),
                );
                cx.emit_with(&Event::new(K::AddMana, b).with_seat(0).with_c(w), &[])
                    .unwrap();
            }
        }
        turn::enter(&mut cx, gx_core::control::step::id::MAIN1).unwrap();
        h
    };
    let Ok(Outcome::Decision(dec)) =
        step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env)
    else {
        panic!("expected priority decision");
    };
    let mut buf = [0u32; 32];
    let want = code(class::CAST, cast::operand(hand as u16, 0, 0));
    let n = {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let (f, mut sink) = (cx.frame(dec.frame).unwrap(), Sink::all(&mut buf));
        legal::enumerate(&mut cx, f, dec.kind, &mut sink);
        sink.count() as usize
    };
    let idx = buf[..n.min(32)].iter().position(|&c| c == want);
    if do_cast {
        let i = idx.expect("listed") as u16;
        let out = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, i);
        assert!(matches!(out, Ok(Outcome::Decision(_))) && g.slots[hand].zone == zone::stack(4));
        assert!((0..mana::CELLS).all(|k| mana::count(mana::cell(&g.seats[0].mana_pool, k)) == 0));
    }
    idx.is_some()
}

/// CR 601.2f, 118.7: `{2}{U}` spell costing `{2}` less with Human + non-Human.
#[test]
fn conjunctive_reduction_applies_only_when_both_creatures_controlled() {
    let book = Book::new();
    for (cards, generic, do_cast, want) in [
        (&[][..], 0, false, false),
        (&[STUB_HUMAN][..], 0, false, false),
        (&[STUB_BEAST][..], 0, false, false),
        (&[STUB_HUMAN, STUB_BEAST][..], 0, true, true),
        (&[][..], 2, false, true),
        (&[STUB_HUMAN][..], 2, false, true),
        (&[STUB_BEAST][..], 2, false, true),
    ] {
        assert_eq!(check(&book, cards, generic, do_cast), want);
    }
}

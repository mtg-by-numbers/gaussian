//! What a priority list offers when no object slot is free (CR 117.3b, 602.2a; #6931, 05
//! "Dead ends"): an activated ability needs a slot for its object on the stack, so it is left
//! out; a mana ability needs none and stays, and so does passing. Invented cards.

gx_alloc::install!();

use gx_core::control::game::{self, Options};
use gx_core::control::{Ctx, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, class_of};
use gx_prog::op::{assemble, d02_ir_program_filters::Op};
use gx_prog::spell::{Ability, mana_bit};
use gx_state::event::{Event, mana};
use gx_state::mutant::limit::{self, Limit};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_state::{journal::Undo, rng::Xoshiro256, scratch::n4::Scratch, store::n4};
use gx_view::ce::part::{Face, Program, features::Features};

const FILLER: u16 = 1;
const WELL: u16 = 2; // "{T}: Add {R}", "{0}: nothing"

const RED: [u32; 1] = [mana::word(mana::key(0, 3, mana::GENERIC), 1)];

struct Book {
    add: [Op; 2],
    done: [Op; 1],
}
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        Face {
            types: gx_compile::layout::types::ARTIFACT,
            name: u32::from(c),
            ..Face::default()
        }
    }
    fn ability(&self, card: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        let mut a = Ability::default();
        match (card, i) {
            (WELL, 0) => {
                (a.tap, a.mana) = (true, mana_bit(false, true, false, false));
                (a.effect.ops, a.effect.consts) = (&self.add, &RED);
            }
            (WELL, 1) => a.effect.ops = &self.done,
            _ => return None,
        }
        (a.effect.routine, a.effect.regs) = (100 + u16::from(i), 2);
        Some(a)
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        self.ability(WELL, 0, r.checked_sub(100)? as u8)
    }
    fn features(&self) -> Features {
        Features::NONE
    }
}

type St = n4::Store;

/// How many of each class seat 0's first main-phase list has with `free` object slots left:
/// `(passes, mana abilities, activations)`, what answering each activation gives, and
/// whether the listing counted the limit.
fn listed(free: usize) -> ([usize; 3], Vec<Result<(), String>>, bool) {
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(n4::Derived::ZERO));
    let (mut x, mut add, mut done) = (Box::new(Scratch::ZERO), [Op::ZERO; 2], [Op::ZERO; 1]);
    assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
    assemble("RET", &mut done).unwrap();
    let (book, decks) = (Book { add, done }, [&[FILLER; 20][..]; 4]);
    g.set_rng(&Xoshiro256::from_seed(7));
    let (mut src, mut log) = (StoreRng, ());
    let mut env = Env::new(&mut src, &book, &mut *x);
    {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let setup = game::Setup { decks: &decks, life: 20, format: 0 };
        game::start_with(&mut cx, &setup, Options::default()).unwrap();
        let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
        // One well, then fillers until `free` slots are left.
        for k in 0.. {
            let open = cx.g.free.iter().map(|w| w.count_ones() as usize).sum::<usize>();
            if k > 0 && open <= free {
                assert_eq!(open, free);
                break;
            }
            let card = if k == 0 { WELL } else { FILLER };
            let slot = gx_state::free_scan::first_set_from(&cx.g.free, 0, cx.g.slots.len()).unwrap();
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot as u32, bf, Cause::Create).with_b(u32::from(card));
            let sl = &mut cx.g.slots[cx.emit_with(&ev, &[]).unwrap().slot as usize];
            sl.set_controller(0);
            sl.status &= !(status::SICK | status::TAPPED);
        }
    }
    // The list is worked out when its decision is posed.
    limit::take();
    let mut o = step::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env).unwrap();
    let dec = loop {
        let Outcome::Decision(dec) = o else { panic!("{o:?}") };
        let main1 = g.turn_plan.active == 0 && g.turn_plan.cursor == gx_core::control::step::id::MAIN1;
        if dec.kind == DecisionKind::Priority && dec.seat == 0 && main1 {
            break dec;
        }
        o = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, 0).unwrap();
    };
    let codes: Vec<u32> = {
        let mut cx = Ctx::<Undo, (), St, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        let f = cx.frame(dec.frame).unwrap();
        let n = legal::fill(&mut cx, f, dec.kind);
        assert_eq!(n, u32::from(dec.count), "the list and the decision agree");
        (0..n).map(|i| legal::nth(&mut cx, f, dec.kind, i).unwrap()).collect()
    };
    let of = |c: u8| codes.iter().filter(|&&x| class_of(x) == c).count();
    let counts = [of(class::PASS), of(class::MANA), of(class::ACTIVATE)];
    let counted = limit::take()[Limit::ObjectSlot as usize] > 0;
    let mut answers = Vec::new();
    for (i, _) in codes.iter().enumerate().filter(|&(_, &c)| class_of(c) == class::ACTIVATE) {
        let (mut g, mut d) = (g.clone(), d.clone());
        let r = apply::<Undo, (), St, StoreRng>(&mut g, &mut d, &mut (), &mut env, dec.tag, i as u16);
        answers.push(r.map(|_| ()).map_err(|e| format!("{e:?}")));
    }
    (counts, answers, counted)
}

#[test]
fn a_full_store_lists_no_activation_and_still_passes() {
    // Control: one free slot holds the ability's object, and nothing is counted.
    assert_eq!(listed(1), ([1, 1, 1], vec![Ok(())], false), "one slot free");
    assert_eq!(listed(0), ([1, 1, 0], vec![], true), "no slot free");
}

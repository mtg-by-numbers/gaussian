//! "Copy that card three times. You may cast the copies" (CR 707.12, 707.12a): one pick list over the
//! copies, which stand in the zone of the card. An undo, a fork and a save in the middle of the choice
//! leave the same copies, a copy that is not cast ceases to exist, and the card stays where it is.

gx_alloc::install!();

use gx_blob::StoreCodec;
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind as DK, Env, Outcome, StoreRng, apply, cast, priority, step,
};
use gx_core::legal::{class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::{Event, emit, open_mark, rollback};
use gx_state::journal::{NoJournal as J, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program};

type St = n4::Store;
const FILL: u16 = 1;
const COPIER: u16 = 2;
const CARD: u16 = 3;
/// `CAST` for free (1), any number with none on the list (2, 8).
const TEXT: &str = "LOAD r1, k0\nSET_ADD s0, r1, #0\nCOPY_CARD s0, #3, ctx.controller\n\
    SET_OP s1, s1, #0\nCAST s0, #11, #65535\nRET";
/// The same of one copy of a card by its number alone (CR 702.192a).
const BY_NUMBER: &str = "LOAD r1, #3\nSET_OP s0, s0, #0\nCOPY_OF_CARD s0, r1, ctx.controller\n\
    SET_OP s1, s1, #0\nCAST s0, #11, #65535\nRET";

struct Cards {
    ops: Vec<Op>,
    ret: Vec<Op>,
    consts: [u32; 1],
}

impl Cards {
    fn new(copier: &str) -> Self {
        let text = |s: &str| {
            let mut ops = [Op::ZERO; 8];
            let n = assemble(s, &mut ops).expect("the text");
            ops[..n + 1].to_vec()
        };
        Self {
            ops: text(copier),
            ret: text("RET"),
            consts: [0],
        }
    }
    fn row(&self, card: u16) -> Option<Spell<'_>> {
        let ops = match card {
            COPIER => &self.ops,
            CARD => &self.ret,
            _ => return None,
        };
        Some(Spell {
            timing: Timing::Instant,
            ops,
            consts: &self.consts,
            regs: 0x28,
            routine: 100 + card,
            ..Spell::EMPTY
        })
    }
}

impl Program for Cards {
    fn face(&self, c: u16, _: u8) -> Face {
        Face {
            types: if c == FILL { 0 } else { 1 << 6 },
            name: u32::from(c),
            ..Default::default()
        }
    }
    fn spell(&self, c: u16, face: u8) -> Option<Spell<'_>> {
        self.row(c).filter(|_| face == 0)
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        self.row(r.checked_sub(100)?)
    }
}

struct Table {
    g: Box<St>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    prog: Cards,
    card: ObjRef,
}

impl Table {
    /// Four players; the card is in exile, and the copier, whose text is `copier`, has resolved up to
    /// its pick list.
    fn new(copier: &str) -> (Self, Decision) {
        let mut t = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            prog: Cards::new(copier),
            card: ObjRef::NONE,
        };
        t.g.set_rng(&Xoshiro256::from_seed(7));
        let setup = Setup {
            decks: &[&[FILL; 16][..]; 4],
            life: 40,
            format: 0,
        };
        t.with(|cx| game::start(cx, &setup).expect("start"));
        let mut out = t.drive(None);
        while let Outcome::Decision(dec) = out {
            let mine = dec.kind == DK::Priority && dec.seat == 0 && t.g.turn_plan.active == 0;
            if mine && t.g.turn_plan.cursor == gx_core::control::step::id::MAIN1 {
                break;
            }
            let act = match dec.kind {
                DK::Priority => code(class::PASS, 0),
                _ => t.x.legal[0],
            };
            out = t.pick(&dec, act);
        }
        // The card is another player's: its copies are still player 0's (CR 707.12).
        t.card = t.spawn(CARD, zone::exile(n4::N), 1);
        t.prog.consts = [t.card.to_u32()];
        let copier = t.spawn(COPIER, zone::hand(0), 0);
        t.with(|cx| priority::after_injected(cx).expect("priority"));
        let Outcome::Decision(dec) = t.drive(None) else {
            panic!("no priority")
        };
        let mut out = t.pick(&dec, code(class::CAST, cast::operand(copier.slot, 0, 0)));
        loop {
            match out {
                Outcome::Decision(d) if d.kind == DK::Priority => {
                    out = t.pick(&d, code(class::PASS, 0));
                }
                Outcome::Decision(d) if d.kind == DK::Choose => return (t, d),
                other => panic!("unexpected: {other:?}"),
            }
        }
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        f(&mut Ctx::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        ))
    }
    fn drive(&mut self, act: Option<(u32, u16)>) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.prog, &mut *self.x);
        let (g, d) = (&mut *self.g, &mut *self.d);
        match act {
            None => step::<J, (), St, StoreRng>(g, d, &mut (), &mut env),
            Some((tag, i)) => apply::<J, (), St, StoreRng>(g, d, &mut (), &mut env, tag, i),
        }
        .expect("a step")
    }
    fn offered(&self, dec: &Decision) -> Vec<u32> {
        self.x.legal[..dec.count as usize].to_vec()
    }
    fn place(&self, dec: &Decision, want: u32) -> u16 {
        let i = self.offered(dec).iter().position(|&c| c == want);
        i.expect("offered") as u16
    }
    fn pick(&mut self, dec: &Decision, want: u32) -> Outcome {
        self.drive(Some((dec.tag, self.place(dec, want))))
    }
    /// The open decision, with its options listed anew.
    fn posed(&mut self) -> Decision {
        self.with(|cx| {
            let dec = cx.decision().expect("reads").expect("a decision");
            let at = cx.frame(dec.frame).expect("its frame");
            gx_core::legal::fill(cx, at, dec.kind);
            dec
        })
    }
    fn spawn(&mut self, card: u16, to: u8, own: u8) -> ObjRef {
        let s = u32::from(self.g.header.slot_high);
        let ev = Event::zone_move(0, s, pack_dest(to, Pos::Top), Cause::Create)
            .with_b(u32::from(card) | u32::from(own) << 24);
        emit::<J, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).expect("a card")
    }
    /// The slots, zones and owners of the copies.
    fn copies(&self) -> Vec<(u16, u8, u8)> {
        (0..self.g.header.slot_high)
            .filter(|&s| self.g.slots[usize::from(s)].status & status::COPY != 0)
            .map(|s| (s, self.g.slots[usize::from(s)].zone, self.g.slots[usize::from(s)].owner()))
            .filter(|&(_, z, _)| z != zone::NONE)
            .collect()
    }
    fn reload(&mut self) {
        let mut blob = vec![0; St::MAX_BYTES];
        let n = self.g.encode(&mut blob).expect("saves");
        let mut g = Box::new(St::EMPTY);
        g.decode(&blob[..n]).expect("loads");
        (self.g, self.d, self.x) = (g, Box::new(n4::Derived::ZERO), Box::new(Scratch::ZERO));
    }
}

#[test]
fn three_copies_are_offered_and_the_card_is_not() {
    let (t, dec) = Table::new(TEXT);
    let copies = t.copies();
    assert_eq!(copies.len(), 3);
    assert!(copies.iter().all(|&(_, z, own)| z == zone::exile(n4::N) && own == 0));
    let mut want: Vec<u32> = copies
        .iter()
        .map(|&(s, ..)| code(class::CHOOSE, u32::from(s)))
        .collect();
    want.push(code(class::DONE, 0));
    assert_eq!(t.offered(&dec), want);
    assert_eq!(t.g.slots[usize::from(t.card.slot)].zone, zone::exile(n4::N));
}

/// CR 707.12a, 704.5e: one copy is cast, the others cease to exist once the player is done.
#[test]
fn copies_that_are_not_cast_cease_to_exist() {
    let (mut t, dec) = Table::new(TEXT);
    let first = t.copies()[1].0;
    let Outcome::Decision(next) = t.pick(&dec, code(class::CHOOSE, u32::from(first))) else {
        panic!("no second question")
    };
    assert_eq!((next.kind, t.offered(&next).len()), (DK::Choose, 3));
    t.pick(&next, code(class::DONE, 0));
    assert_eq!(t.copies(), [(first, zone::stack(n4::N), 0)]);
    assert_eq!(t.g.slots[usize::from(t.card.slot)].zone, zone::exile(n4::N));
}

/// CR 702.192a: the copy is made in exile from the number, and the card itself is not read.
#[test]
fn a_card_number_makes_one_copy_in_exile() {
    let (t, dec) = Table::new(BY_NUMBER);
    let copies = t.copies();
    assert_eq!((copies.len(), copies[0].1, copies[0].2), (1, zone::exile(n4::N), 0));
    assert_eq!(t.g.slots[usize::from(copies[0].0)].card, CARD);
    let want = [code(class::CHOOSE, u32::from(copies[0].0)), code(class::DONE, 0)];
    assert_eq!(t.offered(&dec), want);
}

#[test]
fn a_pick_means_the_same_copy_after_an_undo_a_fork_and_a_save() {
    a_pick_stays(TEXT);
}

#[test]
fn a_copy_by_number_stays_after_an_undo_a_fork_and_a_save() {
    a_pick_stays(BY_NUMBER);
}

fn a_pick_stays(copier: &str) {
    let (mut t, dec) = Table::new(copier);
    let options = t.offered(&dec);
    let posed = t.g.clone();
    for &want in &options {
        let dec = t.posed();
        let i = t.place(&dec, want);
        let mark = open_mark::<Undo, (), St>(&mut t.g, &()).expect("a mark");
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &t.prog, &mut *t.x);
            let (g, d) = (&mut *t.g, &mut *t.d);
            apply::<Undo, (), St, StoreRng>(g, d, &mut (), &mut env, dec.tag, i).expect("a step");
        }
        let played = t.copies();
        rollback::<Undo, (), St>(&mut t.g, &mut t.d, &mut (), mark, &mut [], &[]).expect("undone");
        assert!(*t.g == *posed, "undo of {want:#x}");
        let again = t.posed();
        assert_eq!(t.offered(&again), options);
        for reload in [false, true] {
            if reload {
                t.reload();
            }
            let dec = t.posed();
            assert_eq!(t.offered(&dec), options, "saved {reload}");
            t.pick(&dec, want);
            assert_eq!(t.copies(), played, "{want:#x}, saved {reload}");
            (t.g, t.d) = (posed.clone(), Box::new(n4::Derived::ZERO));
        }
    }
}

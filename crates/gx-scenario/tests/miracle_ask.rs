//! The question a miracle card asks as it is drawn (CR 702.94a), in the middle of a draw step: an
//! undo, a fork and a save keep it, and until the player says yes no other seat's view of the game
//! tells which card was drawn (`gx-core::control::choose::miracle`).
gx_alloc::install!();

use gx_blob::StoreCodec;
use gx_blob::redact::{Room, redact};
use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind as DK, Env, Outcome, StoreRng, apply, priority, step,
};
use gx_core::legal::{class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Pips, Spell, Timing};
use gx_state::event::{Event, emit, open_mark, rollback};
use gx_state::journal::{NoJournal as J, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program};

type St = n4::Store;
const FILL: u16 = 1;
/// Two different cards with miracle.
const OMENS: [u16; 2] = [2, 3];
const RT_OMEN: u16 = 19;
/// The player whose draw step it is.
const DRAWER: u8 = 1;

struct Cards(Vec<Op>);

impl Cards {
    fn new() -> Self {
        let mut ops = [Op::ZERO; 4];
        let n = assemble("LOSE_LIFE ctx.controller, #5\nRET", &mut ops).expect("the text");
        Self(ops[..n].to_vec())
    }
    fn row(&self) -> Spell<'_> {
        Spell {
            timing: Timing::Sorcery,
            ops: &self.0,
            regs: 1,
            routine: RT_OMEN,
            ..Spell::EMPTY
        }
    }
}

impl Program for Cards {
    fn face(&self, c: u16, _: u8) -> Face {
        Face {
            types: if c == FILL { 1 << 3 } else { 1 << 6 },
            name: u32::from(c),
            ..Default::default()
        }
    }
    fn spell(&self, c: u16, _: u8) -> Option<Spell<'_>> {
        OMENS.contains(&c).then(|| self.row())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == RT_OMEN).then(|| self.row())
    }
    fn has_madness(&self) -> bool {
        true
    }
    fn madness_cost(&self, c: u16, _: u8) -> Option<Pips> {
        OMENS.contains(&c).then_some([0; 8])
    }
    fn has_miracle(&self) -> bool {
        true
    }
    fn miracle(&self, c: u16, _: u8) -> bool {
        OMENS.contains(&c)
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
    /// Four players; the second has `omen` on top of its library, and its draw step asks.
    fn asked(omen: u16) -> Self {
        let mut t = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            prog: Cards::new(),
            card: ObjRef::NONE,
        };
        t.g.header.seat_fields[0] = 4;
        t.g.set_rng(&Xoshiro256::from_seed(7));
        let setup = Setup {
            decks: &[&[FILL; 16], &[FILL; 16], &[FILL; 16], &[FILL; 16]],
            life: 20,
            format: 0,
        };
        t.with(|cx| game::start(cx, &setup).expect("start"));
        let out = t.drive(None);
        let _ = t.until(out, |t, d| d.kind == DK::Priority && t.active() == 0);
        let slot = u32::from(t.g.header.slot_high);
        let top = pack_dest(zone::library(usize::from(DRAWER)), Pos::Top);
        let ev = Event::zone_move(0, slot, top, Cause::Create)
            .with_b(u32::from(omen) | u32::from(DRAWER) << 24);
        t.card = emit::<J, (), St>(&mut t.g, &mut t.d, &mut (), &ev, &[]).expect("a card");
        t.with(|cx| priority::after_injected(cx).expect("priority"));
        let out = t.drive(None);
        let dec = t.until(out, |t, d| d.kind == DK::Choose && t.active() == DRAWER);
        assert_eq!((dec.seat, dec.count), (DRAWER, 2));
        t
    }
    fn active(&self) -> u8 {
        self.g.turn_plan.active
    }
    /// Plays on, passing, up to the decision `stop` names.
    fn until(&mut self, mut out: Outcome, stop: impl Fn(&Self, &Decision) -> bool) -> Decision {
        loop {
            let Outcome::Decision(dec) = out else {
                panic!("the game ended")
            };
            if stop(self, &dec) {
                return dec;
            }
            let pass = code(class::PASS, 0);
            let legal = &self.x.legal[..dec.count as usize];
            let i = legal.iter().position(|&c| c == pass).unwrap_or(0);
            out = self.drive(Some((dec.tag, i as u16)));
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
    /// The open decision, with its options listed anew.
    fn posed(&mut self) -> Decision {
        self.with(|cx| {
            let dec = cx.decision().expect("reads").expect("a decision");
            let at = cx.frame(dec.frame).expect("its frame");
            gx_core::legal::fill(cx, at, dec.kind);
            dec
        })
    }
    fn saved(&self) -> Vec<u8> {
        let mut blob = vec![0; St::MAX_BYTES];
        let n = self.g.encode(&mut blob).expect("saves");
        blob.truncate(n);
        blob
    }
    fn reload(&mut self) {
        let mut g = Box::new(St::EMPTY);
        g.decode(&self.saved()).expect("loads");
        (self.g, self.d, self.x) = (g, Box::new(n4::Derived::ZERO), Box::new(Scratch::ZERO));
    }
    /// The game as `seat` gets it.
    fn view(&self, seat: u8) -> Vec<u8> {
        let mut room = Box::new(Room::<St>::ZERO);
        let mut out = vec![0; St::MAX_BYTES];
        let n = redact(&self.saved(), seat, &mut room, &mut out).expect("a view");
        out.truncate(n);
        out
    }
    /// The card id `seat` reads for the drawn card.
    fn sees(&self, seat: u8) -> u16 {
        let mut back = Box::new(St::EMPTY);
        back.decode(&self.view(seat)).expect("loads");
        back.slots[usize::from(self.card.slot)].card
    }
}

/// CR 702.94a: a yes and a no each mean the same in the game played on, in one saved and loaded
/// with the question open, and once either answer is taken back.
#[test]
fn the_question_is_the_same_after_an_undo_a_fork_and_a_save() {
    let mut t = Table::asked(OMENS[0]);
    let posed = t.g.clone();
    let mut ends = vec![];
    for answer in [0u16, 1] {
        let dec = t.posed();
        let mark = open_mark::<Undo, (), St>(&mut t.g, &()).expect("a mark");
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &t.prog, &mut *t.x);
            let (g, d) = (&mut *t.g, &mut *t.d);
            apply::<Undo, (), St, StoreRng>(g, d, &mut (), &mut env, dec.tag, answer)
                .expect("a step");
        }
        rollback::<Undo, (), St>(&mut t.g, &mut t.d, &mut (), mark, &mut [], &[]).expect("undone");
        assert!(*t.g == *posed, "undo of {answer}");
        let mut saved = vec![];
        for reload in [false, true] {
            if reload {
                t.reload();
            }
            let dec = t.posed();
            t.drive(Some((dec.tag, answer)));
            saved.push(t.saved());
            (t.g, t.d) = (posed.clone(), Box::new(n4::Derived::ZERO));
        }
        assert!(saved[0] == saved[1], "answer {answer} after a save");
        ends.push(saved.swap_remove(0));
    }
    assert_ne!(ends[0], ends[1], "a yes and a no differ");
}

/// CR 702.94a, 402.3: two games that differ in the drawn card alone look the same to each of the
/// other three seats while the question is open and after a no; a yes shows the card to all.
#[test]
fn only_a_yes_shows_the_drawn_card_to_the_other_seats() {
    let mut games = OMENS.map(Table::asked);
    let others = |games: &[Table; 2]| {
        for seat in 0..4 {
            let same = games[0].view(seat) == games[1].view(seat);
            assert_eq!(same, seat != DRAWER, "seat {seat}");
            let want = if seat == DRAWER { OMENS } else { [0, 0] };
            assert_eq!([games[0].sees(seat), games[1].sees(seat)], want);
        }
    };
    others(&games);
    let posed = games.each_ref().map(|t| t.g.clone());
    let life = |t: &Table| t.g.seats.iter().map(|s| s.life).collect::<Vec<_>>();
    for t in &mut games {
        let dec = t.posed();
        let no = t.x.legal[..2].iter().position(|&c| c == code(class::CHOOSE, 0));
        t.drive(Some((dec.tag, no.expect("a no") as u16)));
    }
    others(&games);
    for (t, g) in games.iter_mut().zip(posed) {
        (t.g, t.d) = (g, Box::new(n4::Derived::ZERO));
        let before = life(t);
        let dec = t.posed();
        let yes = t.x.legal[..2].iter().position(|&c| c == code(class::CHOOSE, 1));
        t.drive(Some((dec.tag, yes.expect("a yes") as u16)));
        assert_eq!(life(t), before, "the trigger waits on the stack");
    }
    for seat in 0..4 {
        assert_eq!([games[0].sees(seat), games[1].sees(seat)], OMENS);
    }
}

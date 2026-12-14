//! `RESELECT` (CR 508.7, 802.2): its controller chooses again which player,
//! planeswalker or battle an attacking creature attacks.
//!
//! The creature stays attacking and keeps the defender it was declared against
//! (508.7a); the defenders offered are every opponent still in the game and
//! their planeswalkers (508.7c, with the attack-multiple-players option, 802.2),
//! never the attacking seat; an object that is not an attacking creature is left
//! alone (608.2b); and the choice rolls back byte-equal.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, INSTANT, PLANESWALKER};
use gx_core::control::combat::{self, kw};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::id;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op as Instr;
use gx_prog::spell::{Ability, Spell, Target, Timing, Trigger};
use gx_state::event::emit::{combat_at, combat_role};
use gx_state::event::{Event, EventKind as K, emit, next_batch, open_mark, rollback};
use gx_state::journal::{FullLog, Journal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

const FILL: u16 = 1;
const BEAR: u16 = 10;
const WALKER: u16 = 14;
const RESELECT_SPELL: u16 = 20;
const RT_RESELECT: u16 = 1;

const DECK: [u16; 30] = [FILL; 30];
const ONE_CREATURE: [Target; 1] = [Target::plain(1 << 2, CREATURE, false)];

struct Book {
    reselect: [Instr; 3],
}

impl Book {
    fn new() -> Self {
        let mut reselect = [Instr::ZERO; 3];
        assemble("RESELECT r0, #0\nRET", &mut reselect).unwrap();
        Self { reselect }
    }

    fn spell_of(&self, r: u16) -> Option<Spell<'_>> {
        (r == RT_RESELECT).then_some(Spell {
            timing: Timing::Instant,
            ops: &self.reselect,
            targets: &ONE_CREATURE,
            routine: r,
            ..Spell::EMPTY
        })
    }
}

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, power, toughness, keywords) = match card {
            BEAR => (CREATURE, 2, 2, kw::HASTE),
            WALKER => (PLANESWALKER, 0, 0, 0),
            RESELECT_SPELL => (INSTANT, 0, 0, 0),
            _ => return Face::default(),
        };
        Face {
            types,
            power,
            toughness,
            keywords,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }

    fn spell(&self, card: u16, _face: u8) -> Option<Spell<'_>> {
        (card == RESELECT_SPELL)
            .then(|| self.spell_of(RT_RESELECT))
            .flatten()
    }

    fn spell_by_routine(&self, routine: u16) -> Option<Spell<'_>> {
        self.spell_of(routine)
    }

    fn ability(&self, _card: u16, _face: u8, _i: u8) -> Option<Ability<'_>> {
        None
    }

    fn trigger(&self, _card: u16, _face: u8, _i: u8) -> Option<Trigger<'_>> {
        None
    }
}

struct World<'a, J, L> {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: L,
    book: &'a Book,
    _j: core::marker::PhantomData<J>,
}

impl<'a, J: Journal, L: FullLog> World<'a, J, L> {
    fn new(seed: u64, book: &'a Book, mut log: L) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut d = Box::new(Dv::ZERO);
        let mut x = Box::new(Scratch::ZERO);
        let decks: [&[u16]; 4] = [&DECK, &DECK, &DECK, &DECK];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, book, &mut *x);
        let mut cx = Ctx::<J, L, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 40,
                format: 0,
            },
        )
        .unwrap();
        Self {
            g,
            d,
            x,
            log,
            book,
            _j: core::marker::PhantomData,
        }
    }

    fn put(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = (0..self.g.slots.len())
            .find(|&i| zone::bit(&self.g.free, i))
            .expect("free slot");
        let b = next_batch(&mut *self.g).unwrap();
        let ev = Event::zone_move(
            b,
            slot as u32 | (card as u32) << 16,
            pack_dest(to, Pos::Top),
            Cause::Create,
        )
        .with_b(card as u32 | (owner as u32) << 24);
        let r = emit::<J, L, St>(&mut *self.g, &mut *self.d, &mut self.log, &ev, &[]).unwrap();
        if card == WALKER && to == zone::battlefield(n4::N) {
            let b = next_batch(&mut *self.g).unwrap();
            let add = Event::new(K::AddCounters, b)
                .with_a(r.to_u32())
                .with_c(u32::from(gx_view::sba_cand::counter::LOYALTY) | (3 << 8));
            emit::<J, L, St>(&mut *self.g, &mut *self.d, &mut self.log, &add, &[]).unwrap();
        }
        r
    }

    fn drive(&mut self, mut stop: impl FnMut(&St, &Decision) -> bool) -> Decision {
        let mut o = step::<J, L, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
        )
        .unwrap();
        for _ in 0..20_000 {
            let Outcome::Decision(dec) = o else {
                panic!("expected decision, got {o:?}");
            };
            if stop(&self.g, &dec) {
                return dec;
            }
            o = apply::<J, L, St, StoreRng>(
                &mut self.g,
                &mut self.d,
                &mut self.log,
                &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
                dec.tag,
                0,
            )
            .unwrap();
        }
        panic!("did not reach target state");
    }

    /// The legal action codes of `dec`, in `buf`: how many.
    fn legal_into(&mut self, dec: &Decision, buf: &mut [u32; 64]) -> usize {
        let mut sink = legal::Sink::all(buf);
        {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, self.book, &mut *self.x);
            let mut cx =
                Ctx::<J, L, St, StoreRng>::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
            let f = cx.frame(dec.frame).expect("posing frame");
            legal::enumerate(&mut cx, f, dec.kind, &mut sink);
        }
        (sink.count() as usize).min(buf.len())
    }

    /// The legal action codes of `dec`.
    fn legal_of(&mut self, dec: &Decision) -> Vec<u32> {
        let mut buf = [0u32; 64];
        let n = self.legal_into(dec, &mut buf);
        buf[..n].to_vec()
    }

    fn pick(&mut self, dec: Decision, want: u32) -> Decision {
        let mut buf = [0u32; 64];
        let n = self.legal_into(&dec, &mut buf);
        let idx = buf[..n]
            .iter()
            .position(|&c| c == want)
            .unwrap_or_else(|| panic!("action {want:#x} not in {:?}", &buf[..n]));
        let o = apply::<J, L, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Env::new(&mut StoreRng, self.book, &mut *self.x),
            dec.tag,
            idx as u16,
        )
        .unwrap();
        let Outcome::Decision(next) = o else {
            panic!("expected decision, got {o:?}");
        };
        next
    }

    fn cast_at(&mut self, dec: Decision, spell: ObjRef, target: ObjRef) -> Decision {
        let d = self.pick(dec, code(class::CAST, u32::from(spell.slot) << 8));
        assert_eq!(d.kind, DecisionKind::Choose);
        self.pick(
            d,
            code(
                class::CHOOSE,
                legal::operand::OBJECT_BASE + u32::from(target.slot),
            ),
        )
    }

    /// Every seat passes once: what resolves the top of the stack.
    fn pass_round(&mut self, mut dec: Decision) -> Decision {
        for _ in 0..4 {
            assert_eq!(dec.kind, DecisionKind::Priority);
            dec = self.pick(dec, code(class::PASS, 0));
        }
        dec
    }

    fn attack_with(&mut self, attacker: ObjRef, target: u32) -> Decision {
        let dec = self.drive(|_, d| d.kind == DecisionKind::DeclareAttackers);
        let atk = code(class::ATTACK, combat::operand(attacker.slot, target));
        let dec = self.pick(dec, atk);
        let dec = if dec.kind == DecisionKind::DeclareAttackers {
            self.pick(dec, code(class::DONE, 0))
        } else {
            dec
        };
        assert_eq!(dec.kind, DecisionKind::Priority);
        dec
    }

    /// The attacker's combat row: (target, declared target).
    fn row_of(&mut self, o: ObjRef) -> (u32, u32) {
        (0..combat::n_rows(&mut *self.g))
            .find_map(|i| combat::row(&mut *self.g, i).filter(|c| c.obj == o.to_u32()))
            .map(|c| (c.target, c.declared_target))
            .expect("combat row")
    }
}

/// The board of every test: seat `active` attacks `first` with a creature in
/// the declare attackers step, holding priority with the spell in hand and a
/// second creature of its own. Returns the world, the decision, the attacker,
/// the spell and the seats.
fn declared(
    book: &Book,
    seed: u64,
) -> (World<'_, Undo, ()>, Decision, ObjRef, ObjRef, [u8; 3], u8) {
    let mut w = World::<Undo, ()>::new(seed, book, ());
    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN1);
    let active = w.g.turn_plan.active;
    let others = [(active + 1) % 4, (active + 2) % 4, (active + 3) % 4];
    let bf = zone::battlefield(n4::N);
    let attacker = w.put(BEAR, active, bf);
    let spell = w.put(RESELECT_SPELL, active, zone::hand(active as usize));
    let dec = w.attack_with(attacker, u32::from(others[0]));
    (w, dec, attacker, spell, others, active)
}

/// CR 508.7a, 508.7c: every opponent is offered (in seat order, never the
/// attacking seat), the pick moves the attack and keeps the declared defender,
/// and the combat damage goes to the new defender only.
#[test]
fn a_reselected_attacker_attacks_the_new_defender() {
    let book = Book::new();
    let (mut w, dec, attacker, spell, others, active) = declared(&book, 21);
    let dec = w.cast_at(dec, spell, attacker);
    let dec = w.pass_round(dec);
    assert_eq!(dec.kind, DecisionKind::Choose);
    assert_eq!(dec.seat, active);
    // Three opponents: `CHOOSE | 0..3`, no controller, nothing more.
    let list = w.legal_of(&dec);
    assert_eq!(
        list,
        (0..3).map(|i| code(class::CHOOSE, i)).collect::<Vec<_>>()
    );

    let dec = w.pick(dec, code(class::CHOOSE, 2));
    assert_eq!(dec.kind, DecisionKind::Priority);
    let (target, declared) = w.row_of(attacker);
    assert_eq!(target, u32::from(others[2]));
    assert_eq!(declared, u32::from(others[0]));
    assert_ne!(
        w.g.slots[attacker.slot as usize].status & status::ATTACKING,
        0
    );
    assert_ne!(w.g.combat[combat_at::DEFENDING] & (1 << others[2]), 0);

    w.drive(|g, d| d.kind == DecisionKind::Priority && g.turn_plan.cursor == id::MAIN2);
    assert_eq!(w.g.seats[others[0] as usize].life, 40);
    assert_eq!(w.g.seats[others[2] as usize].life, 38);
}

/// CR 508.7c: an opponent's planeswalker is offered after the seats, and the
/// pick attacks it (an `ATTACKED` row), not its controller.
#[test]
fn an_opponents_planeswalker_is_offered_and_attacked() {
    let book = Book::new();
    let (mut w, dec, attacker, spell, others, _) = declared(&book, 22);
    let walker = w.put(WALKER, others[1], zone::battlefield(n4::N));
    let dec = w.cast_at(dec, spell, attacker);
    let dec = w.pass_round(dec);
    assert_eq!(w.legal_of(&dec).len(), 4);
    let _ = w.pick(dec, code(class::CHOOSE, 3));
    let (target, declared) = w.row_of(attacker);
    assert_eq!(target, walker.to_u32());
    assert_eq!(declared, u32::from(others[0]));
    let attacked = (0..combat::n_rows(&mut *w.g)).any(|i| {
        combat::row(&mut *w.g, i).is_some_and(|c| {
            c.obj == walker.to_u32() && c.flags & combat_role::MASK == combat_role::ATTACKED
        })
    });
    assert!(attacked, "the walker is an attacked object now");
}

/// CR 608.2b: a creature that is not attacking is left alone, and nothing is
/// asked.
#[test]
fn a_creature_not_attacking_is_left_alone() {
    let book = Book::new();
    let (mut w, dec, attacker, spell, others, active) = declared(&book, 23);
    let idle = w.put(BEAR, active, zone::battlefield(n4::N));
    let dec = w.cast_at(dec, spell, idle);
    let dec = w.pass_round(dec);
    assert_eq!(dec.kind, DecisionKind::Priority, "no choice is posed");
    assert_eq!(w.row_of(attacker).0, u32::from(others[0]));
    assert_eq!(w.g.slots[idle.slot as usize].status & status::ATTACKING, 0);
}

/// D4, D6: the resolution and its choice roll back byte-equal under an `Undo`
/// mark, with zero allocations while armed.
#[test]
fn the_reselection_rolls_back_byte_equal() {
    let book = Book::new();
    let (mut w, dec, attacker, spell, others, _) = declared(&book, 24);
    let dec = w.cast_at(dec, spell, attacker);
    let snap = *w.g;
    let armed = gx_alloc::check::arm();
    let mark = open_mark::<Undo, (), St>(&mut *w.g, &()).unwrap();
    let dec = w.pass_round(dec);
    let _ = w.pick(dec, code(class::CHOOSE, 1));
    assert_eq!(w.row_of(attacker).0, u32::from(others[1]));
    let mut keeps = [Event::ZERO; 16];
    rollback::<Undo, (), St>(&mut *w.g, &mut *w.d, &mut (), mark, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*w.g == snap, "rollback must restore the byte-equal store");
}

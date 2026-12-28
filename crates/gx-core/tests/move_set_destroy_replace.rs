//! `MOVE_SET` with `Cause::Destroy` under replacements (CR 701.8a, 614.1a,
//! 608.2h, 702.89a, 616.1): redirected destructions stay in the collected set;
//! replacement-destroyed Umbra Armor Auras (both synchronous and across CR
//! 616.1 choice resume) and `EXILE_RIDER` tokens are excluded; an Aura in the
//! original set still counts. Every run armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, SORCERY};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_prog::filter::{Clause, Filter, sig};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Spell, Timing};
use gx_state::event::emit::face_change;
use gx_state::event::emit::pile::{MERGE_OVER, pack_comp};
use gx_state::event::{Event, EventKind as K, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, ZoneClass, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static, attach};
use gx_view::repl_index::{ReplDef, class, filter, qual, routine, stub};

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

const ROUTINE: u16 = 7;
const SWEEP: u16 = 1;
const BEAR: u16 = 2;
const UMBRA: u16 = 3;
const RIDER: u16 = 4;
const TOKEN: u16 = 5;
const PLAIN: u16 = 6;
const BATTLEFIELD: u128 = 1 << 2;
const DECK: [u16; 20] = [SWEEP; 20];

const UMBRA_DEF: [ReplDef; 1] = [ReplDef {
    kind: K::ZoneMove,
    zq: 1 << ZoneClass::Die as u16,
    qualifier: qual::DESTROYED,
    class: class::OTHER,
    flags: 0,
    routine: routine::code(routine::UMBRA_ARMOR, 0),
    affected: filter::HOST,
    source: filter::ANY,
}];

const EXILE_RIDER_DEF: [ReplDef; 1] = [ReplDef {
    kind: K::ZoneMove,
    zq: 1 << ZoneClass::Die as u16,
    qualifier: qual::ANY,
    class: class::OTHER,
    flags: 0,
    routine: routine::code(routine::EXILE_RIDER, 0),
    affected: filter::OPPONENT_NONTOKEN_CREATURE,
    source: filter::ANY,
}];

const GAIN_FOR_EACH_DESTROYED: &str = "\
FOR_EACH_OBJ r0, #0, #3
SET_ADD s0, r0, #0
NEXT #0
MOVE_SET s0, #3, #1
COUNT_SET r1, s0, #0
GAIN_LIFE ctx.controller, r1
RET";

fn bf_filter(types: u16) -> Filter {
    let lit = u128::from(types) << sig::TYPES | BATTLEFIELD << sig::ZONE;
    let mut f = Filter::ANY;
    f.clauses[0] = Clause {
        mask: lit,
        want: lit,
        patch: 0,
    };
    f.n = 1;
    f.with_reads()
}

struct Book {
    ops: [Op; 32],
    n: usize,
    consts: [u32; 16],
}

impl Book {
    fn new(f: Filter) -> Self {
        let mut ops = [Op::ZERO; 32];
        let n = assemble(GAIN_FOR_EACH_DESTROYED, &mut ops).unwrap() + 1;
        let mut consts = [0u32; 16];
        f.encode(&mut consts[..f.words()]);
        Self { ops, n, consts }
    }

    fn spell_of(&self) -> Spell<'_> {
        Spell {
            cost: [0, 0, 1, 0, 0, 0, 0, 0],
            timing: Timing::Instant,
            ops: &self.ops[..self.n],
            consts: &self.consts,
            regs: 0x18,
            routine: ROUTINE,
            ..Spell::EMPTY
        }
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let name = u32::from(card);
        match card {
            SWEEP => Face { types: SORCERY, name, ..Face::default() },
            BEAR | TOKEN => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name,
                ..Face::default()
            },
            UMBRA => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            },
            RIDER | PLAIN | stub::DIE_TO_EXILE => Face { types: ENCHANTMENT, name, ..Face::default() },
            _ => Face::default(),
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] { &[] }
    fn part(&self, _: u16, _: u8) -> Option<Part> { None }
    fn has_repl_defs(&self) -> bool { true }
    fn repl_defs(&self, card: u16, _: u8) -> &[ReplDef] {
        match card {
            UMBRA => &UMBRA_DEF,
            RIDER => &EXILE_RIDER_DEF,
            _ => &[],
        }
    }
    fn repl_token(&self, card: u16, rider: u16) -> u16 {
        if card == RIDER && rider == 0 { TOKEN } else { 0 }
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        (card == SWEEP).then(|| self.spell_of())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(|| self.spell_of())
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: Book,
}

impl World {
    fn new(types: u16) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(bf_filter(types)),
        };
        w.g.set_rng(&Xoshiro256::from_seed(3));
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(cx, &Setup { decks: &decks, life: 20, format: 0 }).unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let (mut src, mut log) = (StoreRng, ());
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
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

    fn put_bf(&mut self, slot: u32, card: u16, owner: u8) -> ObjRef {
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::battlefield(4), Pos::Bottom);
            let ev = Event::zone_move(b, slot, to, Cause::Create)
                .with_b(u32::from(card) | u32::from(owner) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[o.slot as usize].set_controller(owner);
        o
    }

    fn attach(&mut self, aura: ObjRef, host: ObjRef) {
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::Attach, b).with_a(aura.to_u32()).with_b(host.to_u32());
            cx.emit_with(&ev, &[]).unwrap();
        });
    }

    fn life(&self, seat: usize) -> i32 { self.g.seats[seat].life }
    fn stack_len(&self) -> usize { self.g.zones[zone::stack(4) as usize].len as usize }
    fn zone_of(&self, o: ObjRef) -> u8 { self.g.slots[o.slot as usize].zone }

    fn until_cast(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else { panic!("{o:?}") };
            if d.kind == DecisionKind::Priority {
                if d.count > 1 { return d; }
                for s in 0..4 {
                    self.with(|cx| {
                        let b = cx.batch().unwrap();
                        let ev = Event::new(K::AddMana, b)
                            .with_seat(s)
                            .with_c(mana::word(mana::key(0, 2, mana::GENERIC), 1));
                        cx.emit_with(&ev, &[]).unwrap();
                    });
                }
            }
            o = self.apply(&d, 0);
        }
        panic!("no cast offered");
    }

    fn cast_and_resolve(&mut self, d: Decision) -> (usize, i32, u32) {
        let caster = d.seat as usize;
        let before = self.life(caster);
        let Outcome::Decision(mut cur) = self.apply(&d, 1) else { panic!("no priority") };
        let mut choices = 0u32;
        for _ in 0..64 {
            if cur.kind == DecisionKind::Choose { choices += 1; }
            let Outcome::Decision(next) = self.apply(&cur, 0) else { panic!("unexpected") };
            cur = next;
            if cur.kind == DecisionKind::Priority && self.stack_len() == 0 {
                return (caster, self.life(caster) - before, choices);
            }
        }
        panic!("the resolution never ended");
    }
}

/// CR 702.89a, 616.1, 701.8a: two Umbra Armor Auras suspend `MOVE_SET` on a
/// CR 616.1 choice; on resume, the replacement-destroyed Aura is excluded
/// (life +1, not +2).
#[test]
fn move_set_destroy_umbra_armor_excludes_aura_after_choice_resume() {
    let mut w = World::new(CREATURE);
    let armed = gx_alloc::check::arm();
    let plain = w.put_bf(300, BEAR, 1);
    let shielded = w.put_bf(301, BEAR, 1);
    let aura1 = w.put_bf(302, UMBRA, 1);
    let aura2 = w.put_bf(303, UMBRA, 1);
    w.attach(aura1, shielded);
    w.attach(aura2, shielded);
    let d = w.until_cast();
    let (_, gained, choices) = w.cast_and_resolve(d);
    assert_eq!(choices, 1, "CR 616.1: two Umbra Auras pose one choice");
    assert_eq!(w.zone_of(plain), zone::graveyard(1));
    assert_eq!(w.zone_of(shielded), zone::battlefield(4));
    assert_eq!(w.zone_of(aura1), zone::graveyard(1));
    assert_eq!(w.zone_of(aura2), zone::battlefield(4));
    assert_eq!(gained, 1, "only the destroyed creature counts, not the Aura");
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.89a, 701.8a: single Umbra Armor Aura (no choice) also excludes the
/// replacement-destroyed Aura from the set.
#[test]
fn move_set_destroy_single_umbra_armor_excludes_aura() {
    let mut w = World::new(CREATURE);
    let armed = gx_alloc::check::arm();
    let plain = w.put_bf(300, BEAR, 1);
    let shielded = w.put_bf(301, BEAR, 1);
    let aura = w.put_bf(302, UMBRA, 1);
    w.attach(aura, shielded);
    let d = w.until_cast();
    let (_, gained, choices) = w.cast_and_resolve(d);
    assert_eq!(choices, 0);
    assert_eq!(w.zone_of(plain), zone::graveyard(1));
    assert_eq!(w.zone_of(shielded), zone::battlefield(4));
    assert_eq!(w.zone_of(aura), zone::graveyard(1));
    assert_eq!(gained, 1);
    assert_eq!(armed.disarm(), 0);
}

/// CR 701.8a, 614.1a: a destroyed creature redirected to exile instead of
/// graveyard stays in `MOVE_SET`'s collected set (life +1, not +0).
#[test]
fn move_set_destroy_redirected_to_exile_still_counts() {
    let mut w = World::new(CREATURE);
    let armed = gx_alloc::check::arm();
    let bear = w.put_bf(300, BEAR, 1);
    let _rip = w.put_bf(301, stub::DIE_TO_EXILE, 2);
    let d = w.until_cast();
    let (_, gained, _) = w.cast_and_resolve(d);
    assert_eq!(w.zone_of(bear), zone::exile(4));
    assert_eq!(gained, 1, "701.8a: redirected destruction still counts");
    assert_eq!(armed.disarm(), 0);
}

/// CR 701.8a, 614.1a, 111.1: `EXILE_RIDER` redirects a destroyed opponent
/// creature to exile and creates a token in the same batch; the exiled
/// creature counts and the created token is excluded.
#[test]
fn move_set_destroy_exile_rider_counts_creature_not_token() {
    let mut w = World::new(CREATURE);
    let armed = gx_alloc::check::arm();
    let d = w.until_cast();
    let opp = ((d.seat as usize + 1) % 4) as u8;
    let bear = w.put_bf(300, BEAR, opp);
    let _rider = w.put_bf(301, RIDER, d.seat);
    let (_, gained, _) = w.cast_and_resolve(d);
    assert_eq!(w.zone_of(bear), zone::exile(4));
    let tokens = w
        .g
        .slots
        .iter()
        .filter(|s| s.zone == zone::battlefield(4) && s.card == TOKEN)
        .count();
    assert_eq!(tokens, 1);
    assert_eq!(gained, 1, "only the exiled creature counts, not the token");
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.140e, 614.1a, 111.1: a merged permanent shows the card on top and has the ability of
/// the card under it, so it creates the token that card names, not one of the top card's.
#[test]
fn a_merged_permanent_creates_the_token_of_the_component_that_says_so() {
    for over in [false, true] {
        let mut w = World::new(CREATURE);
        let armed = gx_alloc::check::arm();
        let d = w.until_cast();
        let opp = ((d.seat as usize + 1) % 4) as u8;
        let bear = w.put_bf(300, BEAR, opp);
        // The rider on top, or under a card with no ability.
        let (first, then) = if over { (PLAIN, RIDER) } else { (RIDER, PLAIN) };
        let host = w.put_bf(301, first, d.seat);
        w.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::new(K::SetFace, b)
                .with_a(host.to_u32())
                .with_c(MERGE_OVER)
                .with_b(pack_comp(then, 0, 0, 0))
                .with_cause(face_change::MERGE);
            cx.emit_with(&ev, &[]).unwrap();
        });
        w.cast_and_resolve(d);
        assert_eq!(w.zone_of(bear), zone::exile(4));
        let bf = zone::battlefield(4);
        let tokens = w.g.slots.iter().filter(|s| s.zone == bf && s.card == TOKEN).count();
        assert_eq!(tokens, 1, "the rider is on top: {over}");
        assert_eq!(armed.disarm(), 0);
    }
}

/// CR 702.89b: when the original `MOVE_SET` set includes both creature and
/// Aura ("destroy all permanents"), the Aura's own move still counts.
#[test]
fn move_set_destroy_original_member_umbra_aura_still_counts() {
    let mut w = World::new(0);
    let armed = gx_alloc::check::arm();
    let shielded = w.put_bf(300, BEAR, 1);
    let aura = w.put_bf(301, UMBRA, 1);
    w.attach(aura, shielded);
    let d = w.until_cast();
    let (_, gained, _) = w.cast_and_resolve(d);
    assert_eq!(w.zone_of(shielded), zone::battlefield(4));
    assert_eq!(w.zone_of(aura), zone::graveyard(1));
    assert_eq!(gained, 1);
    assert_eq!(armed.disarm(), 0);
}

/// CR 702.89a, 616.1g, 614.1a: Umbra Armor replaces the destruction, so a
/// graveyard-to-exile replacement of the move contained in it waits and nobody is
/// asked. The creature stays, the replacement-destroyed Aura is exiled, and that
/// move preserves `NO_COLLECT` across the redirect so only the plain creature counts.
#[test]
fn move_set_destroy_umbra_armor_goes_before_die_to_exile() {
    let mut w = World::new(CREATURE);
    let armed = gx_alloc::check::arm();
    let plain = w.put_bf(300, BEAR, 1);
    let shielded = w.put_bf(301, BEAR, 1);
    let aura = w.put_bf(302, UMBRA, 1);
    w.attach(aura, shielded);
    let _rip = w.put_bf(303, stub::DIE_TO_EXILE, 2);
    let d = w.until_cast();
    let (_, gained, choices) = w.cast_and_resolve(d);
    assert_eq!(choices, 0);
    assert_eq!(w.zone_of(plain), zone::exile(4));
    assert_eq!(w.zone_of(shielded), zone::battlefield(4));
    assert_eq!(w.zone_of(aura), zone::exile(4));
    assert_eq!(gained, 1);
    assert_eq!(armed.disarm(), 0);
}

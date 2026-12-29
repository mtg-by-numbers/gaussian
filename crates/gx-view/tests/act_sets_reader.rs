//! `act_sets::Reader` answers every index as `act_sets::ability_at` does
//! (CR 113.10a, 605.1a, 305.6, 613.1f, 708.2, 707.2).

gx_alloc::install!();

use gx_prog::op::{Opcode, d02_ir_program_filters::Op as ProgOp};
use gx_prog::spell::{Ability, Spell};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind, emit, mana};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, copy_val, layer};
use gx_view::derive::Buffer;
use gx_view::{act_sets, chars, sba_cand};

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, LAND};

const PLAIN: u16 = 1; // printed: 0 a non-mana, 1 a mana ability
const TYPED: u16 = 2; // a basic land type, one printed mana ability
const BEAR: u16 = 3; // a creature with none
const SAGE: u16 = 4; // printed: 0 a mana, 1 a non-mana ability
const GRANTER: u16 = 10; // grants 102, a trigger (200), 103, 104 (one routine, four parts)
const HUSH: u16 = 11; // every creature and land loses all abilities
const ADD_TYPE: u16 = 12; // adds the basic land type to lands
const MANY: u16 = 13; // grants 105; many of them
const COPY: u16 = 300;

const BASICS: [u16; 5] = [1, 2, 3, 4, 5];
const RET: [ProgOp; 1] = [ProgOp::new(Opcode::Ret, 0, 0, 0, 0)];
const fn one(c: u8) -> [u32; 1] {
    [mana::word(mana::key(0, c, mana::GENERIC), 1)]
}
const CONSTS: [[u32; 1]; 3] = [one(3), one(4), one(5)];

struct Prog;

const fn st(routine: u16, parts: u8) -> [Static; 1] {
    [Static { routine, parts, zones: 0 }]
}
const S: [[Static; 1]; 4] = [st(20, 4), st(21, 1), st(22, 1), st(23, 1)];

const fn part(layer: u8, op: Op, arg: u64) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter: Filter {
            self_only: false,
            types_any: LAND | CREATURE,
            ctl: Rel::Any,
            other: false,
            attached: false,
        },
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            PLAIN | TYPED => LAND,
            BEAR | SAGE => CREATURE,
            _ => ENCHANTMENT,
        };
        Face { types, power: 1, toughness: 1, name: u32::from(card), ..Face::default() }
    }
    fn subtypes(&self, card: u16, _: u8) -> gx_prog::filter::Subtypes {
        [if card == TYPED { 5 } else { 0 }, 0, 0, 0, 0, 0]
    }
    fn subtype_types(&self, id: u16) -> u16 {
        if (1..=5).contains(&id) { LAND } else { 0 }
    }
    fn basic_land_subtypes(&self) -> [u16; 5] {
        BASICS
    }
    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            GRANTER => &S[0],
            HUSH => &S[1],
            ADD_TYPE => &S[2],
            MANY => &S[3],
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (20, 0) => part(layer::L6, Op::GrantActivated, 102),
            (20, 1) => part(layer::L6, Op::GrantTrigger, 200),
            (20, 2) => part(layer::L6, Op::GrantActivated, 103),
            (20, 3) => part(layer::L6, Op::GrantActivated, 104),
            (21, 0) => part(layer::L6, Op::RemoveAll, 0),
            (22, 0) => part(layer::L4, Op::AddSubtypes, 3),
            (23, 0) => part(layer::L6, Op::GrantActivated, 105),
            (COPY, 0) => Part { filter: Filter::SELF, ..part(layer::L1A, Op::Copy, 0) },
            _ => return None,
        })
    }
    fn ability(&self, c: u16, _: u8, i: u8) -> Option<Ability<'_>> {
        match (c, i) {
            (PLAIN, 0) | (SAGE, 1) => self.ability_by_routine(100),
            (PLAIN, 1) | (SAGE, 0) | (TYPED, 0) => self.ability_by_routine(101),
            _ => None,
        }
    }
    fn ability_by_routine(&self, r: u16) -> Option<Ability<'_>> {
        let (mana, consts): (bool, &[u32]) = match r {
            100 | 102 => (false, &[]),
            101 | 103 => (true, &CONSTS[0]),
            104 => (true, &CONSTS[1]),
            105 => (true, &CONSTS[2]),
            _ => return None,
        };
        Some(Ability {
            tap: true,
            mana,
            effect: Spell { ops: &RET, consts, routine: r, ..Spell::EMPTY },
            ..Ability::default()
        })
    }
}

struct World {
    g: Box<St>,
    d: Box<Dv>,
    w: Box<Scratch>,
    next: u32,
}

impl World {
    fn new() -> Self {
        Self { g: Box::new(St::EMPTY), d: Box::new(Dv::ZERO), w: Box::new(Scratch::ZERO), next: 0 }
    }
    fn em(&mut self, ev: Event, payload: &[u16]) {
        emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, payload).expect("emit");
    }
    fn create(&mut self, card: u16) -> u32 {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(N), Pos::Bottom);
        self.em(Event::zone_move(0, slot, to, Cause::Create).with_b(u32::from(card)), &[]);
        self.g.obj(slot as u16).expect("live").to_u32()
    }
    fn copy(&mut self, obj: u32, card: u16) {
        let mut r = CeRecord {
            src: obj,
            scope: obj,
            routine: COPY,
            regs: copy_val::to_regs(copy_val::pack(card, 0, 0)),
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        r.set_flags(ce_flag::LOCKED);
        let mut payload = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut payload));
        self.em(Event::new(EventKind::CeAdd, 0).with_c(0), &payload);
    }

    /// Every index 0 to 40 of every slot: the `Reader`'s answer is
    /// `ability_at`'s. Returns how many slots had a `Reader`, and how many
    /// answers past the printed ones were `Some`.
    fn agree(&mut self) -> (usize, usize) {
        sba_cand::pull(&*self.g, &mut *self.d, &Prog, &mut *self.w).unwrap();
        let v = self.d.view();
        let copies = chars::copies(v.ce_orders);
        let (mut readers, mut some) = (0, 0);
        for si in 0..self.next as usize {
            let face = chars::ability_face(&Prog, copies, &self.g.slots[si], v.chars, si);
            let key = |a: &Option<Ability<'_>>| a.as_ref().map(|a| (a.mana, a.tap, a.effect.routine, a.effect.consts.to_vec()));
            let reader = act_sets::Reader::of(&Prog, &v, face, si);
            readers += usize::from(reader.is_some());
            for i in 0..=40u8 {
                let old = act_sets::ability_at(&Prog, &v, face, si, i);
                let new = reader.as_ref().map_or_else(|| act_sets::ability_at(&Prog, &v, face, si, i), |r| r.get(&Prog, face, i));
                assert_eq!(key(&old), key(&new), "slot {si} index {i}");
                some += usize::from(old.is_some());
            }
        }
        (readers, some)
    }
}

#[test]
fn reader_answers_as_ability_at() {
    let mut w = World::new();
    let (_, _, bear, sage) = (w.create(PLAIN), w.create(TYPED), w.create(BEAR), w.create(SAGE));
    // Printed abilities only: nobody has a granted one, so no `Reader`.
    let (readers, printed) = w.agree();
    assert_eq!((readers, printed), (0, 5));

    // Printed and granted; the granted trigger between two granted abilities
    // has no index (CR 113.10a): 102, 103, 104 are the next three.
    w.create(GRANTER);
    let (readers, some) = w.agree();
    assert_eq!(readers, 4);
    assert_eq!(some, 5 + 3 * 4);
    let v = w.d.view();
    let face = Some((SAGE, 0));
    let routines: Vec<u16> = (2..6)
        .filter_map(|i| act_sets::ability_at(&Prog, &v, face, 3, i).map(|a| a.effect.routine))
        .collect();
    assert_eq!(routines, [102, 103, 104]);

    // A basic land type added by an effect comes after the granted ones.
    w.create(ADD_TYPE);
    let (_, more) = w.agree();
    assert!(more > some, "the lands gained a mana ability");
    // All abilities lost, then one granted (CR 613.1f, 113.10c).
    w.create(HUSH);
    w.agree();
    w.create(MANY);
    assert!(w.agree().1 > 0);

    // Face down: only granted abilities (CR 708.2).
    w.em(Event::new(EventKind::TurnFaceDown, 0).with_a(sage), &[]);
    w.agree();
    // A copy (CR 707.2): the copied face's abilities.
    w.copy(bear, SAGE);
    w.agree();

    // More than 24 granted: no `Reader`, the old reading answers.
    for _ in 0..30 {
        w.create(MANY);
    }
    let (readers, _) = w.agree();
    assert!(readers < w.next as usize, "a slot with more than 24 has no Reader");
}

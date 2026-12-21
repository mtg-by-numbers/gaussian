//! Parity tests for `Program::plain_mana_word`, `Program::plain_mana_multi`,
//! and `activate::plain_ability_word` across basic/dual lands, identity-gated
//! 5-color sources, chosen-color mana, `LOST_ALL`, and flex vs non-flex modes.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT, LAND};
use gx_core::control::activate::{self, plain_ability_word, potential};
use gx_core::control::commander;
use gx_core::control::game::{Options, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_core::legal::{self, class};
use gx_core::mana::pays;
use gx_prog::filter::Filter;
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::spell::{Ability, Leg, Spell, Target, Timing};
use gx_state::event::{Event, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{
    Face, Filter as Pf, Op as Pop, Part, Program, Rel, Static, layer, zone_bit,
};

#[rustfmt::skip]
const W: [[u32; 1]; 6] = [
    [mana::word(mana::key(0, 0, mana::GENERIC), 1)], [mana::word(mana::key(0, 1, mana::GENERIC), 1)],
    [mana::word(mana::key(0, 2, mana::GENERIC), 1)], [mana::word(mana::key(0, 3, mana::GENERIC), 1)],
    [mana::word(mana::key(0, 4, mana::GENERIC), 1)], [mana::word(mana::key(0, mana::CHOSEN, mana::GENERIC), 1)],
];
#[rustfmt::skip]
const WIPE: [Static; 1] = [Static { routine: 0x4001, parts: 1, zones: zone_bit::BATTLEFIELD }];
#[rustfmt::skip]
const ONE_LEG: [Leg; 1] = [Leg { kind: gx_prog::spell_legs::COULD_PRODUCE, n: 4, filter: Filter::ANY }];
#[rustfmt::skip]
const ONE_TGT: [Target; 1] = [Target { zones: 0, types: 0, players: true, filter: Filter::ANY, gift_only: false, kicked_only: false, unkicked_only: false }];

struct Book {
    pre: bool,
    flex: bool,
    add: [Op; 2],
    pain: [Op; 3],
}

#[rustfmt::skip]
impl Book {
    fn new(pre: bool, flex: bool) -> Self {
        let mut add = [Op::ZERO; 2];
        assemble("ADD_MANA ctx.controller, k0\nRET", &mut add).unwrap();
        let mut pain = [Op::ZERO; 3];
        assemble("ADD_MANA ctx.controller, k0\nLOSE_LIFE ctx.controller, #1\nRET", &mut pain).unwrap();
        Self { pre, flex, add, pain }
    }
    fn tap(&self, consts: &'static [u32], identity: u8) -> Ability<'_> {
        Ability {
            any_player: false, cost: [0; 8], tap: true, mana: true,
            effect: Spell { ops: &self.add, consts, regs: 1, timing: Timing::Instant, ..Spell::EMPTY },
            costs: &[], identity, zone: 0,
        }
    }
    fn pain_tap(&self, consts: &'static [u32]) -> Ability<'_> {
        Ability {
            any_player: false, cost: [0; 8], tap: true, mana: true,
            effect: Spell { ops: &self.pain, consts, regs: 1, timing: Timing::Instant, ..Spell::EMPTY },
            costs: &[], identity: 0, zone: 0,
        }
    }
    fn ab(&self, card: u16, i: u8) -> Option<Ability<'_>> {
        match (card, i) {
            (1, 0) => Some(self.tap(&W[4], 0)),
            (2, 0) => Some(self.tap(&W[1], 0)),
            (2, 1) => Some(self.tap(&W[4], 0)),
            (3, 0..=4) => Some(self.tap(&W[usize::from(i)], 1 << i)),
            (4, 0) => Some(self.tap(&W[5], 0)),
            (6, 0) => Some(self.pain_tap(&W[4])),
            _ => None,
        }
    }
}

#[rustfmt::skip]
impl Program for Book {
    fn face(&self, c: u16, _: u8) -> Face {
        let types = match c { 5 => ENCHANTMENT, 10..=12 => CREATURE, _ => LAND };
        Face { types, colours: self.identity(c), name: u32::from(c), ..Face::default() }
    }
    fn identity(&self, c: u16) -> u8 {
        match c { 10 => 1 << 4, 11 => (1 << 1) | (1 << 4), 12 => 0x1f, _ => 0 }
    }
    fn statics(&self, c: u16, f: u8) -> &[Static] { if f == 0 && c == 5 { &WIPE } else { &[] } }
    fn part(&self, r: u16, p: u8) -> Option<Part> {
        (r == 0x4001 && p == 0).then_some(Part {
            ext: 0, layer: layer::L6, op: Pop::RemoveAll, arg: 0, p: 0, t: 0, from_regs: false, cda: false,
            filter: Pf { types_any: LAND, ctl: Rel::Any, ..Pf::default() },
        })
    }
    fn ability(&self, c: u16, f: u8, i: u8) -> Option<Ability<'_>> { (f == 0).then(|| self.ab(c, i)).flatten() }
    fn features(&self) -> Features { Features { flex_mana: self.flex, ..Features::default() } }
    fn plain_mana_word(&self, c: u16, f: u8, i: u8) -> Option<Option<(u32, u8)>> {
        self.pre.then(|| self.ability(c, f, i).and_then(|ab| plain_ability_word(&ab, false).map(|w| (w, ab.identity))))
    }
    fn plain_mana_multi(&self, c: u16, f: u8, mut want: u8, sid: u8) -> Option<Option<(u32, u8)>> {
        if !self.pre { return None; }
        let (mut w0, mut mask) = (0u32, 0u8);
        while f == 0 && want != 0 {
            let i = want.trailing_zeros() as u8;
            want &= want - 1;
            let Some(ab) = self.ab(c, i) else { return Some(None) };
            let Some(w) = plain_ability_word(&ab, false).filter(|&w| w != u32::MAX) else { return Some(None) };
            if ab.identity != 0 && sid & ab.identity == 0 { continue; }
            if mask == 0 { w0 = w; }
            mask |= 1u8 << mana::ty(mana::key_of(w));
        }
        Some((f == 0).then_some((w0, mask)))
    }
}

#[rustfmt::skip]
fn measure(board: &[u16], cmdr: Option<u16>, pre: bool, flex: bool) -> (Vec<u32>, Vec<u32>, [u32; mana::CELLS], [bool; 5]) {
    let (mut g, mut d, mut x) = (Box::new(n4::Store::EMPTY), Box::new(n4::Derived::ZERO), Box::new(Scratch::ZERO));
    g.set_rng(&Xoshiro256::from_seed(42));
    let deck = [1u16; 40];
    let (decks, lists) = ([&deck[..]; 4], [cmdr.as_slice(), &[], &[], &[]]);
    let (b, mut src, mut log) = (Book::new(pre, flex), StoreRng, ());
    let mut env = Env::new(&mut src, &b, &mut *x);
    let mut cx = Ctx::<NoJournal, (), n4::Store, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
    commander::start_with(&mut cx, &Setup { decks: &decks, life: 40, format: 0 }, &lists, Options::DEFAULT).unwrap();
    let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
    for (k, &c) in board.iter().enumerate() {
        let batch = cx.batch().unwrap();
        let o = cx.emit_with(&Event::zone_move(batch, 300 + k as u32, bf, Cause::Create).with_b(u32::from(c)), &[]).unwrap();
        cx.g.slots[o.slot as usize].set_controller(0);
    }
    let (mut b1, mut b2) = ([0u32; 64], [0u32; 64]);
    let (n1, n2) = {
        let (mut s1, mut s2) = (legal::Sink::all(&mut b1), legal::Sink::all(&mut b2));
        activate::list(&mut cx, 0, class::MANA, &mut s1);
        activate::list_paying(&mut cx, 0, &mut s2);
        (s1.count() as usize, s2.count() as usize)
    };
    let sup = potential(&mut cx, 0);
    let p = [0, 1, 2, 3, 4].map(|c| { let mut n = [0u8; 8]; n[c] = 1; pays(&sup, &n, 0) });
    (b1[..n1].to_vec(), b2[..n2].to_vec(), sup.cells, p)
}

#[test]
#[rustfmt::skip]
fn plain_mana_word_and_multi_parity() {
    let book = Book::new(true, true);
    let g = book.tap(&W[4], 0);
    assert_eq!(plain_ability_word(&g, false), Some(W[4][0]));
    assert_eq!(plain_ability_word(&g, true), None);
    assert_eq!(plain_ability_word(&book.tap(&W[4], 16), false), Some(W[4][0]));
    assert_eq!(plain_ability_word(&book.tap(&W[5], 0), false), Some(u32::MAX));
    let bad = [
        Ability { tap: false, ..g }, Ability { mana: false, ..g },
        Ability { cost: [1, 0, 0, 0, 0, 0, 0, 0], ..g }, Ability { costs: &ONE_LEG, ..g },
        Ability { zone: 1, ..g }, Ability { effect: Spell { timing: Timing::Sorcery, ..g.effect }, ..g },
        Ability { effect: Spell { targets: &ONE_TGT, ..g.effect }, ..g },
    ];
    for ab in bad { assert_eq!(plain_ability_word(&ab, false), None); }
    let cases: &[(&[u16], Option<u16>, bool)] = &[
        (&[1], None, false), (&[1, 1], None, false), (&[3], Some(10), false),
        (&[3, 1, 1], Some(10), false), (&[4, 1], None, false), (&[1, 3, 5], Some(12), false),
        (&[6, 1, 1], None, false),
        (&[1, 1], None, true), (&[2], None, true), (&[3], None, true),
        (&[3], Some(10), true), (&[3], Some(11), true), (&[3], Some(12), true),
        (&[3, 2, 1], Some(11), true), (&[4, 1], None, true), (&[1, 2, 3, 5], Some(12), true),
        (&[6, 1, 1], None, true),
    ];
    for &(b, c, f) in cases { assert_eq!(measure(b, c, true, f), measure(b, c, false, f)); }
    assert_eq!(measure(&[3], None, true, true).3, [false; 5]);
    assert_eq!(measure(&[3], Some(10), true, true).3, [false, false, false, false, true]);
    assert_eq!(measure(&[3], Some(11), true, true).3, [false, true, false, false, true]);
    assert_eq!(measure(&[3], Some(12), true, true).3, [true; 5]);
}

#[test]
fn autopay_collect_skips_painland_and_memoizes_basics() {
    use gx_core::control::cast::autopay::plan::{self, Cand, MAX_CANDS};
    let book = Book::new(true, false);
    // Painland still classifies as plain_ability_word (has no flow ops), but
    // autopay Rule 1 must reject it because LOSE_LIFE is a side effect.
    assert_eq!(plain_ability_word(&book.pain_tap(&W[4]), false), Some(W[4][0]));
    let run = |pre: bool| {
        let (mut g, mut d, mut x) = (
            Box::new(n4::Store::EMPTY),
            Box::new(n4::Derived::ZERO),
            Box::new(Scratch::ZERO),
        );
        g.set_rng(&Xoshiro256::from_seed(42));
        let deck = [1u16; 40];
        let decks = [&deck[..]; 4];
        let lists: [&[u16]; 4] = [&[]; 4];
        let (b, mut src, mut log) = (Book::new(pre, false), StoreRng, ());
        let mut env = Env::new(&mut src, &b, &mut *x);
        let mut cx =
            Ctx::<NoJournal, (), n4::Store, StoreRng>::new(&mut *g, &mut *d, &mut log, &mut env);
        commander::start_with(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 40,
                format: 0,
            },
            &lists,
            Options::DEFAULT,
        )
        .unwrap();
        let bf = pack_dest(zone::battlefield(4), Pos::Bottom);
        for (k, &c) in [1u16, 6, 1, 1].iter().enumerate() {
            let batch = cx.batch().unwrap();
            let o = cx
                .emit_with(
                    &Event::zone_move(batch, 300 + k as u32, bf, Cause::Create).with_b(u32::from(c)),
                    &[],
                )
                .unwrap();
            cx.g.slots[o.slot as usize].set_controller(0);
        }
        let mut out = [Cand::EMPTY; MAX_CANDS];
        let n = plan::collect(&mut cx, 0, None, &mut out).unwrap();
        out[..n].to_vec()
    };
    let a = run(true);
    let b = run(false);
    assert_eq!(a, b);
    assert_eq!(a.len(), 3, "three basic lands collected; painland excluded");
}

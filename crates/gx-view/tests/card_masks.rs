//! `CardMasks`, `Program::card_masks` forwarding, and `ce::statics` parity.

gx_alloc::install!();

use core::cell::Cell;
use gx_compile::layout::types::CREATURE;
use gx_state::event::{Event, EventKind as K, emit, emit::{RECORD_WORDS, ce_flag, dur, record_to_words}};
use gx_state::{journal::NoJournal, scratch::n4::Scratch, store::{d06_layers::CeRecord, n4}, zone::{self, Cause, Pos, pack_dest}};
use gx_view::{ce::part::{CardMasks, Face, Filter, Op, Part, Program, Rel, Static, copy_val, layer}, chars, derive::{self, Buffer, ViewId}};

const STATICS_BITS: [u64; 2] = [1 << 2, 1 << 3];
const OTHER_BITS: [u64; 1] = [1 << 5];
const ANTHEM: [Static; 1] = [Static { routine: 2, parts: 1, zones: 0 }];

struct Prog { masked: bool, calls: Cell<u32> }

impl Program for Prog {
    fn face(&self, c: u16, _: u8) -> Face { Face { types: CREATURE, power: 2, toughness: 2, name: u32::from(c), ..Face::default() } }
    fn statics(&self, c: u16, _: u8) -> &[Static] { self.calls.set(self.calls.get() + 1); if c == 2 { &ANTHEM } else { &[] } }
    fn part(&self, r: u16, i: u8) -> Option<Part> {
        let base = Part { ext: 0, layer: layer::L7C, op: Op::ModPt, arg: 0, p: 1, t: 1, from_regs: false, cda: false, filter: Filter { self_only: false, types_any: CREATURE, ctl: Rel::You, other: false, attached: false } };
        match (r, i) { (2, 0) => Some(base), (3, 0) => Some(Part { layer: layer::L1A, op: Op::Copy, p: 0, t: 0, filter: Filter::SELF, ..base }), _ => None }
    }
    fn card_masks(&self) -> Option<CardMasks<'_>> {
        self.masked.then_some(CardMasks { player_rules: &OTHER_BITS, cost_mods: &OTHER_BITS, special_hand: &OTHER_BITS, any_player: &OTHER_BITS, yard_cast: &OTHER_BITS, statics: &STATICS_BITS })
    }
}

struct Wrap(Prog);
impl Program for Wrap { gx_view::forward_program!(self => &self.0); }

#[test]
fn card_masks_has_and_program_forwarding() {
    assert!(!CardMasks::has(&[], 0));
    let bits = [1u64 | (1u64 << 63), 1u64 | (1u64 << 1) | (1u64 << 63)];
    assert!([0u16, 63, 64, 65, 127].into_iter().all(|c| CardMasks::has(&bits, c)));
    assert!([1u16, 66, 128, u16::MAX].into_iter().all(|c| !CardMasks::has(&bits, c)));
    let (inner, w) = (Prog { masked: true, calls: Cell::new(0) }, Wrap(Prog { masked: true, calls: Cell::new(0) }));
    for p in [&w as &dyn Program, &(&inner as &dyn Program)] {
        let m = p.card_masks().expect("card_masks forwarded");
        assert!(CardMasks::has(m.statics, 2) && CardMasks::has(m.statics, 67) && !CardMasks::has(m.statics, 1));
        assert!([m.player_rules, m.cost_mods, m.special_hand, m.any_player, m.yard_cast].into_iter().all(|b| CardMasks::has(b, 5)));
    }
}

fn pull_board(masked: bool, with_copy: bool) -> (Vec<(i16, i16)>, u32) {
    let (mut g, mut d, mut w) = (Box::new(n4::Store::EMPTY), Box::new(n4::Derived::ZERO), Box::new(Scratch::ZERO));
    let (to, mut objs) = (pack_dest(zone::battlefield(n4::N), Pos::Bottom), [0u32; 3]);
    for (i, card) in (if with_copy { [1u16, 1, 1] } else { [1u16, 2, 1] }).into_iter().enumerate() {
        let slot = g.alloc_slot().expect("slot");
        emit::<NoJournal, (), n4::Store>(&mut g, &mut d, &mut (), &Event::zone_move(0, u32::from(slot), to, Cause::Create).with_b(u32::from(card)), &[]).unwrap();
        objs[i] = g.obj(slot).expect("live").to_u32();
    }
    if with_copy {
        let mut r = CeRecord { src: objs[1], scope: objs[1], routine: 3, regs: copy_val::to_regs(copy_val::pack(2, 0, 0)), dur_kind: dur::END_OF_TURN, ..CeRecord::ZERO };
        r.set_flags(ce_flag::LOCKED);
        let mut payload = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut payload));
        emit::<NoJournal, (), n4::Store>(&mut g, &mut d, &mut (), &Event::new(K::CeAdd, 0).with_c(0), &payload).unwrap();
    }
    let prog = Prog { masked, calls: Cell::new(0) };
    derive::pull(&*g, &mut *d, &prog, &mut *w, ViewId::Chars).unwrap();
    let v = d.view();
    ((0..3).map(|i| { let e = chars::get(&v, i).expect("entry"); (e.power, e.toughness) }).collect(), prog.calls.get())
}

#[test]
fn ce_statics_parity_and_copy_safety() {
    let ((u, uc), (m, mc)) = (pull_board(false, false), pull_board(true, false));
    assert_eq!((u, m), (vec![(3, 3); 3], vec![(3, 3); 3]));
    assert!(mc < uc, "masked scan skips non-static cards");
    assert_eq!((pull_board(true, true).0, pull_board(false, true).0), (vec![(3, 3); 3], vec![(3, 3); 3]));
}

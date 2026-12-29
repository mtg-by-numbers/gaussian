//! Parity, redaction, sensitivity, and zero-alloc tests for the P1.2
//! `SeatView` fast paths:
//! - [`SeatView::for_each_object_full`] bit-for-bit parity with `objects()` + `object_extra()`;
//! - [`SeatView::card_of`] bit-for-bit parity with `object_at(at).map(|o| o.card)`;
//! - [`SeatView::has_copy_ce`] parity with `continuous_effects` layer-1a copy entries;
//! - [`SeatView::state_hash`] redaction invariance (under hidden permutations and
//!   revealed-hand reordering) and sensitivity to every visible game mutation.

gx_alloc::install!();

use gx_core::control::{DecisionKind, Topic};
use gx_core::legal::{class, code};
use gx_core::marks::link;
use gx_encode::kit::{permute, restore};
use gx_encode::view::{Board, Object, ObjectExtra, Pending, SeatView};
use gx_prog::subtype_kinds::ty as card_ty;
use gx_state::event::emit::{
    RECORD_WORDS, cast_as, ce_flag, ce_scope, dur, face_change, record_to_words, with_protector,
};
use gx_state::event::{EmitStore as _, Event, EventKind as K, SEAT_NONE, emit, mana, push_ability};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::n4::{Derived, N, Store};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{
    Face, Filter, Op, Part, Program, Static, copy_val, face_down, layer, layout, zone_bit,
};
use gx_view::chars::{self, ch_flag, kw};
use gx_view::derive::Buffer;
use gx_view::sba_cand::ty;

const BEAR: u16 = 1;
const DFC: u16 = 2;
const LORD: u16 = 3;
const SECRET: u16 = 4;
const CDA_CARD: u16 = 5;
const SPELL: u16 = 6;
const SUB_GOBLIN: u16 = 41;
const SUB_WARRIOR: u16 = 42;

const ST_LORD: [Static; 2] = [
    Static {
        routine: 200,
        parts: 1,
        zones: 0,
    },
    Static {
        routine: 201,
        parts: 1,
        zones: 0,
    },
];
const ST_CDA: [Static; 1] = [Static {
    routine: 202,
    parts: 1,
    zones: zone_bit::ALL,
}];

struct FastProg;

impl Program for FastProg {
    fn layout(&self, card: u16) -> u8 {
        if card == DFC {
            layout::MODAL
        } else {
            layout::NORMAL
        }
    }

    fn face(&self, card: u16, face: u8) -> Face {
        match (card, face) {
            (BEAR, _) => Face {
                types: ty::CREATURE,
                supertypes: ty::LEGENDARY,
                power: 2,
                toughness: 3,
                mana_value: 2,
                colours: 0b00010,
                keywords: kw::FLYING,
                name: 1,
                ..Face::default()
            },
            (DFC, 1) => Face {
                types: ty::CREATURE,
                power: 4,
                toughness: 5,
                mana_value: 4,
                name: 21,
                ..Face::default()
            },
            (LORD, _) => Face {
                types: ty::ENCHANTMENT,
                mana_value: 3,
                name: 3,
                ..Face::default()
            },
            (SECRET, _) => Face {
                types: ty::CREATURE,
                supertypes: ty::LEGENDARY,
                power: 7,
                toughness: 7,
                mana_value: 7,
                name: 4,
                ..Face::default()
            },
            (SPELL, _) => Face {
                types: card_ty::INSTANT,
                mana_value: 1,
                colours: 0b01000,
                name: 6,
                ..Face::default()
            },
            _ => Face {
                types: ty::CREATURE,
                power: 2,
                toughness: 2,
                mana_value: 2,
                name: u32::from(card),
                ..Face::default()
            },
        }
    }

    fn subtypes(&self, card: u16, _: u8) -> gx_prog::filter::Subtypes {
        match card {
            BEAR => [SUB_GOBLIN, 0, 0, 0, 0, 0],
            _ => [0; gx_prog::filter::SUBTYPE_CELLS],
        }
    }

    fn subtype_types(&self, id: u16) -> u16 {
        match id {
            SUB_GOBLIN | SUB_WARRIOR => ty::CREATURE,
            _ => 0,
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            LORD => &ST_LORD,
            CDA_CARD => &ST_CDA,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        let p = |l, op, arg, pt, cda, filter| Part {
            ext: 0,
            layer: l,
            op,
            arg,
            p: pt,
            t: pt,
            from_regs: false,
            cda,
            filter,
        };
        let creatures = Filter {
            types_any: ty::CREATURE,
            ..Filter::default()
        };
        let d = Filter::default();
        let cant_untap = u64::from(ch_flag::spare::CANT_UNTAP) << ch_flag::RULE_SPARE_SHIFT;
        let by_tough = u64::from(ch_flag::spare::TOUGHNESS_DAMAGE) << ch_flag::RULE_SPARE_SHIFT;
        Some(match routine {
            200 => p(layer::L4, Op::AddSubtypes, u64::from(SUB_WARRIOR), 0, false, creatures),
            201 => p(layer::L6, Op::Rule, by_tough, 0, false, creatures),
            202 => p(layer::L7A, Op::SetPt, 0, 6, true, Filter { self_only: true, ..d }),
            203 => p(layer::L6, Op::Rule, cant_untap, 0, false, d),
            204 => p(layer::L1A, Op::Copy, 0, 0, false, d),
            205 => p(layer::L7C, Op::ModPt, 0, 2, false, d),
            _ => return None,
        })
    }
}

struct World {
    g: Box<Store>,
    d: Box<Derived>,
    x: Box<Scratch>,
    ce_id: u32,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(Store::EMPTY),
            d: Box::new(Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            ce_id: 0,
        }
    }

    fn em(&mut self, ev: Event, payload: &[u16]) {
        emit::<NoJournal, (), Store>(&mut self.g, &mut self.d, &mut (), &ev, payload).unwrap();
    }

    fn mk(&mut self, slot: u32, z: u8, owner: u8, card: u16) -> u32 {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b(u32::from(card) | (u32::from(owner) << 24));
        self.em(ev, &[]);
        self.g.obj(slot as u16).expect("live").to_u32()
    }

    fn add_ce(&mut self, rec: CeRecord, locked: &[usize]) {
        const SW: usize = gx_state::store::n4::S / 32;
        let mut p = [0u16; RECORD_WORDS + 2 * SW];
        assert!(record_to_words(&rec, &mut p));
        let len = if locked.is_empty() {
            RECORD_WORDS
        } else {
            let mut w = [0u32; SW];
            for &s in locked {
                w[s / 32] |= 1u32 << (s % 32);
            }
            for (i, word) in w.into_iter().enumerate() {
                p[RECORD_WORDS + 2 * i] = word as u16;
                p[RECORD_WORDS + 2 * i + 1] = (word >> 16) as u16;
            }
            RECORD_WORDS + 2 * SW
        };
        let k = self.ce_id;
        self.ce_id += 1;
        self.em(Event::new(K::CeAdd, 0).with_c(k), &p[..len]);
    }

    fn pull(&mut self) {
        chars::pull(&*self.g, &mut *self.d, &FastProg, &mut *self.x).expect("pull");
    }

    fn rebuild(&mut self) {
        *self.d = Derived::ZERO;
        self.pull();
    }
}

fn ce_rec(src: u32, scope: u32, routine: u16, layer: u8, ctl: u8) -> CeRecord {
    let mut r = CeRecord::ZERO;
    r.src = src;
    r.scope = scope;
    r.routine = routine;
    r.layer = layer;
    r.dur_kind = dur::INDEFINITE;
    r.set_controller(ctl);
    r
}

fn complex_world(with_copy: bool) -> World {
    let mut w = World::new();
    let bf = zone::battlefield(N);

    // Battlefield permanents: known bear (0), aura attached to 0 (1), lord (2),
    // face-down permanent owned by seat 1 (3), DFC permanent (4).
    let o0 = w.mk(0, bf, 0, BEAR);
    let o1 = w.mk(1, bf, 0, LORD);
    let _o2 = w.mk(2, bf, 0, LORD);
    let o3 = w.mk(3, bf, 1, SECRET);
    let o4 = w.mk(4, bf, 2, DFC);

    w.g.slots[0].damage = 2;
    w.g.slots[0].status |= status::TAPPED;
    w.g.slots[0].cmdr = with_protector(1, Some(1));
    w.g.facts[0] = 0x1234_5678_9ABC_DEF0;
    w.g.slots[1].attached = o0;
    w.em(
        Event::new(K::SetFace, 0)
            .with_a(o4)
            .with_c(2)
            .with_cause(face_change::CLASS_LEVEL),
        &[],
    );
    w.em(
        Event::new(K::SetFace, 0)
            .with_a(o4)
            .with_c(1)
            .with_cause(face_change::SOLVE),
        &[],
    );
    w.em(
        Event::new(K::TurnFaceDown, 0)
            .with_a(o3)
            .with_cause(face_down::CLOAK),
        &[],
    );
    w.g.facts[3] = 0xDEAD_BEEF;

    // Inline + spilled counters on slot 0.
    for kind in 1..=5u32 {
        w.em(
            Event::new(K::AddCounters, 0)
                .with_seat(SEAT_NONE)
                .with_a(o0)
                .with_c(kind | ((kind + 1) << 8)),
            &[],
        );
    }

    // Stack: normal spell (slot 10), face-down spell (slot 11), activated ability (slot 12).
    let sp = w.mk(10, zone::hand(0), 0, SPELL);
    w.em(
        Event::new(K::PushSpell, 0)
            .with_seat(0)
            .with_a(sp)
            .with_b(77)
            .with_c(u32::from(cast_as::HALF) << 8),
        &[],
    );
    w.g.slots[10].cast_x = 3;

    let fd_sp = w.mk(11, zone::hand(1), 1, SECRET);
    w.em(
        Event::new(K::PushSpell, 0)
            .with_seat(1)
            .with_a(fd_sp)
            .with_b(88)
            .with_c(u32::from(cast_as::FACE_DOWN) << 8),
        &[],
    );
    w.g.slots[11].known = 1 << 1;
    w.g.slots[11].cast_x = 5;

    w.em(
        Event::new(K::PushAbility, 0)
            .with_seat(0)
            .with_a(12)
            .with_b(o0)
            .with_c(99)
            .with_flags(push_ability::ACTIVATED_FLAG),
        &[],
    );

    // Exile (public + hidden), command, graveyards, own hand.
    w.mk(20, zone::exile(N), 0, BEAR);
    w.mk(21, zone::exile(N), 1, SECRET);
    w.g.slots[21].status |= status::FACE_DOWN;
    w.g.slots[21].known = 1 << 1;
    w.mk(22, zone::command(N), 0, BEAR);
    for s in 0..N {
        w.mk(30 + s as u32, zone::graveyard(s), s as u8, BEAR + (s as u16 % 3));
    }
    w.mk(40, zone::hand(0), 0, SPELL);
    w.mk(41, zone::hand(0), 0, BEAR);

    // Seat 1 hand: 2 hidden + 2 revealed to seat 0 (plus a hidden CDA).
    w.mk(50, zone::hand(1), 1, SECRET);
    w.mk(51, zone::hand(1), 1, BEAR);
    w.g.slots[51].known |= 1 << 0;
    w.mk(52, zone::hand(1), 1, CDA_CARD);
    w.mk(53, zone::hand(1), 1, SPELL);
    w.g.slots[53].known |= 1 << 0;

    // Libraries (own & opponent), with 1 known card in seat 0's library.
    w.mk(60, zone::library(0), 0, BEAR);
    w.mk(61, zone::library(0), 0, SPELL);
    w.g.slots[61].known |= 1 << 0;
    w.mk(62, zone::library(0), 0, DFC);
    w.mk(63, zone::library(1), 1, SECRET);
    w.mk(64, zone::library(1), 1, CDA_CARD);

    // Continuous effects: cant_untap on o0, locked pump on o0 + hidden lib slot 63.
    w.add_ce(ce_rec(o1, o0, 203, layer::L6, 0), &[]);
    let mut pump = ce_rec(o1, ce_scope::SET, 205, layer::L7C, 0);
    pump.regs = [2, 2, 0];
    w.add_ce(pump, &[0, 63]);
    if with_copy {
        let mut cp = ce_rec(o0, o4, 204, layer::L1A, 0);
        cp.set_flags(ce_flag::COPY);
        cp.regs = copy_val::to_regs(copy_val::pack(BEAR, 0, 0));
        w.add_ce(cp, &[]);
    }

    // Object marks + chosen mark on o0.
    w.em(
        Event::new(K::LinkSet, 0)
            .with_a(o0)
            .with_b(u32::from(link::CHOSEN_TYPE) | (u32::from(SUB_GOBLIN) << 16)),
        &[],
    );
    w.em(
        Event::new(K::LinkSet, 0)
            .with_a(o0)
            .with_b(u32::from(link::FORETOLD) | ((1u32 | (4 << 3)) << 16)),
        &[],
    );

    w.pull();
    w
}

#[test]
fn for_each_object_full_and_card_of_match_reference_bit_for_bit_zero_alloc() {
    for with_copy in [false, true] {
        let mut w = complex_world(with_copy);
        for with_chars in [false, true] {
            for seat in 0..N as u8 {
                let cv = with_chars.then(|| w.d.view());
                let v = SeatView::new(Board::new(&mut *w.g, cv), seat);

                let ref_pairs: Vec<(Object, ObjectExtra)> = v
                    .objects()
                    .map(|o| {
                        let ex = v.object_extra(o.at).expect("extra");
                        (o, ex)
                    })
                    .collect();
                assert!(!ref_pairs.is_empty());

                let mut fused_pairs = Vec::with_capacity(ref_pairs.len());
                let armed = gx_alloc::check::arm();
                v.for_each_object_full(|o, ex| fused_pairs.push((o, ex)));
                assert_eq!(
                    armed.disarm(),
                    0,
                    "for_each_object_full must not allocate"
                );
                assert_eq!(
                    fused_pairs, ref_pairs,
                    "parity mismatch (with_copy={with_copy}, with_chars={with_chars}, seat={seat})"
                );

                // Verify `cant_untap` and `by_toughness` were actually exercised when chars attached.
                if with_chars {
                    assert!(fused_pairs[0].0.by_toughness);
                    assert!(fused_pairs[0].1.cant_untap);
                }

                // Verify `card_of` bit-for-bit parity + zero-alloc for every position + out-of-range.
                let count = v.object_count();
                let armed = gx_alloc::check::arm();
                for at in 0..=(count + 2) as u16 {
                    assert_eq!(
                        v.card_of(at),
                        v.object_at(at).map(|o| o.card),
                        "card_of({at}) mismatch for seat {seat}"
                    );
                }
                assert_eq!(armed.disarm(), 0, "card_of must not allocate");
            }
        }
    }
}

#[test]
fn has_copy_ce_matches_continuous_effects_and_is_zero_alloc() {
    let mut w_no = complex_world(false);
    let mut w_yes = complex_world(true);

    // Without chars attached: always false.
    {
        let v = SeatView::new(Board::new(&mut *w_yes.g, None), 0);
        let armed = gx_alloc::check::arm();
        assert!(!v.has_copy_ce());
        assert_eq!(armed.disarm(), 0);
    }

    for (w, want) in [(&mut w_no, false), (&mut w_yes, true)] {
        for seat in 0..N as u8 {
            let v = SeatView::new(Board::new(&mut *w.g, Some(w.d.view())), seat);
            let mut slow = false;
            v.continuous_effects(|c| {
                if c.layer == layer::L1A {
                    slow = true;
                }
            });
            let armed = gx_alloc::check::arm();
            let fast = v.has_copy_ce();
            assert_eq!(armed.disarm(), 0, "has_copy_ce must not allocate");
            assert_eq!(fast, want, "seat {seat}");
            assert_eq!(fast, slow, "seat {seat} parity with continuous_effects");
        }
    }
}

/// How many faces an object under a copy effect has itself (`chars::copied`, CR 707.8a) tells a copy from
/// its card. It is the engine's own: no seat's view is another with it than without.
#[test]
fn no_seat_is_shown_the_faces_a_copy_has_itself() {
    const DFC_AS_BEAR: usize = 4;
    let mut w = complex_world(true);
    let copied = |w: &World| chars::copied(&chars::get(&w.d.view(), DFC_AS_BEAR).expect("a row"));
    assert_ne!(copied(&w), 0, "the copy effect applies");
    let codes = [code(class::PASS, 0)];
    let shown = |w: &mut World| -> Vec<_> {
        (0..N as u8)
            .map(|seat| {
                let v = SeatView::new(Board::new(&mut *w.g, Some(w.d.view())), seat);
                let rows: Vec<(Object, ObjectExtra)> = (v.objects())
                    .map(|o| (o, v.object_extra(o.at).expect("extra")))
                    .collect();
                (rows, v.state_hash(&priority_pending(seat, &codes)))
            })
            .collect()
    };
    let with = shown(&mut w);
    // The controller has the low half of the byte, the faces the high one.
    let row = ChEntry::SIZE * DFC_AS_BEAR;
    let at = (row..row + ChEntry::SIZE)
        .find(|&at| {
            w.d.chars[at] ^= 0xF0;
            let other = copied(&w);
            w.d.chars[at] ^= 0xF0;
            other != copied(&w)
        })
        .expect("a byte of the row holds them");
    w.d.chars[at] &= 0x0F;
    assert_eq!(copied(&w), 0, "they are gone");
    assert!(with == shown(&mut w), "a seat sees it");
}

fn priority_pending(answerer: u8, codes: &[u32]) -> Pending<'_> {
    Pending {
        kind: DecisionKind::Priority,
        topic: Topic::Plain,
        answerer,
        frame: 0,
        codes,
        names: &[],
        name_count: 0,
        facts: None,
        wanted: None,
    }
}

#[test]
fn state_hash_obeys_redaction_and_detects_every_visible_change() {
    let mut w = complex_world(true);
    let codes = [code(class::PASS, 0), code(class::CAST, 40)];
    let p0 = priority_pending(0, &codes);

    // 1. Determinism and zero allocation.
    let base_hash = {
        let v = SeatView::new(Board::new(&mut *w.g, Some(w.d.view())), 0);
        let armed = gx_alloc::check::arm();
        let h1 = v.state_hash(&p0);
        let h2 = v.state_hash(&p0);
        assert_eq!(armed.disarm(), 0, "state_hash must not allocate");
        assert_eq!(h1, h2);
        h1
    };

    // 2. Redaction invariance under `kit::permute` (shuffles opponent hand/library
    //    cards & order, own hidden library, and hidden face-down card identities).
    for seed in 1..=5u64 {
        let undo = permute(&mut *w.g, 0, seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        w.rebuild();
        let h_perm = SeatView::new(Board::new(&mut *w.g, Some(w.d.view())), 0).state_hash(&p0);
        restore(&mut *w.g, &undo);
        w.rebuild();
        assert_eq!(
            h_perm, base_hash,
            "hidden permutation seed {seed} must not change state_hash"
        );
    }

    // 3. Reordering seat 1's hand (including swapping the two revealed cards 51 and 53)
    //    must keep seat 0's state_hash identical.
    {
        let z1 = zone::hand(1);
        let rev_hand = |g: &mut Store| {
            let r = g.regions();
            let h = r.zones[usize::from(r.index[usize::from(z1)])];
            let start = usize::from(h.start);
            let len = usize::from(h.len);
            assert_eq!(len, 4);
            r.order[start..start + len].reverse();
        };
        rev_hand(&mut w.g);
        w.rebuild();
        let h_rev = SeatView::new(Board::new(&mut *w.g, Some(w.d.view())), 0).state_hash(&p0);
        rev_hand(&mut w.g);
        w.rebuild();
        assert_eq!(
            h_rev, base_hash,
            "reordering opponent hand (even with multiple revealed cards) must not change hash"
        );
    }

    // 4. NotAnswerer pending codes must not leak into another seat's hash.
    {
        let other_a = [code(class::PASS, 0)];
        let other_b = [code(class::PASS, 0), code(class::CAST, 50)];
        let v0 = SeatView::new(Board::new(&mut *w.g, Some(w.d.view())), 0);
        let ha = v0.state_hash(&priority_pending(1, &other_a));
        let hb = v0.state_hash(&priority_pending(1, &other_b));
        assert_eq!(ha, hb, "non-answerer legal codes must not leak");
    }

    // 5. Sensitivity: every visible change must yield a distinct hash.
    let mut distinct: Vec<(&'static str, (u64, u64))> = vec![("base", base_hash)];

    let mut check_mut = |label: &'static str, f: &dyn Fn(&mut World), p: &Pending<'_>| {
        let mut w2 = complex_world(true);
        f(&mut w2);
        w2.rebuild();
        let h = SeatView::new(Board::new(&mut *w2.g, Some(w2.d.view())), 0).state_hash(p);
        assert_ne!(h, base_hash, "{label} must change state_hash");
        for &(prev_label, prev_h) in &distinct {
            assert_ne!(h, prev_h, "{label} collided with {prev_label}");
        }
        distinct.push((label, h));
    };

    check_mut("visible card id", &|w| w.g.slots[0].card = DFC, &p0);
    check_mut(
        "tapped bit",
        &|w| w.g.slots[0].status &= !status::TAPPED,
        &p0,
    );
    check_mut("seat life", &|w| w.g.seats[0].life = 19, &p0);
    check_mut(
        "seat mana pool",
        &|w| {
            let word = mana::word(mana::key(0, 1, 0), 1);
            w.g.seats[0].mana_pool[..4].copy_from_slice(&word.to_le_bytes());
        },
        &p0,
    );
    check_mut(
        "inline counter",
        &|w| {
            let o0 = w.g.obj(0).unwrap().to_u32();
            w.em(
                Event::new(K::AddCounters, 0)
                    .with_seat(SEAT_NONE)
                    .with_a(o0)
                    .with_c(1 | (1 << 8)),
                &[],
            );
        },
        &p0,
    );
    check_mut(
        "spilled counter",
        &|w| {
            let o0 = w.g.obj(0).unwrap().to_u32();
            w.em(
                Event::new(K::AddCounters, 0)
                    .with_seat(SEAT_NONE)
                    .with_a(o0)
                    .with_c(5 | (1 << 8)),
                &[],
            );
        },
        &p0,
    );
    check_mut("stack item cast_x", &|w| w.g.slots[10].cast_x = 9, &p0);
    check_mut(
        "revealed opponent hand card",
        &|w| w.g.slots[51].card = DFC,
        &p0,
    );
    check_mut(
        "known library card",
        &|w| w.g.slots[61].card = DFC,
        &p0,
    );
    check_mut("attachment removed", &|w| w.g.slots[1].attached = 0, &p0);
    check_mut("turn number", &|w| w.g.turn_plan.turn_no = 5, &p0);

    // Legal action difference.
    let codes_pass_only = [code(class::PASS, 0)];
    let p_pass = priority_pending(0, &codes_pass_only);
    check_mut("legal action list", &|_| {}, &p_pass);
}

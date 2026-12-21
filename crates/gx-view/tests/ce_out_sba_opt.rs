//! Unit tests for `CE_OUT` generation word and `sba_cand` legend-gate /
//! `has_start_engines` / `statics_off_field` optimizations.

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE};
use gx_state::event::emit::{RECORD_WORDS, record_to_words};
use gx_state::event::{Event, EventKind as K, SEAT_NONE, emit};
use gx_state::journal::{Journal, NoJournal};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    Face, Filter, Op, Part, Program, Rel, Static, attach, layer, static_cond,
};
use gx_view::derive::{self, Buffer, Pull, ViewId};
use gx_view::{chars, sba_cand};

struct Prog;

const LIFE_PUMP: [Static; 1] = [Static {
    routine: 6,
    parts: 1,
    zones: 0,
}];

const CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

const fn part(layer: u8, op: Op, p: i16, t: i16, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg: 0,
        p,
        t,
        from_regs: false,
        cda: false,
        filter,
    }
}

static EMPTY_OFF_FIELD: [u64; 1] = [0];

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            2 | 3 => Face {
                types: CREATURE,
                supertypes: sba_cand::ty::LEGENDARY,
                power: 3,
                toughness: 3,
                name: 20,
                ..Face::default()
            },
            4 => Face {
                types: ARTIFACT,
                attach: attach::EQUIPMENT,
                name: 4,
                ..Face::default()
            },
            _ => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            },
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            6 => &LIFE_PUMP,
            _ => &[],
        }
    }
    fn statics_off_field(&self) -> Option<&[u64]> {
        Some(&EMPTY_OFF_FIELD)
    }
    fn has_static_conds(&self) -> bool {
        true
    }
    fn has_start_engines(&self) -> bool {
        false
    }
    fn static_cond(&self, card: u16, _face: u8, i: u8) -> u8 {
        if card == 6 && i == 0 {
            static_cond::LIFE_AT_LEAST
        } else {
            static_cond::NONE
        }
    }
    fn static_cond_arg(&self, card: u16, _face: u8, i: u8) -> (u16, u8) {
        if card == 6 && i == 0 { (0, 25) } else { (0, 0) }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (6, 0) => part(
                layer::L7C,
                Op::ModPt,
                2,
                2,
                Filter {
                    ctl: Rel::You,
                    ..CREATURES
                },
            ),
            (101, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, 0, Filter::SELF)
            },
            _ => return None,
        })
    }
}

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> u32 {
    emit::<J, (), St>(g, d, &mut (), &ev, p)
        .expect("emit")
        .to_u32()
}

fn create(g: &mut St, d: &mut Dv, id: u32, card: u32, seat: u8, z: u8) -> u32 {
    let ev = Event::zone_move(0, id, pack_dest(z, Pos::Bottom), Cause::Create)
        .with_b(card | u32::from(seat) << 24);
    em::<NoJournal>(g, d, ev, &[])
}

#[test]
fn ce_out_keeps_dependents_fresh_on_quiet_ce_and_tracks_dynamic_life() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let bf = zone::battlefield(N);

    let bear = create(&mut g, &mut d, 1, 1, 0, bf);
    let bear_slot = usize::from(gx_state::store::ObjRef::from_u32(bear).slot);
    let eq = create(&mut g, &mut d, 2, 4, 0, bf);
    em::<NoJournal>(&mut g, &mut d, Event::gain_life(0, 0, 20, 0), &[]);
    for v in [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand] {
        derive::pull(&*g, &mut *d, &Prog, &mut *w, v).unwrap();
    }

    // `Attach` bumps `ATTACH` (read by Ce, Chars, SbaCand — NOT TrigIndex/ReplIndex).
    // `ce::refresh` is quiet, so `CE_OUT` must NOT bump and `TrigIndex` stays fresh.
    let ce_out_before =
        d.generations[4 * derive::CE_OUT_WORD..4 * derive::CE_OUT_WORD + 4].to_vec();
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::Attach, 0).with_a(eq).with_b(bear),
        &[],
    );
    derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars).unwrap();
    assert_eq!(
        &d.generations[4 * derive::CE_OUT_WORD..4 * derive::CE_OUT_WORD + 4],
        ce_out_before.as_slice(),
        "quiet ce refresh must not bump CE_OUT"
    );
    assert!(
        derive::fresh_by_mask(&*d, ViewId::TrigIndex),
        "quiet ce refresh must keep TrigIndex in fresh_mask"
    );
    assert_eq!(
        derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::TrigIndex).unwrap(),
        Pull::Fresh,
        "TrigIndex stays Fresh across quiet ce refresh"
    );

    // Adding a LIFE_AT_LEAST(25) static MUST bump CE_OUT.
    create(&mut g, &mut d, 3, 6, 0, bf);
    derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars).unwrap();
    assert_ne!(
        &d.generations[4 * derive::CE_OUT_WORD..4 * derive::CE_OUT_WORD + 4],
        ce_out_before.as_slice(),
        "adding a static must bump CE_OUT"
    );
    assert_eq!(
        chars::get(&d.view(), bear_slot).unwrap().power,
        2,
        "life 20 < 25"
    );

    // Raise seat 0 life to 26: `ce` is quiet (walk-time condition), yet `chars`
    // MUST still re-walk via `dynamic::refresh`.
    em::<NoJournal>(&mut g, &mut d, Event::gain_life(0, 0, 6, 0), &[]);
    derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars).unwrap();
    assert_eq!(
        chars::get(&d.view(), bear_slot).unwrap().power,
        4,
        "life 26 >= 25 pumps creature even when ce is quiet"
    );
}

#[test]
fn sba_cand_legend_gate_skips_damage_but_rebuilds_on_control_ce() {
    gx_alloc::alone!();
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let bf = zone::battlefield(N);

    let leg_a = create(&mut g, &mut d, 1, 2, 0, bf);
    let leg_b = create(&mut g, &mut d, 2, 3, 1, bf);
    let c = sba_cand::pull(&*g, &mut *d, &Prog, &mut *w).unwrap();
    assert_eq!(
        c.summary() & (1 << sba_cand::obj::LEGEND),
        0,
        "different controllers: no legend group"
    );

    #[cfg(debug_assertions)]
    let probes_before = sba_cand::group_probes();
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::DamageDealt, 0)
            .with_seat(SEAT_NONE)
            .with_a(leg_a)
            .with_c(1),
        &[],
    );
    sba_cand::pull(&*g, &mut *d, &Prog, &mut *w).unwrap();
    #[cfg(debug_assertions)]
    assert_eq!(
        sba_cand::group_probes(),
        probes_before,
        "damage to a legend must not probe or rebuild legend_groups"
    );

    let mut rec = CeRecord {
        src: leg_b,
        scope: leg_b,
        routine: 101,
        ..CeRecord::ZERO
    };
    rec.set_controller(0);
    let mut p = [0u16; 192];
    assert!(record_to_words(&rec, &mut p));
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::new(K::CeAdd, 0).with_c(0),
        &p[..RECORD_WORDS],
    );
    let c = sba_cand::pull(&*g, &mut *d, &Prog, &mut *w).unwrap();
    assert_ne!(
        c.summary() & (1 << sba_cand::obj::LEGEND),
        0,
        "CE control change must trigger legend_groups rebuild"
    );

    let mut full = Box::new(Dv::ZERO);
    sba_cand::pull(&*g, &mut *full, &Prog, &mut *w).unwrap();
    assert_eq!(d.sba_cand, full.sba_cand, "sba_cand byte parity");
    assert_eq!(
        d.mana_potential[..gx_view::act_sets::bytes(N, S)],
        full.mana_potential[..gx_view::act_sets::bytes(N, S)],
        "act_sets byte parity"
    );
    // Verify `ce::build::sort` numbers entries in walk order (order == index).
    let v = d.view();
    for (i, e) in gx_view::ce::entries(&v).enumerate() {
        assert_eq!(usize::from(e.order), i, "ce entry order matches index");
    }
}

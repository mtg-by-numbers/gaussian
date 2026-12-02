//! The derive fixes of the #216 review (F2 to F9), each reproduced first:
//! dependency closures, seat bits past eight seats, mismatched regions,
//! full refreshes from zero, the chars epoch slot, and dirty-bit taking per
//! side (docs/hld/06-layers.md "Data"; 09 "Refresh"; 05 "Flow"; D4, D11).
//! F1 is in `layer_walk.rs` (`pull_with_nothing_dirty_does_no_work`).

gx_alloc::install!();

use gx_state::event::facet;
use gx_state::event::{EmitDerived, Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::{n4 as s4, n8 as s8};
use gx_state::store::{n4, n8};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{self, Buffer, DeriveError, Facts, NoProgram, Pull, Source, ViewId};
use gx_view::{chars, sba_cand};
use std::sync::{Mutex, MutexGuard};

static SCRATCH4: Mutex<s4::Scratch> = Mutex::new(s4::Scratch::ZERO);
static SCRATCH8: Mutex<s8::Scratch> = Mutex::new(s8::Scratch::ZERO);
fn sc4() -> MutexGuard<'static, s4::Scratch> {
    SCRATCH4.lock().unwrap_or_else(|e| e.into_inner())
}
fn sc8() -> MutexGuard<'static, s8::Scratch> {
    SCRATCH8.lock().unwrap_or_else(|e| e.into_inner())
}

/// F2: `cast_cand` pulls `mana_potential` first (05 "Flow").
#[test]
fn cast_cand_depends_on_mana_potential() {
    let c = derive::closure(ViewId::CastCand);
    assert_ne!(c & ViewId::ManaPotential.bit(), 0);
    assert_ne!(c & ViewId::Chars.bit(), 0);
}

/// F3: a seat past the eighth never shifts a u8 out of range.
#[test]
fn seat_bits_past_eight_seats_do_not_overflow() {
    let g = Box::new(n8::Store::EMPTY);
    let f = g.facts();
    let wide = Facts { n: 12, ..f };
    for seat in 0..16 {
        assert_eq!(
            sba_cand::seat_bits(&wide, seat) == 0,
            seat >= 8 || g.seats.get(seat).is_none_or(|s| s.life > 0)
        );
    }
    assert_eq!(derive::seat_bit(8), 0);
    assert_eq!(derive::seat_bit(7), 0x80);
}

/// F4: a store and `derived` of different seat counts is an error, and the
/// view stays unbuilt (no generation written).
#[test]
fn mismatched_buffers_are_an_error() {
    let g = Box::new(n4::Store::EMPTY);
    let mut d = Box::new(n8::Derived::ZERO);
    let mut d4 = Box::new(n4::Derived::ZERO);
    let armed = gx_alloc::check::arm();
    assert_eq!(
        derive::pull(&*g, &mut *d, &NoProgram, &mut *sc8(), ViewId::SbaCand),
        Err(DeriveError::Mismatch)
    );
    assert_eq!(derive::view_generation(&*d, ViewId::SbaCand), 0);
    assert_eq!(
        derive::pull(&*g, &mut *d4, &NoProgram, &mut *sc8(), ViewId::Chars),
        Err(DeriveError::Mismatch),
        "a Scratch of another slot count"
    );
    assert_eq!(armed.disarm(), 0);
}

/// F5: a full refresh (a new epoch) rebuilds `sba_cand` from zero: stale
/// bytes of seats past N and of unbuilt checks do not survive.
#[test]
fn full_refresh_rebuilds_from_zero() {
    let g = Box::new(n4::Store::EMPTY);
    let mut d = Box::new(n4::Derived::ZERO);
    d.sba_cand.fill(0xff);
    let armed = gx_alloc::check::arm();
    let v = sba_cand::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
    assert_eq!(v.seat_sets(), sba_cand::recompute(&*g));
    assert_eq!(v.summary() & !sba_cand::seat_summary_mask(), 0);
    assert!(d.sba_cand.iter().skip(4).all(|&b| b == 0 || b == 0x0f));
    assert_eq!(armed.disarm(), 0);
}

/// F8: the chars epoch has its own view-generation slot, past the views,
/// and a slot whose 16-bit `gen` wraps bumps it, so (epoch, gen) only goes
/// up (06 "Data", D11).
#[test]
fn chars_epoch_bumps_when_a_slot_gen_wraps() {
    const { assert!(derive::CHARS_EPOCH >= derive::COUNT && derive::CHARS_EPOCH < 16) };
    let mut g = Box::new(n4::Store::EMPTY);
    let mut d = Box::new(n4::Derived::ZERO);
    let to = pack_dest(zone::battlefield(n4::N), Pos::Bottom);
    let ev = Event::zone_move(0, 0, to, Cause::Create).with_b(1);
    emit::<NoJournal, (), n4::Store>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    let o = g.obj(0).unwrap().to_u32();
    let armed = gx_alloc::check::arm();
    chars::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
    let start = chars::version(&d.view(), 0);
    let mut last = start;
    for i in 0..65_536u32 {
        let k = if i % 2 == 0 {
            EventKind::Tap
        } else {
            EventKind::Untap
        };
        emit::<NoJournal, (), n4::Store>(&mut g, &mut d, &mut (), &Event::new(k, 0).with_a(o), &[])
            .unwrap();
        chars::pull(&*g, &mut *d, &NoProgram, &mut *sc4()).unwrap();
        let now = chars::version(&d.view(), 0);
        assert!(now > last, "step {i}: {now:?} after {last:?}");
        last = now;
    }
    assert_eq!(last.0, start.0 + 1);
    assert_eq!(derive::chars_epoch(&*d), start.0 + 1);
    assert_eq!(armed.disarm(), 0);
}

/// F9: a stale slot reader does not hold back seat dirty bits, and a view
/// never built holds back nothing.
#[test]
fn takeable_keeps_slot_and_seat_inputs_apart() {
    let mut d = Box::new(n4::Derived::ZERO);
    let r = d.regions();
    // Nothing built yet: every view may take everything it reads.
    assert_eq!(
        derive::takeable(&r, ViewId::Ce, facet::ZONE, false),
        facet::ZONE
    );
    assert_eq!(
        derive::takeable(&r, ViewId::SbaCand, facet::LIFE, true),
        facet::LIFE
    );
    let g = Box::new(n4::Store::EMPTY);
    let armed = gx_alloc::check::arm();
    assert!(matches!(
        chars::pull(&*g, &mut *d, &NoProgram, &mut *sc4()),
        Ok(Pull::Refreshed { .. })
    ));
    assert_eq!(armed.disarm(), 0);
    // chars built, then made stale by a ZONE bump: ce may not take ZONE slot
    // bits, but a seat-side ZONE reader would not be held back by chars.
    let mut r = d.regions();
    r.bump(facet::ZONE);
    assert_eq!(derive::takeable(&r, ViewId::Ce, facet::ZONE, false), 0);
    assert_eq!(
        derive::takeable(&r, ViewId::Ce, facet::ZONE, true),
        facet::ZONE
    );
}

/// F7: reads go through a shared borrow; `view_generation` needs no `&mut`.
#[test]
fn reads_take_a_shared_borrow() {
    let d = Box::new(n4::Derived::ZERO);
    let v = d.view();
    let w = d.view();
    assert_eq!(v.view_generation(0), w.view_generation(0));
    assert_eq!(derive::view_generation(&*d, ViewId::Chars), 0);
    assert_eq!(chars::get(&v, n4::S), None);
}

/// Every `ViewId` variant has a `SPECS` row at its discriminant index, and
/// `ViewId::spec` returns that exact row.
#[test]
fn view_id_spec_matches_specs_table() {
    assert_eq!(derive::SPECS.len(), derive::COUNT);
    for (i, s) in derive::SPECS.iter().enumerate() {
        assert_eq!(s.id as usize, i);
        assert_eq!((s.deps as u32) >> i, 0);
        assert!(s.built || s.inputs() == 0);
    }
    for v in ViewId::ALL {
        let Some(row) = derive::SPECS.get(v as usize) else {
            panic!("missing SPECS row for {v:?}");
        };
        let got = v.spec();
        assert_eq!(row.id, v);
        assert_eq!(got.id, row.id);
        assert_eq!(got.name, row.name);
        assert_eq!(got.deps, row.deps);
        assert_eq!(got.slot_inputs, row.slot_inputs);
        assert_eq!(got.seat_inputs, row.seat_inputs);
        assert_eq!(got.built, row.built);
    }
}

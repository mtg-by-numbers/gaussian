//! One `Rows` in `Scratch` (#464, first half): layout sizes and offsets,
//! behavioural parity across `answer_frame`, APNAP in-place sort equivalence,
//! and nested `take_repl` refusal.

gx_alloc::install!();

use core::mem::{offset_of, size_of};

use gx_core::act::{self, Acted, Proposal, observe::NoObserve};
use gx_core::control::replace as rframe;
use gx_core::control::{Ctx, Env, FrameKind, StoreRng};
use gx_core::exec::damage;
use gx_core::replace::{self, Chosen, DECLINE, MAX_ROWS, ReplError, Rows};
use gx_state::event::{Event, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::{self, REPL_ROWS, REPL_SET_WORDS, Scratch};
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{NoProgram, PullCx, Work};
use gx_view::repl_index::{self, Bits, stub};

type St = n4::Store;
type Dv = n4::Derived;

struct Log(Box<[Event; 512]>, usize);

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.0.get_mut(self.1) {
            *e = *ev;
        }
        self.1 += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
}

fn fnv1a_log(log: &Log) -> (usize, u64) {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for ev in &log.0[..log.1] {
        for b in ev.to_bytes() {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    (log.1, h)
}

fn store_hash(g: &St) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mix = |h: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *h ^= u64::from(b);
            *h = h.wrapping_mul(0x0100_0000_01b3);
        }
    };
    mix(&mut h, &g.header.batch_next.to_le_bytes());
    for s in &g.seats {
        mix(&mut h, &s.life.to_le_bytes());
    }
    for sl in &g.slots[..16] {
        mix(&mut h, &sl.damage.to_le_bytes());
        mix(&mut h, &[sl.zone]);
        mix(&mut h, &sl.incarnation.to_le_bytes());
    }
    for sh in &g.shields[..4] {
        mix(&mut h, &sh.remaining.to_le_bytes());
        mix(&mut h, &sh.recipient.to_le_bytes());
    }
    mix(&mut h, &g.control.used.to_le_bytes());
    mix(&mut h, &g.frames[..usize::from(g.control.used)]);
    h
}

/// (a) `Scratch<4, 640>` and `Scratch<8, 1280>` hold `repl_ev` and
/// `repl_applied` right after `zeta` (21,504 B total) and match the updated
/// ledger totals.
#[test]
fn scratch_repl_region_size_and_offsets() {
    assert_eq!(REPL_ROWS, MAX_ROWS);
    assert_eq!(REPL_ROWS, 384);
    assert_eq!(REPL_SET_WORDS, 5);
    assert_eq!(size_of::<[Event; REPL_ROWS]>(), 6_144);
    assert_eq!(size_of::<[[u64; REPL_SET_WORDS]; REPL_ROWS]>(), 15_360);
    assert_eq!(size_of::<Scratch<4, 640>>(), 166_424);
    assert_eq!(size_of::<Scratch<8, 1280>>(), 304_544);

    let z_size = size_of::<[[u16; 64]; 5]>();
    let off4_ev = offset_of!(scratch::n4::Scratch, repl_ev);
    let off4_app = offset_of!(scratch::n4::Scratch, repl_applied);
    assert_eq!(off4_ev, offset_of!(scratch::n4::Scratch, zeta) + z_size);
    assert_eq!(off4_app, off4_ev + 6_144);
    assert_eq!(size_of::<scratch::n4::Scratch>() - off4_ev, 21_504);

    let off8_ev = offset_of!(scratch::n8::Scratch, repl_ev);
    let off8_app = offset_of!(scratch::n8::Scratch, repl_applied);
    assert_eq!(off8_ev, offset_of!(scratch::n8::Scratch, zeta) + z_size);
    assert_eq!(off8_app, off8_ev + 6_144);
    assert_eq!(size_of::<scratch::n8::Scratch>() - off8_ev, 21_504);
}

/// (b) Behavioural: a batch of 3 damage rows with a contested/optional shield
/// beside two damage replacements answered through `answer_frame` leaves the
/// exact same store hash, log hash, and frames as origin/main.
#[test]
fn three_damage_rows_with_optional_replacement_matches_origin_main() {
    // Expected values captured on origin/main fcf531c2.
    const EXP_FRAME0: (u16, u16) = (8, 0);
    const EXP_MID0: (u64, (usize, u64)) =
        (11_671_040_139_267_400_248, (6, 18_365_784_404_021_223_803));
    const EXP_FRAME1: (u16, u16) = (8, 0);
    const EXP_MID1: (u64, (usize, u64)) =
        (9_793_719_781_602_899_554, (8, 2_801_791_899_830_567_522));
    const EXP_FRAME2: (u16, u16) = (8, 0);
    const EXP_DONE: (u16, u16, u8) = (0, 8, 9);
    // Updated from 25 to 29 log rows after #3607 PR 2 added per-object
    // turn-history Designate rows (1 victim + 3 sources) after damage emit.
    const EXP_END: (u64, (usize, u64), u16, i32, u16) = (
        11_979_473_261_637_078_841,
        (29, 7_414_760_642_781_863_465),
        8,
        20,
        0,
    );

    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    for s in 0..4 {
        g.seats[s].life = 20;
    }
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(scratch::n4::Scratch::ZERO);
    let mut log = Log(Box::new([Event::ZERO; 512]), 0);

    {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(&mut g, &mut d, &mut log, &mut env);
        cx.push(FrameKind::Melee, 0, &[]).unwrap();
    }

    let mut next = 0u16;
    let mut create = |card: u16, owner: u8| -> ObjRef {
        let slot = next;
        next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        let r = emit::<Full, Log, St>(&mut g, &mut d, &mut log, &ev, &[]).unwrap();
        g.slots[r.slot as usize].set_controller(owner);
        r
    };

    let src_a = create(10, 0);
    let src_b = create(11, 2);
    let src_c = create(12, 3);
    let target = create(stub::DOUBLE_PREVENT_ONE, 1);

    g.shields[0] = Shield {
        recipient: target.to_u32(),
        source: 0,
        remaining: 3,
        bits_controller: 1,
        ..Shield::ZERO
    };
    g.shields_free[0] &= !1;
    let p = Proposal {
        events: &[
            damage(src_a.to_u32(), target.to_u32(), 2, false),
            damage(src_b.to_u32(), target.to_u32(), 3, false),
            damage(src_c.to_u32(), target.to_u32(), 4, false),
        ],
        own: &[],
        payload: &[],
    };
    let armed = gx_alloc::check::arm();
    let acted0 = act::act_observed::<Full, Log, St, _>(
        &mut g,
        &mut d,
        &mut log,
        &mut PullCx::new(&NoProgram, &mut *x),
        p,
        &mut NoObserve,
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    let frame0 = match acted0 {
        Acted::Suspended { frame, batch } => (frame, batch),
        other => panic!("expected suspension, got {other:?}"),
    };
    assert_eq!(frame0, EXP_FRAME0);
    assert_eq!((store_hash(&g), fnv1a_log(&log)), EXP_MID0);

    let cands0 = {
        let (mut src, mut dummy) = (StoreRng, ());
        let mut env = Env::new(&mut src, &NoProgram, &mut *x);
        let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(&mut g, &mut d, &mut dummy, &mut env);
        let f = cx.top().unwrap();
        let mut m = rframe::choices(&mut *g, f);
        let mut out = Vec::new();
        while let Some(i) = repl_index::first(&m) {
            repl_index::remove(&mut m, i);
            out.push(i as u16);
        }
        out
    };
    assert_eq!(cands0.len(), 3, "expected 3 candidates: {cands0:?}");

    fn answer(
        g: &mut St,
        d: &mut Dv,
        log: &mut Log,
        x: &mut scratch::n4::Scratch,
        chosen: Chosen,
    ) -> Acted {
        let armed = gx_alloc::check::arm();
        let out = rframe::answer_chosen::<Full, Log, St, StoreRng>(
            g,
            d,
            log,
            &mut Env::new(&mut StoreRng, &NoProgram, x),
            chosen,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0);
        out
    }

    let acted1 = answer(
        &mut g,
        &mut d,
        &mut log,
        &mut x,
        Chosen {
            entry: cands0[2],
            amount: 1,
        },
    );
    let frame1 = match acted1 {
        Acted::Suspended { frame, batch } => (frame, batch),
        other => panic!("expected suspension after answer 1, got {other:?}"),
    };
    assert_eq!(frame1, EXP_FRAME1);
    assert_eq!((store_hash(&g), fnv1a_log(&log)), EXP_MID1);

    let acted2 = answer(
        &mut g,
        &mut d,
        &mut log,
        &mut x,
        Chosen {
            entry: cands0[0],
            amount: 0,
        },
    );
    let frame2 = match acted2 {
        Acted::Suspended { frame, batch } => (frame, batch),
        other => panic!("expected suspension at row 1, got {other:?}"),
    };
    assert_eq!(frame2, EXP_FRAME2);

    let acted3 = answer(
        &mut g,
        &mut d,
        &mut log,
        &mut x,
        Chosen {
            entry: DECLINE | cands0[2],
            amount: 0,
        },
    );
    assert!(matches!(acted3, Acted::Suspended { .. }), "{acted3:?}");

    let acted4 = answer(
        &mut g,
        &mut d,
        &mut log,
        &mut x,
        Chosen {
            entry: cands0[1],
            amount: 0,
        },
    );
    assert!(matches!(acted4, Acted::Suspended { .. }), "{acted4:?}");

    let acted5 = answer(
        &mut g,
        &mut d,
        &mut log,
        &mut x,
        Chosen {
            entry: cands0[2],
            amount: 0,
        },
    );
    assert!(matches!(acted5, Acted::Suspended { .. }), "{acted5:?}");

    let acted6 = answer(
        &mut g,
        &mut d,
        &mut log,
        &mut x,
        Chosen {
            entry: cands0[0],
            amount: 0,
        },
    );
    let done = match acted6 {
        Acted::Done {
            batch,
            emitted,
            result,
        } => (batch, emitted, result),
        other => panic!("expected Done, got {other:?}"),
    };
    assert_eq!(done, EXP_DONE);
    assert_eq!(
        (
            store_hash(&g),
            fnv1a_log(&log),
            g.slots[target.slot as usize].damage,
            g.seats[1].life,
            g.shields[0].remaining,
        ),
        EXP_END
    );
}

/// (c) The in-place APNAP sort matches the reference copy sort on 100
/// deterministic shuffles of up to 12 rows with random applied sets.
#[test]
fn apnap_in_place_sort_matches_copy_sort() {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(scratch::n4::Scratch::ZERO);
    for seat in 0..4u8 {
        let ev = Event::zone_move(
            0,
            u32::from(seat),
            pack_dest(zone::battlefield(4), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(stub::DRAW_TWO) | u32::from(seat) << 24);
        let r = emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
        g.slots[r.slot as usize].set_controller(seat);
    }

    let mut rng = Xoshiro256::from_seed(0x0464_a9a9_1234_5678);
    for trial in 0..100u32 {
        let active = (rng.next_u64() % 4) as u8;
        g.turn_plan.active = active;
        let n = 2 + (rng.next_u64() % 11) as usize; // 2..=12
        let mut init_ev = Vec::with_capacity(n);
        let mut init_app = Vec::with_capacity(n);
        for i in 0..n {
            let seat = (rng.next_u64() % 4) as u8;
            let ev = Event::draw(0, seat, (i as u32) + trial * 16);
            // Keep entries 0..4 unset so every seat's DRAW_TWO hears its row.
            let mut app: Bits = [0; 5];
            app[0] = rng.next_u64() & !0xFu64;
            for w in &mut app[1..] {
                *w = rng.next_u64();
            }
            init_ev.push(ev);
            init_app.push(app);
        }

        // Reference copy sort (stable by APNAP rank).
        let rank_of = |ev: &Event| -> u8 {
            let s = usize::from(ev.seat());
            ((s + 4 - usize::from(active)) % 4) as u8
        };
        let mut exp_ev = Vec::with_capacity(n);
        let mut exp_app = Vec::with_capacity(n);
        for k in 0..4u8 {
            for i in 0..n {
                if rank_of(&init_ev[i]) == k {
                    exp_ev.push(init_ev[i]);
                    exp_app.push(init_app[i]);
                }
            }
        }

        let mut pcx = PullCx::new(&NoProgram, &mut *x);
        let buf = pcx.work.take_repl().expect("repl buffer present");
        let mut rows = Rows::over(buf);
        for i in 0..n {
            rows.push(init_ev[i]).unwrap();
            rows.set_applied(i, init_app[i]).unwrap();
        }
        rows.result = (trial as u8) & 0x0F;
        let want_result = rows.result;

        let armed = gx_alloc::check::arm();
        replace::apnap_order(&mut *g, &mut *d, &mut pcx, &mut rows).unwrap();
        assert_eq!(armed.disarm(), 0, "apnap_order allocated on trial {trial}");

        assert_eq!(rows.n, n, "trial {trial}: row count changed");
        assert_eq!(rows.result, want_result, "trial {trial}: result changed");
        assert_eq!(rows.rows(), exp_ev.as_slice(), "trial {trial}: ev mismatch");
        for (i, &want_app) in exp_app.iter().enumerate() {
            assert_eq!(
                rows.applied_of(i),
                want_app,
                "trial {trial} row {i}: applied set mismatch"
            );
        }
        pcx.work.put_repl(rows.into_buf());
    }
}

/// #1994: a four-seat Commander combat stalled at 225 staged rows against 184.
/// The buffer holds that batch and the peak measured since, with room over.
#[test]
fn a_225_row_batch_stages_without_a_stall() {
    let mut x = Box::new(scratch::n4::Scratch::ZERO);
    let mut wp = x.work();
    let mut rows = Rows::over(wp.take_repl().expect("repl buffer present"));
    for i in 0..225 {
        assert_eq!(rows.push(Event::ZERO), Ok(()), "row {i}");
    }
    assert_eq!(rows.n, 225);
    wp.put_repl(rows.into_buf());
}

/// (d) Nested `take_repl` on `WorkParts` returns `None`, and putting the
/// buffer back makes it available again.
#[test]
fn work_parts_nested_take_returns_none_until_put_back() {
    let mut x = Box::new(scratch::n4::Scratch::ZERO);
    let mut wp = x.work();
    let buf = wp.take_repl().expect("first take succeeds");
    assert_eq!(buf.ev.len(), MAX_ROWS);
    assert_eq!(buf.applied.len(), MAX_ROWS);
    assert!(
        wp.take_repl().is_none(),
        "nested take while buffer is held must return None"
    );
    assert_eq!(
        wp.take_repl()
            .map(Rows::over)
            .ok_or(ReplError::Staging)
            .err(),
        Some(ReplError::Staging)
    );
    wp.put_repl(buf);
    let buf2 = wp.take_repl().expect("take succeeds again after put_repl");
    wp.put_repl(buf2);
}

/// (d, release) When the Scratch replacement buffer is already held, phase 1
/// returns `ReplError::Staging` (a counted capacity stall).
#[cfg(not(debug_assertions))]
#[test]
fn nested_act_returns_staging_stall_in_release() {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(scratch::n4::Scratch::ZERO);
    let mut pcx = PullCx::new(&NoProgram, &mut *x);
    let held = pcx.work.take_repl().expect("hold buffer");
    let res = act::act::<NoJournal, (), St>(
        &mut *g,
        &mut *d,
        &mut (),
        &mut pcx,
        &[damage(0, 1, 2, false)],
        &[],
        &[],
    );
    pcx.work.put_repl(held);
    assert!(
        matches!(res, Err(act::ActError::Replace(ReplError::Staging))),
        "expected Staging stall on nested Rows, got {res:?}"
    );
}

/// (d, debug) When the Scratch replacement buffer is already held, phase 1
/// trips the `debug_assert!(false, "nested Rows")` guard.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "nested Rows")]
fn nested_act_trips_debug_assert() {
    let mut g = Box::new(St::EMPTY);
    g.header.seat_fields[0] = 4;
    let mut d = Box::new(Dv::ZERO);
    let mut x = Box::new(scratch::n4::Scratch::ZERO);
    let mut pcx = PullCx::new(&NoProgram, &mut *x);
    let _held = pcx.work.take_repl().expect("hold buffer");
    let _ = act::act::<NoJournal, (), St>(
        &mut *g,
        &mut *d,
        &mut (),
        &mut pcx,
        &[damage(0, 1, 2, false)],
        &[],
        &[],
    );
}

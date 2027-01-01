//! A world dealt after other worlds equals one dealt fresh, field for field
//! (06 "Incremental behaviour", `chars::adopt`, `ce::relocate`): over random
//! boards with cards in every seat's hand, library and graveyard, among them
//! cards whose static works in some of those zones and not in others (CR
//! 604.3, 113.6b), one `Redeal` that deals root after root, seat after seat,
//! gives the stores and every view that a new `Redeal` gives, that a deal with
//! every row marked gives, and that a rebuild of the world's store from zero
//! gives. The stand-in cards are numbered, not named.

gx_alloc::install!();

use gx_search::determinise::{Redeal, Refused, world_seed};
use gx_search::seat::root::{Lists, SeatRoot};
use gx_state::event::emit;
use gx_state::event::{Event, EventKind};
use gx_state::fork::n4 as fk;
use gx_state::journal::{NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::{CeEntry, ChEntry};
use gx_state::store::n4::{Derived as Dv, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer, zone_bit};
use gx_view::chars;
use gx_view::derive::{self, Buffer, ViewId};

const N: usize = 4;

/// Vanilla cards 1 and 3; 2 sets its own size in every zone, 5 and 6 have a
/// static that works in a hand and in a library alone, 7 sets its size in a
/// graveyard alone, 8 in a hand or a library.
const CDA_ALL: [Static; 1] = stat(10, zone_bit::ALL);
const IN_HAND: [Static; 1] = stat(11, zone_bit::HAND);
const IN_LIBRARY: [Static; 1] = stat(12, zone_bit::LIBRARY);
const IN_YARD: [Static; 1] = stat(13, zone_bit::GRAVEYARD);
const IN_BOTH: [Static; 1] = stat(14, zone_bit::HAND | zone_bit::LIBRARY);

const fn stat(routine: u16, zones: u8) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones,
    }]
}

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            power: card as i16,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            2 => &CDA_ALL,
            5 => &IN_HAND,
            6 => &IN_LIBRARY,
            7 => &IN_YARD,
            8 => &IN_BOTH,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let cda = matches!(routine, 10 | 13 | 14);
        ((10..=14).contains(&routine) && i == 0).then_some(Part {
            ext: 0,
            layer: layer::L7A,
            op: Op::SetPt,
            arg: 0,
            p: routine as i16,
            t: 7,
            from_regs: false,
            cda,
            filter: Filter::SELF,
        })
    }
}

/// A board's store and its `derived`, every view pulled.
/// With `rich`, cards 5 to 8 too; else the cards 1 to 3 only, where a card
/// that sets its size can move with its entry (`relocate`).
fn board(rng: &mut u64, rich: bool) -> (Box<St>, Box<Dv>) {
    let pool: &[u32] = if rich { &[1, 1, 3, 2, 5, 6, 7, 8] } else { &[1, 1, 1, 3, 3, 3, 2] };
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let mut at = 0;
    for z in 0..3 * N as u8 {
        let n = match z % 3 {
            0 => 4 + next(rng) % 6,
            1 => 1 + next(rng) % 5,
            _ => next(rng) % 4,
        };
        for _ in 0..n {
            let card = pool[next(rng) as usize % pool.len()];
            let seat = u32::from(z) / 3;
            let ev = Event::zone_move(0, at, pack_dest(z, Pos::Bottom), Cause::Create)
                .with_b(card | seat << 24);
            emit::emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).expect("emit");
            at += 1;
        }
    }
    pull(&g, &mut d, &mut Box::new(Scratch::ZERO));
    (g, d)
}

fn next(s: &mut u64) -> u32 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    (*s >> 32) as u32
}

fn pull(g: &St, d: &mut Dv, w: &mut Scratch) {
    for v in [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand] {
        derive::pull(g, d, &Prog, w, v).expect("built");
    }
}

/// What a read of `derived` holds, copied out, `gen`, `changed` and the effect
/// numbers aside (they count a buffer's history and a rebuild's order).
fn snapshot(d: &Dv) -> (Vec<ChEntry>, Vec<Vec<u8>>) {
    let v = d.view();
    let rows = (0..S)
        .map(|s| {
            let mut e = chars::get(&v, s).unwrap_or(ChEntry::ZERO);
            (e.r#gen, e.changed) = (0, 0);
            e
        })
        .collect();
    let mut ce = d.ce_entries.to_vec();
    for e in ce.as_chunks_mut::<{ CeEntry::SIZE }>().0 {
        e[core::mem::offset_of!(CeEntry, effect)..][..2].fill(0);
    }
    let parts = [
        ce,
        d.ce_orders.to_vec(),
        d.trig_index.to_vec(),
        d.repl_index.to_vec(),
        d.sba_cand.to_vec(),
    ];
    (rows, parts.into())
}

fn same(a: (&St, &mut Dv), b: (&St, &mut Dv), w: &mut Scratch, what: &str) {
    assert!(fk::live_eq(a.0, b.0), "{what}: the stores differ");
    pull(a.0, a.1, w);
    pull(b.0, b.1, w);
    let (x, y) = (snapshot(a.1), snapshot(b.1));
    assert!(x.0 == y.0, "{what}: the rows differ");
    for (i, name) in ["ce_entries", "ce_orders", "trig", "repl", "sba"]
        .into_iter()
        .enumerate()
    {
        assert!(x.1[i] == y.1[i], "{what}: {name} differs");
    }
}

fn rebuilt(g: &St, w: &mut Scratch) -> Box<Dv> {
    let mut d = Box::new(Dv::ZERO);
    pull(g, &mut d, w);
    d
}

/// Random deals of random boards, each against a fresh `Redeal`, a `Redeal`
/// that marks every row, and a rebuild; the first `Redeal` is the one that
/// dealt every world before.
#[test]
fn a_world_dealt_after_worlds_equals_one_dealt_fresh() {
    let mut rng = 0x9e37_79b9_7f4a_7c15u64;
    let mut w = Box::new(Scratch::ZERO);
    let mut used = Redeal::new();
    let (mut worlds, mut moved) = (0, 0);
    for b in 0..40u32 {
        let (g, d) = board(&mut rng, b % 2 == 0);
        for seat in 0..N as u8 {
            for k in 0..3 {
                let ws = world_seed(u64::from(b), k) ^ u64::from(seat);
                let mk = || (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                let ((mut ag, mut ad), (mut bg, mut bd), (mut cg, mut cd)) = (mk(), mk(), mk());
                let mut marking = Redeal::new();
                marking.set_move_rows(false);
                let x = used.world(&g, &d, &mut ag, &mut ad, seat, ws);
                let y = Redeal::new().world(&g, &d, &mut bg, &mut bd, seat, ws);
                let z = marking.world(&g, &d, &mut cg, &mut cd, seat, ws);
                let (Ok(x), Ok(_), Ok(_)) = (x, y, z) else {
                    continue;
                };
                worlds += 1;
                moved += x.rows_moved;
                let what = format!("board {b} seat {seat} world {k}");
                same((&ag, &mut ad), (&bg, &mut bd), &mut w, &format!("{what}, fresh"));
                same((&ag, &mut ad), (&cg, &mut cd), &mut w, &format!("{what}, marked"));
                let mut rd = rebuilt(&ag, &mut w);
                same((&ag, &mut ad), (&ag, &mut rd), &mut w, &format!("{what}, rebuilt"));
            }
        }
    }
    assert!(worlds > 0 && moved > 0, "{worlds} worlds, {moved} rows moved");
}

/// The same through a seat root and its cached deal (`Redeal::world_of`): the
/// `Redeal` that has dealt other roots against one that has dealt nothing.
#[test]
fn a_world_of_a_seat_root_dealt_after_worlds_equals_one_dealt_fresh() {
    let mut rng = 0x2545_f491_4f6c_dd1du64;
    let mut w = Box::new(Scratch::ZERO);
    let (mut used, mut sr) = (Redeal::new(), SeatRoot::new());
    let (mut worlds, mut moved) = (0, 0);
    for b in 0..40u32 {
        let (g, d) = board(&mut rng, b % 2 == 0);
        for seat in 0..N as u8 {
            if sr
                .of((&g, &d), seat, Lists::Exact, &Prog, &mut w)
                .is_err()
            {
                continue;
            }
            for k in 0..3 {
                let ws = world_seed(u64::from(b), k) ^ u64::from(seat);
                let mk = || (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                let ((mut ag, mut ad), (mut bg, mut bd)) = (mk(), mk());
                let x = used.world_of(&sr, &mut ag, &mut ad, seat, ws);
                let y = Redeal::new().world_of(&sr, &mut bg, &mut bd, seat, ws);
                let (Ok(x), Ok(_)) = (x, y) else { continue };
                worlds += 1;
                moved += x.rows_moved;
                let what = format!("board {b} seat {seat} world {k}");
                same((&ag, &mut ad), (&bg, &mut bd), &mut w, &format!("{what}, fresh"));
                let mut rd = rebuilt(&ag, &mut w);
                same((&ag, &mut ad), (&ag, &mut rd), &mut w, &format!("{what}, rebuilt"));
            }
        }
    }
    assert!(worlds > 0 && moved > 0, "{worlds} worlds, {moved} rows moved");
}

/// When a redeal moves every dealt row (`rows_marked == 0`), `TrigIndex`,
/// `ReplIndex`, and `SbaCand` stay fresh (no rebuild on `derive::pull`) and
/// match a full rebuild from `Derived::ZERO` byte-for-byte; and `world_of`
/// (reusing `SeatRoot`'s cached sorted units and pin sets) matches a direct
/// `Redeal::world` on the seat root bit-for-bit, including non-zero `base` and
/// mixed `origin` subgames.
#[test]
fn redeal_keeps_trig_repl_sba_fresh_and_matches_rebuild() {
    let mut rng = 0x517c_c1b7_2722_0a95u64;
    let mut w = Box::new(Scratch::ZERO);
    let (mut sr, mut cached) = (SeatRoot::new(), Redeal::new());
    let mut checked_fresh = 0u32;
    for b in 0..24u32 {
        let (mut g, mut d) = board(&mut rng, false);
        // For half the boards, reveal all libraries (b < 6) or all hands
        // (6..12) so every hidden card shares one zone per owner and every
        // deal moves 100% of rows (`rows_marked == 0`), exercising
        // `adopt::adopted`'s keep-fresh path end-to-end.
        if b < 12 {
            let reveal_zone_mod = if b < 6 { 1 } else { 0 };
            for s in g.slots.iter_mut().take(usize::from(g.header.slot_high)) {
                if usize::from(s.zone) < 3 * N && s.zone % 3 == reveal_zone_mod {
                    s.known = 0xFF;
                }
            }
            pull(&g, &mut d, &mut w);
        }
        // Exercise both the `u64` fast path and the `u128` general path
        // (non-zero `base`, mixed `origin`).
        if b % 6 == 4 {
            for s in g.slots.iter_mut().take(usize::from(g.header.slot_high)) {
                if s.card == 3 {
                    s.base = 0x0012_3456;
                }
            }
            pull(&g, &mut d, &mut w);
        } else if b % 6 == 5 {
            for (i, s) in g.slots.iter_mut().take(usize::from(g.header.slot_high)).enumerate() {
                s.origin = (i % 3) as u16;
            }
            pull(&g, &mut d, &mut w);
        }
        for seat in 0..N as u8 {
            if sr.of((&g, &d), seat, Lists::Exact, &Prog, &mut w).is_err() {
                continue;
            }
            for k in 0..3 {
                let ws = world_seed(u64::from(b) + 100, k) ^ u64::from(seat);
                let (mut ag, mut ad) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                let (mut bg, mut bd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                let mut direct = Redeal::new();
                let x = cached
                    .world_of(&sr, &mut ag, &mut ad, seat, ws)
                    .expect("world_of");
                let y = direct
                    .world(sr.store(), sr.derived(), &mut bg, &mut bd, seat, ws)
                    .expect("world");
                assert!(fk::live_eq(&ag, &bg), "b={b} seat={seat} k={k}: stores differ");
                let xp: Vec<_> = cached.dealt_pairs().collect();
                let yp: Vec<_> = direct.dealt_pairs().collect();
                assert_eq!(xp, yp, "b={b} seat={seat} k={k}: dealt_pairs differ");
                assert_eq!(
                    (x.hidden, x.moved, x.rows_moved, x.rows_marked),
                    (y.hidden, y.moved, y.rows_moved, y.rows_marked),
                    "b={b} seat={seat} k={k}: dealt counts differ"
                );
                if x.rows_marked == 0 && x.rows_moved > 0 {
                    for v in [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand] {
                        assert!(
                            ad.fresh_mask() & u32::from(v.bit()) != 0,
                            "b={b} seat={seat} k={k}: {v:?} dropped from fresh_mask"
                        );
                        assert!(
                            derive::is_fresh(&ad.parts().dr, v),
                            "b={b} seat={seat} k={k}: {v:?} stamp stale"
                        );
                        assert_eq!(
                            derive::pull(&*ag, &mut *ad, &Prog, &mut *w, v).expect("pull"),
                            derive::Pull::Fresh,
                            "b={b} seat={seat} k={k}: {v:?} rebuilt after plain redeal"
                        );
                    }
                    let rd = rebuilt(&ag, &mut w);
                    assert_eq!(
                        snapshot(&ad),
                        snapshot(&rd),
                        "b={b} seat={seat} k={k}: fresh views disagree with rebuild"
                    );
                    assert_eq!(
                        ad.mana_potential, rd.mana_potential,
                        "b={b} seat={seat} k={k}: mana_potential disagrees with rebuild"
                    );
                    checked_fresh += 1;
                }
            }
        }
    }
    assert!(checked_fresh > 0, "no plain redeal exercised freshness");
}

fn vanilla_board(rng: &mut u64) -> (Box<St>, Box<Dv>) {
    let pool: &[u32] = &[1, 3];
    let (mut g, mut d) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let mut at = 0;
    for z in 0..3 * N as u8 {
        let n = match z % 3 {
            0 => 4 + next(rng) % 4,
            1 => 2 + next(rng) % 3,
            _ => 1,
        };
        for _ in 0..n {
            let card = pool[next(rng) as usize % pool.len()];
            let seat = u32::from(z) / 3;
            let ev = Event::zone_move(0, at, pack_dest(z, Pos::Bottom), Cause::Create)
                .with_b(card | seat << 24);
            emit::emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).expect("emit");
            at += 1;
        }
    }
    pull(&g, &mut d, &mut Box::new(Scratch::ZERO));
    (g, d)
}

#[test]
fn world_cached_matches_world_bit_for_bit() {
    let mut rng = 0x94d0_49bb_1331_11ebu64;
    let mut w = Box::new(Scratch::ZERO);
    let (mut sr, mut cached) = (SeatRoot::new(), Redeal::new());
    let mut stamp = 1u64;
    let mut checked = 0u32;
    for b in 0..16u32 {
        let (g, d) = board(&mut rng, b >= 8);
        for seat in 0..N as u8 {
            if sr.of((&g, &d), seat, Lists::Exact, &Prog, &mut w).is_err() {
                continue;
            }
            let cur_stamp = stamp;
            stamp += 1;
            for k in 0..4 {
                let ws = world_seed(u64::from(b) + 500, k) ^ u64::from(seat);
                let (mut ag, mut ad) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                let (mut bg, mut bd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                let mut direct = Redeal::new();
                let x = cached
                    .world_cached(
                        cur_stamp,
                        (sr.store(), sr.derived()),
                        (&mut ag, &mut ad),
                        seat,
                        ws,
                    )
                    .expect("world_cached");
                let y = direct
                    .world(sr.store(), sr.derived(), &mut bg, &mut bd, seat, ws)
                    .expect("world");
                assert!(fk::live_eq(&ag, &bg), "b={b} seat={seat} k={k}: stores differ");
                assert_eq!(
                    ad.fresh_mask(),
                    bd.fresh_mask(),
                    "b={b} seat={seat} k={k}: fresh_mask differs"
                );
                let xp: Vec<_> = cached.dealt_pairs().collect();
                let yp: Vec<_> = direct.dealt_pairs().collect();
                assert_eq!(xp, yp, "b={b} seat={seat} k={k}: dealt_pairs differ");
                assert_eq!(x, y, "b={b} seat={seat} k={k}: Dealt differs");
                pull(&ag, &mut ad, &mut w);
                pull(&bg, &mut bd, &mut w);
                assert_eq!(
                    snapshot(&ad),
                    snapshot(&bd),
                    "b={b} seat={seat} k={k}: derived views differ"
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 0);
}

#[test]
fn world_cached_cache_invalidation_and_domain_isolation() {
    let mut rng = 0xfeed_face_cafe_beefu64;
    let mut w = Box::new(Scratch::ZERO);
    let (g1, d1) = vanilla_board(&mut rng);
    let (g2, d2) = board(&mut rng, true);
    let mut sr = SeatRoot::new();
    sr.of((&g2, &d2), 0, Lists::Exact, &Prog, &mut w)
        .expect("seat root");
    // `SeatRoot::of` starts its monotonic stamp at 1 on the first build.
    let sr_stamp = 1u64;

    let mut re = Redeal::new();
    let mut direct = Redeal::new();
    let (mut ag, mut ad) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let (mut bg, mut bd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));

    // Seed `world_cached` with the exact same numeric stamp as `sr.stamp()`.
    let ws = world_seed(77, 0);
    let x = re
        .world_cached(sr_stamp, (&g1, &d1), (&mut ag, &mut ad), 0, ws)
        .expect("world_cached");
    let y = direct.world(&g1, &d1, &mut bg, &mut bd, 0, ws).expect("world");
    assert_eq!(x, y);
    assert!(fk::live_eq(&ag, &bg));
    assert!(re.hidden_all_unpinned());

    // Interleaved `world_of` with the same numeric stamp must not collide with `world_cached`.
    let x = re.world_of(&sr, &mut ag, &mut ad, 0, ws).expect("world_of");
    let y = direct
        .world(sr.store(), sr.derived(), &mut bg, &mut bd, 0, ws)
        .expect("world");
    assert_eq!(x, y);
    assert!(fk::live_eq(&ag, &bg));
    assert!(!re.hidden_all_unpinned(), "world_of must clear hidden_all_unpinned");

    // Stamp 0 disables caching and resets `hidden_all_unpinned`.
    re.world_cached(42, (&g1, &d1), (&mut ag, &mut ad), 0, ws)
        .expect("warm");
    assert!(re.hidden_all_unpinned());
    let x = re
        .world_cached(0, (&g1, &d1), (&mut ag, &mut ad), 0, world_seed(77, 1))
        .expect("stamp 0");
    let y = direct
        .world(&g1, &d1, &mut bg, &mut bd, 0, world_seed(77, 1))
        .expect("direct");
    assert_eq!(x, y);
    assert!(fk::live_eq(&ag, &bg));
    assert!(!re.hidden_all_unpinned(), "stamp 0 delegates to world()");

    // Toggle `set_move_rows`: immediately disables `hidden_all_unpinned` and invalidates cache.
    re.world_cached(42, (&g1, &d1), (&mut ag, &mut ad), 0, ws)
        .expect("warm");
    assert!(re.hidden_all_unpinned());
    re.set_move_rows(false);
    assert!(!re.hidden_all_unpinned());
    direct.set_move_rows(false);
    let x = re
        .world_cached(42, (&g1, &d1), (&mut ag, &mut ad), 0, world_seed(77, 2))
        .expect("move_rows=false");
    let y = direct
        .world(&g1, &d1, &mut bg, &mut bd, 0, world_seed(77, 2))
        .expect("direct move_rows=false");
    assert_eq!(x, y);
    assert!(fk::live_eq(&ag, &bg));
    assert!(!re.hidden_all_unpinned());
    re.set_move_rows(true);
    direct.set_move_rows(true);

    // Refused root (open undo mark touching a hidden slot) must return Err and clear cache.
    re.world_cached(42, (&g1, &d1), (&mut ag, &mut ad), 0, ws)
        .expect("warm");
    assert!(re.hidden_all_unpinned());
    let (mut gm, mut dm) = vanilla_board(&mut rng);
    let s = gm.zone_slots(zone::hand(1))[0];
    let obj = u32::from(s) | u32::from(gm.slots[usize::from(s)].incarnation) << 16;
    let ev = Event::zone_move(1, obj, pack_dest(zone::library(1), Pos::Top), Cause::Effect);
    emit::open_mark::<Undo, (), St>(&mut gm, &()).expect("open_mark");
    emit::emit::<Undo, (), St>(&mut gm, &mut dm, &mut (), &ev, &[]).expect("emit undo");
    let err = re.world_cached(43, (&gm, &dm), (&mut ag, &mut ad), 0, ws);
    assert_eq!(err, Err(Refused::MarkHoldsHidden));
    assert!(
        !re.hidden_all_unpinned(),
        "failed world_cached must not leave stale hidden_all_unpinned"
    );
}

#[test]
fn hidden_all_unpinned_tracks_riders_links_and_move_rows() {
    let mut rng = 0x1234_5678_9abc_def0u64;
    let mut w = Box::new(Scratch::ZERO);
    let (g_plain, d_plain) = vanilla_board(&mut rng);
    let mut re = Redeal::new();
    let mut direct = Redeal::new();
    let (mut ag, mut ad) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
    let (mut bg, mut bd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));

    // Vanilla board: cold miss and warm hit both report `hidden_all_unpinned() == true`.
    for k in 0..3 {
        let ws = world_seed(900, k);
        re.world_cached(10, (&g_plain, &d_plain), (&mut ag, &mut ad), 0, ws)
            .expect("plain");
        assert!(re.hidden_all_unpinned(), "k={k}: plain board should be unpinned");
    }

    // Adding a hidden non-public link must flip `hidden_all_unpinned` to false and blank
    // links identically to `world()` on both cold miss and warm cache hits.
    let (mut g_link, mut d_link) = vanilla_board(&mut rng);
    let hs = g_link.zone_slots(zone::hand(1))[0];
    let obj = u32::from(hs) | u32::from(g_link.slots[usize::from(hs)].incarnation) << 16;
    let ev = Event::new(EventKind::LinkSet, 1)
        .with_a(obj)
        .with_b(5 | (u32::from(g_link.slots[usize::from(hs)].card) << 16));
    emit::emit::<NoJournal, (), St>(&mut g_link, &mut d_link, &mut (), &ev, &[])
        .expect("emit link");
    pull(&g_link, &mut d_link, &mut w);
    for k in 0..3 {
        let ws = world_seed(901, k);
        let x = re
            .world_cached(11, (&g_link, &d_link), (&mut ag, &mut ad), 0, ws)
            .expect("link cached");
        let y = direct
            .world(&g_link, &d_link, &mut bg, &mut bd, 0, ws)
            .expect("link direct");
        assert!(x.links_blanked > 0, "k={k}: expected hidden link to be blanked");
        assert_eq!(x, y, "k={k}: Dealt differs with hidden link");
        assert!(fk::live_eq(&ag, &bg), "k={k}: stores differ with hidden link");
        assert!(
            !re.hidden_all_unpinned(),
            "k={k}: board with blanked hidden link must not report hidden_all_unpinned"
        );
    }

    // A board with CDA/static cards in hidden zones must report `hidden_all_unpinned() == false`.
    let (g_rich, d_rich) = board(&mut rng, true);
    re.world_cached(12, (&g_rich, &d_rich), (&mut ag, &mut ad), 0, world_seed(902, 0))
        .expect("rich");
    assert!(
        !re.hidden_all_unpinned(),
        "board with hidden riders/pinned statics must not report hidden_all_unpinned"
    );
}

/// CR 718.2: an Attraction deck is dealt among its own cards. In every world each holds the cards it held, no hand or
/// library has one of them, and their order is not always the true one.
#[test]
fn an_attraction_deck_is_dealt_apart() {
    const FIRST: u16 = 100;
    let mut rng = 0x6a09_e667_f3bc_c909u64;
    let mut w = Box::new(Scratch::ZERO);
    let (mut sr, mut used) = (SeatRoot::new(), Redeal::new());
    let deck = |g: &St, s: usize| -> Vec<u16> {
        let z = zone::attraction_deck(s);
        let mut v: Vec<u16> = g
            .slots
            .iter()
            .filter(|x| x.zone == z)
            .map(|x| x.card)
            .collect();
        v.sort_unstable();
        v
    };
    let cards = |g: &St| -> Vec<u16> { g.slots.iter().map(|x| x.card).collect() };
    let mut mixed = 0;
    for b in 0..8u32 {
        let (mut g, mut d) = board(&mut rng, false);
        let mut at = u32::from(g.header.slot_high);
        for s in 0..N as u32 {
            for i in 0..5 {
                let card = u32::from(FIRST) + 10 * s + i;
                let to = pack_dest(zone::attraction_deck(s as usize), Pos::Bottom);
                let ev = Event::zone_move(0, at, to, Cause::Create).with_b(card | s << 24);
                emit::emit::<NoJournal, (), St>(&mut g, &mut d, &mut (), &ev, &[]).expect("emit");
                at += 1;
            }
        }
        pull(&g, &mut d, &mut w);
        for seat in 0..N as u8 {
            sr.of((&g, &d), seat, Lists::Exact, &Prog, &mut w)
                .expect("seat root");
            for k in 0..4 {
                let ws = world_seed(u64::from(b), k) ^ u64::from(seat);
                let (mut ag, mut ad) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                let (mut bg, mut bd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                used.world(&g, &d, &mut ag, &mut ad, seat, ws)
                    .expect("world");
                used.world_of(&sr, &mut bg, &mut bd, seat, ws)
                    .expect("world of the root");
                for x in [&ag, &bg] {
                    assert!(
                        (0..N).all(|s| deck(x, s) == deck(&g, s)),
                        "board {b} seat {seat}"
                    );
                    let high = usize::from(g.header.slot_high) - 5 * N;
                    mixed += u32::from(cards(x)[high..] != cards(&g)[high..]);
                }
            }
        }
    }
    assert!(
        mixed > 100,
        "{mixed} of 256 worlds have an Attraction deck in another order"
    );
}

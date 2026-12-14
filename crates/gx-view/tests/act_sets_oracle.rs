//! The per-seat activation sets (`act_sets`, kept by `sba_cand`'s refresh)
//! against a full rebuild: after every event of a seeded game (creates onto
//! the battlefield, deaths into graveyards, taps and untaps, control changes
//! of many permanents at once, an ability remover and an anthem in play,
//! copy effects, face-down permanents, rollbacks to undo marks), the
//! incrementally pulled sets and per-slot ability masks equal those of a
//! zeroed `derived`, and each equals the definition read off the store and
//! `chars` slot by slot: the three sets (any activated ability, a mana
//! ability, a non-mana ability) and the three masks (non-mana, mana, `{T}`
//! in the cost) (CR 602.1, 602.2, 605.1a, 107.5, 613.1b, 613.1f, 707.2,
//! 708.2a). Four and eight seats; the checking allocator sees zero
//! allocations (14 "Incremental behaviour"; D4, D6, D11).

gx_alloc::install!();

use gx_prog::spell::{Ability, Spell};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, face_change, record_to_words};
use gx_state::event::{Event, EventKind, emit, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::d06_layers::CeRecord;
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, copy_val, layer};
use gx_view::derive::Buffer;
use gx_view::{act_sets, chars, sba_cand};
use std::sync::{Mutex, MutexGuard};

use gx_compile::layout::types::CREATURE;

/// Cards: 1 a bear (no ability); 2 a lord (other creatures you control get
/// +1/+1) with one activated ability; 3 a remover (creatures its
/// controller controls lose all abilities, layer 6); 4 a mana source (one mana ability); 5 a creature
/// with a non-`{T}` activated ability then a `{T}` mana ability; 6 one with
/// a `{T}` non-mana, a non-`{T}` mana and a non-`{T}` non-mana ability.
/// Routines 100 on are resolution parts: 100 a control change to the
/// effect's controller (613.1b), 101 "loses all abilities" on itself
/// (613.1f), 105 a copy of the card its registers name (707.2, 613.2a).
struct Prog;

const LORD: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: 0,
}];
const REMOVER: [Static; 1] = [Static {
    routine: 3,
    parts: 1,
    zones: 0,
}];

const fn part(layer: u8, op: Op, p: i16, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer,
        op,
        arg: 0,
        p,
        t: p,
        from_regs: false,
        cda: false,
        filter,
    }
}

const OTHERS_YOU: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::You,
    other: true,
    attached: false,
};
const YOURS: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::You,
    other: false,
    attached: false,
};

const COPY: u16 = 105;

fn ability(mana: bool, tap: bool) -> Ability<'static> {
    Ability {
        any_player: false,
        cost: [0; 8],
        tap,
        mana,
        effect: Spell::EMPTY,
        costs: &[],
        identity: 0,
        zone: 0,
    }
}

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        Face {
            types: CREATURE,
            power: 1,
            toughness: 1,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, face: u8) -> &[Static] {
        match (card, face) {
            (2, 0) => &LORD,
            (3, 0) => &REMOVER,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        Some(match (routine, i) {
            (2, 0) => part(layer::L7C, Op::ModPt, 1, OTHERS_YOU),
            (3, 0) => part(layer::L6, Op::RemoveAll, 0, YOURS),
            (100, 0) => Part {
                arg: Part::EFFECT_CONTROLLER,
                ..part(layer::L2, Op::Control, 0, Filter::SELF)
            },
            (101, 0) => part(layer::L6, Op::RemoveAll, 0, Filter::SELF),
            (COPY, 0) => part(layer::L1A, Op::Copy, 0, Filter::SELF),
            _ => return None,
        })
    }
    fn ability(&self, card: u16, face: u8, i: u8) -> Option<Ability<'_>> {
        match (card, face, i) {
            // Front face (face 0).
            (2, 0, 0) | (6, 0, 0) => Some(ability(false, true)),
            (5, 0, 0) | (6, 0, 2) => Some(ability(false, false)),
            (4, 0, 0) | (5, 0, 1) => Some(ability(true, true)),
            (6, 0, 1) => Some(ability(true, false)),
            // Back face (face 1): different ability set from face 0 so
            // `SetFace` moves every card's activation masks and sets.
            (1, 1, 0) => Some(ability(true, true)),
            (3, 1, 0) => Some(ability(false, false)),
            (4, 1, 0) | (6, 1, 0) => Some(ability(false, true)),
            (5, 1, 0) => Some(ability(true, false)),
            _ => None,
        }
    }
}

macro_rules! suite {
    ($m:ident) => {
        mod $m {
            use super::*;
            use gx_state::scratch::$m::Scratch;
            use gx_state::store::$m as lay;

            type St = lay::Store;
            type Dv = lay::Derived;
            const N: usize = lay::N;
            const S: usize = lay::S;

            static SCRATCH: Mutex<Scratch> = Mutex::new(Scratch::ZERO);
            fn sc() -> MutexGuard<'static, Scratch> {
                SCRATCH.lock().unwrap_or_else(|e| e.into_inner())
            }

            fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, payload: &[u16]) -> bool {
                emit::<J, (), St>(g, d, &mut (), &ev, payload).is_ok()
            }

            fn battlefield(g: &St) -> &[u16] {
                g.zone_slots(zone::battlefield(N))
            }

            fn free_record(g: &St) -> Option<usize> {
                (0..g.ce.len()).find(|&k| g.ce_free[k / 32] & (1 << (k % 32)) != 0)
            }

            /// A `CeAdd` of routine `routine` on `o`, run by seat `ctl`, its
            /// registers `regs`.
            fn ce_add(
                k: usize,
                o: u32,
                (routine, regs): (u16, [i16; 3]),
                ctl: u8,
                payload: &mut [u16],
            ) -> Event {
                let mut r = CeRecord {
                    src: o,
                    scope: o,
                    routine,
                    regs,
                    dur_kind: dur::END_OF_TURN,
                    ..CeRecord::ZERO
                };
                r.set_controller(ctl);
                r.set_flags(ce_flag::LOCKED);
                assert!(record_to_words(&r, payload));
                Event::new(EventKind::CeAdd, 0).with_a(0).with_c(k as u32)
            }

            /// Every slot is a battlefield permanent or empty; a third of
            /// the board is created up front so every card is in play.
            fn random_event(g: &St, rng: &mut Xoshiro256, payload: &mut [u16]) -> Option<Event> {
                let bf = battlefield(g);
                let pick = |rng: &mut Xoshiro256| {
                    bf.get(rng.below(bf.len().max(1) as u32) as usize).copied()
                };
                let seat = rng.below(N as u32);
                Some(match rng.below(16) {
                    0..=2 => {
                        let slot =
                            (0..S as u32).find(|&s| g.slots[s as usize].zone == zone::NONE)?;
                        let to = if rng.below(4) == 0 {
                            zone::graveyard(seat as usize)
                        } else {
                            zone::battlefield(N)
                        };
                        Event::zone_move(0, slot, pack_dest(to, Pos::Bottom), Cause::Create)
                            .with_b((1 + rng.below(6)) | seat << 24)
                    }
                    3 => {
                        let o = g.obj(pick(rng)?)?.to_u32();
                        let to = zone::graveyard(seat as usize);
                        Event::zone_move(0, o, pack_dest(to, Pos::Top), Cause::Destroy)
                    }
                    4 => {
                        // A graveyard card returns: control of its face
                        // follows the new incarnation.
                        let gy = g.zone_slots(zone::graveyard(seat as usize));
                        let s = *gy.get(rng.below(gy.len().max(1) as u32) as usize)?;
                        let o = g.obj(s)?.to_u32();
                        let to = zone::battlefield(N);
                        Event::zone_move(0, o, pack_dest(to, Pos::Bottom), Cause::Effect)
                    }
                    5 => Event::tap(0, g.obj(pick(rng)?)?.to_u32()),
                    6 => {
                        let k = free_record(g)?;
                        let o = g.obj(pick(rng)?)?.to_u32();
                        ce_add(k, o, (100, [0; 3]), seat as u8, payload)
                    }
                    7 => {
                        let k = free_record(g)?;
                        let o = g.obj(pick(rng)?)?.to_u32();
                        ce_add(k, o, (101, [0; 3]), seat as u8, payload)
                    }
                    8 => {
                        let k =
                            (0..g.ce.len()).find(|&k| g.ce_free[k / 32] & (1 << (k % 32)) == 0)?;
                        Event::new(EventKind::CeEnd, 0).with_c(k as u32)
                    }
                    9 => {
                        // A copy of a random card's face 0 (707.2).
                        let k = free_record(g)?;
                        let o = g.obj(pick(rng)?)?.to_u32();
                        let card = 1 + rng.below(6) as u16;
                        let regs = copy_val::to_regs(copy_val::pack(card, 0, 0));
                        ce_add(k, o, (COPY, regs), seat as u8, payload)
                    }
                    10 => {
                        let o = g.obj(pick(rng)?)?.to_u32();
                        Event::new(EventKind::TurnFaceDown, 0).with_a(o)
                    }
                    11 => {
                        // Turn a face-down permanent back face up (CR 708.8).
                        let n_fd = bf
                            .iter()
                            .filter(|&&s| g.slots[s as usize].status & status::FACE_DOWN != 0)
                            .count();
                        let s = bf
                            .iter()
                            .copied()
                            .filter(|&s| g.slots[s as usize].status & status::FACE_DOWN != 0)
                            .nth(rng.below(n_fd.max(1) as u32) as usize)?;
                        Event::new(EventKind::TurnFaceUp, 0).with_a(g.obj(s)?.to_u32())
                    }
                    12 => {
                        // Transform between face 0 and face 1 (CR 701.27, 712.6d).
                        let s = pick(rng)?;
                        let o = g.obj(s)?.to_u32();
                        let next = u32::from(g.slots[s as usize].face == 0);
                        Event::new(EventKind::SetFace, 0)
                            .with_a(o)
                            .with_c(next)
                            .with_cause(face_change::TRANSFORM)
                    }
                    13 => {
                        // Store controller change (CR 613.1b, 110.2).
                        let o = g.obj(pick(rng)?)?.to_u32();
                        Event::new(EventKind::ControlChange, 0)
                            .with_a(o)
                            .with_seat(seat as u8)
                    }
                    _ => Event::untap(0, g.obj(pick(rng)?)?.to_u32()),
                })
            }

            /// Pulls `sba_cand` current, with the checking allocator armed.
            fn pull(g: &St, d: &mut Dv) {
                let armed = gx_alloc::check::arm();
                sba_cand::pull(g, d, &Prog, &mut *sc()).expect("sba_cand builds");
                assert_eq!(armed.disarm(), 0);
            }

            /// Slot `si`'s (seat, [non-mana, mana, `{T}`] masks) by
            /// definition, from the store and `chars` alone: `None` when it
            /// is no activator of any seat.
            fn defined_slot(g: &St, d: &Dv, si: usize) -> Option<(usize, [u8; 3])> {
                let v = d.view();
                let s = &g.slots[si];
                let e = chars::get(&v, si).unwrap();
                if s.zone != zone::battlefield(N) || e.flags & chars::ch_flag::LOST_ALL != 0 {
                    return None;
                }
                // The face whose abilities it has: none face down (708.2a),
                // a copy's copiable values (707.2).
                let (card, face) =
                    chars::ability_face(&Prog, chars::copies(v.ce_orders), s, v.chars, si)?;
                let mut m = [0u8; 3];
                for (i, a) in (0..act_sets::MAX_ABILITIES)
                    .map_while(|i| Prog.ability(card, face, i))
                    .enumerate()
                {
                    m[usize::from(a.mana)] |= 1 << i;
                    m[2] |= u8::from(a.tap) << i;
                }
                (m != [0; 3]).then_some((usize::from(e.controller()), m))
            }

            /// The sets by definition: `which` 0 any activated ability, 1 a
            /// mana ability, 2 a non-mana ability.
            fn defined(g: &St, d: &Dv, seat: usize, which: usize) -> Vec<u16> {
                (0..S)
                    .filter(|&si| {
                        defined_slot(g, d, si).is_some_and(|(s, m)| {
                            s == seat
                                && match which {
                                    0 => m[0] | m[1] != 0,
                                    1 => m[1] != 0,
                                    _ => m[0] != 0,
                                }
                        })
                    })
                    .map(|si| si as u16)
                    .collect()
            }

            fn set_of<'v>(d: &'v Dv, seat: usize, which: usize) -> act_sets::Set<'v> {
                match which {
                    0 => act_sets::set(&d.view(), seat, false),
                    1 => act_sets::set(&d.view(), seat, true),
                    _ => act_sets::nonmana(&d.view(), seat),
                }
            }

            /// Returns the number of members checked.
            fn check(g: &St, d: &mut Dv, full: &mut Dv, what: &str) -> usize {
                pull(g, d);
                *full = Dv::ZERO;
                pull(g, full);
                let mut n = 0;
                for seat in 0..N {
                    for which in 0..3 {
                        let got: Vec<u16> = set_of(d, seat, which).members().collect();
                        let want = defined(g, d, seat, which);
                        let fresh: Vec<u16> = set_of(full, seat, which).members().collect();
                        assert_eq!(
                            fresh, want,
                            "{what}: rebuild vs definition, seat {seat} set {which}"
                        );
                        assert_eq!(got, want, "{what}: seat {seat} set {which}");
                        assert_eq!(got, fresh, "{what}: rebuild, seat {seat} set {which}");
                        n += got.len();
                    }
                }
                for si in 0..S {
                    let want = defined_slot(g, d, si).map_or([0; 3], |(_, m)| m);
                    let got = act_sets::masks(&d.view(), si);
                    let fresh = act_sets::masks(&full.view(), si);
                    assert_eq!(fresh, want, "{what}: slot {si} masks of a rebuild");
                    assert_eq!(got, want, "{what}: slot {si} masks");
                }
                assert_eq!(
                    d.mana_potential[..act_sets::bytes(N, S)],
                    full.mana_potential[..act_sets::bytes(N, S)],
                    "{what}: set bytes and word masks"
                );
                n
            }

            #[test]
            fn activation_sets_equal_a_rebuild_and_the_definition() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let mut full = Box::new(Dv::ZERO);
                let mut payload = [0u16; RECORD_WORDS];
                let (mut members, mut moved) = (0usize, 0usize);
                let (mut face_up, mut set_face, mut ctl_chg) = (0usize, 0usize, 0usize);
                for seed in 1..=3u64 {
                    *g = St::EMPTY;
                    *d = Dv::ZERO;
                    let mut rng = Xoshiro256::from_seed(seed);
                    // Every card on every seat's battlefield first, so
                    // control of many permanents is in play from the start.
                    for s in 0..(3 * N) as u32 {
                        let ev = Event::zone_move(
                            0,
                            s,
                            pack_dest(zone::battlefield(N), Pos::Bottom),
                            Cause::Create,
                        )
                        .with_b((1 + s % 4) | (s % N as u32) << 24);
                        assert!(em::<NoJournal>(&mut g, &mut d, ev, &[]));
                    }
                    let mut mark = None;
                    for step in 0..400u32 {
                        match (rng.below(30), mark) {
                            (0, None) => mark = open_mark::<Undo, (), St>(&mut g, &()).ok(),
                            (1, Some(h)) => {
                                rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[])
                                    .expect("rollback");
                                mark = None;
                            }
                            _ => {
                                if let Some(ev) = random_event(&g, &mut rng, &mut payload) {
                                    let ok = if mark.is_some() {
                                        em::<Undo>(&mut g, &mut d, ev, &payload)
                                    } else {
                                        em::<NoJournal>(&mut g, &mut d, ev, &payload)
                                    };
                                    moved += usize::from(ok);
                                    if ok {
                                        match EventKind::from_u8(ev.kind) {
                                            Some(EventKind::TurnFaceUp) => face_up += 1,
                                            Some(EventKind::SetFace) => set_face += 1,
                                            Some(EventKind::ControlChange) => ctl_chg += 1,
                                            _ => {}
                                        }
                                    }
                                }
                            }
                        }
                        // Pull every other step, so changes gather over
                        // several events before a refresh reads them.
                        if step % 2 == 0 {
                            members +=
                                check(&g, &mut d, &mut full, &format!("seed {seed} step {step}"));
                        }
                    }
                    if let Some(h) = mark {
                        rollback::<Undo, (), St>(&mut g, &mut d, &mut (), h, &mut [], &[])
                            .expect("rollback");
                    }
                    members += check(&g, &mut d, &mut full, "after the last rollback");
                }
                assert!(moved > 300, "events applied: {moved}");
                assert!(members > 300, "members compared: {members}");
                assert!(face_up > 0, "TurnFaceUp events applied: {face_up}");
                assert!(set_face > 0, "SetFace events applied: {set_face}");
                assert!(ctl_chg > 0, "ControlChange events applied: {ctl_chg}");
            }

            /// A fork copies the sets: the forked `derived` reads the same
            /// members, then follows the same events as the original.
            #[test]
            fn a_fork_carries_the_activation_sets() {
                let mut g = Box::new(St::EMPTY);
                let mut d = Box::new(Dv::ZERO);
                let mut payload = [0u16; RECORD_WORDS];
                let mut rng = Xoshiro256::from_seed(9);
                for s in 0..(3 * N) as u32 {
                    let ev = Event::zone_move(
                        0,
                        s,
                        pack_dest(zone::battlefield(N), Pos::Bottom),
                        Cause::Create,
                    )
                    .with_b((1 + s % 4) | (s % N as u32) << 24);
                    assert!(em::<NoJournal>(&mut g, &mut d, ev, &[]));
                }
                pull(&g, &mut d);
                let (mut fg, mut fd) = (Box::new(St::EMPTY), Box::new(Dv::ZERO));
                gx_state::fork::$m::fork(&g, &d, &mut fg, &mut fd);
                for _ in 0..200 {
                    if let Some(ev) = random_event(&g, &mut rng, &mut payload) {
                        em::<NoJournal>(&mut g, &mut d, ev, &payload);
                        em::<NoJournal>(&mut fg, &mut fd, ev, &payload);
                    }
                    pull(&g, &mut d);
                    pull(&fg, &mut fd);
                    for seat in 0..N {
                        for which in 0..3 {
                            assert!(
                                set_of(&d, seat, which)
                                    .members()
                                    .eq(set_of(&fd, seat, which).members()),
                                "seat {seat} set {which}"
                            );
                        }
                    }
                    for si in 0..S {
                        assert_eq!(
                            act_sets::masks(&d.view(), si),
                            act_sets::masks(&fd.view(), si),
                            "slot {si}"
                        );
                    }
                }
            }
        }
    };
}

suite!(n4);
suite!(n8);

/// More than 8 activated abilities on one permanent (printed + granted) spill
/// into the `OVERFLOW` sentinel and decode exact `u64` masks up to
/// `MAX_SLOT_ABILITIES` (64), while a 65th stalls with `SbaCand`.
#[test]
fn overflow_abilities_decode_and_cap_stalls() {
    use gx_state::store::n4 as lay;
    use gx_view::derive::{DeriveError, ViewId};

    struct Wide(u8);

    impl Program for Wide {
        fn face(&self, card: u16, _face: u8) -> Face {
            Face {
                types: if card == 1 { 1 << 3 } else { 1 << 2 },
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            }
        }
        fn statics(&self, card: u16, _face: u8) -> &[Static] {
            static GRANT: [Static; 1] = [Static {
                routine: 300,
                parts: 1,
                zones: 0,
            }];
            if card >= 10 { &GRANT } else { &[] }
        }
        fn part(&self, routine: u16, i: u8) -> Option<Part> {
            (routine == 300 && i == 0).then_some(Part {
                ext: 0,
                layer: layer::L6,
                op: Op::GrantActivated,
                arg: 400,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: Filter {
                    self_only: false,
                    types_any: 1 << 3,
                    ctl: Rel::Any,
                    other: true,
                    attached: false,
                },
            })
        }
        fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
            (card == 1 && i < self.0).then(|| Ability {
                tap: i % 2 == 1,
                mana: false,
                ..Ability::default()
            })
        }
        fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
            (routine == 400).then(|| Ability {
                tap: true,
                mana: true,
                ..Ability::default()
            })
        }
    }

    let mut g = Box::new(lay::Store::EMPTY);
    let mut d = Box::new(lay::Derived::ZERO);
    let mut x = Box::new(gx_state::scratch::n4::Scratch::ZERO);
    let bf = pack_dest(zone::battlefield(lay::N), Pos::Bottom);
    // Slot 0: card 1 with 8 printed abilities; slots 1..=8: 8 granters (16 total).
    emit::<NoJournal, (), lay::Store>(
        &mut g,
        &mut d,
        &mut (),
        &Event::zone_move(0, 0, bf, Cause::Create).with_b(1),
        &[],
    )
    .unwrap();
    for s in 1..=8u32 {
        emit::<NoJournal, (), lay::Store>(
            &mut g,
            &mut d,
            &mut (),
            &Event::zone_move(0, s, bf, Cause::Create).with_b(10 + s),
            &[],
        )
        .unwrap();
    }
    let prog = Wide(8);
    sba_cand::pull(&*g, &mut *d, &prog, &mut *x).expect("16 abilities fit via overflow");
    let v = d.view();
    let m = act_sets::masks(&v, 0);
    assert!(act_sets::is_overflow(m));
    assert_eq!(m, [act_sets::OVERFLOW, act_sets::OVERFLOW, 0]);
    assert!(act_sets::has_mana(&v, 0));
    assert_eq!(act_sets::to_decode(&v, 0, true, false), act_sets::OVERFLOW);
    assert_eq!(
        act_sets::decode_maybe_overflow(&v, &g.slots[0], &prog, 0, true, false),
        0xFF00
    );
    assert_eq!(
        act_sets::decode_maybe_overflow(&v, &g.slots[0], &prog, 0, true, true),
        0x0000
    );
    assert_eq!(
        act_sets::decode_maybe_overflow(&v, &g.slots[0], &prog, 0, false, false),
        0x00FF
    );
    assert_eq!(
        act_sets::decode_maybe_overflow(&v, &g.slots[0], &prog, 0, false, true),
        0x0055
    );
    // Up to MAX_SLOT_ABILITIES (64 = 8 printed + 56 granted) still fits.
    for s in 9..=56u32 {
        emit::<NoJournal, (), lay::Store>(
            &mut g,
            &mut d,
            &mut (),
            &Event::zone_move(0, s, bf, Cause::Create).with_b(10 + s),
            &[],
        )
        .unwrap();
    }
    sba_cand::pull(&*g, &mut *d, &prog, &mut *x).expect("64 abilities fit");
    assert_eq!(
        act_sets::decode_maybe_overflow(&d.view(), &g.slots[0], &prog, 0, true, false),
        !0xFFu64
    );
    // 57th granter -> 65th ability stalls with SbaCand.
    emit::<NoJournal, (), lay::Store>(
        &mut g,
        &mut d,
        &mut (),
        &Event::zone_move(0, 57, bf, Cause::Create).with_b(67),
        &[],
    )
    .unwrap();
    assert_eq!(
        sba_cand::pull(&*g, &mut *d, &prog, &mut *x).err(),
        Some(DeriveError::Capacity(ViewId::SbaCand))
    );
}

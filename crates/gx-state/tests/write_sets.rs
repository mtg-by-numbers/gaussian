//! Every fold writes only its declared write-set (03 "Read-sets and
//! write-sets", D5; REVIEW-main F6, AUDIT-w4b section 5): for each folded
//! kind, events over a grid of operands are emitted on a board with a
//! `Resolve` frame whose set registers hold every slot (so the set sweep
//! writes too); every success may change only `WRITES[kind]`, every
//! failure nothing, and every folded kind must succeed at least once.

gx_alloc::install!();

use gx_state::event::emit::{
    COLLECT_NONE, NO_BODY, NO_LKI, RECORD_WORDS, RESOLVE_KIND, TRIG_LKI_WORDS, TRIG_RECORD_WORDS,
    bytes_to_words, delayed_to_bytes, frame_bytes, frame_set, mana, pending_to_bytes,
    record_to_words, set_tail,
};
use gx_state::event::verify::StoreFacets;
use gx_state::event::{
    EmitError, Event, EventKind as K, FOLDED, Purpose, SourceFlag, WRITES, emit,
};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::d08_triggers::{Delayed, Pending};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};

type St = n4::Store;
type Dv = n4::Derived;

fn em(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Result<ObjRef, EmitError> {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, p)
}

fn set(g: &mut St, d: &mut Dv, at: usize, width: usize, v: u64) {
    let ev = Event::new(K::FrameSet, 0)
        .with_b(v as u32)
        .with_a((v >> 32) as u32)
        .with_c(frame_set(at as u16, width));
    em(g, d, ev, &[]).unwrap();
}

/// Libraries of 4 for every seat (slots 0 to 15), a hand card each (16 to
/// 19), two permanents each (20 to 27), a spell and an ability on the
/// stack; a `Resolve` frame with k = 2 whose registers hold every slot.
fn board() -> (Box<St>, Box<Dv>, [u32; 8]) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(11));
    g.header.seat_fields[0] = 4;
    let mut d = Box::new(Dv::ZERO);
    let mk = |g: &mut St, d: &mut Dv, slot: u32, z: u8, owner: u32| {
        let ev = Event::zone_move(0, slot, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b((100 + slot) | owner << 24);
        em(g, d, ev, &[]).unwrap().to_u32()
    };
    for s in 0..4u32 {
        for k in 0..4 {
            mk(&mut g, &mut d, 4 * s + k, zone::library(s as usize), s);
        }
        mk(&mut g, &mut d, 16 + s, zone::hand(s as usize), s);
        mk(&mut g, &mut d, 20 + 2 * s, zone::battlefield(4), s);
        mk(&mut g, &mut d, 21 + 2 * s, zone::battlefield(4), s);
    }
    let spell = Event::new(K::PushSpell, 1)
        .with_a(g.obj(17).unwrap().to_u32())
        .with_seat(1);
    let spell = em(&mut g, &mut d, spell, &[]).unwrap().to_u32();
    let ability = Event::new(K::PushAbility, 1)
        .with_seat(2)
        .with_a(30)
        .with_b(g.obj(22).unwrap().to_u32())
        .with_c(3);
    let ability = em(&mut g, &mut d, ability, &[]).unwrap().to_u32();
    let s = g.slots.len();
    let push = |size: usize, kind: u8| {
        Event::new(K::FramePush, 1)
            .with_a(NO_BODY)
            .with_c(frame_bytes(kind, size, 0))
    };
    em(&mut g, &mut d, push(16, 0), &[]).unwrap();
    em(
        &mut g,
        &mut d,
        push(FrameResolve::SIZE + 8 + 2 * (s / 8), RESOLVE_KIND),
        &[],
    )
    .unwrap();
    let t = 16 + FrameResolve::SIZE;
    set(&mut g, &mut d, t + set_tail::K, 1, 2);
    set(
        &mut g,
        &mut d,
        t + set_tail::COLLECT,
        1,
        u64::from(COLLECT_NONE),
    );
    for at in (t + set_tail::SETS..t + set_tail::SETS + 2 * (s / 8)).step_by(8) {
        set(&mut g, &mut d, at, 8, u64::MAX);
    }
    let o = |g: &St, s: u16| g.obj(s).unwrap().to_u32();
    let objs = [
        o(&g, 20),
        o(&g, 23),
        o(&g, 0),
        o(&g, 16),
        spell,
        ability,
        1,
        0,
    ];
    (g, d, objs)
}

/// The payload: a pending record with no LKI, a delayed record, or a
/// library order (whichever the kind reads at `a` = 0).
fn payload(k: K, out: &mut [u16; 64]) -> usize {
    match k {
        K::TriggerPend => {
            let p = Pending {
                source: 1,
                subject: 1,
                ability: 1,
                source_lki: NO_LKI,
                subject_lki: NO_LKI,
                ..Pending::ZERO
            };
            assert!(bytes_to_words(&pending_to_bytes(&p), out));
            // One LKI image, read with `cause` SUBJECT_LKI (1).
            out[TRIG_RECORD_WORDS..TRIG_RECORD_WORDS + TRIG_LKI_WORDS].fill(7);
            TRIG_RECORD_WORDS + TRIG_LKI_WORDS
        }
        K::DelayedAdd => {
            let rec = Delayed {
                named_lki: NO_LKI,
                ..Delayed::ZERO
            };
            assert!(bytes_to_words(&delayed_to_bytes(&rec), out));
            TRIG_RECORD_WORDS
        }
        _ => {
            for (i, w) in out.iter_mut().enumerate() {
                *w = (3 - i as u16 % 4) % 4;
            }
            4
        }
    }
}

/// The explicit events for kinds the grid cannot reach, after any setup
/// they need (applied to `g` unchecked).
fn extra(k: K, g: &mut St, d: &mut Dv, objs: &[u32; 8], w: &mut [u16; 64]) -> Option<Event> {
    let pre = |g: &mut St, d: &mut Dv, ev: Event, p: &[u16]| {
        em(g, d, ev, p).unwrap();
    };
    let attack = Event::new(K::DeclareAttacker, 1).with_a(objs[0]).with_b(1);
    Some(match k {
        K::StackWord => Event::new(K::StackWord, 1)
            .with_a(objs[4])
            .with_b(objs[0])
            .with_c(1 << 8),
        K::Chance => Event::chance(1, Purpose::Die, 1, 0, SourceFlag::Rng),
        K::Draw => Event::draw(1, 2, g.obj(8).unwrap().to_u32()),
        K::SpendMana => {
            let add = Event::new(K::AddMana, 1)
                .with_seat(1)
                .with_c(mana::word(mana::key(0, 1, mana::GENERIC), 2));
            pre(g, d, add, &[]);
            Event::new(K::SpendMana, 1)
                .with_seat(1)
                .with_c(mana::word(mana::key(0, 1, mana::GENERIC), 1))
        }
        K::PushAbility => Event::new(K::PushAbility, 1)
            .with_seat(2)
            .with_a(31)
            .with_b(objs[1])
            .with_c(3),
        // CR 707.10: a copy of the spell on the stack, in a free slot.
        K::CopyStack => Event::new(K::CopyStack, 1)
            .with_seat(1)
            .with_a(32)
            .with_b(objs[4]),
        K::PopStack => Event::new(K::PopStack, 1)
            .with_a(objs[5])
            .with_cause(Cause::Resolve as u8),
        K::DeclareBlocker | K::RemoveFromCombat => {
            pre(g, d, attack, &[]);
            if k == K::RemoveFromCombat {
                Event::new(k, 1).with_a(objs[0])
            } else {
                Event::new(k, 1).with_a(objs[1]).with_b(objs[0])
            }
        }
        K::CeAdd | K::CeEnd => {
            let r = CeRecord {
                src: objs[0],
                scope: objs[0],
                routine: 1,
                ..CeRecord::ZERO
            };
            assert!(record_to_words(&r, w));
            let add = Event::new(K::CeAdd, 1).with_c(0);
            if k == K::CeAdd {
                return Some(add);
            }
            pre(g, d, add, &w[..RECORD_WORDS]);
            Event::new(K::CeEnd, 1).with_c(0)
        }
        K::ShieldUse => {
            g.shields_free[0] &= !1;
            g.shields[0].remaining = 5;
            Event::new(K::ShieldUse, 1).with_b(2).with_c(0)
        }
        K::DelayedEnd => {
            let n = payload(K::DelayedAdd, w);
            pre(g, d, Event::new(K::DelayedAdd, 1), &w[..n]);
            Event::new(K::DelayedEnd, 1).with_c(0)
        }
        K::TriggerPut => {
            let n = payload(K::TriggerPend, w);
            pre(g, d, Event::new(K::TriggerPend, 1).with_cause(1), &w[..n]);
            Event::new(K::TriggerPut, 1).with_c(0)
        }
        K::DropTurn => {
            pre(g, d, Event::new(K::AddTurn, 1).with_seat(1), &[]);
            Event::new(K::DropTurn, 1).with_seat(1)
        }
        _ => return None,
    })
}

/// Emits `ev`: 1 on a success that wrote only `WRITES[kind]` (then undone
/// by copy), 0 on a failure that wrote nothing.
fn tries(ev: Event, p: &[u16], g: &mut St, d: &mut Dv) -> usize {
    let k = ev.event_kind().unwrap();
    let before = *g;
    match em(g, d, ev, p) {
        Ok(_) => {
            let t = before.touched(g);
            assert_eq!(t & !WRITES[k as usize], 0, "{k:?} {ev:?} wrote {t:#x}");
            *g = before;
            1
        }
        Err(_) => {
            assert!(before == *g, "{k:?} {ev:?}: a failed emit wrote");
            0
        }
    }
}

#[test]
fn every_fold_writes_only_its_write_set() {
    let (base, base_d, objs) = board();
    let mut words = [0u16; 64];
    let mut missing = [None; 128];
    let a_s = objs;
    let b_s = [0, 1, 2, objs[1]];
    let c_s = [
        0,
        1,
        0x101,
        pack_dest(zone::graveyard(0), Pos::Top),
        pack_dest(zone::exile(4), Pos::Top),
    ];
    for k in K::ALL {
        if FOLDED & k.mask() == 0 {
            continue;
        }
        let n = payload(k, &mut words);
        let p = &words[..n];
        let mut ok = 0;
        let (mut g, mut d) = (Box::new(*base), Box::new(*base_d));
        let mut w = [0u16; 64];
        if let Some(ev) = extra(k, &mut g, &mut d, &objs, &mut w) {
            let p = if k == K::CeAdd { &w[..RECORD_WORDS] } else { p };
            ok += tries(ev, p, &mut g, &mut d);
        }
        'grid: for &a in &a_s {
            for &b in &b_s {
                for &c in &c_s {
                    for cause in 0..2u8 {
                        for seat in 0..2u8 {
                            if ok >= 2 {
                                break 'grid;
                            }
                            let ev = Event::new(k, 1)
                                .with_a(a)
                                .with_b(b)
                                .with_c(c)
                                .with_cause(cause)
                                .with_seat(seat);
                            ok += tries(ev, p, &mut g, &mut d);
                        }
                    }
                }
            }
        }
        if ok == 0 {
            missing[k as usize] = Some(k);
        }
    }
    let missing: Vec<K> = missing.iter().flatten().copied().collect();
    assert!(missing.is_empty(), "no event reached: {missing:?}");
}

/// `StepBegin` of the beginning of combat step clears an earlier combat's
/// header (CR 507.1): `COMBAT` is in its write-set and its generation moves
/// then; a `StepBegin` that clears nothing leaves `COMBAT`'s generation where
/// it was, so views keyed on it do not recompute every step (D4, D5;
/// REVIEW-main-c078104 F8).
#[test]
fn step_begin_writes_combat_only_when_it_clears_the_header() {
    use gx_state::event::EmitDerived;
    use gx_state::event::emit::combat_at;
    use gx_state::event::facet;
    let (mut g, mut d, _) = board();
    let bit = facet::bit::COMBAT as usize;
    let gen_of = |d: &mut Dv| EmitDerived::regions(d).generation(bit);
    let quiet = gen_of(&mut d);
    let ev = Event::new(K::StepBegin, 1).with_c(4);
    assert_eq!(tries(ev, &[], &mut g, &mut d), 1);
    assert_eq!(gen_of(&mut d), quiet, "nothing cleared: COMBAT untouched");
    g.combat[combat_at::DEFENDING] = 1;
    g.combat[combat_at::FLAGS] = 1;
    assert_eq!(tries(ev, &[], &mut g, &mut d), 1);
    assert_eq!(gen_of(&mut d), quiet + 1, "the clear bumps COMBAT");
}

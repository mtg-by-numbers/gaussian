//! Role SBA stale-incarnation and sibling-retest guards (CR 704.5z, 400.7).
//!
//! Verifies that:
//! 1. A stale Role left in a flickered host slot's `attach_head` chain from a
//!    vanished incarnation is never treated as a sibling of a fresh Role
//!    attached to the host's live incarnation (full and incremental parity).
//! 2. Dirtying multiple attachments on one host in a single batch keeps
//!    incremental `sba_cand` identical to a full rebuild while deduplicating
//!    the host walk and skipping non-Role siblings.
//!
//! All paths run with zero heap allocations under `gx_alloc::check::arm()`.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_state::event::emit::{attached_to, chain_of, face_change};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Program, attach};
use gx_view::derive::{self, Pull, ViewId};
use gx_view::sba_cand::{self, obj};

const ROLE_SUBTYPE: u16 = 1;
const HOST_ID: u16 = 1;
const ROLE_ID: u16 = 2;
const AURA_ID: u16 = 3;

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        match card {
            HOST_ID => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                name: 1,
                ..Face::default()
            },
            ROLE_ID => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name: 2,
                ..Face::default()
            },
            AURA_ID => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name: 3,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn subtypes(&self, card: u16, _face: u8) -> gx_prog::filter::Subtypes {
        if card == ROLE_ID {
            [ROLE_SUBTYPE, 0, 0, 0, 0, 0]
        } else {
            [0; gx_prog::filter::SUBTYPE_CELLS]
        }
    }

    fn role_subtype(&self) -> u16 {
        ROLE_SUBTYPE
    }
}

fn em(g: &mut St, d: &mut Dv, ev: Event) -> ObjRef {
    emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]).expect("emit")
}

fn spawn_bf(g: &mut St, d: &mut Dv, slot: u16, owner: u8, card: u16) -> ObjRef {
    let ev = Event::zone_move(
        0,
        u32::from(slot),
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card) | u32::from(owner) << 24);
    em(g, d, ev)
}

fn attach_obj(g: &mut St, d: &mut Dv, a: ObjRef, host: ObjRef) {
    let ev = Event::new(K::Attach, 0)
        .with_a(a.to_u32())
        .with_b(host.to_u32());
    em(g, d, ev);
}

fn bump_timestamp(g: &mut St, d: &mut Dv, o: ObjRef) {
    let ev = Event::new(K::SetFace, 0)
        .with_cause(face_change::TRANSFORM)
        .with_a(o.to_u32())
        .with_c(0);
    em(g, d, ev);
}

fn has_bit(set: &[u8], slot: u16) -> bool {
    let i = slot as usize;
    set[i / 8] & (1 << (i % 8)) != 0
}

#[test]
fn stale_role_in_flickered_host_chain_is_not_sibling_of_fresh_role() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut full = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);

    let armed = gx_alloc::check::arm();

    // Host H at slot 10 (incarnation 1) with Role r_stale attached.
    let h1 = spawn_bf(&mut g, &mut d, 10, 0, HOST_ID);
    let r_stale = spawn_bf(&mut g, &mut d, 11, 0, ROLE_ID);
    attach_obj(&mut g, &mut d, r_stale, h1);
    derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::SbaCand).expect("warm pull");

    // Flicker H to exile and back to battlefield without running SBAs so H
    // keeps slot 10 with a new incarnation while r_stale stays in slot 10's
    // attach_head chain with stale `attached = h1` (CR 400.7).
    let h_exile = em(
        &mut g,
        &mut d,
        Event::zone_move(
            0,
            h1.to_u32(),
            pack_dest(zone::exile(N), Pos::Top),
            Cause::Effect,
        ),
    );
    let h2 = em(
        &mut g,
        &mut d,
        Event::zone_move(
            0,
            h_exile.to_u32(),
            pack_dest(zone::battlefield(N), Pos::Bottom),
            Cause::Effect,
        ),
    );
    assert_eq!(h2.slot, h1.slot);
    assert_ne!(h2.incarnation, h1.incarnation);
    assert!(
        chain_of(&g.slots, h2.slot as usize).any(|x| x == r_stale.slot as usize),
        "r_stale must still sit in slot h's attach_head chain"
    );
    assert!(
        !attached_to(&g.slots, h2.slot as usize).any(|x| x == r_stale.slot as usize),
        "r_stale must not resolve as attached_to live host h2"
    );

    // Attach r_fresh (same controller p0) to live host h2, then refresh.
    let r_fresh = spawn_bf(&mut g, &mut d, 12, 0, ROLE_ID);
    attach_obj(&mut g, &mut d, r_fresh, h2);
    derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::SbaCand).expect("pre-bump pull");

    // Give r_stale a newer timestamp than r_fresh while r_stale remains a
    // stale link in slot h's attach_head chain.
    bump_timestamp(&mut g, &mut d, r_stale);
    assert!(g.slots[r_stale.slot as usize].timestamp > g.slots[r_fresh.slot as usize].timestamp);

    // Incremental refresh into `d` and full rebuild into `full`.
    let inc_sum = sba_cand::pull(&*g, &mut *d, &Prog, &mut *w)
        .expect("inc pull")
        .summary();
    *full = Dv::ZERO;
    {
        let reb = sba_cand::pull(&*g, &mut *full, &Prog, &mut *w).expect("full pull");
        assert!(
            !has_bit(reb.slots(obj::ROLE), r_fresh.slot),
            "full refresh must not mark r_fresh with obj::ROLE from stale sibling r_stale (CR 704.5z, 400.7)"
        );
        assert_eq!(
            reb.summary() & (1 << obj::ROLE),
            0,
            "full refresh summary must have no obj::ROLE candidate"
        );
        assert!(
            has_bit(reb.slots(obj::AURA), r_stale.slot),
            "r_stale must be flagged by obj::AURA (CR 704.5m)"
        );
        assert!(
            !has_bit(reb.slots(obj::AURA), r_fresh.slot),
            "r_fresh is legally attached to live host h2"
        );
        assert_eq!(
            inc_sum,
            reb.summary(),
            "incremental vs full sba_cand summary parity"
        );
    }
    assert_eq!(
        d.sba_cand, full.sba_cand,
        "incremental vs full sba_cand byte parity"
    );

    assert_eq!(armed.disarm(), 0, "stale Role SBA check must not allocate");
}

#[test]
fn multi_dirty_attachments_dedup_host_and_skip_non_roles() {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut full = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);

    let armed = gx_alloc::check::arm();

    // Host h with 2 Roles (r1, r2) and 4 plain non-Role Auras (a1..a4).
    let h = spawn_bf(&mut g, &mut d, 10, 0, HOST_ID);
    let r1 = spawn_bf(&mut g, &mut d, 11, 0, ROLE_ID);
    let r2 = spawn_bf(&mut g, &mut d, 12, 0, ROLE_ID);
    let a1 = spawn_bf(&mut g, &mut d, 13, 0, AURA_ID);
    let a2 = spawn_bf(&mut g, &mut d, 14, 0, AURA_ID);
    let a3 = spawn_bf(&mut g, &mut d, 15, 0, AURA_ID);
    let a4 = spawn_bf(&mut g, &mut d, 16, 0, AURA_ID);
    for a in [r1, r2, a1, a2, a3, a4] {
        attach_obj(&mut g, &mut d, a, h);
    }
    derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::SbaCand).expect("warm pull");

    // Dirty 4 attachments on the same host in one batch: r1 gets a newer
    // timestamp than r2 (flipping which Role has obj::ROLE), and a1..a3 also
    // get timestamp updates.
    bump_timestamp(&mut g, &mut d, r1);
    bump_timestamp(&mut g, &mut d, a1);
    bump_timestamp(&mut g, &mut d, a2);
    bump_timestamp(&mut g, &mut d, a3);

    // Pull Chars first so the SbaCand pull reports only SbaCand's own tested count.
    derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::Chars).expect("chars pull");
    let pull = derive::pull(&*g, &mut *d, &Prog, &mut *w, ViewId::SbaCand).expect("sba pull");
    let entries = match pull {
        Pull::Refreshed { entries, .. } => entries,
        Pull::Fresh => panic!("expected SbaCand refresh"),
    };

    // Full rebuild parity check.
    *full = Dv::ZERO;
    {
        let reb = sba_cand::pull(&*g, &mut *full, &Prog, &mut *w).expect("full pull");
        assert!(!has_bit(reb.slots(obj::ROLE), r1.slot), "r1 is now newest");
        assert!(has_bit(reb.slots(obj::ROLE), r2.slot), "r2 is now older");
    }
    assert_eq!(
        d.sba_cand, full.sba_cand,
        "incremental vs full sba_cand byte parity after 4 dirty attachments"
    );

    // 4 dirty slots + 1 Role sibling (r2); host deduplicated across a1..a3
    // and non-Role siblings a1..a4 skipped (on origin/main: 4 + 4*5 = 24).
    assert_eq!(
        entries, 5,
        "expected 4 dirty slots + 1 Role sibling retest (host dedup + non-Role skip), got {entries}"
    );

    assert_eq!(
        armed.disarm(),
        0,
        "multi-attachment sibling retest must not allocate"
    );
}

//! Role state-based action (CR 704.5z): per-controller newest-timestamp check,
//! owner's graveyard destination, incremental `sba_cand` refresh parity with a
//! full recompute (attach, layer-2 control change, phasing out), and zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, attach, layer};
use gx_view::sba_cand::{self, OBJ_CHECKS, obj};

type St = n4::Store;
type Dv = n4::Derived;
const N: usize = n4::N;

const ROLE_SUBTYPE: u16 = 1;
const HOST_ID: u16 = 1;
const ROLE_ID: u16 = 2;
const AURA_ID: u16 = 3;
const SEIZE_R: u16 = 10;

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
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

    fn subtypes(&self, card: u16, _: u8) -> gx_prog::filter::Subtypes {
        if card == ROLE_ID {
            [ROLE_SUBTYPE, 0, 0, 0, 0, 0]
        } else {
            [0; gx_prog::filter::SUBTYPE_CELLS]
        }
    }

    fn role_subtype(&self) -> u16 {
        ROLE_SUBTYPE
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine == SEIZE_R && part == 0).then_some(Part {
            ext: 0,
            layer: layer::L2,
            op: Op::Control,
            arg: Part::EFFECT_CONTROLLER,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
}

static PROG: Prog = Prog;

struct Log {
    ev: [Event; 2048],
    n: usize,
}

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.ev.get_mut(self.n) {
            *e = *ev;
        }
        self.n += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.n as u64,
            chain_hash: 0,
        }
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.n = m.ring_tail as usize;
        Ok(())
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Box<Log>,
    next: u16,
}

const DECK: [u16; 12] = [HOST_ID; 12];

impl W {
    fn new() -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(7));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 2048],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 2] = [&DECK, &DECK];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *w.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(&mut w.g, &mut w.d, &mut *w.log, &mut env);
        game::start(
            &mut cx,
            &Setup {
                decks: &decks,
                life: 20,
                format: 0,
            },
        )
        .unwrap();
        let mut o = w.step();
        let dec = loop {
            let Outcome::Decision(d) = o else {
                panic!("unexpected outcome: {o:?}");
            };
            if d.kind == DecisionKind::Priority && w.g.turn_plan.cursor == 3 {
                break d;
            }
            o = w.apply(&d, 0);
        };
        w.log.n = 0;
        (w, dec)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &PROG, &mut *self.x);
        apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    fn spawn_bf(&mut self, owner: u8, card: u16) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(zone::battlefield(N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        self.em(ev)
    }

    fn attach_to(&mut self, a: ObjRef, host: ObjRef) {
        let ev = Event::new(K::Attach, 0)
            .with_a(a.to_u32())
            .with_b(host.to_u32());
        self.em(ev);
    }

    fn seize(&mut self, k: u32, o: ObjRef, ctl: u8) {
        let mut r = CeRecord {
            src: o.to_u32(),
            scope: o.to_u32(),
            routine: SEIZE_R,
            dur_kind: dur::INDEFINITE,
            ..CeRecord::ZERO
        };
        r.set_controller(ctl);
        r.set_flags(ce_flag::LOCKED);
        let mut p = [0u16; RECORD_WORDS];
        assert!(record_to_words(&r, &mut p));
        let ev = Event::new(K::CeAdd, 0).with_c(k);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &p).unwrap();
    }

    fn assert_sba_parity(&mut self) {
        let inc_sum = sba_cand::pull(&*self.g, &mut *self.d, &PROG, &mut *self.x)
            .unwrap()
            .summary();
        let mut fresh = Box::new(Dv::ZERO);
        let full_sum = sba_cand::pull(&*self.g, &mut *fresh, &PROG, &mut *self.x)
            .unwrap()
            .summary();
        assert_eq!(inc_sum, full_sum, "sba_cand summary parity");
        for c in 0..OBJ_CHECKS {
            let inc_c = sba_cand::pull(&*self.g, &mut *self.d, &PROG, &mut *self.x)
                .unwrap()
                .slots(c)
                .to_vec();
            let full_c = sba_cand::pull(&*self.g, &mut *fresh, &PROG, &mut *self.x)
                .unwrap()
                .slots(c)
                .to_vec();
            assert_eq!(inc_c, full_c, "obj check {c} parity");
        }
    }
}

#[test]
fn role_sba_keeps_newest_per_controller_and_uses_owners_graveyard() {
    let (mut w, dec) = W::new();
    let h1 = w.spawn_bf(1, HOST_ID);
    let h2 = w.spawn_bf(1, HOST_ID);

    // Three Roles under p0 on h1 (oldest, middle, newest), one Role under p1 on h1,
    // one non-Role Aura under p0 on h1 (newer than all Roles), and one Role under p0 on h2.
    let r1 = w.spawn_bf(0, ROLE_ID);
    w.attach_to(r1, h1);
    let r2 = w.spawn_bf(0, ROLE_ID);
    w.attach_to(r2, h1);
    let r3 = w.spawn_bf(0, ROLE_ID);
    w.attach_to(r3, h1);
    let theirs = w.spawn_bf(1, ROLE_ID);
    w.attach_to(theirs, h1);
    let plain_aura = w.spawn_bf(0, AURA_ID);
    w.attach_to(plain_aura, h1);
    let other_host = w.spawn_bf(0, ROLE_ID);
    w.attach_to(other_host, h2);

    w.assert_sba_parity();
    w.log.n = 0;

    // Pass priority armed for zero allocations; the SBA pass runs before the next
    // player receives priority and poses no choice decision.
    let armed = gx_alloc::check::arm();
    let out = w.apply(&dec, 0);
    assert_eq!(armed.disarm(), 0, "Role SBA must not allocate");
    assert!(
        matches!(out, Outcome::Decision(d) if d.kind == DecisionKind::Priority),
        "no choice decision is posed for CR 704.5z: {out:?}"
    );

    let bf = zone::battlefield(N);
    let gy0 = zone::graveyard(0);
    let sba_moves: Vec<Event> = w.log.ev[..w.log.n]
        .iter()
        .copied()
        .filter(|e| e.kind == K::ZoneMove as u8 && e.cause == Cause::Sba as u8)
        .collect();
    assert_eq!(sba_moves.len(), 2, "two older Roles moved by SBA");
    for ev in &sba_moves {
        assert_eq!(ev.c(), pack_dest(gy0, Pos::Top));
    }
    assert_eq!(w.g.slots[r1.slot as usize].zone, gy0);
    assert_eq!(w.g.slots[r2.slot as usize].zone, gy0);
    assert_eq!(w.g.slots[r3.slot as usize].zone, bf);
    assert_eq!(w.g.slots[theirs.slot as usize].zone, bf);
    assert_eq!(w.g.slots[plain_aura.slot as usize].zone, bf);
    assert_eq!(w.g.slots[other_host.slot as usize].zone, bf);
}

#[test]
fn role_sba_incremental_refresh_tracks_control_and_phasing() {
    let (mut w, dec) = W::new();
    let h = w.spawn_bf(1, HOST_ID);

    // p0 controls r_old (owned by p0), p1 controls r_new (owned by p1) on the same host.
    let r_old = w.spawn_bf(0, ROLE_ID);
    w.attach_to(r_old, h);
    let r_new = w.spawn_bf(1, ROLE_ID);
    w.attach_to(r_new, h);

    w.assert_sba_parity();
    assert_eq!(
        sba_cand::pull(&*w.g, &mut *w.d, &PROG, &mut *w.x)
            .unwrap()
            .summary()
            & (1 << obj::ROLE),
        0
    );

    // A layer-2 control effect gives r_new to p0: now r_old must become a Role SBA
    // candidate via incremental sibling re-test.
    w.seize(0, r_new, 0);
    w.assert_sba_parity();
    let cand = sba_cand::pull(&*w.g, &mut *w.d, &PROG, &mut *w.x).unwrap();
    assert_ne!(cand.summary() & (1 << obj::ROLE), 0);
    let role_set = cand.slots(obj::ROLE);
    assert_ne!(
        role_set[r_old.slot as usize / 8] & (1 << (r_old.slot % 8)),
        0
    );
    assert_eq!(
        role_set[r_new.slot as usize / 8] & (1 << (r_new.slot % 8)),
        0
    );

    // Phase out r_new: r_old is now the only phased-in Role on h, so its candidate
    // bit must clear on incremental refresh.
    let ph = Event::new(K::PhaseOut, 0).with_a(r_new.to_u32());
    w.em(ph);
    assert_ne!(
        w.g.slots[r_new.slot as usize].status & status::PHASED_OUT,
        0
    );
    w.assert_sba_parity();
    assert_eq!(
        sba_cand::pull(&*w.g, &mut *w.d, &PROG, &mut *w.x)
            .unwrap()
            .summary()
            & (1 << obj::ROLE),
        0
    );

    // Phase r_new back in, give control of r_old to p1 and end r_new's control effect:
    // now p1 controls both r_old (owned by p0) and r_new (owned by p1), so passing
    // priority puts r_old into p0's (its OWNER's) graveyard.
    w.em(Event::new(K::PhaseIn, 0).with_a(r_new.to_u32()));
    w.em(Event::new(K::CeEnd, 0).with_c(0));
    w.seize(1, r_old, 1);
    w.assert_sba_parity();
    let out = w.apply(&dec, 0);
    assert!(matches!(out, Outcome::Decision(d) if d.kind == DecisionKind::Priority));
    assert_eq!(w.g.slots[r_old.slot as usize].zone, zone::graveyard(0));
    assert_eq!(w.g.slots[r_new.slot as usize].zone, zone::battlefield(N));
}

#[test]
fn role_sba_ignores_stale_role_from_flickered_host_incarnation() {
    let (mut w, dec) = W::new();
    let h1 = w.spawn_bf(1, HOST_ID);
    let r_stale = w.spawn_bf(0, ROLE_ID);
    w.attach_to(r_stale, h1);
    w.assert_sba_parity();

    // Flicker h1 to exile and back into the same slot without an intervening
    // SBA pass: r_stale remains in slot h's attach_head chain with stale
    // `attached = h1` (CR 400.7).
    let h_exile = w.em(Event::zone_move(
        0,
        h1.to_u32(),
        pack_dest(zone::exile(N), Pos::Top),
        Cause::Effect,
    ));
    let h2 = w.em(Event::zone_move(
        0,
        h_exile.to_u32(),
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Effect,
    ));
    assert_eq!(h2.slot, h1.slot);
    assert_ne!(h2.incarnation, h1.incarnation);

    // Attach r_fresh (same controller p0) to live host h2, then give r_stale
    // a newer timestamp than r_fresh within the same batch before SBAs run.
    let r_fresh = w.spawn_bf(0, ROLE_ID);
    w.attach_to(r_fresh, h2);

    w.em(Event::new(K::SetFace, 0)
        .with_cause(gx_state::event::emit::face_change::TRANSFORM)
        .with_a(r_stale.to_u32())
        .with_c(0));
    assert!(
        w.g.slots[r_stale.slot as usize].timestamp > w.g.slots[r_fresh.slot as usize].timestamp
    );

    // Run SBA pass via priority pass: r_stale goes to graveyard (CR 704.5m
    // illegal attachment), while r_fresh must remain on the battlefield
    // (CR 704.5z, 400.7).
    let armed = gx_alloc::check::arm();
    let out = w.apply(&dec, 0);
    assert_eq!(armed.disarm(), 0, "Role SBA pass must not allocate");
    assert!(matches!(out, Outcome::Decision(d) if d.kind == DecisionKind::Priority));
    assert_eq!(
        w.g.slots[r_stale.slot as usize].zone,
        zone::graveyard(0),
        "r_stale must be binned by CR 704.5m"
    );
    assert_eq!(
        w.g.slots[r_fresh.slot as usize].zone,
        zone::battlefield(N),
        "r_fresh must remain on the battlefield (CR 704.5z, 400.7)"
    );
}

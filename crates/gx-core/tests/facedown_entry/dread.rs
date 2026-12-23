//! Manifest dread with `MAY_EXILE_ENTERING` (CR 701.62a, 701.62b, 614.1a):
//! exact checks for both accepting (option 0) and declining (option 1) the
//! optional exile replacement.

use gx_state::journal::Full;

use super::{
    Book, DREAD_WATCH, Decision, DecisionKind, Env, Event, FullLog, FullLogError, FullMark, K,
    ObjRef, Outcome, PLAIN_CARD, Pos, SPELL_CARD, St, StoreRng, World, apply, status, stub, zone,
};

struct RecLog {
    rows: Box<[Event; 1024]>,
    n: usize,
}

impl RecLog {
    fn new() -> Self {
        Self {
            rows: Box::new([Event::ZERO; 1024]),
            n: 0,
        }
    }

    fn rows(&self) -> &[Event] {
        &self.rows[..self.n.min(self.rows.len())]
    }
}

impl FullLog for RecLog {
    fn append(&mut self, ev: &Event) {
        if let Some(slot) = self.rows.get_mut(self.n) {
            *slot = *ev;
        }
        self.n += 1;
    }

    fn mark(&self) -> FullMark {
        FullMark {
            ring_tail: self.n as u64,
            chain_hash: 0,
        }
    }

    fn check(&self, _: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }

    fn restore(&mut self, m: FullMark) -> Result<(), FullLogError> {
        self.n = m.ring_tail as usize;
        Ok(())
    }
}

fn apply_logged(w: &mut World, log: &mut RecLog, d: &Decision, i: u16) -> Outcome {
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &w.book, &mut *w.x);
    apply::<Full, dyn FullLog, St, StoreRng>(&mut w.g, &mut w.d, log, &mut env, d.tag, i).expect("apply")
}

fn resolve_logged(w: &mut World, log: &mut RecLog, start: Decision, choices: &[u16]) -> u32 {
    let mut d = start;
    let mut ci = 0;
    let mut seen_choose = 0u32;
    for _ in 0..128 {
        let pick = if d.kind == DecisionKind::Choose {
            seen_choose += 1;
            let p = choices.get(ci).copied().unwrap_or(0);
            ci += 1;
            p
        } else {
            0
        };
        let Outcome::Decision(next) = apply_logged(w, log, &d, pick) else {
            panic!("expected decision");
        };
        d = next;
        if d.kind == DecisionKind::Priority && w.stack_len() == 0 {
            return seen_choose;
        }
    }
    panic!("resolution did not finish");
}

struct DreadRun {
    w: World,
    log: RecLog,
    caster: u8,
    first: ObjRef,
    second: ObjRef,
    choices: u32,
}

fn run_dread_with_exile(choices: &[u16]) -> DreadRun {
    let deck = [SPELL_CARD; 15];
    let mut w = World::new(
        Book::new("MANIFEST r0, ctx.controller, #2\nRET", 0x11),
        &deck,
    );
    let (d, caster) = w.ready_to_cast();
    let bf = zone::battlefield(4);
    let lib = zone::library(usize::from(caster));

    w.put_card(stub::MAY_EXILE_ENTERING, caster, bf);
    w.put_card(DREAD_WATCH, caster, bf);
    w.clear_library(caster);
    let first = w.put_card_at(PLAIN_CARD, caster, lib, Pos::Bottom);
    let second = w.put_card_at(PLAIN_CARD, caster, lib, Pos::Bottom);

    let mut log = RecLog::new();
    let armed = gx_alloc::check::arm();
    let p = match apply_logged(&mut w, &mut log, &d, 1) {
        Outcome::Decision(d) => d,
        other => panic!("expected decision {other:?}"),
    };
    let seen = resolve_logged(&mut w, &mut log, p, choices);
    assert_eq!(armed.disarm(), 0);
    assert!(
        log.n <= log.rows.len(),
        "event log overflowed ({} > {})",
        log.n,
        log.rows.len()
    );

    DreadRun {
        w,
        log,
        caster,
        first,
        second,
        choices: seen,
    }
}

/// CR 701.62a, 701.62b, 614.1a: when the decider accepts `MAY_EXILE_ENTERING`
/// (choice 0) during manifest dread, the chosen card is exiled face up, the
/// paired `TurnFaceDown` row naming the object the move made is dropped, the
/// unchosen card is milled to the graveyard, and the "manifests dread" trigger
/// still fires.
#[test]
fn manifest_dread_with_may_exile_entering_accepted_exiles_the_card_face_up() {
    // Choice 0: pick first card; Choice 1: accept exile replacement (option 0).
    let run = run_dread_with_exile(&[0, 0]);
    let gy = zone::graveyard(usize::from(run.caster));
    let exile = zone::exile(4);

    assert!(
        run.choices >= 2,
        "expected library + replacement choice, got {}",
        run.choices
    );
    let s1 = run.w.g.slots[usize::from(run.first.slot)];
    let z1 = s1.zone;
    assert_eq!(z1, exile, "accepted MAY_EXILE_ENTERING must exile first");
    assert_eq!(
        s1.status & status::FACE_DOWN,
        0,
        "exiled card must not have FACE_DOWN status"
    );

    let made = ObjRef {
        slot: run.first.slot,
        incarnation: zone::next_incarnation(run.first.incarnation),
    };
    assert_eq!(
        s1.incarnation, made.incarnation,
        "first moved once to make the exiled object"
    );
    let turned_face_down = run
        .log
        .rows()
        .iter()
        .any(|ev| ev.event_kind() == Some(K::TurnFaceDown) && ev.a == made.to_u32());
    assert!(
        !turned_face_down,
        "no TurnFaceDown row may name the object the redirected move made"
    );

    assert_eq!(
        run.w.g.slots[usize::from(run.second.slot)].zone,
        gy,
        "second must be milled to graveyard"
    );
    assert_eq!(
        run.w.g.seats[usize::from(run.caster)].life,
        23,
        "manifests-dread trigger must fire"
    );
}

/// CR 701.62a, 701.62b, 614.1a: when the decider declines `MAY_EXILE_ENTERING`
/// (choice 1) during manifest dread, the chosen card enters the battlefield
/// face down, the unchosen card is milled to the graveyard, and the "manifests
/// dread" trigger fires.
#[test]
fn manifest_dread_with_may_exile_entering_declined_manifests_the_card() {
    // Choice 0: pick first card; Choice 1: decline exile replacement (option 1).
    let run = run_dread_with_exile(&[0, 1]);
    let bf = zone::battlefield(4);
    let gy = zone::graveyard(usize::from(run.caster));

    assert!(
        run.choices >= 2,
        "expected library + replacement choice, got {}",
        run.choices
    );
    let s1 = run.w.g.slots[usize::from(run.first.slot)];
    let z1 = s1.zone;
    assert_eq!(
        z1, bf,
        "declined MAY_EXILE_ENTERING must manifest first onto battlefield"
    );
    assert_ne!(
        s1.status & status::FACE_DOWN,
        0,
        "manifested card must enter face down"
    );

    let made = ObjRef {
        slot: run.first.slot,
        incarnation: zone::next_incarnation(run.first.incarnation),
    };
    assert_eq!(
        s1.incarnation, made.incarnation,
        "first moved once to make the manifested permanent"
    );
    let turned_face_down = run
        .log
        .rows()
        .iter()
        .any(|ev| ev.event_kind() == Some(K::TurnFaceDown) && ev.a == made.to_u32());
    assert!(
        turned_face_down,
        "declined manifest must emit TurnFaceDown naming the manifested object"
    );

    assert_eq!(
        run.w.g.slots[usize::from(run.second.slot)].zone,
        gy,
        "second must be milled to graveyard"
    );
    assert_eq!(
        run.w.g.seats[usize::from(run.caster)].life,
        23,
        "manifests-dread trigger must fire"
    );
}

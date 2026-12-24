//! #437 & CR 508.1a / 509.1a: combat declaration undo marks always open and
//! replay. CR 508.1a opens the mark before the first declare-attackers decision
//! and closes it once tapping and any attack costs (508.1f-508.1j) complete;
//! CR 509.1a opens a mark per defending seat before its first declare-blockers
//! decision and closes it once that seat finishes (509.1d-509.1f). Every
//! decision and answer sits under an open mark (03 "Undo marks", "Savepoints";
//! 10 "Combat") and replays byte-identically under `gx-log`. Every engine call
//! runs armed with zero allocations.

gx_alloc::install!();

mod combat_support;
use combat_support as cs;
use cs::{Decision, DecisionKind, Full, ObjRef, Outcome, Rec, class, code};
use gx_compile::layout::types as ty;
use gx_state::event::EmitStore;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::zone::Cause;
use gx_view::ce::part::{Face, Program};

/// A [`cs::W`] whose `Full` log is a replayable record.
type W = cs::W<Full, Rec>;

impl W {
    /// Puts `card` onto the battlefield for `owner` through a logged
    /// `ZoneMove` alone: no store write outside a row, so the game replays.
    fn put(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next_slot();
        let ev = cs::Event::zone_move(
            0,
            u32::from(slot),
            cs::pack_dest(cs::zone::battlefield(cs::n4::N), cs::Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        gx_state::event::emit::<Full, Rec, cs::St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &ev,
            &[],
        )
        .unwrap()
    }
}

/// CR 508.1a, 508.1h-508.1j, 734.1: an attack cost `{W}` paid with a dual
/// source in the 508.1i mana window. The declaration's mark opens before the
/// first attacker decision and closes when the cost is paid, and every
/// decision in between replays.
#[test]
fn a_combat_payment_mark_replays() {
    let mut w = W::logged(13);
    let a = w.active();
    let def = cs::next_seat(a);
    let boar = w.put(cs::TOLL_BOAR_W, a);
    let dual = w.put(cs::DUAL_WR, a);
    assert_eq!(
        w.g.slots[boar.slot as usize].controller(),
        a,
        "the row set it"
    );

    // The boar attacks only once it is not summoning-sick (CR 302.6), so
    // step to a declaration that lists its ATTACK code.
    let code = cs::attack_code(boar, u32::from(def));
    let o = w.step();
    let Outcome::Decision(d) = w.until(o, |w, d| {
        d.kind == DecisionKind::DeclareAttackers && w.codes(d).contains(&code)
    }) else {
        panic!("expected a declare-attackers decision listing the boar");
    };

    // The mark is open at the decision: replay holds it (MarkOpen).
    assert_eq!(w.g.regions().mb.open_marks(), 1, "508.1a: the mark is open");
    assert_eq!(w.count(cs::EventKind::MarkOpen), 1);
    assert_replays(&w);

    let Outcome::Decision(d) = pick(&mut w, &d, code) else {
        panic!("expected the 508.1i mana window");
    };
    assert_eq!(d.kind, DecisionKind::Choose);
    // The mark stays open through the window, and the answer's savepoint
    // lines are logged (SaveLine: open, then back to the mark's line).
    assert_eq!(w.g.regions().mb.open_marks(), 1);
    assert!(w.count(cs::EventKind::SaveLine) >= 2, "one guard answered");
    assert_eq!(w.count(cs::EventKind::SaveLine) % 2, 0);
    assert_replays(&w);

    let white = cs::code(
        cs::class::MANA,
        gx_core::control::activate::operand(dual.slot, 0),
    );
    // Activating the source for {W} lets the frame pay at the 508.1j payment
    // step without a further window: the locked cost is paid and the mark
    // closes.
    let Outcome::Decision(_) = pick(&mut w, &d, white) else {
        panic!("expected the game after the payment");
    };
    assert_eq!(w.g.regions().mb.open_marks(), 0, "508.1j: the mark closed");
    assert_eq!(w.count(cs::EventKind::MarkClose), 1);
    assert_ne!(w.g.slots[boar.slot as usize].status & cs::status::TAPPED, 0);
    assert_ne!(w.g.slots[dual.slot as usize].status & cs::status::TAPPED, 0);
    assert_replays(&w);

    // The next step after the payment replays too, with no mark open.
    let _ = w.step();
    assert_eq!(w.g.regions().mb.open_marks(), 0, "no mark is left open");
    assert_replays(&w);
}

fn pick(w: &mut W, d: &cs::Decision, want: u32) -> Outcome {
    w.pick(d, want)
}

#[track_caller]
fn assert_replays(w: &W) {
    if let Err(e) = w.verify() {
        panic!(
            "the replay differs from the live store at {} rows: {e:?}",
            w.log.log.len()
        );
    }
}

/// Minimal `Program` with `has_combat_checks() == false` so plain combat runs
/// the fast path (`TAP -> OBSERVE`, `DONE -> finish_seat`) without `pc::TOTAL`.
struct PlainBook;

impl Program for PlainBook {
    fn face(&self, card: u16, _: u8) -> Face {
        if card == cs::BEAR {
            Face {
                types: ty::CREATURE,
                power: 2,
                toughness: 2,
                name: u32::from(card),
                ..Face::default()
            }
        } else {
            Face::default()
        }
    }
}

type PlainCtx<'a> = cs::Ctx<'a, 'a, Full, Rec, cs::St, cs::StoreRng>;

struct Plain {
    g: Box<cs::St>,
    d: Box<cs::Dv>,
    x: Box<Scratch>,
    log: Rec,
    next: u16,
}

impl Plain {
    fn logged(seed: u64) -> Self {
        let mut g = Box::new(cs::St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let log = Rec::new(*g);
        let mut p = Self {
            g,
            d: Box::new(cs::Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log,
            next: 400,
        };
        let deck = [1u16; 12];
        let decks: [&[u16]; 4] = [&deck; 4];
        let mut src = cs::StoreRng;
        let mut env = cs::Env::new(&mut src, &PlainBook, &mut *p.x);
        let mut cx = PlainCtx::new(&mut p.g, &mut p.d, &mut p.log, &mut env);
        let setup = cs::Setup {
            decks: &decks,
            life: 20,
            format: 0,
        };
        cs::game::start(&mut cx, &setup).unwrap();
        let o = p.step();
        p.advance(o, |_, d| d.kind == DecisionKind::Priority);
        p
    }

    fn active(&mut self) -> u8 {
        gx_core::control::step::active(&mut *self.g)
    }

    fn put_bear(&mut self, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let dst = cs::pack_dest(cs::zone::battlefield(cs::n4::N), cs::Pos::Bottom);
        let ev = cs::Event::zone_move(0, u32::from(slot), dst, Cause::Create)
            .with_b(u32::from(cs::BEAR) | u32::from(owner) << 24);
        gx_state::event::emit::<Full, Rec, cs::St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &ev,
            &[],
        )
        .unwrap()
    }

    fn step(&mut self) -> Outcome {
        let mut src = cs::StoreRng;
        let mut env = cs::Env::new(&mut src, &PlainBook, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = cs::step::<Full, Rec, cs::St, cs::StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "step allocated");
        r
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = cs::StoreRng;
        let mut env = cs::Env::new(&mut src, &PlainBook, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = cs::apply::<Full, Rec, cs::St, cs::StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "apply allocated");
        r
    }

    fn codes(&mut self, d: &Decision) -> Vec<u32> {
        let mut src = cs::StoreRng;
        let mut env = cs::Env::new(&mut src, &PlainBook, &mut *self.x);
        let mut cx = PlainCtx::new(&mut self.g, &mut self.d, &mut self.log, &mut env);
        let f = cx.frame(d.frame).unwrap();
        (0..d.count)
            .map(|i| gx_core::legal::nth(&mut cx, f, d.kind, u32::from(i)).unwrap())
            .collect()
    }

    fn pick(&mut self, d: &Decision, want: u32) -> Outcome {
        let i = self.codes(d).iter().position(|&c| c == want).expect("code");
        self.apply(d, i as u16)
    }

    fn advance(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut Self, &Decision) -> bool,
    ) -> Outcome {
        let done = code(class::DONE, 0);
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else { return o };
            if stop(self, &d) {
                return o;
            }
            let combat = matches!(
                d.kind,
                DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers
            );
            o = if combat && self.codes(&d).contains(&done) {
                self.pick(&d, done)
            } else {
                self.apply(&d, 0)
            };
        }
        panic!("no stop");
    }

    fn count(&self, k: cs::EventKind) -> usize {
        (0..self.log.log.len())
            .filter(|&i| self.log.log.event(i).and_then(|e| e.event_kind()) == Some(k))
            .count()
    }

    #[track_caller]
    fn check(&mut self, open: usize, opens: usize, closes: usize) {
        assert_eq!(self.g.regions().mb.open_marks(), open);
        assert_eq!(self.count(cs::EventKind::MarkOpen), opens);
        assert_eq!(self.count(cs::EventKind::MarkClose), closes);
        if let Err(e) = gx_log::replay::verify(&self.log, &self.g) {
            panic!("plain replay differs at {} rows: {e:?}", self.log.log.len());
        }
    }
}

fn dec(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

/// CR 508.1a (`!has_combat_checks()`): `DeclareAttackers` opens a mark before
/// the first decision, keeps it across choices, closes it on `DONE` (with or
/// without attackers), and replays byte-identically.
#[test]
fn plain_declare_attackers_opens_and_closes_508_1a_mark_and_replays() {
    assert!(!PlainBook.has_combat_checks());
    let mut p = Plain::logged(21);
    let a = p.active();
    let def = cs::next_seat(a);
    let (c1, c2) = (p.put_bear(a), p.put_bear(a));
    let atk1 = cs::attack_code(c1, u32::from(def));

    let o = p.step();
    let d = dec(p.advance(o, |p, d| {
        d.kind == DecisionKind::DeclareAttackers && p.codes(d).contains(&atk1)
    }));
    p.check(1, 1, 0);

    let d = dec(p.pick(&d, atk1));
    assert_eq!(d.kind, DecisionKind::DeclareAttackers);
    p.check(1, 1, 0);

    let after = dec(p.pick(&d, code(class::DONE, 0)));
    assert_eq!(after.kind, DecisionKind::Priority);
    p.check(0, 1, 1);
    assert_ne!(p.g.slots[c1.slot as usize].status & cs::status::TAPPED, 0);
    assert_eq!(p.g.slots[c2.slot as usize].status & cs::status::TAPPED, 0);

    // Zero-attacker DONE also opens and closes its 508.1a mark cleanly.
    let mut p0 = Plain::logged(22);
    let a0 = p0.active();
    let bear = p0.put_bear(a0);
    let atk0 = cs::attack_code(bear, u32::from(cs::next_seat(a0)));
    let o = p0.step();
    let d = dec(p0.advance(o, |p, d| {
        d.kind == DecisionKind::DeclareAttackers && p.codes(d).contains(&atk0)
    }));
    p0.check(1, 1, 0);
    let _ = dec(p0.pick(&d, code(class::DONE, 0)));
    p0.check(0, 1, 1);
}

/// CR 509.1a (`!has_combat_checks()`, 4P APNAP): each defending seat with
/// blockers opens and closes its own mark (both `n == 0` and `DONE` paths); a
/// seat with no blockers opens no mark. Every boundary replays identically.
#[test]
fn plain_declare_blockers_multi_seat_apnap_opens_and_closes_mark_per_seat() {
    let mut p = Plain::logged(31);
    let a = p.active();
    let d1 = cs::next_seat(a);
    let d2 = cs::next_seat(d1);
    let d3 = cs::next_seat(d2);
    let (a1, a2, a3) = (p.put_bear(a), p.put_bear(a), p.put_bear(a));
    let (b1, b2a, _b2b) = (p.put_bear(d1), p.put_bear(d2), p.put_bear(d2));
    let atk1 = cs::attack_code(a1, u32::from(d1));
    let atk2 = cs::attack_code(a2, u32::from(d2));
    let atk3 = cs::attack_code(a3, u32::from(d3));

    let o = p.step();
    let d = dec(p.advance(o, |p, d| {
        d.kind == DecisionKind::DeclareAttackers && d.seat == a && p.codes(d).contains(&atk1)
    }));
    let base = p.count(cs::EventKind::MarkOpen);
    p.check(1, base, base - 1);

    let d = dec(p.pick(&d, atk1));
    let d = dec(p.pick(&d, atk2));
    let o = p.pick(&d, atk3);
    p.check(0, base, base);

    let d = dec(p.advance(o, |_, d| d.kind == DecisionKind::DeclareBlockers));
    assert_eq!(d.seat, d1);
    p.check(1, base + 1, base);

    // `d1` exhausts blockers (`n == 0` -> finish_seat closes d1's mark) and `d2` opens its mark.
    let blk1 = cs::block_code(&p.g, b1, a1);
    let d = dec(p.pick(&d, blk1));
    assert_eq!(d.seat, d2);
    p.check(1, base + 2, base + 1);

    let blk2 = cs::block_code(&p.g, b2a, a2);
    let d = dec(p.pick(&d, blk2));
    assert_eq!((d.kind, d.seat), (DecisionKind::DeclareBlockers, d2));
    p.check(1, base + 2, base + 1);

    // `d2` chooses DONE (closes d2's mark); `d3` has no blockers (opens no mark) -> Priority.
    let after = dec(p.pick(&d, code(class::DONE, 0)));
    assert_eq!(after.kind, DecisionKind::Priority);
    p.check(0, base + 2, base + 2);
    let _ = p.step();
    p.check(0, base + 2, base + 2);
}

/// CR 508.1j, 509.1f, 734.1: unpayable attack and block taxes roll back to
/// their 508.1a / 509.1a marks, re-open cleanly on retry, and replay.
#[test]
fn unpayable_attack_and_block_taxes_roll_back_and_reopen_marks_cleanly() {
    let done = code(class::DONE, 0);

    // Part A: unpayable attack tax rolls back and re-opens the 508.1a mark.
    let mut w = W::logged(41);
    let a = w.active();
    let def = cs::next_seat(a);
    let (boar, pain) = (w.put(cs::TOLL_BOAR_W, a), w.put(cs::PAIN_WR, a));
    let life = w.g.seats[usize::from(a)].life;
    let atk = cs::attack_code(boar, u32::from(def));
    let o = w.step();
    let d = dec(w.until(o, |w, d| {
        d.kind == DecisionKind::DeclareAttackers && w.codes(d).contains(&atk)
    }));
    assert_eq!(w.g.regions().mb.open_marks(), 1);
    let d = dec(pick(&mut w, &d, atk));
    let red = code(
        class::MANA,
        gx_core::control::activate::operand(pain.slot, 1),
    );
    let retry = dec(pick(&mut w, &d, red));
    assert_eq!(retry.kind, DecisionKind::DeclareAttackers);
    assert_eq!(w.g.regions().mb.open_marks(), 1);
    assert_eq!(w.g.seats[usize::from(a)].life, life);
    assert_eq!(
        w.g.slots[boar.slot as usize].status & (cs::status::TAPPED | cs::status::ATTACKING),
        0
    );
    assert_eq!(w.g.slots[pain.slot as usize].status & cs::status::TAPPED, 0);
    assert_replays(&w);
    let _ = dec(pick(&mut w, &retry, done));
    assert_eq!(w.g.regions().mb.open_marks(), 0);
    assert_replays(&w);

    // Part B: unpayable block tax rolls back and re-opens the 509.1a mark.
    let mut w = W::logged(42);
    let a = w.active();
    let def = cs::next_seat(a);
    let (bear, guard, pain) = (
        w.put(cs::BEAR, a),
        w.put(cs::TOLL_GUARD_W, def),
        w.put(cs::PAIN_WR, def),
    );
    let def_life = w.g.seats[usize::from(def)].life;
    let atk = cs::attack_code(bear, u32::from(def));
    let mut o = w.step();
    let d = loop {
        let d = dec(o);
        if d.kind == DecisionKind::DeclareAttackers && d.seat == a && w.codes(&d).contains(&atk) {
            break d;
        }
        let combat = matches!(
            d.kind,
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers
        );
        o = if combat && w.codes(&d).contains(&done) {
            pick(&mut w, &d, done)
        } else {
            w.apply(&d, 0)
        };
    };
    assert_eq!(w.g.regions().mb.open_marks(), 1);
    let o = pick(&mut w, &d, atk);
    assert_eq!(w.g.regions().mb.open_marks(), 0);
    let d = dec(w.until(o, |_, d| d.kind == DecisionKind::DeclareBlockers));
    assert_eq!((d.seat, w.g.regions().mb.open_marks()), (def, 1));
    assert_replays(&w);
    let blk = cs::block_code(&w.g, guard, bear);
    let d = dec(pick(&mut w, &d, blk));
    let red = code(
        class::MANA,
        gx_core::control::activate::operand(pain.slot, 1),
    );
    let retry = dec(pick(&mut w, &d, red));
    assert_eq!(
        (retry.kind, retry.seat),
        (DecisionKind::DeclareBlockers, def)
    );
    assert_eq!(w.g.regions().mb.open_marks(), 1);
    assert_eq!(w.g.seats[usize::from(def)].life, def_life);
    assert_eq!(
        w.g.slots[guard.slot as usize].status & cs::status::BLOCKING,
        0
    );
    assert_eq!(w.g.slots[pain.slot as usize].status & cs::status::TAPPED, 0);
    assert_replays(&w);
    let _ = dec(pick(&mut w, &retry, done));
    assert_eq!(w.g.regions().mb.open_marks(), 0);
    assert_replays(&w);
}

/// Regression test for mid-combat search (`Child::Mark`): opening a caller
/// `Undo` mark at a `DeclareAttackers` or `DeclareBlockers` decision (where the
/// 508.1a / 509.1a mark is already open), finishing combat under `Undo`, and
/// rolling back the caller mark restores the root store byte-for-byte.
#[test]
fn search_undo_mark_over_open_combat_mark_closes_and_rolls_back_cleanly() {
    use gx_state::event::{open_mark, rollback};
    use gx_state::fork::n4 as fk;
    use gx_state::journal::{MarkError, Undo};

    let done = code(class::DONE, 0);
    let mut p = Plain::logged(51);
    let a = p.active();
    let def = cs::next_seat(a);
    let atk_obj = p.put_bear(a);
    let blk_obj = p.put_bear(def);
    let atk = cs::attack_code(atk_obj, u32::from(def));

    let o = p.step();
    let d_atk = dec(p.advance(o, |p, d| {
        d.kind == DecisionKind::DeclareAttackers && d.seat == a && p.codes(d).contains(&atk)
    }));
    assert_eq!(p.g.regions().mb.open_marks(), 1);

    // Search `Child::Mark` at `DeclareAttackers` root: apply `DONE`, roll back.
    let before_atk = Box::new(*p.g);
    let h = open_mark::<Undo, (), cs::St>(&mut *p.g, &()).unwrap();
    let idx = p.codes(&d_atk).iter().position(|&c| c == done).unwrap() as u16;
    {
        let mut src = cs::StoreRng;
        let mut env = cs::Env::new(&mut src, &PlainBook, &mut *p.x);
        let armed = gx_alloc::check::arm();
        let o = cs::apply::<Undo, (), cs::St, cs::StoreRng>(
            &mut p.g,
            &mut p.d,
            &mut (),
            &mut env,
            d_atk.tag,
            idx,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "undo apply allocated");
        assert_eq!(dec(o).kind, DecisionKind::Priority);
    }
    let mut keeps = [cs::Event::ZERO; 4];
    rollback::<Undo, (), cs::St>(&mut p.g, &mut p.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert!(fk::live_eq(&p.g, &before_atk), "attack root restored");
    assert_eq!(p.g.regions().mb.open_marks(), 1);

    // Re-pose and finish DeclareAttackers normally, then advance to DeclareBlockers.
    let d_atk = dec(p.step());
    let o = p.pick(&d_atk, atk);
    let d_blk = dec(p.advance(o, |_, d| d.kind == DecisionKind::DeclareBlockers));
    assert_eq!((d_blk.seat, p.g.regions().mb.open_marks()), (def, 1));

    // Search `Child::Mark` at `DeclareBlockers` root: apply `BLOCK`, roll back.
    let before_blk = Box::new(*p.g);
    let blk = cs::block_code(&p.g, blk_obj, atk_obj);
    let h = open_mark::<Undo, (), cs::St>(&mut *p.g, &()).unwrap();
    let idx = p.codes(&d_blk).iter().position(|&c| c == blk).unwrap() as u16;
    {
        let mut src = cs::StoreRng;
        let mut env = cs::Env::new(&mut src, &PlainBook, &mut *p.x);
        let o = cs::apply::<Undo, (), cs::St, cs::StoreRng>(
            &mut p.g,
            &mut p.d,
            &mut (),
            &mut env,
            d_blk.tag,
            idx,
        )
        .unwrap();
        assert_eq!(dec(o).kind, DecisionKind::Priority);
    }
    rollback::<Undo, (), cs::St>(&mut p.g, &mut p.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert!(fk::live_eq(&p.g, &before_blk), "block root restored");
    assert_eq!(p.g.regions().mb.open_marks(), 1);

    // Unpayable attack tax under a caller `Undo` mark refuses to wipe out the
    // caller mark (`NotNewest`) so the caller's rollback still restores the root.
    let mut w = W::logged(52);
    let a = w.active();
    let def = cs::next_seat(a);
    let (boar, pain) = (w.put(cs::TOLL_BOAR_W, a), w.put(cs::PAIN_WR, a));
    let atk = cs::attack_code(boar, u32::from(def));
    let o = w.step();
    let d = dec(w.until(o, |w, d| {
        d.kind == DecisionKind::DeclareAttackers && w.codes(d).contains(&atk)
    }));
    let before_tax = Box::new(*w.g);
    let h = open_mark::<Undo, (), cs::St>(&mut *w.g, &()).unwrap();
    let atk_i = w.codes(&d).iter().position(|&c| c == atk).unwrap() as u16;
    let d_mana = {
        let mut src = cs::StoreRng;
        let mut env = cs::Env::new(&mut src, &w.book, &mut *w.x);
        dec(cs::apply::<Undo, (), cs::St, cs::StoreRng>(
            &mut w.g,
            &mut w.d,
            &mut (),
            &mut env,
            d.tag,
            atk_i,
        )
        .unwrap())
    };
    let red = code(
        class::MANA,
        gx_core::control::activate::operand(pain.slot, 1),
    );
    let red_i = w.codes(&d_mana).iter().position(|&c| c == red).unwrap() as u16;
    let err = {
        let mut src = cs::StoreRng;
        let mut env = cs::Env::new(&mut src, &w.book, &mut *w.x);
        cs::apply::<Undo, (), cs::St, cs::StoreRng>(
            &mut w.g,
            &mut w.d,
            &mut (),
            &mut env,
            d_mana.tag,
            red_i,
        )
        .unwrap_err()
    };
    assert_eq!(
        err,
        cs::StepError::Emit(gx_state::event::EmitError::Mark(MarkError::NotNewest))
    );
    rollback::<Undo, (), cs::St>(&mut w.g, &mut w.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert!(fk::live_eq(&w.g, &before_tax), "tax root restored intact");
    assert_eq!(w.g.regions().mb.open_marks(), 1);
}

/// Whether `o` is an attacking creature, as the maintained views say and as views built from
/// nothing say.
fn attacks(w: &mut W, o: ObjRef) -> [bool; 2] {
    use gx_view::derive::{Buffer, PullCx, ViewId};
    let mut new = Box::new(cs::Dv::ZERO);
    [&mut *w.d, &mut *new].map(|d| {
        PullCx::new(&w.book, &mut *w.x)
            .pull(&*w.g, d, ViewId::Chars)
            .unwrap();
        let e = gx_view::chars::entry_at(d.view().chars, usize::from(o.slot));
        gx_view::chars::status(&e) & 1 << gx_prog::filter::status::ATTACKING != 0
    })
}

/// CR 508.1k, 733.1: a chosen creature is attacking only once its cost is paid, and undoing
/// either end of the payment (by a guard's savepoint or the declaration's mark) puts the views back too.
#[test]
fn the_views_follow_a_payment_and_its_undo() {
    use gx_state::event::emit::{guard, undo_guard, unpaid};
    let mut w = W::logged(61);
    let a = w.active();
    let boar = w.put(cs::TOLL_BOAR_W, a);
    let pain = w.put(cs::PAIN_WR, a);
    let atk = cs::attack_code(boar, u32::from(cs::next_seat(a)));
    let o = w.step();
    let _ = dec(w.until(o, |w, d| {
        d.kind == DecisionKind::DeclareAttackers && w.codes(d).contains(&atk)
    }));
    assert_eq!(attacks(&mut w, boar), [false; 2], "not chosen yet");
    let d = dec(w.step());
    let d = dec(pick(&mut w, &d, atk));
    assert_eq!(d.kind, DecisionKind::Choose, "508.1i: the mana window");
    assert_ne!(w.g.slots[boar.slot as usize].status & cs::status::ATTACKING, 0);
    assert_eq!(attacks(&mut w, boar), [false; 2], "508.1i: being paid for");

    // The payment ends under a guard, and the guard is undone.
    let h = guard::<Full, Rec, cs::St>(&mut *w.g, &mut w.log).unwrap();
    let at = w.g.regions().control.top;
    let mut src = cs::StoreRng;
    let mut env = cs::Env::new(&mut src, &w.book, &mut *w.x);
    PlainCtx::new(&mut w.g, &mut w.d, &mut w.log, &mut env)
        .set_pc(at, unpaid::ATTACK.1[1] + 1)
        .unwrap();
    unpaid::restage(&w.g.regions(), &mut gx_state::event::EmitDerived::regions(&mut *w.d));
    assert_eq!(attacks(&mut w, boar), [true; 2], "508.1k: past the payment");
    undo_guard::<Full, Rec, cs::St>(&mut w.g, &mut w.d, &mut w.log, h).unwrap();
    assert_eq!(attacks(&mut w, boar), [false; 2], "being paid for again");

    // The mana has the wrong colour: the declaration is taken back whole.
    let mana = |i| code(class::MANA, gx_core::control::activate::operand(pain.slot, i));
    let d = dec(w.step());
    let d = dec(pick(&mut w, &d, mana(1)));
    assert_eq!(d.kind, DecisionKind::DeclareAttackers, "733.1: taken back");
    assert_eq!(attacks(&mut w, boar), [false; 2], "733.1: never declared");
    let d = dec(pick(&mut w, &d, atk));
    assert_eq!(attacks(&mut w, boar), [false; 2], "508.1i: being paid for");
    let _ = pick(&mut w, &d, mana(0));
    assert_eq!(attacks(&mut w, boar), [true; 2], "508.1k: paid");
}

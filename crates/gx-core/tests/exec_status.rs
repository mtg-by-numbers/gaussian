//! `gx-core::exec::status` (cr2-status): PHASE_OUT, PHASE_IN, PHASE_ALL,
//! DESIGNATE and UNDESIGNATE (CR 702.26b, 702.26g, 726.3, 727.3, 702.131c).

gx_alloc::install!();

use gx_core::exec::{Context, Exec, ExecError, Routine, Work};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Ctx, assemble, key_operand};
use gx_state::event::{Event, EventKind as K, designation, emit, open_mark, rollback};
use gx_state::event::{Purpose, SourceFlag};
use gx_state::journal::{Full, FullLog, FullMark, Undo};
use gx_state::rng::{ChanceError, ChanceSource};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::derive::{NoProgram, PullCx};
use gx_view::trig_index::filter;

type St = n4::Store;
type Dv = n4::Derived;

/// Counts emitted rows by kind.
struct Count([u32; 128]);

impl FullLog for Count {
    fn append(&mut self, ev: &Event) {
        self.0[(ev.kind & 0x7f) as usize] += 1;
    }
    fn mark(&self) -> FullMark {
        FullMark::ZERO
    }
    fn check(&self, _: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _: FullMark) -> Result<(), gx_state::journal::FullLogError> {
        Ok(())
    }
}

/// A chance source nothing draws from.
struct Never;

impl ChanceSource for Never {
    const FLAG: SourceFlag = SourceFlag::Tape;
    fn chance(&mut self, _: Purpose, _: u32) -> Result<u32, ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
    fn shuffle(&mut self, _: &mut [u16]) -> Result<(), ChanceError> {
        Err(ChanceError::BadResult { draw: 0 })
    }
}

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    log: Count,
    next: u16,
}

impl Game {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 4;
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            log: Count([0; 128]),
            next: 0,
        }
    }

    fn card(&mut self, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(7 | (owner as u32) << 24);
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Count([0; 128]), &ev, &[]).unwrap()
    }

    fn bf(&mut self, owner: u8) -> ObjRef {
        self.card(owner, zone::battlefield(4))
    }

    fn attach(&mut self, aura: ObjRef, host: ObjRef) {
        let ev = Event::new(K::Attach, 0)
            .with_a(aura.to_u32())
            .with_b(host.to_u32());
        emit::<Full, dyn FullLog, St>(&mut self.g, &mut self.d, &mut Count([0; 128]), &ev, &[]).unwrap();
    }

    fn run(&mut self, text: &str, regs: &[u32]) -> Result<(), ExecError> {
        self.run_dead(text, regs, 0)
    }

    fn run_dead(&mut self, text: &str, regs: &[u32], dead: u8) -> Result<(), ExecError> {
        self.run_ctx(Context::seats(0, 0), text, regs, dead)
    }

    fn run_with(&mut self, source: ObjRef, text: &str, regs: &[u32]) -> Result<(), ExecError> {
        let mut ctx = Context::seats(0, 0);
        ctx.slots[Ctx::Source as usize] = source.to_u32();
        self.run_ctx(ctx, text, regs, 0)
    }

    fn run_ctx(
        &mut self,
        ctx: Context,
        text: &str,
        regs: &[u32],
        dead: u8,
    ) -> Result<(), ExecError> {
        let mut ops = [Op::ZERO; 16];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let mut staged = [Event::ZERO; 32];
        let mut payload = [0u16; 32];
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            ctx,
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&NoProgram, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        ex.regs.dead = dead;
        let r = ex.run::<Full, dyn FullLog, St, Never>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Never,
            &routine,
            100,
        );
        assert_eq!(armed.disarm(), 0, "exec allocated");
        r.map(|_| ())
    }

    fn out(&self, o: ObjRef) -> bool {
        self.g.slots[o.slot as usize].status & status::PHASED_OUT != 0
    }

    fn holds(&self, seat: usize, id: u8) -> bool {
        self.g.seats[seat].designations & (1 << id) != 0
    }
}

/// CR 702.26b, 702.26d: the permanent phases out and stays the same object.
#[test]
fn phase_out_marks_the_permanent_and_keeps_it() {
    let mut t = Game::new();
    let a = t.bf(0);
    t.run("PHASE_OUT r0\nPHASE_OUT r0\nRET", &[a.to_u32()])
        .unwrap();
    assert!(t.out(a));
    assert!(t.g.resolve(a).is_some(), "same incarnation");
    assert_eq!(t.log.0[K::PhaseOut as usize], 1, "already out: nothing");
}

/// CR 702.26g: an attached Aura or Equipment phases out with its host.
#[test]
fn phase_out_takes_attachments() {
    let mut t = Game::new();
    let host = t.bf(0);
    let spur = t.bf(1);
    let other = t.bf(0);
    t.attach(spur, host);
    t.run("PHASE_OUT r0\nRET", &[host.to_u32()]).unwrap();
    assert!(t.out(host) && t.out(spur));
    assert!(!t.out(other));
    assert_eq!(t.log.0[K::PhaseOut as usize], 2);
}

/// A permanent not on the battlefield does not phase out.
#[test]
fn phase_out_needs_a_battlefield_permanent() {
    let mut t = Game::new();
    let c = t.card(0, zone::hand(0));
    t.run("PHASE_OUT r0\nRET", &[c.to_u32()]).unwrap();
    assert!(!t.out(c));
    assert_eq!(t.log.0[K::PhaseOut as usize], 0);
}

/// CR 702.26b, 702.26g: `PHASE_IN` clears `PHASED_OUT` on a phased-out
/// permanent and any indirectly phased-out attachment, keeping the same
/// incarnation; a second `PHASE_IN` in the same batch emits nothing more.
#[test]
fn phase_in_restores_permanent_and_attachment_and_dedups_in_batch() {
    let mut t = Game::new();
    let host = t.bf(0);
    let gear = t.bf(1);
    let other = t.bf(0);
    t.attach(gear, host);
    t.run(
        "PHASE_OUT r0\nPHASE_OUT r1\nRET",
        &[host.to_u32(), other.to_u32()],
    )
    .unwrap();
    assert!(t.out(host) && t.out(gear) && t.out(other));

    // Two PHASE_INs in one batch emit only one PhaseIn per object (host + gear).
    t.run(
        "BATCH_OPEN\nPHASE_IN r0\nPHASE_IN r0\nBATCH_CLOSE\nRET",
        &[host.to_u32()],
    )
    .unwrap();
    assert!(!t.out(host) && !t.out(gear));
    assert!(t.out(other), "unrelated phased-out permanent stays out");
    assert!(t.g.resolve(host).is_some(), "same incarnation");
    assert!(t.g.resolve(gear).is_some(), "same incarnation");
    assert_eq!(t.log.0[K::PhaseIn as usize], 2);
}

/// CR 702.26b, 608.2b: `PHASE_IN` on a phased-in permanent, a non-battlefield
/// card, a stale ref, or a dead register emits nothing.
#[test]
fn phase_in_ignores_phased_in_non_battlefield_stale_and_dead() {
    let mut t = Game::new();
    let a = t.bf(0);
    let hand = t.card(0, zone::hand(0));
    let stale = ObjRef {
        slot: a.slot,
        incarnation: a.incarnation.wrapping_add(1),
    };
    for o in [a, hand, stale] {
        t.run("PHASE_IN r0\nRET", &[o.to_u32()]).unwrap();
    }
    // Dead register (CR 608.2b) skips even when r0 holds a phased-out object.
    t.run("PHASE_OUT r0\nRET", &[a.to_u32()]).unwrap();
    assert!(t.out(a));
    t.run_dead("PHASE_IN r0\nRET", &[a.to_u32()], 1).unwrap();
    assert!(t.out(a), "dead operand skipped");
    assert_eq!(t.log.0[K::PhaseIn as usize], 0);
}

/// `PHASE_ALL seat`: everything the seat controls phases out, nothing else.
#[test]
fn phase_all_phases_out_a_seats_permanents() {
    let mut t = Game::new();
    let (a, b, c) = (t.bf(0), t.bf(0), t.bf(1));
    t.run("PHASE_ALL r0\nRET", &[0]).unwrap();
    assert!(t.out(a) && t.out(b) && !t.out(c));
}

/// CR 726.3, 727.3: one holder at a time; 702.131c: any number.
#[test]
fn designations_move_or_share() {
    let mut t = Game::new();
    for id in [designation::MONARCH, designation::INITIATIVE] {
        t.run(&format!("DESIGNATE r0, #{id}, #0\nRET"), &[1])
            .unwrap();
        assert!(t.holds(1, id));
        t.run(&format!("DESIGNATE r0, #{id}, #0\nRET"), &[1])
            .unwrap();
        t.run(&format!("DESIGNATE r0, #{id}, #0\nRET"), &[2])
            .unwrap();
        assert!(t.holds(2, id) && !t.holds(1, id), "id {id}");
    }
    let c = designation::CITYS_BLESSING;
    t.run(
        &format!("DESIGNATE r0, #{c}, #0\nDESIGNATE r1, #{c}, #0\nRET"),
        &[1, 2],
    )
    .unwrap();
    assert!(t.holds(1, c) && t.holds(2, c));
    t.run(&format!("UNDESIGNATE r0, #{c}\nRET"), &[1]).unwrap();
    assert!(!t.holds(1, c) && t.holds(2, c));
    // Re-taking a held designation is no new event, except the initiative
    // (CR 727.5): 2 + 3 + 2 takes, 1 loss each for the monarch and the
    // initiative moves, 1 undesignate.
    assert_eq!(t.log.0[K::Designate as usize], 7);
    assert_eq!(t.log.0[K::Undesignate as usize], 3);
}

/// An object operand (goaded, suspected: no store byte) is not built.
#[test]
fn designating_an_object_is_unsupported() {
    let mut t = Game::new();
    let a = t.bf(0);
    let r = t.run("DESIGNATE r0, #0, #0\nRET", &[a.to_u32()]);
    assert_eq!(
        r,
        Err(ExecError::Unsupported(gx_prog::op::Opcode::Designate))
    );
}

/// CR 701.37a, 701.37b: `DESIGNATE obj, OBJ_MONSTROUS, #0` sets the monstrous
/// bit of a live battlefield permanent's facts word and never touches
/// `status`; a stale reference, a card off the battlefield or a phased-out
/// permanent is a no-op (CR 702.26b, and the store refuses a designation
/// outside its zone); `UNDESIGNATE` clears it.
#[test]
fn designate_monstrous_marks_the_facts_word() {
    use gx_core::control::combat::require::OBJ_MONSTROUS;
    use gx_state::facts;

    let mut t = Game::new();
    let a = t.bf(0);
    let hand = t.card(0, zone::hand(0));
    let out = t.bf(0);
    t.run("PHASE_OUT r0\nRET", &[out.to_u32()]).unwrap();
    let status = t.g.slots[a.slot as usize].status;

    t.run(
        &format!("DESIGNATE r0, #{OBJ_MONSTROUS}, #0\nRET"),
        &[a.to_u32()],
    )
    .unwrap();
    assert_eq!(facts::get(t.g.facts[a.slot as usize], facts::MONSTROUS), 1);
    assert_eq!(
        t.g.slots[a.slot as usize].status, status,
        "status untouched"
    );
    assert_eq!(t.log.0[K::Designate as usize], 1);

    // A card that is not on the battlefield, or a reference to a past
    // incarnation of it: no bit and no event.
    let stale = ObjRef {
        slot: a.slot,
        incarnation: a.incarnation.wrapping_add(1),
    };
    for o in [hand, stale] {
        t.run(
            &format!("DESIGNATE r0, #{OBJ_MONSTROUS}, #0\nRET"),
            &[o.to_u32()],
        )
        .unwrap();
    }
    assert_eq!(
        facts::get(t.g.facts[hand.slot as usize], facts::MONSTROUS),
        0
    );
    assert_eq!(t.log.0[K::Designate as usize], 1);

    // A phased-out permanent is treated as though it does not exist (CR
    // 702.26b): no bit, no event.
    t.run(
        &format!("DESIGNATE r0, #{OBJ_MONSTROUS}, #1\nRET"),
        &[out.to_u32()],
    )
    .unwrap();
    assert_eq!(
        facts::get(t.g.facts[out.slot as usize], facts::MONSTROUS),
        0
    );
    assert_eq!(t.log.0[K::Designate as usize], 1);

    // UNDESIGNATE clears it.
    t.run(
        &format!("UNDESIGNATE r0, #{OBJ_MONSTROUS}\nRET"),
        &[a.to_u32()],
    )
    .unwrap();
    assert_eq!(facts::get(t.g.facts[a.slot as usize], facts::MONSTROUS), 0);
    assert_eq!(t.log.0[K::Undesignate as usize], 1);
}

/// CR 701.43, 701.43a: `DESIGNATE obj, OBJ_EXERT, seat` marks a live, phased-in
/// battlefield permanent via `EXERT_LINK`, merges distinct exerting seats into
/// one bitmask, is idempotent for the same seat, and ignores non-battlefield,
/// phased-out and stale objects.
#[test]
fn designate_exert_marks_battlefield_permanents_and_handles_edges() {
    use gx_core::control::combat::require::{EXERT_LINK, OBJ_EXERT};
    use gx_state::event::EmitStore;

    let mut t = Game::new();
    let a = t.bf(0);
    let hand = t.card(0, zone::hand(0));
    let out = t.bf(0);
    t.run("PHASE_OUT r0\nRET", &[out.to_u32()]).unwrap();

    // Exert `a` for seat 0: writes one LinkSet with bit 0.
    t.run(
        &format!("DESIGNATE r0, #{OBJ_EXERT}, #0\nRET"),
        &[a.to_u32()],
    )
    .unwrap();
    // Repeat for seat 0: idempotent, no second LinkSet.
    let before = t.log.0[K::LinkSet as usize];
    t.run(
        &format!("DESIGNATE r0, #{OBJ_EXERT}, #0\nRET"),
        &[a.to_u32()],
    )
    .unwrap();
    assert_eq!(t.log.0[K::LinkSet as usize], before);
    // Exert `a` for seat 2 too: merges bit 2 into the same record.
    t.run(
        &format!("DESIGNATE r0, #{OBJ_EXERT}, #2\nRET"),
        &[a.to_u32()],
    )
    .unwrap();
    let mask = {
        let r = t.g.regions();
        r.links.iter().enumerate().find_map(|(i, rec)| {
            let free = r
                .links_free
                .get(i / 32)
                .is_some_and(|w| w & (1 << (i % 32)) != 0);
            (!free && rec.owner == a.to_u32() && rec.link == EXERT_LINK).then_some(rec.value)
        })
    };
    assert_eq!(mask, Some((1 << 0) | (1 << 2)));

    // Non-battlefield, phased-out, and stale objects do nothing.
    let count = t.log.0[K::LinkSet as usize];
    let stale = ObjRef {
        slot: a.slot,
        incarnation: a.incarnation.wrapping_add(1),
    };
    for o in [hand, out, stale] {
        t.run(
            &format!("DESIGNATE r0, #{OBJ_EXERT}, #0\nRET"),
            &[o.to_u32()],
        )
        .unwrap();
    }
    assert_eq!(t.log.0[K::LinkSet as usize], count);

    // Invalid seat is an operand error.
    let bad = t.run(
        &format!("DESIGNATE r0, #{OBJ_EXERT}, #9\nRET"),
        &[a.to_u32()],
    );
    assert!(matches!(bad, Err(ExecError::Operand { .. })));
}

/// CR 702.26b, 702.26g: `PHASE_IN` on an already phased-in host is a no-op
/// and must not phase in a directly phased-out attachment.
#[test]
fn phase_in_skips_already_phased_in_host_and_keeps_phased_out_attachment() {
    let mut t = Game::new();
    let host = t.bf(0);
    let aura = t.bf(0);
    t.attach(aura, host);
    t.run("PHASE_OUT r0\nRET", &[aura.to_u32()]).unwrap();
    assert!(!t.out(host) && t.out(aura));

    t.run("PHASE_IN r0\nRET", &[host.to_u32()]).unwrap();
    assert!(!t.out(host));
    assert!(t.out(aura), "directly phased-out attachment stays out");
    assert_eq!(t.log.0[K::PhaseIn as usize], 0);
}

/// CR 702.26g: `PHASE_IN` on an indirectly phased-out attachment while its
/// host is phased out is a no-op and keeps it attached and phased out.
#[test]
fn phase_in_skips_indirectly_phased_out_attachment() {
    let mut t = Game::new();
    let host = t.bf(0);
    let aura = t.bf(0);
    t.attach(aura, host);
    t.run("PHASE_OUT r0\nRET", &[host.to_u32()]).unwrap();
    assert!(t.out(host) && t.out(aura));

    t.run("PHASE_IN r0\nRET", &[aura.to_u32()]).unwrap();
    assert!(t.out(host));
    assert!(t.out(aura), "indirectly phased-out attachment stays out");
    assert_eq!(t.g.slots[aura.slot as usize].attached, host.to_u32());
    assert_eq!(t.log.0[K::PhaseIn as usize], 0);
}

/// CR 610.4a: early `PHASE_IN` cancels any live `PHASE_UNTIL` delayed record
/// for the object via `DelayedEnd` in the same batch (deduped across repeat
/// `PHASE_IN` ops in an open batch).
#[test]
fn phase_in_cancels_live_phase_until_delayed_record() {
    let mut t = Game::new();
    let src = t.bf(0);
    let perm = t.bf(1);
    let key = key_operand(K::ZoneMove as u8, true, 0);
    let flt = filter::SELF;
    let asm = format!("PHASE_OUT r0\nLINK r0, #43\nDELAY #43, #{flt}, #{key}\nRET");
    t.run_with(src, &asm, &[perm.to_u32()]).unwrap();
    assert!(t.out(perm));
    assert_eq!(t.g.delayed_free[0] & 1, 0, "delayed row 0 live");
    assert_ne!(t.g.delayed[0].flags & 2, 0, "PHASE_UNTIL bit set");

    t.run(
        "BATCH_OPEN\nPHASE_IN r0\nPHASE_IN r0\nBATCH_CLOSE\nRET",
        &[perm.to_u32()],
    )
    .unwrap();
    assert!(!t.out(perm));
    assert_ne!(t.g.delayed_free[0] & 1, 0, "delayed row 0 freed");
    assert_eq!(t.log.0[K::PhaseIn as usize], 1);
    assert_eq!(t.log.0[K::DelayedEnd as usize], 1);
}

/// D6, CR 610.4a: rolling back a `PHASE_IN` batch that also staged `DelayedEnd`
/// restores both the permanent's phased-out status and the live `PHASE_UNTIL`
/// delayed record byte-for-byte with zero allocations.
#[test]
fn phase_in_with_delayed_end_rollback_is_byte_equal() {
    let mut t = Game::new();
    let src = t.bf(0);
    let perm = t.bf(1);
    let key = key_operand(K::ZoneMove as u8, true, 0);
    let flt = filter::SELF;
    let asm = format!("PHASE_OUT r0\nLINK r0, #43\nDELAY #43, #{flt}, #{key}\nRET");
    t.run_with(src, &asm, &[perm.to_u32()]).unwrap();
    assert!(t.out(perm));
    assert_eq!(t.g.delayed_free[0] & 1, 0);

    let before = *t.g;
    let mark = open_mark::<Undo, (), St>(&mut t.g, &()).unwrap();

    let mut ops = [Op::ZERO; 8];
    let n = assemble("PHASE_IN r0\nRET", &mut ops).expect("assembles");
    let routine = Routine {
        ops: &ops[..n + 1],
        consts: &[],
    };
    let mut staged = [Event::ZERO; 32];
    let mut payload = [0u16; 32];
    let armed = gx_alloc::check::arm();
    let mut ex = Exec::new(
        Context::seats(0, 0),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&NoProgram, &mut *t.x),
        },
    );
    ex.regs.r[0] = perm.to_u32();
    ex.run::<Undo, (), St, Never>(&mut t.g, &mut t.d, &mut (), &mut Never, &routine, 100)
        .unwrap();
    assert!(!t.out(perm));
    assert_ne!(t.g.delayed_free[0] & 1, 0);
    rollback::<Undo, (), St>(&mut t.g, &mut t.d, &mut (), mark, &mut [], &[]).unwrap();
    assert_eq!(armed.disarm(), 0, "exec or rollback allocated");
    assert!(*t.g == before, "rollback restores store byte-for-byte");
}

/// The marks `o` holds, `(link, value)`, by link id.
fn marks(t: &Game, o: ObjRef) -> Vec<(u16, u16)> {
    let rows = t.g.links.iter().filter(|r| r.owner == o.to_u32());
    let mut v: Vec<_> = rows.map(|r| (r.link, r.value)).collect();
    v.sort_unstable();
    v
}

/// CR 614.1c, 614.12: each effect that has a spell enter with more counters adds to one mark of
/// its kind; none and less than none (CR 107.1b) add nothing, and a sum past the mark stops by
/// name.
#[test]
fn counters_given_to_a_spell_add_up_by_kind() {
    let mut t = Game::new();
    let spell = t.card(0, zone::stack(4));
    let bear = t.bf(0);
    let o = spell.to_u32();
    t.run("DESIGNATE r0, #27, #2\nDESIGNATE r0, #27, r1\nRET", &[o, 3])
        .unwrap();
    t.run("DESIGNATE r0, #29, #4\nDESIGNATE r0, #28, r1\nRET", &[o, u32::MAX])
        .unwrap();
    assert_eq!(marks(&t, spell), [(0x7FB2, 5), (0x7FB4, 4)]);
    t.run("DESIGNATE r0, #27, #2\nRET", &[bear.to_u32()]).unwrap();
    assert_eq!(marks(&t, bear), [], "no spell on the stack");
    let r = t.run("DESIGNATE r0, #27, r1\nRET", &[o, 65_531]);
    assert!(matches!(r, Err(ExecError::Operand { .. })), "{r:?}");
}

/// D6: an undo takes the counters given to a spell off again, the first and the later ones.
#[test]
fn counters_given_to_a_spell_roll_back_byte_equal() {
    let mut t = Game::new();
    let spell = t.card(0, zone::stack(4));
    t.run("DESIGNATE r0, #27, #2\nRET", &[spell.to_u32()]).unwrap();
    let before = *t.g;
    let mark = open_mark::<Undo, (), St>(&mut t.g, &()).unwrap();
    let mut ops = [Op::ZERO; 8];
    let n = assemble("DESIGNATE r0, #27, #1\nDESIGNATE r0, #29, #3\nRET", &mut ops);
    let routine = Routine {
        ops: &ops[..n.expect("assembles") + 1],
        consts: &[],
    };
    let (mut staged, mut payload) = ([Event::ZERO; 32], [0u16; 32]);
    let mut ex = Exec::new(
        Context::seats(0, 0),
        Work {
            staged: &mut staged,
            payload: &mut payload,
            derive: PullCx::new(&NoProgram, &mut *t.x),
        },
    );
    ex.regs.r[0] = spell.to_u32();
    ex.run::<Undo, (), St, Never>(&mut t.g, &mut t.d, &mut (), &mut Never, &routine, 100)
        .unwrap();
    assert_eq!(marks(&t, spell), [(0x7FB2, 3), (0x7FB4, 3)]);
    rollback::<Undo, (), St>(&mut t.g, &mut t.d, &mut (), mark, &mut [], &[]).unwrap();
    assert!(*t.g == before, "rollback restores the store byte for byte");
}

//! Damage in one batch (07 "Damage", 03 "Event batches"; D4): `DEAL_DAMAGE`
//! proposes `DamageDealt`, phase 1 prevents or replaces each row on its own
//! and stages its results after it (CR 120.3, 120.4, 120.9, 615). Every run
//! is armed: zero allocations.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, LAND, PLANESWALKER};
use gx_core::act::{self, Acted};
use gx_core::exec::{self, Context, Exec, Routine, Work};
use gx_prog::op::assemble;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_state::event::{EmitDerived, Event, EventKind as K, emit, facet};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark, NoJournal};
use gx_state::rng::{Rng, Xoshiro256};
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;
use gx_view::repl_index::stub;
use gx_view::sba_cand::{counter, counters_in};

type St = n4::Store;
type Dv = n4::Derived;

/// Card ids of [`Faces`].
const FIGHTER: u16 = 1;
const WALKER: u16 = 2;
const FIELD: u16 = 3;
/// A creature with lifelink.
const LEECH: u16 = 4;

/// A program whose faces have the card type their id names; stub cards are
/// creatures (02-signature `types`: creature 3, land 8, planeswalker 11).
struct Faces;

impl Program for Faces {
    fn face(&self, card: u16, _: u8) -> Face {
        let types = match card {
            WALKER => PLANESWALKER,
            FIELD => LAND,
            _ => CREATURE,
        };
        let keywords = if card == LEECH {
            gx_view::chars::kw::LIFELINK
        } else {
            0
        };
        Face {
            types,
            keywords,
            ..Default::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    /// No card here reads excess damage, so no batch records it (CR 120.10).
    fn rare(&self) -> u32 {
        self.rare_scan() & !gx_prog::rare::EXCESS
    }
}

/// Keeps every emitted row.
struct Rows {
    rows: [Event; 64],
    n: usize,
}

impl Rows {
    fn of(&self, k: K) -> impl Iterator<Item = &Event> {
        self.rows[..self.n.min(64)]
            .iter()
            .filter(move |e| e.event_kind() == Some(k))
    }
}

impl FullLog for Rows {
    fn append(&mut self, ev: &Event) {
        if let Some(r) = self.rows.get_mut(self.n) {
            *r = *ev;
        }
        self.n += 1;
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

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<gx_state::scratch::n4::Scratch>,
    log: Rows,
    next: u16,
}

impl Game {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        for s in 0..2 {
            g.seats[s].life = 20;
        }
        Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            log: Rows {
                rows: [Event::ZERO; 64],
                n: 0,
            },
            next: 0,
        }
    }

    /// Card `card` onto the battlefield under `owner`.
    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let to = pack_dest(zone::battlefield(4), Pos::Bottom);
        let ev = Event::zone_move(0, slot as u32, to, Cause::Create)
            .with_b(u32::from(card) | (owner as u32) << 24);
        self.emit(&ev)
    }

    fn emit(&mut self, ev: &Event) -> ObjRef {
        let mut quiet = Rows {
            rows: [Event::ZERO; 64],
            n: 0,
        };
        emit::<NoJournal, dyn FullLog, St>(&mut self.g, &mut self.d, &mut quiet, ev, &[]).unwrap()
    }

    /// A shield row protecting `recipient` from the next `remaining` damage.
    fn shield(&mut self, row: usize, recipient: u32, remaining: u16) {
        self.g.shields[row] = Shield {
            recipient,
            remaining,
            ..Shield::ZERO
        };
        self.g.shields_free[row / 32] &= !(1 << (row % 32));
        EmitDerived::regions(&mut *self.d).bump(facet::SHIELDS);
    }

    /// Runs `text` with `regs` preloaded, armed: asserts zero allocations.
    fn run(&mut self, text: &str, regs: &[u32]) {
        let mut ops = [Op::ZERO; 16];
        let n = assemble(text, &mut ops).expect("assembles");
        let routine = Routine {
            ops: &ops[..n + 1],
            consts: &[],
        };
        let mut staged = [Event::ZERO; 32];
        let mut payload = [0u16; 8];
        let armed = gx_alloc::check::arm();
        let mut ex = Exec::new(
            Context::seats(0, 0),
            Work {
                staged: &mut staged,
                payload: &mut payload,
                derive: PullCx::new(&Faces, &mut *self.x),
            },
        );
        ex.regs.r[..regs.len()].copy_from_slice(regs);
        let r = ex.run::<Full, dyn FullLog, St, Rng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut Rng::new(Xoshiro256::from_seed(1)),
            &routine,
            100,
        );
        assert_eq!(armed.disarm(), 0, "exec allocated");
        r.unwrap();
    }

    fn damage(&self, o: ObjRef) -> u16 {
        self.g.slots[o.slot as usize].damage
    }
}

/// "Deals 3 damage to each creature and each player" inside one open batch
/// (CR 120.9; 07 "Damage"): every `DamageDealt` row and every result shares
/// one batch id. Each recipient is prevented on its own: a creature that
/// prevents all damage to itself takes none and has no row (CR 615.1), a
/// creature with a 2-point shield takes 1 (615.7), a seat with a shield takes
/// none (audit W4-10), and the rest are dealt 3. A land is dealt nothing
/// (CR 120.1a).
#[test]
fn damage_to_each_shares_one_batch_and_is_prevented_per_recipient() {
    let mut t = Game::new();
    let src = t.bf(FIGHTER, 0);
    let warded = t.bf(stub::PREVENT_SELF, 1);
    let shielded = t.bf(FIGHTER, 1);
    let land = t.bf(FIELD, 1);
    t.shield(0, shielded.to_u32(), 2);
    t.shield(1, 0, 0xFFFF);
    t.run(
        "BATCH_OPEN\nDEAL_DAMAGE r0, r1, #3\nDEAL_DAMAGE r0, r2, #3\nDEAL_DAMAGE r0, r3, #3\n\
         DEAL_DAMAGE r0, r0, #3\nDEAL_DAMAGE r0, r4, #3\nDEAL_DAMAGE r0, r5, #3\nBATCH_CLOSE\nRET",
        &[
            src.to_u32(),
            warded.to_u32(),
            shielded.to_u32(),
            land.to_u32(),
            0,
            1,
        ],
    );
    assert_eq!(
        (
            t.damage(src),
            t.damage(warded),
            t.damage(shielded),
            t.damage(land)
        ),
        (3, 0, 1, 0)
    );
    assert_eq!((t.g.seats[0].life, t.g.seats[1].life), (20, 17));
    let batch = t.log.rows[0].batch;
    assert!(
        t.log.rows[..t.log.n].iter().all(|e| e.batch == batch),
        "one batch"
    );
    // What was really dealt, per recipient (CR 120.4b): no row for prevented
    // or undealable damage.
    let mut dealt = [(0u32, 0u32); 4];
    let mut k = 0;
    for e in t.log.of(K::DamageDealt) {
        dealt[k] = (e.b, e.c());
        k += 1;
    }
    assert_eq!(k, 3, "{:?}", &dealt[..k]);
    // The batch holds an entry that hears its rows, so it is in APNAP order
    // of its deciders (CR 101.4): the active seat's creature, then the
    // other seat's creature and the seat itself.
    assert_eq!(
        dealt[..3],
        [(src.to_u32(), 3), (shielded.to_u32(), 1), (1, 3)]
    );
    assert_eq!(t.log.of(K::MarkDamage).count(), 2);
    assert_eq!(t.log.of(K::LoseLife).count(), 1);
    assert_eq!(t.log.of(K::ShieldUse).count(), 2);
}

/// A "next time" shield (CR 615.8) serves every row of the source that used
/// it first before it ends, and the batch then holds one `ShieldUse` for
/// them (the fold frees the shield at the first). One source deals 3 and 2
/// to the shielded seat in one batch: both are prevented, the use is 5, and
/// the shield is gone after the batch. A shield of "all" that is not "next
/// time" keeps its row.
#[test]
fn a_once_shield_serves_every_row_of_its_source() {
    use gx_state::event::emit::shield_flag;
    for once in [true, false] {
        let mut t = Game::new();
        let src = t.bf(FIGHTER, 0);
        t.shield(0, 1, 0xFFFF);
        if once {
            t.g.shields[0].flags = shield_flag::ONCE;
        }
        t.run(
            "BATCH_OPEN\nDEAL_DAMAGE r0, r1, #3\nDEAL_DAMAGE r0, r1, #2\nBATCH_CLOSE\nRET",
            &[src.to_u32(), 1],
        );
        assert_eq!(t.g.seats[1].life, 20, "both rows are prevented");
        assert_eq!(t.log.of(K::DamageDealt).count(), 0);
        let uses: Vec<(u32, u32)> = t.log.of(K::ShieldUse).map(|e| (e.a, e.b)).collect();
        if once {
            assert_eq!(uses, [(src.to_u32(), 5)], "one use for the source");
        } else {
            assert_eq!(uses.len(), 2, "a plain shield is used per row");
        }
        let freed = t.g.shields_free[0] & 1 != 0;
        assert_eq!(freed, once, "a once shield ends, a plain one stays");
    }
}

/// Damage to a planeswalker removes that many loyalty counters (CR 120.3c);
/// its `DamageDealt` row comes first, in the same batch.
#[test]
fn damage_to_a_planeswalker_removes_loyalty() {
    let mut t = Game::new();
    let src = t.bf(FIGHTER, 0);
    let pw = t.bf(WALKER, 1);
    let loyalty = u32::from(counter::LOYALTY) | 4 << 8;
    t.emit(
        &Event::new(K::AddCounters, 0)
            .with_a(pw.to_u32())
            .with_c(loyalty),
    );
    t.run("DEAL_DAMAGE r0, r1, #3\nRET", &[src.to_u32(), pw.to_u32()]);
    let s = &t.g.slots[pw.slot as usize];
    assert_eq!(
        (
            counters_in(&t.g.counter_spill, s, counter::LOYALTY),
            s.damage
        ),
        (1, 0)
    );
    assert_eq!(t.log.rows[0].event_kind(), Some(K::DamageDealt));
    assert_eq!(t.log.rows[1].event_kind(), Some(K::RemoveCounters));
    assert_eq!(t.log.rows[0].batch, t.log.rows[1].batch);
    // CR 120.3c, 122.6: the damage source rides in `b`; no player removes them.
    assert_eq!((t.log.rows[1].b, t.log.rows[1].seat()), (src.to_u32(), 15));
}

/// Combat damage's interface (CR 510.2; 07 "Damage"): one `act` call with a
/// `DamageDealt` row per source and recipient, flagged combat. Two
/// attackers deal damage to one player and a blocker at once: one batch.
#[test]
fn combat_damage_is_one_act_call() {
    let mut t = Game::new();
    let a = t.bf(FIGHTER, 0);
    let b = t.bf(FIGHTER, 0);
    let blocker = t.bf(FIGHTER, 1);
    let rows = [
        exec::damage(a.to_u32(), 1, 2, true),
        exec::damage(b.to_u32(), blocker.to_u32(), 3, true),
        exec::damage(blocker.to_u32(), b.to_u32(), 1, true),
    ];
    let armed = gx_alloc::check::arm();
    let mut pcx = PullCx::new(&Faces, &mut *t.x);
    let r =
        act::act::<NoJournal, dyn FullLog, St>(&mut t.g, &mut t.d, &mut t.log, &mut pcx, &rows, &[], &[]);
    assert_eq!(armed.disarm(), 0, "act allocated");
    // Six members: three damage rows and their results. Seat 1's row also writes
    // its per-turn combat-damage record (D-M1S-1), a seventh row of the batch that
    // is no member of it.
    assert!(matches!(r, Ok(Acted::Done { emitted: 6, .. })), "{r:?}");
    assert_eq!(
        (t.g.seats[1].life, t.damage(blocker), t.damage(b)),
        (18, 3, 1)
    );
    let batch = t.log.rows[0].batch;
    assert!(t.log.rows[..7].iter().all(|e| e.batch == batch));
    assert!(t.log.of(K::DamageDealt).all(|e| e.flags() == 1));
}

/// CR 120.1a, 120.8, 702.15b: a lifelink source dealing
/// damage to a land deals none, so its controller gains nothing and no
/// `DamageDealt` row survives. Damage to a creature still gains life. Before
/// the fix the gain was staged with no damage result, keeping the row.
#[test]
fn lifelink_gains_nothing_from_damage_to_a_land() {
    let mut t = Game::new();
    let src = t.bf(LEECH, 0);
    let land = t.bf(FIELD, 1);
    t.run(
        "DEAL_DAMAGE r0, r1, #3\nRET",
        &[src.to_u32(), land.to_u32()],
    );
    assert_eq!(t.damage(land), 0);
    assert_eq!(t.g.seats[0].life, 20, "no life from undealt damage");
    assert_eq!(t.log.of(K::DamageDealt).count(), 0);
    assert_eq!(t.log.of(K::GainLife).count(), 0);
    let bear = t.bf(FIGHTER, 1);
    t.run(
        "DEAL_DAMAGE r0, r1, #3\nRET",
        &[src.to_u32(), bear.to_u32()],
    );
    assert_eq!(t.damage(bear), 3);
    assert_eq!(t.g.seats[0].life, 23);
}

/// Zero damage is not dealt (CR 120.8; F22): no replacement or prevention
/// is probed for it, so a shield on the recipient is not used and no row
/// is written.
#[test]
fn zero_damage_probes_nothing() {
    let mut t = Game::new();
    let src = t.bf(FIGHTER, 0);
    let shielded = t.bf(FIGHTER, 1);
    t.shield(0, shielded.to_u32(), 2);
    t.run(
        "DEAL_DAMAGE r0, r1, #0\nDEAL_DAMAGE r0, r2, #0\nRET",
        &[src.to_u32(), shielded.to_u32(), 1],
    );
    assert_eq!(t.damage(shielded), 0);
    assert_eq!(t.g.shields[0].remaining, 2, "the shield is untouched");
    assert_eq!(t.log.of(K::ShieldUse).count(), 0);
    assert_eq!(t.log.of(K::DamageDealt).count(), 0);
    assert_eq!(t.g.seats[1].life, 20);
}

/// A store whose seat header leaves `n_seats` at 0 counts the layout's
/// seats, as `Ctx::seats` does:
/// damage to seat 1 is dealt (CR 120.3a), not dropped.
#[test]
fn damage_to_a_player_with_no_seat_count_is_dealt() {
    let mut t = Game::new();
    t.g.header.seat_fields[0] = 0;
    let src = t.bf(FIGHTER, 0);
    t.run("DEAL_DAMAGE r0, r1, #3\nRET", &[src.to_u32(), 1]);
    assert_eq!(t.g.seats[1].life, 17);
    assert_eq!(t.log.of(K::LoseLife).count(), 1);
}

/// F22 (CR 608.2h, 113.7a, 702.15b): a lifelink source that has left the
/// battlefield before its triggered ability resolves still gains its
/// controller life, read from the LKI row the stack object holds (08
/// "Lifetimes"). Before the fix the departed source had no keywords, so
/// its controller gained nothing.
#[test]
fn a_departed_lifelink_source_reads_last_known_information() {
    use gx_state::event::push_ability::LKI_MASK;
    use gx_state::store::d01_store_identity_zones::Lki;
    use gx_view::derive::Buffer;
    let mut t = Game::new();
    let src = t.bf(LEECH, 0);
    let mut x = Box::new(gx_state::scratch::n4::Scratch::ZERO);
    let mut pcx = PullCx::new(&Faces, &mut *x);
    pcx.pull(&*t.g, &mut *t.d, gx_view::derive::ViewId::Chars)
        .unwrap();
    let si = src.slot as usize;
    let mut lki = Lki {
        old: src.to_u32(),
        ..Lki::ZERO
    };
    lki.chars_copy.copy_from_slice(
        &t.d.view().chars[gx_state::store::d06_layers::ChEntry::SIZE * si
            ..gx_state::store::d06_layers::ChEntry::SIZE * (si + 1)],
    );
    let die = Event::zone_move(
        1,
        src.to_u32(),
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Destroy,
    );
    t.emit(&die);
    t.g.lki[0] = lki;
    t.g.lki_free[0] &= !1;
    // The triggered ability on the stack, holding its source's LKI row 0.
    let ab = t.next;
    t.next += 1;
    let to = pack_dest(zone::stack(4), Pos::Top);
    t.emit(&Event::zone_move(0, ab as u32, to, Cause::Create).with_b(u32::from(LEECH)));
    let s = &mut t.g.slots[ab as usize];
    s.stack_source = src.to_u32();
    s.cast_flags = 1 & LKI_MASK;
    t.run("DEAL_DAMAGE r0, r1, #3\nRET", &[src.to_u32(), 1]);
    assert_eq!(t.g.seats[1].life, 17, "the damage is dealt");
    assert_eq!(t.g.seats[0].life, 23, "lifelink by last known information");
}

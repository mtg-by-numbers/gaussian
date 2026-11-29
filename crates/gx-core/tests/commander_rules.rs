//! Commander at four seats through `step` and `apply` (docs/hld/13-multiplayer.md,
//! 09-sba.md "704.6d is edge-triggered"; CR 903.8, 903.9a, 903.10a, 704.6c,
//! 704.6d, 601.2f). Invented cards: every card is a 2/2 creature spell with a
//! mana cost of `{2}`. Every engine call runs armed with zero allocations.

gx_alloc::install!();

use gx_core::control::game::{self, Setup};
use gx_core::control::{
    Ctx, Decision, DecisionKind, Env, FrameKind, Outcome, StoreRng, apply, cast, frame_at, step,
};
use gx_core::legal::{self, class, code};
use gx_prog::spell::{GENERIC, Spell, Timing};
use gx_state::event::emit::DEALT_COMBAT;
use gx_state::event::emit::commander as cmdr;
use gx_state::event::{EmitStore, Event, EventKind as K, designation, emit, mana};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};

type St = n4::Store;
type Dv = n4::Derived;

const ROUTINE: u16 = 9;
const CARD: u16 = 301;
/// A commander whose spell costs `{X}` and nothing else (CR 107.3).
const XCARD: u16 = 302;

/// Every card: a 2/2 creature, and an instant-speed spell costing `{2}`.
struct Book;

fn spell() -> Spell<'static> {
    let mut cost = [0u8; 8];
    cost[GENERIC] = 2;
    Spell {
        cost,
        timing: Timing::Instant,
        regs: 1,
        routine: ROUTINE,
        ..Spell::EMPTY
    }
}

impl Program for Book {
    fn face(&self, _card: u16, _face: u8) -> Face {
        Face {
            types: 1 << 3,
            power: 2,
            toughness: 2,
            name: 1,
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn spell(&self, card: u16, _: u8) -> Option<Spell<'_>> {
        if card == XCARD {
            return Some(Spell {
                cost: [0; 8],
                x: true,
                ..spell()
            });
        }
        Some(spell())
    }
    fn spell_by_routine(&self, r: u16) -> Option<Spell<'_>> {
        (r == ROUTINE).then(spell)
    }
}

static BOOK: Book = Book;

struct Log {
    ev: [Event; 8192],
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
        FullMark::ZERO
    }
    fn check(&self, _m: FullMark) -> Result<(), FullLogError> {
        Ok(())
    }
    fn restore(&mut self, _m: FullMark) -> Result<(), FullLogError> {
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

const DECK: [u16; 12] = [CARD; 12];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

impl W {
    /// A four-seat Commander game (format row 0) at its first priority decision.
    fn new(seed: u64) -> (W, Decision) {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap()
        });
        let o = w.step();
        let d = w.until(o, |_, d| d.kind == DecisionKind::Priority);
        (w, decision(d))
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, Log, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, Log, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut *self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &BOOK, &mut *self.x);
        step::<Full, Log, St, StoreRng>(&mut self.g, &mut self.d, &mut *self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &BOOK, &mut *self.x);
        apply::<Full, Log, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut *self.log,
            &mut env,
            d.tag,
            i,
        )
        .unwrap()
    }

    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..2000 {
            let Outcome::Decision(d) = o else {
                return o;
            };
            if stop(self, &d) {
                return o;
            }
            o = self.apply(&d, 0);
        }
        panic!("no stop");
    }

    fn posing(&mut self, d: &Decision) -> Option<FrameKind> {
        let r = self.g.regions();
        frame_at(r.frames, r.control.used, d.frame).map(|f| f.kind)
    }

    /// The index of action `want` in decision `d`'s legal list.
    fn index_of(&mut self, d: &Decision, want: u32) -> Option<u16> {
        let posing = d.frame;
        let kind = d.kind;
        let count = d.count;
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| legal::nth(cx, f, kind, i) == Some(want))
                .map(|i| i as u16)
        })
    }

    fn em(&mut self, ev: Event) -> ObjRef {
        emit::<Full, Log, St>(&mut self.g, &mut self.d, &mut *self.log, &ev, &[]).unwrap()
    }

    /// A card of `owner` created in zone `z`, marked as commander `k` (0 or
    /// 1): the marker is physical and set at setup (13, D20).
    fn commander(&mut self, owner: u8, z: u8, k: u8) -> ObjRef {
        self.commander_of(CARD, owner, z, k)
    }

    /// [`W::commander`] for card `card`.
    fn commander_of(&mut self, card: u16, owner: u8, z: u8, k: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(z, Pos::Top), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = self.em(ev);
        self.g.slots[r.slot as usize].set_controller(owner);
        let mark = Event::new(K::Designate, 0)
            .with_a(r.to_u32())
            .with_c(u32::from(designation::COMMANDER) | u32::from(k + 1) << 8);
        self.em(mark);
        r
    }

    fn move_to(&mut self, o: ObjRef, z: u8, cause: Cause) -> ObjRef {
        self.em(Event::zone_move(
            0,
            o.to_u32(),
            pack_dest(z, Pos::Top),
            cause,
        ))
    }

    /// `n` colourless mana in `seat`'s pool.
    fn add_mana(&mut self, seat: u8, n: u8) {
        let key = mana::key(0, 5, mana::GENERIC);
        self.em(Event::new(K::AddMana, 0)
            .with_seat(seat)
            .with_c(mana::word(key, n)));
    }

    fn pool_units(&self, seat: usize) -> u32 {
        (0..mana::CELLS)
            .map(|i| u32::from(mana::count(mana::cell(&self.g.seats[seat].mana_pool, i))))
            .sum()
    }

    fn castable(&mut self, seat: u8, slot: u16) -> bool {
        self.with(|cx| cast::castable(cx, seat, slot).unwrap())
    }

    fn stack_top(&mut self) -> ObjRef {
        let r = self.g.regions();
        let s = zone::segment(r.order, r.zones, r.index, zone::stack(4))[0];
        ObjRef {
            slot: s,
            incarnation: r.slots[s as usize].incarnation,
        }
    }

    fn left(&mut self) -> u8 {
        self.g.regions().seat_fields[4]
    }

    /// Passes (entry 0) to a decision the `Sba` frame poses, or to a priority
    /// decision after `rounds` more `StepBegin` rows.
    fn next_sba_choice(&mut self) -> Option<Decision> {
        let o = self.step();
        let start = self.log.n;
        let o = self.until(o, |w, d| {
            w.posing(d) == Some(FrameKind::Sba)
                || (d.kind == DecisionKind::Priority
                    && w.log.ev[start..w.log.n.min(8192)]
                        .iter()
                        .any(|e| e.event_kind() == Some(K::StepBegin)))
        });
        let d = decision(o);
        (self.posing(&d) == Some(FrameKind::Sba)).then_some(d)
    }
}

/// CR 903.8: a commander is cast from the command zone only by its owner;
/// each cast from there costs `{2}` more than the last (601.2f), counted by
/// `CastCommitted` with cause command zone in the owner's `cmd_casts`.
#[test]
fn commander_cast_from_command_zone_pays_the_tax() {
    let (mut w, d) = W::new(7);
    let armed = gx_alloc::check::arm();
    let seat = 2u8;
    let c = w.commander(seat, zone::command(n4::N), 0);
    assert!(!w.castable(seat, c.slot), "no mana");
    let mut o = Outcome::Decision(d);
    for (cast_no, mana) in [(0u8, 2u8), (1, 4), (2, 6)] {
        // At the priority of the seat before the caster, fill its pool, so
        // the caster's next priority decision is posed with it.
        let mut filled = false;
        let d = loop {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && d.seat == seat && filled {
                if w.pool_units(seat as usize) == u32::from(mana) {
                    break d;
                }
                // The step ended first and the pool emptied (500.4).
                filled = false;
            }
            if d.kind == DecisionKind::Priority && d.seat == seat - 1 {
                let have = w.pool_units(seat as usize) as u8;
                w.add_mana(seat, mana - 1 - have);
                let slot = w.stack_top_or_command(c.slot);
                assert!(
                    !w.castable(seat, slot),
                    "cast {cast_no}: one short of {mana}"
                );
                assert!(!w.castable(1, slot), "903.8: only its owner");
                w.add_mana(seat, 1);
                assert!(w.castable(seat, slot), "cast {cast_no}: {mana} pays");
                filled = true;
            }
            o = w.apply(&d, 0);
        };
        let slot = w.stack_top_or_command(c.slot);
        let i = w
            .index_of(&d, code(class::CAST, u32::from(slot)))
            .expect("listed from the command zone");
        let p = decision(w.apply(&d, i));
        assert_eq!(p.kind, DecisionKind::Priority, "601.2i");
        assert_eq!(w.pool_units(seat as usize), 0, "cast {cast_no} paid {mana}");
        assert_eq!(cmdr::casts(&w.g.seats[seat as usize], 0), cast_no + 1);
        let spell = w.stack_top();
        assert_eq!(
            w.g.slots[spell.slot as usize].cmdr & 3,
            1,
            "D20: the marker travels"
        );
        // Back to the command zone for the next cast (as 903.9b would put it).
        w.move_to(spell, zone::command(n4::N), Cause::Effect);
        o = w.apply(&p, 0);
    }
    assert_eq!(armed.disarm(), 0);
}

impl W {
    /// The command-zone slot of the commander first created in `slot`.
    fn stack_top_or_command(&mut self, slot: u16) -> u16 {
        let r = self.g.regions();
        zone::segment(r.order, r.zones, r.index, zone::command(4))
            .iter()
            .copied()
            .find(|&s| r.slots[s as usize].cmdr & 3 != 0)
            .unwrap_or(slot)
    }
}

/// CR 903.9a, 704.6d: a commander that dies is in the graveyard (dies
/// triggers see it there), and at the next check its owner may put it into
/// the command zone: a `Choose` the `Sba` frame poses to the owner.
#[test]
fn commander_dies_owner_returns_it_at_the_next_check() {
    let (mut w, _) = W::new(8);
    let c = w.commander(1, zone::battlefield(n4::N), 0);
    w.em(Event::new(K::MarkDamage, 0).with_a(c.to_u32()).with_c(2));
    let armed = gx_alloc::check::arm();
    let d = w.next_sba_choice().expect("the 903.9a offer");
    assert_eq!((d.kind, d.seat, d.count), (DecisionKind::Choose, 1, 2));
    let dead = w.g.slots[c.slot as usize];
    assert_eq!(dead.zone, zone::graveyard(1), "it died first");
    assert_ne!(
        cmdr::flags(&w.g.seats[1]) & cmdr::return_bit(0),
        0,
        "the offered bit is cleared in the pass's batch, not before (F23)"
    );
    w.apply(&d, 1);
    assert_eq!(
        w.g.slots[c.slot as usize].zone,
        zone::command(n4::N),
        "903.9a"
    );
    assert_eq!(cmdr::flags(&w.g.seats[1]) & cmdr::return_bit(0), 0);
    assert_eq!(armed.disarm(), 0);
}

/// CR 903.9a: a declined return is not offered again; the commander stays
/// in exile (the edge is the pending-return bit, 09).
#[test]
fn commander_declined_return_is_not_offered_again() {
    let (mut w, _) = W::new(9);
    let c = w.commander(3, zone::battlefield(n4::N), 1);
    let armed = gx_alloc::check::arm();
    let gone = w.move_to(c, zone::exile(n4::N), Cause::Exile);
    assert_ne!(
        cmdr::flags(&w.g.seats[3]) & cmdr::return_bit(1),
        0,
        "set by ZoneMove"
    );
    let d = w.next_sba_choice().expect("the 903.9a offer");
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 3));
    w.apply(&d, 0);
    for _ in 0..3 {
        assert!(w.next_sba_choice().is_none(), "never offered again");
    }
    assert_eq!(w.g.slots[gone.slot as usize].zone, zone::exile(n4::N));
    assert_eq!(armed.disarm(), 0);
}

/// CR 903.10a, 704.6c at four seats: two commanders damage seat 0; only
/// combat damage counts, each commander's own column, keyed by owner so a
/// commander that changes controller keeps its record; 21 from one loses.
#[test]
fn commander_damage_from_one_commander_reaches_21() {
    let (mut w, _) = W::new(10);
    let a = w.commander(1, zone::battlefield(n4::N), 0);
    let b = w.commander(2, zone::battlefield(n4::N), 0);
    let hit = |src: ObjRef, n: u32, flags: u8| {
        Event::new(K::DamageDealt, 0)
            .with_a(src.to_u32())
            .with_b(0)
            .with_c(n)
            .with_flags(flags)
    };
    let armed = gx_alloc::check::arm();
    w.em(hit(a, 11, DEALT_COMBAT));
    w.em(hit(b, 20, DEALT_COMBAT));
    w.em(hit(a, 21, 0));
    let row = &w.g.cmd_damage[0];
    assert_eq!(
        (row[2], row[4]),
        (11, 20),
        "per commander; non-combat ignored"
    );
    assert!(w.next_sba_choice().is_none());
    assert_eq!(w.left() & 1, 0, "11 and 20 from two commanders: no loss");
    // Seat 3 gains control of seat 1's commander: the record stays with it.
    w.g.slots[a.slot as usize].set_controller(3);
    w.em(hit(a, 10, DEALT_COMBAT));
    assert_eq!(w.g.cmd_damage[0][2], 21);
    w.next_sba_choice();
    assert_eq!(w.left() & 1, 1, "704.6c: 21 from one commander");
    assert_eq!(armed.disarm(), 0);
}

/// CR 903.6, 903.7, 408.3, 103.5c: a Commander game starts with each seat's
/// commanders in the command zone (two with partner), marked and recorded
/// in `cmd_card`; life 40 from the format row; the first mulligan is free
/// in multiplayer (the row's column, read at each keep).
#[test]
fn commander_game_starts_with_commanders_in_the_command_zone() {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(11));
    let mut w = W {
        g,
        d: Box::new(Dv::ZERO),
        x: Box::new(Scratch::ZERO),
        log: Box::new(Log {
            ev: [Event::ZERO; 8192],
            n: 0,
        }),
        next: 500,
    };
    let decks: [&[u16]; 4] = [&DECK; 4];
    let cmdrs: [&[u16]; 4] = [&[401], &[402, 403], &[404], &[405]];
    let life = gx_core::control::commander::starting_life(0, 4).unwrap();
    assert_eq!(life, 40, "903.7");
    let row = gx_prog::format::format(0).unwrap();
    assert_eq!(
        row.free_mulligan,
        gx_prog::format::FreeMulligan::Multiplayer,
        "800.6, 103.5c: the row's free first mulligan"
    );
    let armed = gx_alloc::check::arm();
    w.with(|cx| {
        let setup = Setup {
            decks: &decks,
            life,
            format: 0,
        };
        gx_core::control::commander::start(cx, &setup, &cmdrs).unwrap()
    });
    let o = w.step();
    decision(w.until(o, |_, d| d.kind == DecisionKind::Priority));
    assert_eq!(armed.disarm(), 0);
    let r = w.g.regions();
    let cz: Vec<(u16, u8, u8)> = zone::segment(r.order, r.zones, r.index, zone::command(4))
        .iter()
        .map(|&s| {
            let x = &r.slots[s as usize];
            (x.card, x.owner(), x.cmdr & 3)
        })
        .collect();
    for (card, owner, k) in [
        (401, 0, 1),
        (402, 1, 1),
        (403, 1, 2),
        (404, 2, 1),
        (405, 3, 1),
    ] {
        assert!(cz.contains(&(card, owner, k)), "{card} in {cz:?}");
    }
    for s in 0..4 {
        assert_eq!(w.g.seats[s].life, 40);
    }
    let seat1 = &w.g.seats[1].commander;
    assert_eq!(seat1[0..4], [0x92, 0x01, 0x93, 0x01], "cmd_card");
}

impl W {
    /// From `o`, plays on to `seat`'s priority with `mana` colourless in its
    /// pool (filled at the priority before it), and casts the commander in
    /// the command zone; returns the first decision after the cast.
    fn cast_commander(&mut self, mut o: Outcome, seat: u8, slot: u16, mana: u8) -> Outcome {
        let mut filled = false;
        let d = loop {
            let d = decision(o);
            if d.kind == DecisionKind::Priority && d.seat == seat && filled {
                if self.pool_units(seat as usize) == u32::from(mana) {
                    break d;
                }
                filled = false;
            }
            if d.kind == DecisionKind::Priority && d.seat == seat - 1 {
                let have = self.pool_units(seat as usize) as u8;
                self.add_mana(seat, mana.saturating_sub(have));
                filled = true;
            }
            o = self.apply(&d, 0);
        };
        let i = self
            .index_of(&d, code(class::CAST, u32::from(slot)))
            .expect("listed from the command zone");
        self.apply(&d, i)
    }
}

/// CR 903.8, 107.3a, 601.2f: the largest X offered for a commander cast
/// from the command zone leaves room for its tax. With 5 mana and a tax of
/// 2, X runs 0 to 3, never to 5.
#[test]
fn commander_x_leaves_room_for_the_tax() {
    let (mut w, d) = W::new(21);
    let armed = gx_alloc::check::arm();
    let seat = 2u8;
    let c = w.commander_of(XCARD, seat, zone::command(n4::N), 0);
    // First cast: no tax, no mana, X is 0.
    let o = w.cast_commander(Outcome::Decision(d), seat, c.slot, 0);
    let o = w.until(o, |_, d| d.kind == DecisionKind::Priority);
    assert_eq!(cmdr::casts(&w.g.seats[seat as usize], 0), 1);
    let spell = w.stack_top();
    w.move_to(spell, zone::command(n4::N), Cause::Effect);
    let slot = w.stack_top_or_command(c.slot);
    let o = w.apply(&decision(o), 0);
    let o = w.cast_commander(o, seat, slot, 5);
    let o = w.until(o, |_, d| {
        d.topic == gx_core::control::Topic::Announce || d.kind == DecisionKind::Priority
    });
    let x = decision(o);
    assert_eq!(
        x.topic,
        gx_core::control::Topic::Announce,
        "601.2b: X announced"
    );
    assert_eq!(x.count, 4, "903.8: X is 0 to 3 with 5 mana and a tax of 2");
    // X = 3 pays: 5 mana, nothing left (601.2g, 601.2h).
    let p = decision(w.apply(&x, 3));
    let p = decision(w.until(Outcome::Decision(p), |_, d| {
        d.kind == DecisionKind::Priority
    }));
    assert_eq!(p.kind, DecisionKind::Priority);
    assert_eq!(w.pool_units(seat as usize), 0, "X 3 plus tax 2 paid 5");
    assert_eq!(armed.disarm(), 0);
}

/// CR 903.8 with two commanders (702.124): each has its own tax. Casting
/// one twice leaves the other at no tax.
#[test]
fn two_commanders_carry_two_taxes() {
    let (mut w, d) = W::new(22);
    let armed = gx_alloc::check::arm();
    let seat = 2u8;
    let a = w.commander_of(XCARD, seat, zone::command(n4::N), 0);
    let b = w.commander(seat, zone::command(n4::N), 1);
    let o = w.cast_commander(Outcome::Decision(d), seat, a.slot, 0);
    let o = w.until(o, |_, d| d.kind == DecisionKind::Priority);
    let spell = w.stack_top();
    w.move_to(spell, zone::command(n4::N), Cause::Effect);
    let a_slot = w.stack_top_or_command(a.slot);
    assert_eq!(cmdr::casts(&w.g.seats[seat as usize], 0), 1);
    assert_eq!(cmdr::casts(&w.g.seats[seat as usize], 1), 0);
    use gx_core::control::commander::tax;
    assert_eq!(tax(&mut *w.g, a_slot), 2, "903.8: one earlier cast");
    assert_eq!(tax(&mut *w.g, b.slot), 0, "the other commander's own count");
    // Two mana casts the second commander's {2} spell.
    let _ = decision(o);
    w.add_mana(seat, 2);
    assert!(w.castable(seat, b.slot), "no tax on the second commander");
    assert_eq!(armed.disarm(), 0);
}

/// CR 903.3, 707.10: a copy of a commander is not a commander: the copy's
/// slot carries no marker, so it pays no tax and is not cast from the
/// command zone, even in a slot a commander used before.
#[test]
fn a_copy_of_a_commander_carries_no_designation() {
    let (mut w, _) = W::new(23);
    let armed = gx_alloc::check::arm();
    let c = w.commander(2, zone::battlefield(n4::N), 0);
    let slot = w.next;
    w.next += 1;
    let copy = Event::zone_move(
        0,
        u32::from(slot) | u32::from(CARD) << 16,
        pack_dest(zone::battlefield(n4::N), Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(CARD) | 2 << 24)
    .with_flags(gx_state::event::emit::CREATE_COPY);
    let r = w.em(copy);
    assert_eq!(w.g.slots[r.slot as usize].cmdr & 3, 0, "903.3: no marker");
    assert_eq!(
        w.g.slots[c.slot as usize].cmdr & 3,
        1,
        "the card keeps its own"
    );
    w.move_to(r, zone::command(n4::N), Cause::Effect);
    let r2 = w.stack_top_or_command(u16::MAX);
    assert_eq!(r2, u16::MAX, "no marked object in the command zone");
    use gx_core::control::commander::{from_command, tax};
    assert!(!from_command(&mut *w.g, 2, r.slot));
    assert_eq!(tax(&mut *w.g, r.slot), 0);
    assert_eq!(armed.disarm(), 0);
}

/// CR 514.3a, 704.3, 903.9a (REVIEW-main-c078104 F6): a cleanup whose
/// 514.3a check offers a commander's return, declined, performed no
/// state-based action: no priority in that cleanup and no second cleanup.
/// The commander leaves during the cleanup discard, so the first check that
/// sees it is the cleanup's.
#[test]
fn a_declined_return_in_cleanup_gives_no_priority() {
    let (mut w, d) = W::new(10);
    let o = w.apply(&d, 0);
    let armed = gx_alloc::check::arm();
    // Pass to the first cleanup discard (a hand of eight after a draw).
    let o = w.until(o, |w, d| {
        d.kind == DecisionKind::Choose
            && w.g.turn_plan.cursor == step::id::CLEANUP
            && w.posing(d) == Some(FrameKind::Choose)
    });
    let dis = decision(o);
    armed.disarm();
    let c = w.commander(dis.seat, zone::battlefield(n4::N), 0);
    let gone = w.move_to(c, zone::exile(n4::N), Cause::Exile);
    let armed = gx_alloc::check::arm();
    let offer = decision(w.apply(&dis, 0));
    assert_eq!(w.posing(&offer), Some(FrameKind::Sba), "the 903.9a offer");
    let turn = w.g.turn_plan.turn_no;
    let next = decision(w.apply(&offer, 0));
    assert_eq!(armed.disarm(), 0);
    assert!(
        w.g.turn_plan.turn_no != turn || w.g.turn_plan.cursor != step::id::CLEANUP,
        "{:?} in the same cleanup",
        next.kind
    );
    assert_eq!(w.g.slots[gone.slot as usize].zone, zone::exile(n4::N));
}

/// 05 "Automatic payment" (REVIEW-main-c078104 F34): the game option holds
/// in a Commander game too; `start_with` passes it to `GameSetup`.
#[test]
fn commander_game_keeps_the_autopay_option() {
    for on in [false, true] {
        let mut w = W {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Box::new(Log {
                ev: [Event::ZERO; 8192],
                n: 0,
            }),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        let cmdrs: [&[u16]; 4] = [&[401], &[402], &[404], &[405]];
        w.with(|cx| {
            let setup = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            let opt = gx_core::control::game::Options { autopay: on };
            gx_core::control::commander::start_with(cx, &setup, &cmdrs, opt).unwrap()
        });
        assert_eq!(
            gx_core::control::cast::autopay::autopay_on(&mut *w.g),
            on,
            "autopay {on}"
        );
    }
}

/// CR 800.4a, 800.4d, 903.9a (fx-turn3 "Not done" 5, fx-turn4 item 7): the
/// seat that owns a commander offered its return at the next check concedes
/// while the `Sba` frame holds that `Choose`. The offer is withdrawn: the
/// departed seat is asked nothing more, its commander (an object it owns)
/// ceases to exist rather than going to the command zone, no `ZoneMove` to
/// the command zone is logged, and the game goes on with the seats left.
///
/// Defect: the step after the departure fails with `Emit(Stale(..))`: the
/// `Sba` frame still holds the commander's `ObjRef`, which ceased to exist
/// with the leaver's objects, and the withdrawn offer re-reads it. Minimal
/// reproduction: this test with the `#[ignore]` removed.
#[test]
#[ignore = "defect: step after a seat concedes at its commander offer fails with Emit(Stale)"]
fn a_seat_that_concedes_at_its_commander_offer_is_asked_nothing() {
    let (mut w, _) = W::new(8);
    let c = w.commander(1, zone::battlefield(n4::N), 0);
    w.em(Event::new(K::MarkDamage, 0).with_a(c.to_u32()).with_c(2));
    let offer = w.next_sba_choice().expect("the 903.9a offer");
    assert_eq!((offer.kind, offer.seat), (DecisionKind::Choose, 1));
    assert_eq!(w.posing(&offer), Some(FrameKind::Sba));
    let from = w.log.n;
    let armed = gx_alloc::check::arm();
    let alive = w.with(|cx| game::leave(cx, 1 << 1).unwrap());
    assert!(alive, "three seats are left");
    assert_eq!(w.left() & 0b10, 0b10, "seat 1 has left");
    let mut src = StoreRng;
    let mut env = Env::new(&mut src, &BOOK, &mut *w.x);
    let o = step::<Full, Log, St, StoreRng>(&mut w.g, &mut w.d, &mut *w.log, &mut env);
    assert_eq!(armed.disarm(), 0);
    let next = decision(o.expect("the game goes on after the departure"));
    assert_ne!(next.answerer, 1, "the departed seat is asked nothing");
    assert_ne!(next.seat, 1);
    assert_ne!(
        w.posing(&next),
        Some(FrameKind::Sba),
        "the withdrawn offer is not posed again"
    );
    let to_command = w.log.ev[from..w.log.n.min(8192)].iter().any(|e| {
        e.event_kind() == Some(K::ZoneMove) && e.c() & 0xFF == u32::from(zone::command(n4::N))
    });
    assert!(
        !to_command,
        "no move to the command zone after the departure"
    );
    assert_ne!(
        w.g.slots[c.slot as usize].zone,
        zone::command(n4::N),
        "its commander did not return"
    );
    assert!(
        gx_state::store::resolve(w.g.regions().slots, c).is_none(),
        "an object the departed seat owns has ceased to exist"
    );
}

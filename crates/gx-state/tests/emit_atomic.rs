//! Every fold is all or nothing (03 "Algorithms"; D4, D6): an emit that
//! stalls on the undo mark at any fill of the mark buffer leaves every store
//! byte as it was. Also the `DamageDealt` combat bit (CR 903.10a), a
//! shuffle hiding a revealed card (CR 401.5) and a sourceless ability
//! leaving the stack (CR 113.3c, 608.2n).

gx_alloc::install!();

use gx_state::event::emit::{
    DEALT_COMBAT, NO_LKI, SOURCELESS, TRIG_LKI_WORDS, TRIG_RECORD_WORDS, bytes_to_words,
    delayed_to_bytes, mana, pend, pending_to_bytes, pflag, stack_word, trig_put,
};
use gx_state::event::{EmitError, Event, EventKind as K, SourceFlag, counter, emit, open_mark};
use gx_state::journal::{Capacity, Journal, NoJournal, Undo};
use gx_state::rng::Xoshiro256;
use gx_state::store::d08_triggers::{Delayed, Pending};
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};

type St = n4::Store;
type Dv = n4::Derived;

/// The permanent the filler taps; no target event touches it.
const FILLER: u16 = 7;

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event, p: &[u16]) -> Result<ObjRef, EmitError> {
    emit::<J, (), St>(g, d, &mut (), &ev, p)
}

fn obj(g: &St, s: u16) -> u32 {
    g.obj(s).unwrap().to_u32()
}

/// Seat 0 has a 4-card library (slots 0 to 3); slots 4 to 7 are
/// permanents of seats 1, 2, 3 and 0.
fn game() -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(5));
    let mut d = Box::new(Dv::ZERO);
    for i in 0..8u32 {
        let (z, owner) = if i < 4 {
            (zone::library(0), 0)
        } else {
            (zone::battlefield(4), (i - 3) % 4)
        };
        let ev = Event::zone_move(0, i, pack_dest(z, Pos::Bottom), Cause::Create)
            .with_b((100 + i) | owner << 24);
        em::<NoJournal>(&mut g, &mut d, ev, &[]).unwrap();
    }
    (g, d)
}

/// Tries `ev` at every fill of an open mark from 512 free bytes to full
/// (each filler record is 16 bytes, no wider than any record a fold pushes,
/// so every save of the fold is the first to fail at some fill). A stall
/// must leave the store byte-equal, and no emit allocates. Returns the
/// stalls seen.
fn all_or_nothing(g: &St, d: &Dv, ev: Event, p: &[u16]) -> usize {
    let (mut g, mut d) = (Box::new(*g), Box::new(*d));
    open_mark::<Undo, (), St>(&mut g, &()).unwrap();
    {
        let (mut c, mut cd) = (Box::new(*g), Box::new(*d));
        em::<Undo>(&mut c, &mut cd, ev, p).expect("emits with room");
    }
    let mut tap = false;
    let mut fill = |g: &mut St, d: &mut Dv| {
        tap = !tap;
        let o = obj(g, FILLER);
        let ev = if tap {
            Event::tap(1, o)
        } else {
            Event::new(K::Untap, 1).with_a(o)
        };
        em::<Undo>(g, d, ev, &[]).is_ok()
    };
    while g.mark_buffer.free() > 512 {
        assert!(fill(&mut g, &mut d));
    }
    let mut stalls = 0;
    loop {
        let (mut c, mut cd) = (Box::new(*g), Box::new(*d));
        let free = g.mark_buffer.free();
        let armed = gx_alloc::check::arm();
        let r = em::<Undo>(&mut c, &mut cd, ev, p);
        assert_eq!(armed.disarm(), 0);
        match r {
            Ok(_) => {}
            Err(EmitError::Capacity(x)) if x.what == Capacity::Undo => {
                assert!(
                    *c == *g,
                    "{:?} stalled at {free} B free and changed the store",
                    ev.event_kind()
                );
                stalls += 1;
            }
            Err(e) => panic!("{:?} at {free} B free: {e:?}", ev.event_kind()),
        }
        if !fill(&mut g, &mut d) {
            break;
        }
    }
    stalls
}

fn pending_payload(p: &Pending, lkis: usize, out: &mut [u16]) -> usize {
    assert!(bytes_to_words(&pending_to_bytes(p), out));
    for (i, w) in out
        .iter_mut()
        .enumerate()
        .skip(TRIG_RECORD_WORDS)
        .take(lkis * TRIG_LKI_WORDS)
    {
        *w = i as u16;
    }
    TRIG_RECORD_WORDS + lkis * TRIG_LKI_WORDS
}

/// The two folds the review named: a keyword counter's timestamp (first and
/// second spill cell) and `SeatLeaves` over three seats.
#[test]
fn counters_and_seat_leaves_are_all_or_nothing() {
    let (mut g, mut d) = game();
    for s in 1..4 {
        g.seats[s].flags |= zone::DREW_EMPTY;
    }
    let kw = |id: u8, g: &St| {
        Event::new(K::AddCounters, 1)
            .with_a(obj(g, 4))
            .with_c(id as u32 | 1 << 8)
    };
    assert!(all_or_nothing(&g, &d, kw(counter::KEYWORD_FROM, &g), &[]) > 0);
    let first = kw(counter::KEYWORD_FROM, &g);
    em::<NoJournal>(&mut g, &mut d, first, &[]).unwrap();
    assert!(all_or_nothing(&g, &d, kw(counter::KEYWORD_FROM + 1, &g), &[]) > 0);
    let leaves = Event::new(K::SeatLeaves, 1).with_b(0b1110);
    assert!(all_or_nothing(&g, &d, leaves, &[]) >= 3);
}

/// The trigger folds: a state trigger pending with two LKI images, its put
/// and drop, a delayed record's add and end, and a state trigger ability
/// leaving the stack.
#[test]
fn trigger_folds_are_all_or_nothing() {
    let (mut g, mut d) = game();
    let mut words = [0u16; 128];
    let p = Pending {
        source: obj(&g, 5),
        subject: obj(&g, 6),
        ability: 3,
        controller: 2,
        flags: pflag::STATE,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let n = pending_payload(&p, 2, &mut words);
    let pend_ev = Event::new(K::TriggerPend, 1)
        .with_a(0)
        .with_cause(pend::SUBJECT_LKI | pend::SOURCE_LKI);
    assert!(all_or_nothing(&g, &d, pend_ev, &words[..n]) >= 4);
    em::<NoJournal>(&mut g, &mut d, pend_ev, &words[..n]).unwrap();
    let drop = Event::new(K::TriggerPut, 1)
        .with_c(0)
        .with_cause(trig_put::DROP);
    assert!(all_or_nothing(&g, &d, drop, &[]) >= 4);
    let put = Event::new(K::TriggerPut, 1)
        .with_c(0)
        .with_cause(trig_put::PUT);
    assert!(all_or_nothing(&g, &d, put, &[]) >= 3);

    let mut rec = Delayed::ZERO;
    rec.named_lki = NO_LKI;
    let mut dw = [0u16; TRIG_RECORD_WORDS];
    assert!(bytes_to_words(&delayed_to_bytes(&rec), &mut dw));
    let add = Event::new(K::DelayedAdd, 1).with_a(0);
    assert!(all_or_nothing(&g, &d, add, &dw) >= 2);
    em::<NoJournal>(&mut g, &mut d, add, &dw).unwrap();
    let end = Event::new(K::DelayedEnd, 1).with_c(0);
    assert!(all_or_nothing(&g, &d, end, &[]) >= 2);

    // The state trigger's ability on the stack; its PopStack clears the mark.
    let push = Event::new(K::PushAbility, 1)
        .with_seat(2)
        .with_a(20)
        .with_b(p.source)
        .with_c(3);
    em::<NoJournal>(&mut g, &mut d, push, &[]).unwrap();
    let pop = Event::new(K::PopStack, 1)
        .with_a(obj(&g, 20))
        .with_cause(Cause::Resolve as u8);
    assert!(all_or_nothing(&g, &d, pop, &[]) >= 2);
}

/// CR 603.10a, D17: a pending trigger with a subject and a source LKI takes
/// two distinct LKI rows, holding each image, and takes only one pending
/// row; putting it frees both LKI rows and the pending row. The LKI and
/// pending free words share a target number (1) in different regions, and
/// before this fix an LKI take cleared a pending free bit instead.
#[test]
fn two_lki_images_take_two_lki_rows_and_one_pending_row() {
    let (mut g, mut d) = game();
    let mut words = [0u16; 128];
    let p = Pending {
        source: obj(&g, 5),
        subject: obj(&g, 6),
        ability: 3,
        controller: 2,
        source_lki: NO_LKI,
        subject_lki: NO_LKI,
        ..Pending::ZERO
    };
    let n = pending_payload(&p, 2, &mut words);
    let taken = |w: &[u32]| {
        (0..32 * w.len())
            .filter(|&i| w[i / 32] & (1 << (i % 32)) == 0)
            .count()
    };
    let (pend0, lki0) = (taken(&g.pending_free), taken(&g.lki_free));
    let pend_ev = Event::new(K::TriggerPend, 1)
        .with_a(0)
        .with_cause(pend::SUBJECT_LKI | pend::SOURCE_LKI);
    let armed = gx_alloc::check::arm();
    em::<NoJournal>(&mut g, &mut d, pend_ev, &words[..n]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(taken(&g.pending_free), pend0 + 1);
    assert_eq!(taken(&g.lki_free), lki0 + 2);
    let row = g.pending[0];
    assert_ne!(row.subject_lki, row.source_lki);
    let sub = g.lki[row.subject_lki as usize];
    let src = g.lki[row.source_lki as usize];
    assert_ne!(sub, src, "each LKI row holds its own image");
    let put = Event::new(K::TriggerPut, 1)
        .with_c(0)
        .with_cause(trig_put::PUT);
    em::<NoJournal>(&mut g, &mut d, put, &[]).unwrap();
    assert_eq!(taken(&g.pending_free), pend0);
    assert_eq!(taken(&g.lki_free), lki0);
}

/// Moves, draws, a shuffle, damage, life and taps: the other folds a game
/// emits most.
#[test]
fn object_and_seat_folds_are_all_or_nothing() {
    let (g, d) = game();
    let evs = [
        Event::zone_move(
            1,
            obj(&g, 4),
            pack_dest(zone::graveyard(1), Pos::Top),
            Cause::Destroy,
        ),
        Event::draw(1, 0, obj(&g, 0)),
        Event::shuffle(1, 0, 0, SourceFlag::Rng),
        Event::new(K::MarkDamage, 1).with_a(obj(&g, 5)).with_c(2),
        Event::gain_life(1, 2, 3, 0),
        Event::tap(1, obj(&g, 6)),
    ];
    for ev in evs {
        assert!(all_or_nothing(&g, &d, ev, &[]) > 0, "{:?}", ev.event_kind());
    }
}

/// CR 601.2c (#6670): the write of the entry just past the run's last, with a larger count,
/// grows the run of stack object `o` (three entries, the first and last chosen): the entries
/// before keep their places and the rest are unchosen, at every size. A larger count at any
/// other entry, and a run the pool has no piece for, change nothing.
fn grown_runs_are_all_or_nothing(g: &St, d: &Dv, o: u32) {
    let (mut g, mut d) = (Box::new(*g), Box::new(*d));
    let t = obj(&g, 7);
    let write = |i: usize, n: usize| {
        Event::new(K::StackWord, 1)
            .with_a(o)
            .with_b(t)
            .with_c(stack_word::c(stack_word::TARGETS, i as u8, n as u8))
    };
    let entries = |g: &St| {
        let (first, n) = stack_word::run(g.slots[5].targets_at).unwrap();
        (first..first + n).map(|i| g.targets[i].to_u32()).collect::<Vec<_>>()
    };
    for i in [1, 2] {
        assert!(em::<NoJournal>(&mut g, &mut d, write(i, 32), &[]).is_err());
    }
    let mut want = entries(&g);
    for n in [32, 33, 64, stack_word::MAX_TARGETS] {
        let at = want.len();
        assert!(all_or_nothing(&g, &d, write(at, n), &[]) >= 3);
        let armed = gx_alloc::check::arm();
        em::<NoJournal>(&mut g, &mut d, write(at, n), &[]).unwrap();
        assert_eq!(armed.disarm(), 0);
        want.push(t);
        want.resize(n, stack_word::UNCHOSEN);
        assert_eq!(entries(&g), want);
        let used = |w: &u32| w.count_zeros() as usize;
        assert_eq!(g.targets_free.iter().map(used).sum::<usize>(), n);
    }
}

/// The casting folds main gained later (05; CR 106.4, 601.2c, 601.2h,
/// 601.2i): `AddMana`, `SpendMana`, `CastCommitted`, and `StackWord`'s
/// first write (run, slot and entry), a later write, and its release.
#[test]
fn cast_folds_are_all_or_nothing() {
    let (mut g, mut d) = game();
    let w = mana::word(mana::key(0, 1, mana::GENERIC), 2);
    let add = Event::new(K::AddMana, 1).with_seat(1).with_c(w);
    assert!(all_or_nothing(&g, &d, add, &[]) >= 1);
    em::<NoJournal>(&mut g, &mut d, add, &[]).unwrap();
    let spend = Event::new(K::SpendMana, 1)
        .with_seat(1)
        .with_c(mana::word(mana::key(0, 1, mana::GENERIC), 1));
    assert!(all_or_nothing(&g, &d, spend, &[]) >= 1);

    let spell = Event::new(K::PushSpell, 1).with_a(obj(&g, 5)).with_b(9);
    em::<NoJournal>(&mut g, &mut d, spell, &[]).unwrap();
    let o = obj(&g, 5);
    let cast = Event::new(K::CastCommitted, 1).with_a(o);
    assert!(all_or_nothing(&g, &d, cast, &[]) >= 1);

    let word = |i: u8, t: u32| {
        Event::new(K::StackWord, 1)
            .with_a(o)
            .with_b(t)
            .with_c(stack_word::c(stack_word::TARGETS, i, 3))
    };
    let first = word(0, obj(&g, 4));
    assert!(all_or_nothing(&g, &d, first, &[]) >= 3);
    em::<NoJournal>(&mut g, &mut d, first, &[]).unwrap();
    assert_ne!(g.slots[5].targets_at, 0);
    let second = word(2, obj(&g, 6));
    assert!(all_or_nothing(&g, &d, second, &[]) >= 1);
    em::<NoJournal>(&mut g, &mut d, second, &[]).unwrap();
    grown_runs_are_all_or_nothing(&g, &d, o);
    let release = Event::new(K::StackWord, 1)
        .with_a(o)
        .with_c(stack_word::c(stack_word::TARGETS, 0, 3) | stack_word::RELEASE);
    assert!(all_or_nothing(&g, &d, release, &[]) >= 5);
    let armed = gx_alloc::check::arm();
    em::<NoJournal>(&mut g, &mut d, release, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.slots[5].targets_at, 0);
    let all_free =
        |g: &St| (0..g.targets.len()).all(|i| g.targets_free[i / 32] & (1 << (i % 32)) != 0);
    assert!(all_free(&g));

    // A spell's run is freed when it leaves the stack by `ZoneMove`
    // (countered, CR 701.6a): the release is saved with the move.
    let again = word(1, obj(&g, 4));
    em::<NoJournal>(&mut g, &mut d, again, &[]).unwrap();
    assert!(!all_free(&g));
    let counter = Event::zone_move(
        1,
        o,
        pack_dest(zone::graveyard(2), Pos::Top),
        Cause::Counter,
    )
    .with_b(105 | 2 << 24);
    let moved_alone = {
        let (mut h, mut hd) = (Box::new(*g), Box::new(*d));
        let rel = Event::new(K::StackWord, 1)
            .with_a(o)
            .with_c(stack_word::c(stack_word::TARGETS, 0, 3) | stack_word::RELEASE);
        em::<NoJournal>(&mut h, &mut hd, rel, &[]).unwrap();
        all_or_nothing(&h, &hd, counter, &[])
    };
    assert!(all_or_nothing(&g, &d, counter, &[]) > moved_alone);
    let armed = gx_alloc::check::arm();
    em::<NoJournal>(&mut g, &mut d, counter, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.slots[5].zone, zone::graveyard(2));
    assert_eq!(g.slots[5].targets_at, 0);
    assert!(all_free(&g));

    // An ability's run is freed when it leaves by `PopStack` (CR 608.2n).
    let push = Event::new(K::PushAbility, 1)
        .with_seat(1)
        .with_a(20)
        .with_b(obj(&g, 4))
        .with_c(2);
    em::<NoJournal>(&mut g, &mut d, push, &[]).unwrap();
    let a = obj(&g, 20);
    let aim = Event::new(K::StackWord, 1)
        .with_a(a)
        .with_b(obj(&g, 6))
        .with_c(stack_word::c(stack_word::TARGETS, 1, 2));
    em::<NoJournal>(&mut g, &mut d, aim, &[]).unwrap();
    assert_ne!(g.slots[20].targets_at, 0);
    assert!(!all_free(&g));
    let pop = Event::new(K::PopStack, 1)
        .with_a(a)
        .with_cause(Cause::Resolve as u8);
    let popped_alone = {
        let (mut h, mut hd) = (Box::new(*g), Box::new(*d));
        let rel = Event::new(K::StackWord, 1)
            .with_a(a)
            .with_c(stack_word::c(stack_word::TARGETS, 0, 2) | stack_word::RELEASE);
        em::<NoJournal>(&mut h, &mut hd, rel, &[]).unwrap();
        all_or_nothing(&h, &hd, pop, &[])
    };
    assert!(all_or_nothing(&g, &d, pop, &[]) > popped_alone);
    let armed = gx_alloc::check::arm();
    em::<NoJournal>(&mut g, &mut d, pop, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.slots[20].zone, zone::NONE);
    assert_eq!(g.slots[20].targets_at, 0);
    assert!(all_free(&g));
}

/// `StackWord` pools 1 and 2 (05 "Divide at cast"; CR 601.2b, 601.2d,
/// 107.3): a choice-pool first write (run, slot, word), a later write, X
/// into `cast_x`, and the release when the spell leaves the stack; each is
/// all or nothing.
#[test]
fn choice_pool_folds_are_all_or_nothing() {
    let (mut g, mut d) = game();
    let spell = Event::new(K::PushSpell, 1).with_a(obj(&g, 5)).with_b(9);
    em::<NoJournal>(&mut g, &mut d, spell, &[]).unwrap();
    let o = obj(&g, 5);
    let n = stack_word::run_words(3) as u8;
    let word = |i: u8, v: u32| {
        Event::new(K::StackWord, 1)
            .with_a(o)
            .with_b(v)
            .with_c(stack_word::c(stack_word::CHOICES, i, n))
    };
    let first = word(0, 0b10);
    assert!(all_or_nothing(&g, &d, first, &[]) >= 3);
    em::<NoJournal>(&mut g, &mut d, first, &[]).unwrap();
    assert_ne!(g.slots[5].choice_at, 0);
    let shares = word(1, 2 | 1 << 16);
    assert!(all_or_nothing(&g, &d, shares, &[]) >= 1);
    em::<NoJournal>(&mut g, &mut d, shares, &[]).unwrap();
    // An object that a run names is alone in it: a run of shares takes no second length, so
    // `gx_blob::canon` looks for objects in runs of one word only.
    let alone = shares.with_c(stack_word::c(stack_word::CHOICES, 0, 1));
    assert!(em::<NoJournal>(&mut g, &mut d, alone, &[]).is_err());
    let x = Event::new(K::StackWord, 1)
        .with_a(o)
        .with_b(7)
        .with_c(stack_word::c(stack_word::X, 0, 1));
    assert!(all_or_nothing(&g, &d, x, &[]) >= 1);
    em::<NoJournal>(&mut g, &mut d, x, &[]).unwrap();
    assert_eq!(g.slots[5].cast_x, 7);
    let all_free =
        |g: &St| (0..g.choices.len()).all(|i| g.choices_free[i / 32] & (1 << (i % 32)) != 0);
    assert!(!all_free(&g));
    let counter = Event::zone_move(
        1,
        o,
        pack_dest(zone::graveyard(2), Pos::Top),
        Cause::Counter,
    )
    .with_b(105 | 2 << 24);
    assert!(all_or_nothing(&g, &d, counter, &[]) >= 1);
    let armed = gx_alloc::check::arm();
    em::<NoJournal>(&mut g, &mut d, counter, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.slots[5].choice_at, 0);
    assert!(
        all_free(&g),
        "the run is freed when the spell leaves the stack"
    );
}

/// CR 903.10a: only combat damage from a commander is commander damage;
/// noncombat damage from it writes nothing.
#[test]
fn only_combat_damage_is_commander_damage() {
    let (mut g, mut d) = game();
    g.slots[4].cmdr = 1;
    let hit = Event::new(K::DamageDealt, 1)
        .with_a(obj(&g, 4))
        .with_b(2)
        .with_c(5);
    let armed = gx_alloc::check::arm();
    em::<NoJournal>(&mut g, &mut d, hit, &[]).unwrap();
    assert_eq!(g.cmd_damage[2], [0; 8]);
    em::<NoJournal>(&mut g, &mut d, hit.with_flags(DEALT_COMBAT), &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert_eq!(g.cmd_damage[2], [0, 0, 5, 0, 0, 0, 0, 0]);
}

/// CR 401.5: a shuffled library's cards are new objects nobody has seen, so
/// a revealed card stops being revealed.
#[test]
fn shuffle_hides_revealed_cards() {
    let (mut g, mut d) = game();
    for s in 0..4 {
        g.slots[s].status |= status::REVEALED;
    }
    let armed = gx_alloc::check::arm();
    em::<NoJournal>(
        &mut g,
        &mut d,
        Event::shuffle(1, 0, 0, SourceFlag::Rng),
        &[],
    )
    .unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!((0..4).all(|s| g.slots[s].status & status::REVEALED == 0));
}

/// A sourceless ability (an inherent triggered ability) can be pushed and
/// can leave the stack by `PopStack`; a spell still cannot.
#[test]
fn sourceless_ability_leaves_the_stack() {
    let (mut g, mut d) = game();
    let push = Event::new(K::PushAbility, 1)
        .with_seat(1)
        .with_a(20)
        .with_c(2);
    let armed = gx_alloc::check::arm();
    em::<NoJournal>(&mut g, &mut d, push, &[]).unwrap();
    assert_eq!(g.slots[20].stack_source, SOURCELESS);
    assert!(
        g.obj(SOURCELESS as u16)
            .is_none_or(|r| r.to_u32() != SOURCELESS)
    );
    let pop = Event::new(K::PopStack, 1)
        .with_a(obj(&g, 20))
        .with_cause(Cause::Resolve as u8);
    em::<NoJournal>(&mut g, &mut d, pop, &[]).unwrap();
    assert_eq!(g.slots[20].zone, zone::NONE);
    let spell = Event::new(K::PushSpell, 1).with_a(obj(&g, 5)).with_b(9);
    em::<NoJournal>(&mut g, &mut d, spell, &[]).unwrap();
    let pop = Event::new(K::PopStack, 1)
        .with_a(obj(&g, 5))
        .with_cause(Cause::Resolve as u8);
    assert_eq!(
        em::<NoJournal>(&mut g, &mut d, pop, &[]),
        Err(EmitError::BadOperand(K::PopStack))
    );
    assert_eq!(armed.disarm(), 0);
}

/// A library longer than 1,024 cards shuffles on the eight-seat layout
/// (S = 1,280, D17), and undo keeps its order.
#[test]
fn eight_seat_libraries_past_1024_shuffle() {
    use gx_state::store::n8;
    assert_eq!(gx_state::rng::MAX_SHUFFLE, n8::S);
    let mut g = Box::new(n8::Store::EMPTY);
    g.set_rng(&Xoshiro256::from_seed(9));
    let mut d = Box::new(n8::Derived::ZERO);
    for i in 0..1_100u32 {
        let ev = Event::zone_move(
            0,
            i,
            pack_dest(zone::library(0), Pos::Bottom),
            Cause::Create,
        )
        .with_b(1 + i % 50);
        emit::<NoJournal, (), n8::Store>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    }
    let before = g.slots[0].card;
    let snap = *g;
    let m = open_mark::<Undo, (), n8::Store>(&mut g, &()).unwrap();
    let armed = gx_alloc::check::arm();
    let ev = Event::shuffle(1, 0, 0, SourceFlag::Rng);
    emit::<Undo, (), n8::Store>(&mut g, &mut d, &mut (), &ev, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!((0..1_100).any(|s| g.slots[s].card != snap.slots[s].card) || before != g.slots[0].card);
    gx_state::event::rollback::<Undo, (), n8::Store>(&mut g, &mut d, &mut (), m, &mut [], &[])
        .unwrap();
    assert!(*g == snap);
}

/// The commander paths of the folds (13; CR 903.3, 903.8, 903.9a): the
/// object `Designate` that marks a commander (slot and `cmd_card`), the
/// `ZoneMove` that sets its pending-return bit, the seat `Undesignate` that
/// clears it, and `CastCommitted` from the command zone (the tax count).
#[test]
fn commander_folds_are_all_or_nothing() {
    use gx_state::event::{cast_zone, designation, emit::commander as cmdr};
    let (mut g, mut d) = game();
    let mark = Event::new(K::Designate, 1)
        .with_a(obj(&g, 5))
        .with_c(u32::from(designation::COMMANDER) | 1 << 8);
    assert!(all_or_nothing(&g, &d, mark, &[]) >= 2);
    em::<NoJournal>(&mut g, &mut d, mark, &[]).unwrap();
    assert_eq!(g.slots[5].cmdr & 3, 1);
    let dies = Event::zone_move(
        1,
        obj(&g, 5),
        pack_dest(zone::graveyard(2), Pos::Top),
        Cause::Destroy,
    );
    assert!(all_or_nothing(&g, &d, dies, &[]) >= 1);
    em::<NoJournal>(&mut g, &mut d, dies, &[]).unwrap();
    assert_ne!(
        cmdr::flags(&g.seats[2]) & cmdr::return_bit(0),
        0,
        "903.9a edge"
    );
    let clear = Event::new(K::Undesignate, 1)
        .with_seat(2)
        .with_c(u32::from(designation::CMDR_RETURN) | 1 << 8);
    assert!(all_or_nothing(&g, &d, clear, &[]) >= 1);
    em::<NoJournal>(&mut g, &mut d, clear, &[]).unwrap();
    assert_eq!(cmdr::flags(&g.seats[2]) & cmdr::return_bit(0), 0);
    let to_cz = Event::zone_move(
        1,
        obj(&g, 5),
        pack_dest(zone::command(4), Pos::Top),
        Cause::Sba,
    );
    em::<NoJournal>(&mut g, &mut d, to_cz, &[]).unwrap();
    let spell = Event::new(K::PushSpell, 1)
        .with_a(obj(&g, 5))
        .with_b(9)
        .with_seat(2);
    em::<NoJournal>(&mut g, &mut d, spell, &[]).unwrap();
    let cast = Event::new(K::CastCommitted, 1)
        .with_a(obj(&g, 5))
        .with_cause(cast_zone::COMMAND);
    assert!(all_or_nothing(&g, &d, cast, &[]) >= 2);
    em::<NoJournal>(&mut g, &mut d, cast, &[]).unwrap();
    assert_eq!(cmdr::casts(&g.seats[2], 0), 1, "903.8");
}

/// (D4; CR 302.6, 305.2, 500.1, 507.1): `TurnBegin`
/// with summoning-sick permanents and lands played to clear, and
/// `StepBegin` of the beginning of combat with an earlier combat's header
/// to clear, are all or nothing: each journals every byte before its first
/// store write, so a stall at any fill changes nothing.
#[test]
fn turn_and_step_begin_are_all_or_nothing() {
    let (mut g, d) = game();
    for s in [4u16, 7] {
        g.slots[s as usize].status |= status::SICK;
    }
    g.seats[0].lands_played = 1;
    let begin = Event::new(K::TurnBegin, 1).with_seat(0);
    assert!(all_or_nothing(&g, &d, begin, &[]) > 0, "TurnBegin");
    let h = gx_state::event::emit::combat_at::DEFENDING;
    g.combat[h] = 1;
    g.combat[gx_state::event::emit::combat_at::FLAGS] = 1;
    let combat = Event::new(K::StepBegin, 1).with_c(4);
    assert!(all_or_nothing(&g, &d, combat, &[]) > 0, "StepBegin");
}

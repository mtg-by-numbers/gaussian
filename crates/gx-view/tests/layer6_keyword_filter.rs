//! Layer 6 keyword-filter dependency (CR 613.8a, 613.8b, 613.8c): a layer-6
//! static whose scope reads keywords waits for any other layer-6 effect that
//! gives or takes a keyword it reads and so changes who it applies to,
//! whatever the timestamps; a loop falls back to timestamp order; a board with
//! no keyword-reading scope keeps `ABILITY_REACHED` clear and runs no trial.

gx_alloc::install!();

use core::cell::Cell;
use std::sync::RwLock;

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_prog::filter::{self as pf, Clause, sig};
use gx_state::event::emit::{RECORD_WORDS, ce_flag, dur, record_to_words};
use gx_state::event::{Event, EventKind as K, SEAT_NONE, counter, emit, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::{CeRecord, ChEntry};
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{
    Face, Filter, GrantedStatic, Op, Part, Program, Rel, Static, attach, layer, static_cond,
};
use gx_view::chars::{self, kw};
use gx_view::derive::{self, Buffer, ViewId};

/// `ce_orders` offset of `SPECIAL` and the `ABILITY_REACHED` bit (06 "Header bits").
const SPECIAL_AT: usize = 8;
const SP_ABILITY_REACHED: u32 = 1 << 16;

const CARD_BEAR: u16 = 1; // 2/2
const CARD_FLYER: u16 = 2; // 2/2 flying
const CARD_LORD: u16 = 3; // 2/2: other creatures you control with flying have indestructible
const CARD_GIVER: u16 = 4; // enchantment: creatures you control have flying
const CARD_TAKER: u16 = 5; // enchantment: creatures you control lose flying
const CARD_X_LOOP: u16 = 6; // enchantment: creatures with flying have trample
const CARD_Y_LOOP: u16 = 7; // enchantment: creatures with trample have flying
const CARD_TRAMPLER: u16 = 8; // 2/2 trample
const CARD_FLY_WIPE: u16 = 9; // enchantment: creatures you control with flying lose all abilities
const CARD_GRANT_VIGIL: u16 = 10; // aura: enchanted creature has "this creature has vigilance"
const CARD_GRANT_LORD: u16 = 11; // aura: enchanted creature has "other creatures you control with flying have indestructible"
const ROUTINE_REMOVE_ALL: u16 = 15; // locked-record RemoveAll on target creature
const ROUTINE_GRANTED_VIGIL: u16 = 20; // granted layer-6 static: self has vigilance
const ROUTINE_GRANTED_LORD: u16 = 21; // granted layer-6 static: other yours with flying have indestructible

static TRIAL_LOCK: RwLock<()> = RwLock::new(());

const fn st1(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const OTHER_YOURS: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::You,
    other: true,
    attached: false,
};
const ALL_YOURS: Filter = Filter {
    ctl: Rel::You,
    other: false,
    ..OTHER_YOURS
};
const ALL_CREATURES: Filter = Filter {
    ctl: Rel::Any,
    other: false,
    ..OTHER_YOURS
};

const fn part(op: Op, arg: u64, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer: layer::L6,
        op,
        arg,
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

fn has_keyword(k: u64) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    let m = 1u128 << (sig::KEYWORDS + k.trailing_zeros());
    f.clauses[0] = Clause {
        mask: m,
        want: m,
        patch: pf::patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

struct Prog {
    flying: pf::Filter,
    trample: pf::Filter,
    /// Times a part was asked for its filter.
    asked: Cell<u32>,
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        let name = u32::from(card);
        let creature = |keywords| Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            keywords,
            name,
            ..Face::default()
        };
        match card {
            CARD_FLYER => creature(kw::FLYING),
            CARD_TRAMPLER => creature(kw::TRAMPLE),
            CARD_BEAR | CARD_LORD => creature(0),
            CARD_GRANT_VIGIL | CARD_GRANT_LORD => Face {
                types: ENCHANTMENT,
                attach: attach::AURA,
                enchant: CREATURE,
                name,
                ..Face::default()
            },
            _ => Face {
                types: ENCHANTMENT,
                name,
                ..Face::default()
            },
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        const S_LORD: [Static; 1] = st1(10);
        const S_GIVER: [Static; 1] = st1(11);
        const S_TAKER: [Static; 1] = st1(12);
        const S_X: [Static; 1] = st1(13);
        const S_Y: [Static; 1] = st1(14);
        const S_FLY_WIPE: [Static; 1] = st1(16);
        const S_GRANT_VIGIL: [Static; 1] = st1(17);
        const S_GRANT_LORD: [Static; 1] = st1(18);
        match card {
            CARD_LORD => &S_LORD,
            CARD_GIVER => &S_GIVER,
            CARD_TAKER => &S_TAKER,
            CARD_X_LOOP => &S_X,
            CARD_Y_LOOP => &S_Y,
            CARD_FLY_WIPE => &S_FLY_WIPE,
            CARD_GRANT_VIGIL => &S_GRANT_VIGIL,
            CARD_GRANT_LORD => &S_GRANT_LORD,
            _ => &[],
        }
    }

    fn granted_static(&self, routine: u16) -> Option<GrantedStatic<'_>> {
        matches!(routine, ROUTINE_GRANTED_VIGIL | ROUTINE_GRANTED_LORD)
            .then_some(GrantedStatic::new(1, static_cond::NONE))
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        Some(match routine {
            10 => part(Op::AddKeywords, kw::INDESTRUCTIBLE, OTHER_YOURS),
            11 => part(Op::AddKeywords, kw::FLYING, ALL_YOURS),
            12 => part(Op::RemoveKeywords, kw::FLYING, ALL_YOURS),
            13 => part(Op::AddKeywords, kw::TRAMPLE, ALL_CREATURES),
            14 => part(Op::AddKeywords, kw::FLYING, ALL_CREATURES),
            ROUTINE_REMOVE_ALL => part(Op::RemoveAll, 0, ALL_CREATURES),
            16 => part(Op::RemoveAll, 0, ALL_YOURS),
            17 => part(
                Op::GrantStatic,
                u64::from(ROUTINE_GRANTED_VIGIL),
                Filter::ATTACHED,
            ),
            18 => part(
                Op::GrantStatic,
                u64::from(ROUTINE_GRANTED_LORD),
                Filter::ATTACHED,
            ),
            ROUTINE_GRANTED_VIGIL => part(Op::AddKeywords, kw::VIGILANCE, Filter::SELF),
            ROUTINE_GRANTED_LORD => part(Op::AddKeywords, kw::INDESTRUCTIBLE, OTHER_YOURS),
            _ => return None,
        })
    }

    fn has_part_filters(&self) -> bool {
        true
    }

    fn part_filter(&self, routine: u16, part: u8) -> Option<&pf::Filter> {
        self.asked.update(|n| n + 1);
        match (routine, part) {
            (10 | 13 | 16 | ROUTINE_GRANTED_LORD, 0) => Some(&self.flying),
            (14, 0) => Some(&self.trample),
            _ => None,
        }
    }
}

fn prog() -> Prog {
    Prog {
        flying: has_keyword(kw::FLYING),
        trample: has_keyword(kw::TRAMPLE),
        asked: Cell::new(0),
    }
}

const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

fn em<J: Journal>(g: &mut St, d: &mut Dv, ev: Event) -> ObjRef {
    match emit::<J, (), St>(g, d, &mut (), &ev, &[]) {
        Ok(o) => o,
        Err(e) => panic!("{ev:?}: {e:?}"),
    }
}

fn pull_all(g: &St, d: &mut Dv, p: &Prog, w: &mut Scratch) {
    for v in TOP {
        derive::pull(g, d, p, w, v).expect("pull");
    }
}

fn create(g: &mut St, d: &mut Dv, slot: u32, card: u16) {
    let ev = Event::zone_move(
        0,
        slot,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(card));
    em::<NoJournal>(g, d, ev);
    let _ = K::Attach;
}

fn special(d: &Dv) -> u32 {
    u32::from_le_bytes([
        d.ce_orders[SPECIAL_AT],
        d.ce_orders[SPECIAL_AT + 1],
        d.ce_orders[SPECIAL_AT + 2],
        d.ce_orders[SPECIAL_AT + 3],
    ])
}

fn entry(d: &Dv, si: usize) -> ChEntry {
    let mut e = chars::get(&d.view(), si).expect("entry");
    (e.r#gen, e.changed) = (0, 0);
    e
}

fn same(d: &Dv, full: &Dv) -> bool {
    (0..S).all(|s| {
        let z = ChEntry::ZERO;
        let (mut x, mut y) = (
            chars::get(&d.view(), s).unwrap_or(z),
            chars::get(&full.view(), s).unwrap_or(z),
        );
        (x.r#gen, x.changed, y.r#gen, y.changed) = (0, 0, 0, 0);
        x == y
    }) && d.ce_entries == full.ce_entries
        && d.ce_orders == full.ce_orders
        && d.sba_cand == full.sba_cand
}

fn rebuilt_same(g: &St, d: &Dv, p: &Prog, w: &mut Scratch) -> bool {
    let mut full = Box::new(Dv::ZERO);
    pull_all(g, &mut full, p, w);
    same(d, &full)
}

fn board(cards: &[u16], p: &Prog, w: &mut Scratch) -> (Box<St>, Box<Dv>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for (i, c) in cards.iter().enumerate() {
        create(&mut g, &mut d, i as u32, *c);
    }
    pull_all(&g, &mut d, p, w);
    (g, d)
}

/// CR 613.8a: an older "other creatures you control with flying have
/// indestructible" waits for a newer "creatures you control have flying", so
/// the ground creature ends up flying and indestructible; with the grant
/// older (timestamp order already right) the result is the same.
#[test]
fn an_older_keyword_filtered_grant_waits_for_the_newer_keyword_grant() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));
    let (g, d) = board(&[CARD_BEAR, CARD_LORD, CARD_GIVER], &p, &mut w);
    assert!(chars::has(&entry(&d, 0), kw::FLYING));
    assert!(
        chars::has(&entry(&d, 0), kw::INDESTRUCTIBLE),
        "613.8a: the older lord waits for the newer flying grant"
    );
    assert_eq!(special(&d) & SP_ABILITY_REACHED, SP_ABILITY_REACHED);
    assert!(rebuilt_same(&g, &d, &p, &mut w));

    let (g2, d2) = board(&[CARD_BEAR, CARD_GIVER, CARD_LORD], &p, &mut w);
    assert!(chars::has(&entry(&d2, 0), kw::FLYING));
    assert!(chars::has(&entry(&d2, 0), kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g2, &d2, &p, &mut w));
}

/// CR 613.8a: a newer "creatures you control lose flying" takes the flyer out
/// of the older lord's scope, so the flyer is not indestructible.
#[test]
fn an_older_keyword_filtered_grant_waits_for_the_newer_keyword_loss() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));
    let (g, d) = board(&[CARD_FLYER, CARD_LORD, CARD_TAKER], &p, &mut w);
    assert!(!chars::has(&entry(&d, 0), kw::FLYING));
    assert!(
        !chars::has(&entry(&d, 0), kw::INDESTRUCTIBLE),
        "613.8a: the lord waits for the newer loss of flying"
    );
    assert!(rebuilt_same(&g, &d, &p, &mut w));
}

/// CR 613.8b: two keyword-filtered grants that each grant the other's keyword
/// form a loop and fall back to timestamp order in both orders.
#[test]
fn a_keyword_filtered_loop_falls_back_to_timestamp_order() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));
    // X older: flyers gain trample first (the trampler already has it), then
    // tramplers (now both) gain flying.
    let (g, d) = board(
        &[CARD_FLYER, CARD_TRAMPLER, CARD_X_LOOP, CARD_Y_LOOP],
        &p,
        &mut w,
    );
    assert!(chars::has(&entry(&d, 0), kw::TRAMPLE));
    assert!(chars::has(&entry(&d, 1), kw::FLYING));
    assert!(rebuilt_same(&g, &d, &p, &mut w));
    // Y older: tramplers gain flying first, then flyers (now both) gain trample.
    let (g2, d2) = board(
        &[CARD_FLYER, CARD_TRAMPLER, CARD_Y_LOOP, CARD_X_LOOP],
        &p,
        &mut w,
    );
    assert!(chars::has(&entry(&d2, 0), kw::TRAMPLE));
    assert!(chars::has(&entry(&d2, 1), kw::FLYING));
    assert!(rebuilt_same(&g2, &d2, &p, &mut w));
}

/// CR 613.8a: no keyword-reading scope on the board leaves `ABILITY_REACHED`
/// clear and runs no trial.
#[test]
fn a_board_without_a_keyword_reading_scope_runs_no_trial() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.write().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));
    #[cfg(debug_assertions)]
    let before = chars::trial_count();
    let (g, d) = board(&[CARD_BEAR, CARD_GIVER, CARD_TAKER], &p, &mut w);
    assert_eq!(special(&d) & SP_ABILITY_REACHED, 0);
    #[cfg(debug_assertions)]
    assert_eq!(chars::trial_count() - before, 0);
    assert!(rebuilt_same(&g, &d, &p, &mut w));
}

/// CR 613.8a: a single-part layer-6 provider over more than 32 creatures
/// streams one trial copy at a time instead of retrying through `windowed`,
/// keeping both matching and non-matching probes to a single trial pass and
/// zero allocations.
#[test]
fn more_than_thirty_two_creatures_streams_in_one_trial() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.write().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    for i in 0..70u32 {
        create(&mut g, &mut d, i, CARD_BEAR);
    }
    create(&mut g, &mut d, 70, CARD_LORD);
    create(&mut g, &mut d, 71, CARD_GIVER);
    #[cfg(debug_assertions)]
    let before = chars::trial_count();
    let armed = gx_alloc::check::arm();
    let r = derive::pull(&*g, &mut *d, &p, &mut *w, ViewId::Chars);
    assert_eq!(armed.disarm(), 0);
    assert_eq!(r.err(), None);
    #[cfg(debug_assertions)]
    assert_eq!(
        chars::trial_count() - before,
        1,
        "single-part streaming trial must not retry across 32-slot windows"
    );
    for si in [0, 31, 32, 63, 64, 69] {
        assert!(chars::has(&entry(&d, si), kw::FLYING), "bear {si}");
        assert!(chars::has(&entry(&d, si), kw::INDESTRUCTIBLE), "bear {si}");
    }
    pull_all(&g, &mut d, &p, &mut w);
    assert!(rebuilt_same(&g, &d, &p, &mut w));

    // Non-matching case: 70 flyers already have flying, so the trial visits
    // every member past slot 64 and still completes in one trial pass.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    for i in 0..70u32 {
        create(&mut g2, &mut d2, i, CARD_FLYER);
    }
    create(&mut g2, &mut d2, 70, CARD_LORD);
    create(&mut g2, &mut d2, 71, CARD_GIVER);
    #[cfg(debug_assertions)]
    let before_fly = chars::trial_count();
    let armed_fly = gx_alloc::check::arm();
    let r2 = derive::pull(&*g2, &mut *d2, &p, &mut *w, ViewId::Chars);
    assert_eq!(armed_fly.disarm(), 0);
    assert_eq!(r2.err(), None);
    #[cfg(debug_assertions)]
    assert_eq!(
        chars::trial_count() - before_fly,
        1,
        "non-matching >32-member single-part trial must still run once"
    );
    for si in [0, 31, 32, 63, 64, 69] {
        assert!(
            chars::has(&entry(&d2, si), kw::INDESTRUCTIBLE),
            "flyer {si}"
        );
    }
    pull_all(&g2, &mut d2, &p, &mut w);
    assert!(rebuilt_same(&g2, &d2, &p, &mut w));
}

/// CR 613.8a: an effect that gives a keyword the scope does not read is no
/// provider. The board orders nothing and tries nothing, and the scope that
/// reads that keyword still waits.
#[test]
fn a_grant_of_a_keyword_the_scope_does_not_read_is_no_pair() {
    gx_alloc::alone!();
    let p = prog();
    let mut w = Box::new(Scratch::ZERO);
    let before = chars::trial_count();
    // Both read flying; one gives indestructible, the other trample.
    let cards = [CARD_LORD, CARD_FLYER, CARD_X_LOOP, CARD_BEAR];
    let (g, d) = board(&cards, &p, &mut w);
    assert_eq!(special(&d) & SP_ABILITY_REACHED, 0, "no pair");
    assert_eq!(chars::trial_count(), before, "no trial");
    assert!(chars::has(
        &entry(&d, 1),
        kw::FLYING | kw::INDESTRUCTIBLE | kw::TRAMPLE
    ));
    assert!(rebuilt_same(&g, &d, &p, &mut w));
    let (_, d) = board(&[CARD_LORD, CARD_FLYER, CARD_Y_LOOP], &p, &mut w);
    assert_ne!(special(&d) & SP_ABILITY_REACHED, 0, "flying is given");
}

/// CR 613.7, 613.8a: while the earliest open effect waits for nothing, only its
/// own pairs are tried: one per later provider, not one per pair of effects.
#[test]
fn the_earliest_ready_effect_is_taken_without_trying_the_rest() {
    gx_alloc::alone!();
    let p = prog();
    let mut w = Box::new(Scratch::ZERO);
    // Four grants of flying, older than the three scopes that read it.
    let mut cards = vec![CARD_GIVER; 4];
    cards.extend([CARD_LORD, CARD_LORD, CARD_LORD, CARD_FLYER]);
    let before = chars::trial_count();
    let (g, d) = board(&cards, &p, &mut w);
    let tried = chars::trial_count() - before;
    assert_ne!(special(&d) & SP_ABILITY_REACHED, 0);
    assert_eq!(tried, 0, "a grant reads no keyword, so it waits for nothing");
    assert!(chars::has(&entry(&d, 7), kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g, &d, &p, &mut w));
}

/// CR 613.8a: whether an effect can wait for another at all is read once an
/// effect, so the questions of a refresh grow with the effects, not with their
/// pairs. Each grant here gives flying and reads no keyword; the one scope that
/// reads flying keeps the layer in dependency order.
#[test]
fn the_questions_grow_with_the_effects_not_with_their_pairs() {
    gx_alloc::alone!();
    let mut w = Box::new(Scratch::ZERO);
    let mut asked = |grants: usize| {
        let p = prog();
        let mut cards = vec![CARD_GIVER; grants];
        cards.extend([CARD_LORD, CARD_BEAR]);
        let (g, d) = board(&cards, &p, &mut w);
        assert_ne!(special(&d) & SP_ABILITY_REACHED, 0);
        assert!(chars::has(&entry(&d, grants + 1), kw::INDESTRUCTIBLE));
        p.asked.set(0);
        let mut fresh = Box::new(Dv::ZERO);
        pull_all(&g, &mut fresh, &p, &mut w);
        p.asked.get()
    };
    let (few, some, many) = (asked(7), asked(14), asked(28));
    assert_eq!(many - some, 2 * (some - few), "{few}, {some}, {many}");
}

/// CR 613.8a: a dependency pair widens a walk to all it can reach only when
/// something its order can read moved. A tap is patched, an ability on the
/// stack is walked alone, and a creature that enters walks them all.
#[test]
fn a_tap_or_an_ability_on_the_stack_walks_no_member_of_a_pair() {
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));
    let mut cards = vec![CARD_LORD, CARD_GIVER];
    cards.extend([CARD_BEAR; 12]);
    let (mut g, mut d) = board(&cards, &p, &mut w);
    assert_ne!(special(&d) & SP_ABILITY_REACHED, 0);
    let mut tested = |g: &St, d: &mut Dv| {
        let n = match derive::pull(g, d, &p, &mut *w, ViewId::Chars).expect("chars") {
            derive::Pull::Refreshed { entries, .. } => entries,
            _ => 0,
        };
        pull_all(g, d, &p, &mut w);
        assert!(rebuilt_same(g, d, &p, &mut w));
        n
    };
    let bear = g.obj(5).expect("live").to_u32();
    em::<NoJournal>(&mut g, &mut d, Event::new(K::Tap, 0).with_a(bear));
    let n = tested(&g, &mut d);
    assert!(n < 4, "a tap: {n} tested");
    for (slot, to, few) in [
        (20, zone::stack(N), true),
        (21, zone::battlefield(N), false),
    ] {
        let ev = Event::zone_move(0, slot, pack_dest(to, Pos::Top), Cause::Create)
            .with_b(u32::from(CARD_BEAR));
        em::<NoJournal>(&mut g, &mut d, ev);
        let n = tested(&g, &mut d);
        assert_eq!(n < 6, few, "slot {slot}: {n} tested");
    }
    assert!(chars::has(&entry(&d, 21), kw::FLYING | kw::INDESTRUCTIBLE));
}

fn kw_counter(g: &mut St, d: &mut Dv, slot: usize, kind: K, bit: u64) {
    let x = g.obj(slot as u16).expect("live").to_u32();
    let cid = counter::KEYWORD_FROM + bit.trailing_zeros() as u8;
    let ev = Event::new(kind, 0)
        .with_seat(SEAT_NONE)
        .with_a(x)
        .with_c(u32::from(cid) | (1 << 8));
    em::<NoJournal>(g, d, ev);
}

fn add_remove_all_record(g: &mut St, d: &mut Dv, target: usize, k: u32) {
    let obj = g.obj(target as u16).expect("live").to_u32();
    let mut rec = CeRecord {
        src: obj,
        scope: obj,
        routine: ROUTINE_REMOVE_ALL,
        part: 0,
        layer: layer::L6,
        dur_kind: dur::END_OF_TURN,
        ..CeRecord::ZERO
    };
    rec.set_flags(ce_flag::LOCKED);
    let mut pl = [0u16; RECORD_WORDS];
    assert!(record_to_words(&rec, &mut pl));
    emit::<NoJournal, (), St>(
        g,
        d,
        &mut (),
        &Event::new(K::CeAdd, 0).with_a(0).with_c(k),
        &pl,
    )
    .expect("emit CeAdd");
}

/// CR 122.1b, 613.1f, 613.7c, 613.8a: an older static reading flying waits for
/// a newer flying counter on another creature, even across an intervening
/// `RemoveAll` on that creature; removing the counter or removing the static's
/// source updates incrementally and equals a rebuild; an older counter applies
/// in timestamp order with zero trials.
#[test]
fn a_keyword_counter_orders_with_an_older_keyword_scoped_static() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.write().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));

    // Board: lord (slot 0, older), bear (slot 1), then flying counter on bear.
    let (mut g, mut d) = board(&[CARD_LORD, CARD_BEAR], &p, &mut w);
    assert_eq!(special(&d) & SP_ABILITY_REACHED, 0);
    kw_counter(&mut g, &mut d, 1, K::AddCounters, kw::FLYING);
    pull_all(&g, &mut d, &p, &mut w);
    assert!(chars::has(&entry(&d, 1), kw::FLYING));
    assert!(
        chars::has(&entry(&d, 1), kw::INDESTRUCTIBLE),
        "613.8a: the older lord waits for the newer flying counter"
    );
    assert!(rebuilt_same(&g, &d, &p, &mut w));

    // Counter removed again: bear loses both flying and indestructible.
    kw_counter(&mut g, &mut d, 1, K::RemoveCounters, kw::FLYING);
    pull_all(&g, &mut d, &p, &mut w);
    assert!(!chars::has(&entry(&d, 1), kw::FLYING));
    assert!(!chars::has(&entry(&d, 1), kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g, &d, &p, &mut w));

    // Re-add counter, then static's own source leaves: bear keeps flying only.
    kw_counter(&mut g, &mut d, 1, K::AddCounters, kw::FLYING);
    pull_all(&g, &mut d, &p, &mut w);
    assert!(chars::has(&entry(&d, 1), kw::FLYING | kw::INDESTRUCTIBLE));
    let lord = g.obj(0).expect("lord").to_u32();
    let leave = Event::zone_move(
        0,
        lord,
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Effect,
    );
    em::<NoJournal>(&mut g, &mut d, leave);
    pull_all(&g, &mut d, &p, &mut w);
    assert!(chars::has(&entry(&d, 1), kw::FLYING));
    assert!(!chars::has(&entry(&d, 1), kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g, &d, &p, &mut w));

    // RemoveAll between static and flying counter: static waits past both,
    // counter is not an ability so RemoveAll does not prevent it.
    let (mut g2, mut d2) = board(&[CARD_LORD, CARD_BEAR], &p, &mut w);
    add_remove_all_record(&mut g2, &mut d2, 1, 0);
    kw_counter(&mut g2, &mut d2, 1, K::AddCounters, kw::FLYING);
    pull_all(&g2, &mut d2, &p, &mut w);
    assert!(chars::has(&entry(&d2, 1), kw::FLYING | kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g2, &d2, &p, &mut w));

    // Counter older than static (CR 613.7c): counter applies first, zero trials.
    let mut g3 = Box::new(St::EMPTY);
    let mut d3 = Box::new(Dv::ZERO);
    create(&mut g3, &mut d3, 0, CARD_BEAR);
    kw_counter(&mut g3, &mut d3, 0, K::AddCounters, kw::FLYING);
    create(&mut g3, &mut d3, 1, CARD_LORD);
    #[cfg(debug_assertions)]
    let before = chars::trial_count();
    pull_all(&g3, &mut d3, &p, &mut w);
    #[cfg(debug_assertions)]
    assert_eq!(chars::trial_count(), before, "older counter needs no trial");
    assert!(chars::has(&entry(&d3, 0), kw::FLYING | kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g3, &d3, &p, &mut w));
}

/// CR 613.8a: a keyword counter of a keyword the static's scope does not read
/// runs no trial.
#[test]
fn a_keyword_counter_not_read_by_the_scope_runs_no_trial() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.write().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));
    let (mut g, mut d) = board(&[CARD_LORD, CARD_BEAR], &p, &mut w);
    #[cfg(debug_assertions)]
    let before = chars::trial_count();
    kw_counter(&mut g, &mut d, 1, K::AddCounters, kw::TRAMPLE);
    pull_all(&g, &mut d, &p, &mut w);
    #[cfg(debug_assertions)]
    assert_eq!(chars::trial_count(), before, "unrelated counter needs no trial");
    assert!(chars::has(&entry(&d, 1), kw::TRAMPLE));
    assert!(!chars::has(&entry(&d, 1), kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g, &d, &p, &mut w));
}

/// Blocker 1 (CR 613.7c, 613.8a-c): counters with different timestamps are
/// never one group. S1 ("creatures you control with flying lose all abilities",
/// ts1) depends on Bear A's flying counter (ts2), not on Bear A's trample
/// counter (ts3) and not on a later flying counter on another slot (ts4). So
/// Bear A loses flying to S1 and keeps trample, both on the battlefield and
/// when the ts4 counter sits on a graveyard card (incremental == rebuild).
#[test]
fn counters_with_different_timestamps_do_not_merge_across_an_intervening_counter() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));

    // Battlefield form: P2's Bear B carries the ts4 flying counter.
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    create(&mut g, &mut d, 0, CARD_BEAR); // P1 Bear A
    create(&mut g, &mut d, 1, CARD_FLY_WIPE); // P1 S1 (ts1)
    let p2_bear = Event::zone_move(
        0,
        2,
        pack_dest(zone::battlefield(N), Pos::Bottom),
        Cause::Create,
    )
    .with_b(u32::from(CARD_BEAR) | (1u32 << 24));
    em::<NoJournal>(&mut g, &mut d, p2_bear); // P2 Bear B
    kw_counter(&mut g, &mut d, 0, K::AddCounters, kw::FLYING); // ts2
    kw_counter(&mut g, &mut d, 0, K::AddCounters, kw::TRAMPLE); // ts3
    kw_counter(&mut g, &mut d, 2, K::AddCounters, kw::FLYING); // ts4
    pull_all(&g, &mut d, &p, &mut w);
    assert!(
        !chars::has(&entry(&d, 0), kw::FLYING),
        "S1 wiped Bear A's flying"
    );
    assert!(
        chars::has(&entry(&d, 0), kw::TRAMPLE),
        "CR 613.7c/613.8c: Bear A's ts3 trample counter applies after S1"
    );
    assert!(rebuilt_same(&g, &d, &p, &mut w));

    // Graveyard form: ts4 flying counter sits on a graveyard card; incremental
    // refresh on Bear A must agree with a rebuild from zero.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    create(&mut g2, &mut d2, 0, CARD_BEAR);
    create(&mut g2, &mut d2, 1, CARD_FLY_WIPE);
    let gy_card = Event::zone_move(
        0,
        2,
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Create,
    )
    .with_b(u32::from(CARD_BEAR));
    em::<NoJournal>(&mut g2, &mut d2, gy_card);
    kw_counter(&mut g2, &mut d2, 0, K::AddCounters, kw::FLYING); // ts2
    kw_counter(&mut g2, &mut d2, 0, K::AddCounters, kw::TRAMPLE); // ts3
    kw_counter(&mut g2, &mut d2, 2, K::AddCounters, kw::FLYING); // ts4 (in graveyard)
    pull_all(&g2, &mut d2, &p, &mut w);
    // Touch Bear A so an incremental refresh walks R = battlefield only.
    let bear_ref = g2.obj(0).expect("bear").to_u32();
    let plus = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(bear_ref)
        .with_c(1 | (1 << 8));
    em::<NoJournal>(&mut g2, &mut d2, plus);
    pull_all(&g2, &mut d2, &p, &mut w);
    assert!(!chars::has(&entry(&d2, 0), kw::FLYING));
    assert!(chars::has(&entry(&d2, 0), kw::TRAMPLE));
    assert!(
        rebuilt_same(&g2, &d2, &p, &mut w),
        "graveyard ts4 counter must match incremental against rebuild"
    );
}

/// Blocker 2: a layer-6 keyword-reading static beside an `Op::GrantStatic`
/// Aura and an unrelated keyword counter must not stall with `NotBuilt`; a
/// matching counter beside a layer-6 granted static must also keep playing
/// (never worse than main).
#[test]
fn granted_static_with_keyword_counter_does_not_stall() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));
    let (mut g, mut d) = board(&[CARD_LORD, CARD_BEAR, CARD_GRANT_VIGIL], &p, &mut w);
    let aura = g.obj(2).expect("aura").to_u32();
    let bear = g.obj(1).expect("bear").to_u32();
    em::<NoJournal>(&mut g, &mut d, Event::new(K::Attach, 0).with_a(aura).with_b(bear));
    // Unrelated counter (trample; lord reads flying): must not enter dep_order.
    kw_counter(&mut g, &mut d, 1, K::AddCounters, kw::TRAMPLE);
    pull_all(&g, &mut d, &p, &mut w);
    assert!(chars::has(&entry(&d, 1), kw::TRAMPLE | kw::VIGILANCE));
    assert!(!chars::has(&entry(&d, 1), kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g, &d, &p, &mut w));

    // Matching counter (flying) beside a layer-6 granted static: orders both
    // the flying counter and the granted static cleanly (CR 613.8a).
    kw_counter(&mut g, &mut d, 1, K::AddCounters, kw::FLYING);
    pull_all(&g, &mut d, &p, &mut w);
    assert!(chars::has(
        &entry(&d, 1),
        kw::FLYING | kw::VIGILANCE | kw::INDESTRUCTIBLE
    ));
    assert!(rebuilt_same(&g, &d, &p, &mut w));

    // A granted keyword-reading static itself waits for a newer flying counter.
    let (mut g2, mut d2) = board(&[CARD_BEAR, CARD_BEAR, CARD_GRANT_LORD], &p, &mut w);
    let a2 = g2.obj(2).expect("aura").to_u32();
    let host = g2.obj(0).expect("host").to_u32();
    em::<NoJournal>(&mut g2, &mut d2, Event::new(K::Attach, 0).with_a(a2).with_b(host));
    kw_counter(&mut g2, &mut d2, 1, K::AddCounters, kw::FLYING);
    pull_all(&g2, &mut d2, &p, &mut w);
    assert!(chars::has(&entry(&d2, 1), kw::FLYING | kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g2, &d2, &p, &mut w));
}

/// Board A (CR 122.1b, 613.7c, 613.8a): 70 creatures carrying distinct-stamp
/// flying counters beside `CARD_LORD` (`ABILITY_REACHED == 0`) all receive
/// flying and indestructible, with no counter table cap or fallback; rebuild,
/// touching one creature incrementally, and rolling back that touch all agree.
#[test]
fn many_keyword_counters_beyond_group_limit_do_not_stall() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    create(&mut g, &mut d, 0, CARD_LORD);
    for i in 1..=70u32 {
        create(&mut g, &mut d, i, CARD_BEAR);
        kw_counter(&mut g, &mut d, i as usize, K::AddCounters, kw::FLYING);
    }
    pull_all(&g, &mut d, &p, &mut w);
    assert_eq!(special(&d) & SP_ABILITY_REACHED, 0);
    for si in 1..=70usize {
        assert!(
            chars::has(&entry(&d, si), kw::FLYING | kw::INDESTRUCTIBLE),
            "creature {si} should get flying and indestructible"
        );
    }
    assert!(rebuilt_same(&g, &d, &p, &mut w), "initial build");

    // Touch Bear 1 incrementally (+1/+1 counter), then roll back: both must
    // match a rebuild from zero.
    let bear1 = g.obj(1).expect("bear 1").to_u32();
    let plus = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(bear1)
        .with_c(1 | (1 << 8));
    let mark = open_mark::<Undo, (), St>(&mut g, &()).expect("mark");
    em::<Undo>(&mut g, &mut d, plus);
    pull_all(&g, &mut d, &p, &mut w);
    assert!(chars::has(&entry(&d, 1), kw::FLYING | kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g, &d, &p, &mut w), "incremental after touch");
    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), mark, &mut [], &[]).expect("rollback");
    pull_all(&g, &mut d, &p, &mut w);
    assert!(chars::has(&entry(&d, 1), kw::FLYING | kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g, &d, &p, &mut w), "after undo");

    // Same-timestamp counters across 70 creatures also order by CR 613.8a.
    let ts = g.header.next_ts;
    for i in 1..=70usize {
        let cell = usize::from(g.slots[i].spill);
        g.counter_spill[cell].stamp = ts;
    }
    let mut fresh = Box::new(Dv::ZERO);
    pull_all(&g, &mut fresh, &p, &mut w);
    for si in [1usize, 32, 64, 70] {
        assert!(
            chars::has(&entry(&fresh, si), kw::FLYING | kw::INDESTRUCTIBLE),
            "same-stamp creature {si} should get flying and indestructible"
        );
    }
}

/// Board B (CR 122.1b, 613.7c, 613.8a): `CARD_LORD` + `CARD_FLY_WIPE`
/// (`ABILITY_REACHED == 1`) + 1 battlefield Bear with a flying counter + 64
/// graveyard cards with distinct-stamp flying counters. Incremental touch on
/// the battlefield Bear and rollback of that touch must both agree with a
/// rebuild from zero.
#[test]
fn off_battlefield_keyword_counters_beyond_group_limit_match_rebuild_and_undo() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    create(&mut g, &mut d, 0, CARD_LORD);
    create(&mut g, &mut d, 1, CARD_FLY_WIPE);
    create(&mut g, &mut d, 2, CARD_BEAR);
    kw_counter(&mut g, &mut d, 2, K::AddCounters, kw::FLYING);
    for i in 3..67u32 {
        let gy = Event::zone_move(
            0,
            i,
            pack_dest(zone::graveyard(0), Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(CARD_BEAR));
        em::<NoJournal>(&mut g, &mut d, gy);
        kw_counter(&mut g, &mut d, i as usize, K::AddCounters, kw::FLYING);
    }
    pull_all(&g, &mut d, &p, &mut w);
    assert_ne!(special(&d) & SP_ABILITY_REACHED, 0);
    assert!(
        !chars::has(&entry(&d, 2), kw::FLYING),
        "CARD_FLY_WIPE wipes Bear's flying counter"
    );
    assert!(!chars::has(&entry(&d, 2), kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g, &d, &p, &mut w), "initial build");

    let bear = g.obj(2).expect("bear").to_u32();
    let plus = Event::new(K::AddCounters, 0)
        .with_seat(SEAT_NONE)
        .with_a(bear)
        .with_c(1 | (1 << 8));
    let mark = open_mark::<Undo, (), St>(&mut g, &()).expect("mark");
    em::<Undo>(&mut g, &mut d, plus);
    pull_all(&g, &mut d, &p, &mut w);
    assert!(!chars::has(&entry(&d, 2), kw::FLYING));
    assert!(!chars::has(&entry(&d, 2), kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g, &d, &p, &mut w), "incremental after touch");

    rollback::<Undo, (), St>(&mut g, &mut d, &mut (), mark, &mut [], &[]).expect("rollback");
    pull_all(&g, &mut d, &p, &mut w);
    assert!(!chars::has(&entry(&d, 2), kw::FLYING));
    assert!(!chars::has(&entry(&d, 2), kw::INDESTRUCTIBLE));
    assert!(rebuilt_same(&g, &d, &p, &mut w), "after undo");
}

/// CR 122.1b, 613.7c, 613.8a: a half-open `u64` counter window ending at
/// `u64::from(u32::MAX) + 1` handles a counter stamped at `u32::MAX` without
/// re-applying it after a wipe, and keeps `u32::MAX - 1` separate from a later
/// `u32::MAX` counter.
#[test]
fn keyword_counter_at_u32_max_is_not_resurrected_or_merged_with_previous() {
    gx_alloc::alone!();
    let _g = TRIAL_LOCK.read().unwrap_or_else(|e| e.into_inner());
    let (p, mut w) = (prog(), Box::new(Scratch::ZERO));

    // Board 1: static (ts1) wipes flyers; Bear has a flying counter at u32::MAX.
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    create(&mut g, &mut d, 0, CARD_FLY_WIPE);
    create(&mut g, &mut d, 1, CARD_BEAR);
    kw_counter(&mut g, &mut d, 1, K::AddCounters, kw::FLYING);
    let cell = usize::from(g.slots[1].spill);
    g.counter_spill[cell].stamp = u32::MAX;
    pull_all(&g, &mut d, &p, &mut w);
    assert!(
        !chars::has(&entry(&d, 1), kw::FLYING),
        "u32::MAX flying counter wiped by ts1 static must not be resurrected"
    );
    assert!(rebuilt_same(&g, &d, &p, &mut w));

    // Board 2: flying counter at u32::MAX - 1 beside trample counter at u32::MAX.
    let mut g2 = Box::new(St::EMPTY);
    let mut d2 = Box::new(Dv::ZERO);
    create(&mut g2, &mut d2, 0, CARD_FLY_WIPE);
    create(&mut g2, &mut d2, 1, CARD_BEAR);
    kw_counter(&mut g2, &mut d2, 1, K::AddCounters, kw::FLYING);
    kw_counter(&mut g2, &mut d2, 1, K::AddCounters, kw::TRAMPLE);
    let mut c = usize::from(g2.slots[1].spill);
    let fly_id = counter::KEYWORD_FROM + kw::FLYING.trailing_zeros() as u8;
    while c < g2.counter_spill.len() {
        let id = (g2.counter_spill[c].cell & 0xff) as u8;
        g2.counter_spill[c].stamp = if id == fly_id { u32::MAX - 1 } else { u32::MAX };
        c = usize::from(g2.counter_spill[c].next);
    }
    pull_all(&g2, &mut d2, &p, &mut w);
    assert!(
        !chars::has(&entry(&d2, 1), kw::FLYING),
        "u32::MAX - 1 flying counter is wiped by ts1 static"
    );
    assert!(
        chars::has(&entry(&d2, 1), kw::TRAMPLE),
        "u32::MAX trample counter applies after ts1 static"
    );
    assert!(rebuilt_same(&g2, &d2, &p, &mut w));
}

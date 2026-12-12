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
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::{Journal, NoJournal};
use gx_state::scratch::n4::Scratch;
use gx_state::store::ObjRef;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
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
        match card {
            CARD_LORD => &S_LORD,
            CARD_GIVER => &S_GIVER,
            CARD_TAKER => &S_TAKER,
            CARD_X_LOOP => &S_X,
            CARD_Y_LOOP => &S_Y,
            _ => &[],
        }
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
            _ => return None,
        })
    }

    fn has_part_filters(&self) -> bool {
        true
    }

    fn part_filter(&self, routine: u16, part: u8) -> Option<&pf::Filter> {
        self.asked.update(|n| n + 1);
        match (routine, part) {
            (10 | 13, 0) => Some(&self.flying),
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

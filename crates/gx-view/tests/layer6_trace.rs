//! `chars::layer6_trace` (CR 613.1f, 613.6, 613.8a): the layer-6 steps of the
//! real walk, reported in the order the walk applies them, with `reaches` the
//! member set the walk fixed for that entry, and nothing committed.

gx_alloc::install!();

use gx_compile::layout::types::{CREATURE, ENCHANTMENT};
use gx_state::event::{Event, EventKind as K, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::ChEntry;
use gx_state::store::n4::{Derived as Dv, N, S, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars::{self, L6Step, kw, layer6_trace};
use gx_view::derive::{self, Buffer, ViewId};

const CARD_TRAMPLER: u16 = 1; // 2/2 trample
const CARD_GIVER: u16 = 2; // creatures you control have flying
const CARD_TAKER: u16 = 3; // creatures you control lose flying
const CARD_SELF: u16 = 4; // this permanent gains vigilance
const CARD_X: u16 = 5; // creatures have trample
const CARD_STRIP: u16 = 6; // creatures lose all abilities
const CARD_RELIC: u16 = 7; // noncreature enchantment

const R_GIVER: u16 = 10;
const R_TAKER: u16 = 11;
const R_SELF: u16 = 12;
const R_X: u16 = 13;
const R_STRIP: u16 = 14;

const ALL_YOURS: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::You,
    other: false,
    attached: false,
};
const ALL_CREATURES: Filter = Filter {
    ctl: Rel::Any,
    ..ALL_YOURS
};

const fn st(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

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

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _: u8) -> Face {
        match card {
            CARD_TRAMPLER => Face {
                types: CREATURE,
                power: 2,
                toughness: 2,
                keywords: kw::TRAMPLE,
                ..Face::default()
            },
            CARD_GIVER | CARD_TAKER | CARD_SELF | CARD_X | CARD_STRIP | CARD_RELIC => Face {
                types: ENCHANTMENT,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        const G: [Static; 1] = st(R_GIVER);
        const T: [Static; 1] = st(R_TAKER);
        const F: [Static; 1] = st(R_SELF);
        const X: [Static; 1] = st(R_X);
        const ST: [Static; 1] = st(R_STRIP);
        match card {
            CARD_GIVER => &G,
            CARD_TAKER => &T,
            CARD_SELF => &F,
            CARD_X => &X,
            CARD_STRIP => &ST,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        if i != 0 {
            return None;
        }
        Some(match routine {
            R_GIVER => part(Op::AddKeywords, kw::FLYING, ALL_YOURS),
            R_TAKER => part(Op::RemoveKeywords, kw::FLYING, ALL_YOURS),
            R_SELF => part(Op::AddKeywords, kw::VIGILANCE, Filter::SELF),
            R_X => part(Op::AddKeywords, kw::TRAMPLE, ALL_CREATURES),
            R_STRIP => part(Op::RemoveAll, 0, ALL_CREATURES),
            _ => return None,
        })
    }
}

const TOP: [ViewId; 3] = [ViewId::TrigIndex, ViewId::ReplIndex, ViewId::SbaCand];

fn em(g: &mut St, d: &mut Dv, ev: Event) {
    match emit::<NoJournal, (), St>(g, d, &mut (), &ev, &[]) {
        Ok(_) => {}
        Err(e) => panic!("{ev:?}: {e:?}"),
    }
}

fn board(cards: &[u16]) -> (Box<St>, Box<Dv>, Box<Scratch>) {
    let mut g = Box::new(St::EMPTY);
    let mut d = Box::new(Dv::ZERO);
    let mut w = Box::new(Scratch::ZERO);
    let p = Prog;
    for (i, c) in cards.iter().enumerate() {
        let ev = Event::zone_move(
            0,
            i as u32,
            pack_dest(zone::battlefield(N), Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(*c));
        em(&mut g, &mut d, ev);
    }
    for v in TOP {
        derive::pull(&*g, &mut *d, &p, &mut *w, v).expect("pull");
    }
    (g, d, w)
}

/// The layer-6 entries of `d`, decoded, in `ce` walk order.
fn layer6_entries(d: &Dv) -> Vec<gx_state::store::d06_layers::CeEntry> {
    gx_view::ce::entries(&d.view())
        .filter(|e| e.layer == layer::L6)
        .collect()
}

/// CR 613.1f, 613.7: every layer-6 entry the walk applies is reported once, in
/// walk order, and `reaches` is the member set the walk fixed for it.
#[test]
fn the_trace_visits_each_layer_six_entry_once_in_walk_order() {
    let (g, mut d, mut w) = board(&[CARD_TRAMPLER, CARD_GIVER, CARD_TAKER, CARD_SELF, CARD_X]);
    let p = Prog;
    let mut steps: Vec<L6Step> = Vec::new();
    let mut n = 0;
    layer6_trace(&*g, &mut *d, &p, &mut *w, 0, &mut |s| {
        steps.push(s);
        n += 1;
    })
    .expect("trace");
    let entries = layer6_entries(&d);
    assert_eq!(n, entries.len(), "one visit per applied layer-6 entry");
    assert_eq!(steps.len(), entries.len());

    // Giver (ts 1) grants flying to all your creatures, taker (ts 2) takes it,
    // the self-only grant (ts 3) does not reach slot 0, and X (ts 4) grants
    // trample to every creature: walk order is timestamp order here.
    let want = [
        (Op::AddKeywords, kw::FLYING, true),
        (Op::RemoveKeywords, kw::FLYING, true),
        (Op::AddKeywords, kw::VIGILANCE, false),
        (Op::AddKeywords, kw::TRAMPLE, true),
    ];
    for (i, (op, arg, reaches)) in want.into_iter().enumerate() {
        let s = steps[i];
        assert_eq!((s.op, s.arg, s.reaches), (op, arg, reaches), "step {i}");
    }
    // The third entry is the self-only one: it reached its own source, not 0.
    assert!(!steps[2].reaches, "self-only never reaches slot 0");
}

/// The trace commits nothing: the `chars` region, the dirty bits, the view
/// generations and the `ce` bytes are byte-equal before and after, and the
/// call allocates nothing.
#[test]
fn the_trace_commits_nothing_and_allocates_nothing() {
    let (g, mut d, mut w) = board(&[CARD_TRAMPLER, CARD_GIVER, CARD_TAKER, CARD_X]);
    let p = Prog;
    let before = Snapshot::of(&d);
    let armed = gx_alloc::check::arm();
    let mut steps = 0usize;
    layer6_trace(&*g, &mut *d, &p, &mut *w, 0, &mut |_| steps += 1).expect("trace");
    let allocs = armed.disarm();
    assert!(steps > 0, "the trace reported the layer-6 steps");
    assert_eq!(Snapshot::of(&d), before, "the trace wrote no byte");
    assert_eq!(allocs, 0, "the trace allocated");
}

/// CR 702.37e, 702.168d, 613.1f: `chars::face_up` evaluates layers 1..7 on
/// the permanent's face-up characteristics without committing or allocating.
/// Under "creatures lose all abilities", a face-down creature card still loses
/// all abilities face up, while a face-down noncreature card does not even
/// though it loses all abilities while face down.
#[test]
fn face_up_probe_applies_layer_six_without_committing_or_allocating() {
    let (mut g, mut d, mut w) = board(&[CARD_TRAMPLER, CARD_RELIC, CARD_STRIP]);
    let p = Prog;
    for si in [0usize, 1] {
        let obj = gx_state::store::ObjRef {
            slot: si as u16,
            incarnation: g.slots[si].incarnation,
        };
        em(&mut g, &mut d, Event::new(K::TurnFaceDown, 0).with_a(obj.to_u32()));
    }
    for v in TOP {
        derive::pull(&*g, &mut *d, &p, &mut *w, v).expect("pull");
    }
    // Face down, both permanents are 2/2 creatures and lose all abilities.
    for si in [0usize, 1] {
        let e = chars::get(&d.view(), si).expect("face-down entry");
        assert_ne!(
            e.flags & chars::ch_flag::LOST_ALL,
            0,
            "slot {si} is a creature while face down"
        );
    }
    let before = Snapshot::of(&d);
    let armed = gx_alloc::check::arm();
    let up_creature = chars::face_up(&*g, &mut *d, &p, &mut *w, 0)
        .expect("face_up 0")
        .expect("entry 0");
    let up_noncreature = chars::face_up(&*g, &mut *d, &p, &mut *w, 1)
        .expect("face_up 1")
        .expect("entry 1");
    let allocs = armed.disarm();
    assert_ne!(
        up_creature.flags & chars::ch_flag::LOST_ALL,
        0,
        "face-up creature loses all abilities"
    );
    assert_eq!(
        up_noncreature.flags & chars::ch_flag::LOST_ALL,
        0,
        "face-up noncreature keeps its abilities"
    );
    assert_eq!(chars::types(&up_noncreature), ENCHANTMENT);
    assert_eq!(Snapshot::of(&d), before, "face_up wrote no committed byte");
    assert_eq!(allocs, 0, "face_up allocated");
}

/// The committed regions and the target's entry, compared field for field.
#[derive(PartialEq, Eq, Debug)]
struct Snapshot {
    chars: Vec<u8>,
    dirty: Vec<u8>,
    generations: Vec<u8>,
    ce_entries: Vec<u8>,
    ce_orders: Vec<u8>,
    walk: ChEntry,
}

impl Snapshot {
    fn of(d: &Dv) -> Self {
        Self {
            chars: d.chars.to_vec(),
            dirty: d.dirty.to_vec(),
            generations: d.generations.to_vec(),
            ce_entries: d.ce_entries.to_vec(),
            ce_orders: d.ce_orders.to_vec(),
            walk: chars::get(&d.view(), 0).expect("entry"),
        }
    }
}

/// S is the slot count the snapshot compares; keep it named so a layout change
/// fails here rather than silently shrinking the comparison.
const _: () = assert!(S >= 8);

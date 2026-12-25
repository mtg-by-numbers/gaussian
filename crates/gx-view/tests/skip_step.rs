//! `repl_index` surfaces `player_rule::kind::SKIP_STEP` permanents as
//! `EventKind::StepBegin` drop entries (CR 614.10), drops them when the
//! permanent leaves or loses abilities in layer 6 (CR 613.1f), preserves
//! `numbering_in_order`, allocates zero bytes, and keeps `may_hear` sound.

gx_alloc::install!();

use gx_compile::layout::types::CREATURE;
use gx_prog::player_rule::{PlayerRule, ban, kind, skip};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n2::Scratch;
use gx_state::store::n2 as lay;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::repl_index::{self, class, filter, qual, routine};

const SKIPPER: u16 = 1;
const REMOVER: u16 = 2;
const PLAIN: u16 = 3;

const SKIP_DRAW: [PlayerRule; 1] = [PlayerRule {
    kind: kind::SKIP_STEP,
    n: skip::encode(ban::YOU, 2),
    ..PlayerRule::NONE
}];

const REMOVER_STATIC: [Static; 1] = [Static {
    routine: 2,
    parts: 1,
    zones: 0,
}];

const ALL_CREATURES: Filter = Filter {
    self_only: false,
    types_any: CREATURE,
    ctl: Rel::Any,
    other: false,
    attached: false,
};

struct Prog;

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: CREATURE,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        if card == REMOVER { &REMOVER_STATIC } else { &[] }
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        (routine, part).eq(&(2, 0)).then_some(Part {
            ext: 0,
            layer: layer::L6,
            op: Op::RemoveAll,
            arg: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: ALL_CREATURES,
        })
    }
    fn has_player_rules(&self) -> bool {
        true
    }
    fn player_rules(&self, card: u16, _face: u8) -> &[PlayerRule] {
        if card == SKIPPER { &SKIP_DRAW } else { &[] }
    }
}

fn create(g: &mut lay::Store, d: &mut lay::Derived, slot: u32, card: u16, to: u8) -> u32 {
    let ev = Event::zone_move(0, slot, pack_dest(to, Pos::Bottom), Cause::Create)
        .with_b(u32::from(card));
    emit::<NoJournal, (), lay::Store>(g, d, &mut (), &ev, &[]).expect("create");
    g.obj(slot as u16).expect("created").to_u32()
}

#[test]
fn skip_step_permanent_is_indexed_ordered_and_drops_on_layer6_or_leave() {
    let mut g = Box::new(lay::Store::EMPTY);
    g.set_rng(&gx_state::rng::Xoshiro256::from_seed(7));
    let mut d = Box::new(lay::Derived::ZERO);
    let mut w = Box::new(Scratch::ZERO);

    let bf = zone::battlefield(lay::N);
    let gy = zone::graveyard(0);
    let hand = zone::hand(0);

    create(&mut g, &mut d, 0, PLAIN, bf);
    let skipper_ref = create(&mut g, &mut d, 1, SKIPPER, hand);
    let rem_ref = create(&mut g, &mut d, 2, REMOVER, hand);

    // Before the skipper enters, StepBegin is not in the index.
    let armed = gx_alloc::check::arm();
    {
        let idx = repl_index::pull(&*g, &mut *d, &Prog, &mut *w).expect("pull");
        assert_eq!(idx.kinds() & EventKind::StepBegin.mask(), 0);
    }
    assert!(repl_index::numbering_in_order(&*g, &*d, &Prog));

    // Move the skipper onto the battlefield: may_hear must return None (must refresh).
    let enter = Event::zone_move(0, skipper_ref, pack_dest(bf, Pos::Top), Cause::Resolve);
    emit::<NoJournal, (), lay::Store>(&mut g, &mut d, &mut (), &enter, &[]).expect("enter");
    let skipper_ref = g.obj(1).expect("skipper on bf").to_u32();
    assert!(
        repl_index::may_hear(&*g, &mut *d, &Prog).is_none(),
        "entering SKIP_STEP permanent must invalidate may_hear"
    );

    {
        let idx = repl_index::pull(&*g, &mut *d, &Prog, &mut *w).expect("pull");
        assert_ne!(idx.kinds() & EventKind::StepBegin.mask(), 0);
        let head = idx.by_object(1);
        assert_ne!(head, repl_index::NIL);
        let e = idx.entry(usize::from(head));
        assert_eq!(e.kind, EventKind::StepBegin.entry_byte());
        assert_eq!(e.qualifier, qual::STEP_BASE + 2);
        assert_eq!(e.class(), class::OTHER);
        assert_eq!(e.routine, routine::code(routine::DROP, 0));
        assert_eq!(e.affected_filter, filter::YOU);
    }
    assert!(repl_index::numbering_in_order(&*g, &*d, &Prog));

    // Remover enters -> layer 6 removes all abilities -> StepBegin entry drops.
    let rem_enter = Event::zone_move(0, rem_ref, pack_dest(bf, Pos::Top), Cause::Resolve);
    emit::<NoJournal, (), lay::Store>(&mut g, &mut d, &mut (), &rem_enter, &[])
        .expect("remover enters");
    let rem_ref = g.obj(2).expect("remover on bf").to_u32();
    {
        let idx = repl_index::pull(&*g, &mut *d, &Prog, &mut *w).expect("pull");
        assert_eq!(idx.kinds() & EventKind::StepBegin.mask(), 0);
    }
    assert!(repl_index::numbering_in_order(&*g, &*d, &Prog));

    // Remover leaves -> skipper regains ability -> StepBegin returns.
    let rem_leave = Event::zone_move(0, rem_ref, pack_dest(gy, Pos::Top), Cause::Destroy);
    emit::<NoJournal, (), lay::Store>(&mut g, &mut d, &mut (), &rem_leave, &[])
        .expect("remover leaves");
    {
        let idx = repl_index::pull(&*g, &mut *d, &Prog, &mut *w).expect("pull");
        assert_ne!(idx.kinds() & EventKind::StepBegin.mask(), 0);
    }
    assert!(repl_index::numbering_in_order(&*g, &*d, &Prog));

    // Skipper leaves -> StepBegin drops again.
    let leave = Event::zone_move(0, skipper_ref, pack_dest(gy, Pos::Top), Cause::Destroy);
    emit::<NoJournal, (), lay::Store>(&mut g, &mut d, &mut (), &leave, &[])
        .expect("skipper leaves");
    {
        let idx = repl_index::pull(&*g, &mut *d, &Prog, &mut *w).expect("pull");
        assert_eq!(idx.kinds() & EventKind::StepBegin.mask(), 0);
    }
    assert!(repl_index::numbering_in_order(&*g, &*d, &Prog));
    assert_eq!(armed.disarm(), 0, "skip_step pulls must not allocate");
}

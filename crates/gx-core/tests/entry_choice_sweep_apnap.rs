//! Two post-merge review findings on "as this enters, choose ..." (M1L-4a;
//! docs/hld/07-replacement.md "Entry choices"): the chosen-type and
//! chosen-colour marks are object-lifetime rows the turn sweep must free once
//! their permanent leaves (CR 400.7), and simultaneous entry choices are
//! questions asked in APNAP order even when no `repl_index` entry hears the
//! batch (CR 101.4, 614.12a). Four seats; every engine call runs armed and
//! allocates nothing.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::act::{self, Acted};
use gx_core::chosen::{CHOSEN_TYPE_LINK, MARK_PENDING, chosen_colour, chosen_type, colour};
use gx_core::control::game::{self, Setup};
use gx_core::control::step::none_used;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal;
use gx_core::replace::{MAX_ROWS, Rows, apnap_order};
use gx_prog::chosen::kind;
use gx_prog::enter::Entry;
use gx_prog::subtype_kinds::ty;
use gx_state::event::emit::CREATE_TOKEN;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program};
use gx_view::derive::{PullCx, ViewId};
use gx_view::repl_index::{Bits, EMPTY};

type St = n4::Store;
type Dv = n4::Derived;

/// Every card the deck names: a 2/2 creature.
const CARD: u16 = 301;
/// "Stand-in Type Flag": an artifact whose entry chooses a creature type.
const FLAG: u16 = 320;
/// "Stand-in Colour Flag": an artifact whose entry chooses a colour.
const TINT: u16 = 321;
/// The subtype ids the program numbers: two creature types, then a
/// non-creature one (CR 205.3m).
const GOBLIN: u16 = 1;
const MERFOLK: u16 = 2;
const TRINKET: u16 = 3;
/// One past the highest subtype id (02 "Subtypes in faces and filters").
const SUBTYPES_END: u16 = 4;

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, pt) = match card {
            FLAG | TINT => (gx_compile::layout::types::ARTIFACT, 0),
            _ => (gx_compile::layout::types::CREATURE, 2),
        };
        Face {
            types,
            power: pt,
            toughness: pt,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, _: u16, _: u8) -> &[gx_view::ce::part::Static] {
        &[]
    }
    fn part(&self, _: u16, _: u8) -> Option<Part> {
        None
    }
    fn has_entries(&self) -> bool {
        true
    }
    fn entry(&self, card: u16, _: u8) -> Entry {
        match card {
            FLAG => Entry {
                choose: [kind::TYPE, 0],
                ..Entry::NONE
            },
            TINT => Entry {
                choose: [kind::COLOUR, 0],
                ..Entry::NONE
            },
            _ => Entry::NONE,
        }
    }
    fn subtype_types(&self, id: u16) -> u16 {
        match id {
            GOBLIN | MERFOLK => ty::CREATURE | ty::KINDRED,
            TRINKET => ty::ARTIFACT,
            _ => 0,
        }
    }
    fn subtype_id_end(&self) -> u16 {
        SUBTYPES_END
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| Book);

/// The full log: every emitted row, in order.
struct Log(Box<[Event; 8192]>, usize);

impl FullLog for Log {
    fn append(&mut self, ev: &Event) {
        if let Some(e) = self.0.get_mut(self.1) {
            *e = *ev;
        }
        self.1 += 1;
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

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: Log,
    next: u16,
}

const DECK: [u16; 12] = [CARD; 12];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

/// A live link row: its owner `ObjRef`, its link id and its value.
type LiveRow = (u32, u16, u16);

impl W {
    /// A four-seat game, dealt and ready to enter its first turn: nothing is
    /// posed yet, so a proposed batch's own decision is the first one.
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log(Box::new([Event::ZERO; 8192]), 0),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            let s = Setup {
                decks: &decks,
                life: 40,
                format: 0,
            };
            game::start(cx, &s).unwrap()
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, Full, dyn FullLog, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        step::<Full, dyn FullLog, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env).unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<Full, dyn FullLog, St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut env,
            d.tag,
            i,
        );
        assert_eq!(armed.disarm(), 0, "apply allocated");
        o.unwrap()
    }

    /// Puts card `card` owned by `owner` into `to` and returns the object.
    fn card(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &*BOOK, &mut *self.x);
        let mut cx = Ctx::<Full, dyn FullLog, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        let ev = Event::zone_move(
            0,
            u32::from(slot),
            pack_dest(to, Pos::Bottom),
            Cause::Create,
        )
        .with_b(u32::from(card) | u32::from(owner) << 24);
        cx.emit(&ev).unwrap()
    }

    /// Proposes `evs` as one batch through `act`, as a spell's resolution or
    /// an effect does (D4): the entry stage suspends the batch when a face's
    /// entry poses a choice.
    fn act_batch(&mut self, evs: &[Event]) -> Acted {
        let mut pcx = PullCx::new(&*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            evs,
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "act allocated");
        r
    }

    /// The live object of `o`'s slot (its `ObjRef` after a move, CR 400.7).
    fn now(&self, o: ObjRef) -> ObjRef {
        ObjRef {
            slot: o.slot,
            incarnation: self.g.slots[usize::from(o.slot)].incarnation,
        }
    }

    /// The index of the first action of `d`'s legal list that `want` accepts.
    fn index_where(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Option<u16> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| legal::nth(cx, f, kind, i).is_some_and(&want))
                .map(|i| i as u16)
        })
    }

    /// The live rows of the `links` pool.
    fn live_links(&mut self) -> Vec<LiveRow> {
        let r = self.g.regions();
        (0..r.links.len())
            .filter_map(|i| {
                let free = r
                    .links_free
                    .get(i / 32)
                    .is_some_and(|w| w & (1 << (i % 32)) != 0);
                let rec = r.links.get(i)?;
                (!free).then_some((rec.owner, rec.link, rec.value))
            })
            .collect()
    }

    /// Whether the `links` pool holds no live row.
    fn links_empty(&mut self) -> bool {
        let r = self.g.regions();
        none_used(r.links_free, r.links.len())
    }

    /// Answers `d` with the first action `want` accepts.
    fn answer(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Outcome {
        let i = self.index_where(d, want).expect("the action is offered");
        self.apply(d, i)
    }

    /// Applies PASS decisions (and the opening hands' KEEP, CR 103.5) from
    /// `o` until the turn number moves past the one it starts at: the sweep
    /// runs inside the next turn's `TurnBegin`.
    fn pass_to_next_turn(&mut self, mut o: Outcome) -> Outcome {
        use gx_core::legal::{class, code};
        let t0 = self.g.turn_plan.turn_no;
        for _ in 0..800 {
            if self.g.turn_plan.turn_no > t0 {
                return o;
            }
            let d = decision(o);
            o = match d.kind {
                DecisionKind::Priority => self.answer(&d, |c| c == code(class::PASS, 0)),
                DecisionKind::Mulligan => self.answer(&d, |c| c == code(class::KEEP, 0)),
                other => panic!("{other:?} while passing"),
            };
        }
        panic!("the turn never advanced");
    }
}

/// Enters `cards` (each a card and its owner) onto the battlefield in one
/// batch and answers every entry choice: GOBLIN for a type, BLUE for a
/// colour. Returns the entering objects and the first decision posed after
/// the batch ran.
fn enter(w: &mut W, cards: &[(u16, u8)]) -> (Vec<ObjRef>, Outcome) {
    use gx_core::legal::{class, code};
    let objs: Vec<ObjRef> = cards
        .iter()
        .map(|&(card, owner)| w.card(card, owner, zone::library(usize::from(owner))))
        .collect();
    let bf = zone::battlefield(w.g.regions().n);
    let evs: Vec<Event> = objs
        .iter()
        .map(|&o| Event::zone_move(0, o.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect))
        .collect();
    assert!(
        matches!(w.act_batch(&evs), Acted::Suspended { .. }),
        "the entry stage waits"
    );
    let mut o = w.step();
    for _ in 0..cards.len() {
        let d = decision(o);
        assert_eq!(d.kind, DecisionKind::Choose, "an entry choice");
        o = if d.count == 2 {
            w.answer(&d, |c| c == code(class::CHOOSE, u32::from(GOBLIN)))
        } else {
            assert_eq!(d.count, 5, "W U B R G");
            w.answer(&d, |c| c == code(class::CHOOSE, u32::from(colour::BLUE)))
        };
    }
    (objs.iter().map(|&o| w.now(o)).collect(), o)
}

/// CR 400.7: the chosen-type and chosen-colour marks are the entering
/// permanent's, so the turn sweep frees them once that permanent is gone; a
/// live permanent keeps its mark and its choice across the same sweep.
#[test]
fn departed_chosen_type_and_colour_links_are_swept_on_turn_advance() {
    // A pair of entry-choice permanents leaves the battlefield: neither mark
    // row it wrote is live after the next turn's sweep.
    let mut w = W::new(7);
    let (gone, o) = enter(&mut w, &[(FLAG, 0), (TINT, 0)]);
    assert_eq!(w.live_links().len(), 2, "one mark row per choice");
    assert_eq!(chosen_type(&mut *w.g, gone[0].slot as usize), Some(GOBLIN));
    assert_eq!(
        chosen_colour(&mut *w.g, gone[1].slot as usize),
        Some(colour::BLUE)
    );
    let gy = zone::graveyard(w.g.regions().n);
    let away: Vec<Event> = gone
        .iter()
        .map(|&o| Event::zone_move(0, o.to_u32(), pack_dest(gy, Pos::Top), Cause::Effect))
        .collect();
    assert!(matches!(w.act_batch(&away), Acted::Done { .. }));
    assert_eq!(w.live_links().len(), 2, "the marks stay until the sweep");
    let _ = w.pass_to_next_turn(o);
    assert!(
        w.links_empty(),
        "the departed marks are freed by the sweep (CR 400.7): {:?}",
        w.live_links()
    );

    // A third permanent that stays keeps its choice: only departed owners are
    // swept.
    let mut w = W::new(7);
    let (objs, o) = enter(&mut w, &[(FLAG, 0), (TINT, 0), (FLAG, 0)]);
    let keeper = objs[2];
    let away: Vec<Event> = objs[..2]
        .iter()
        .map(|&o| Event::zone_move(0, o.to_u32(), pack_dest(gy, Pos::Top), Cause::Effect))
        .collect();
    assert!(matches!(w.act_batch(&away), Acted::Done { .. }));
    let _ = w.pass_to_next_turn(o);
    assert_eq!(
        chosen_type(&mut *w.g, keeper.slot as usize),
        Some(GOBLIN),
        "a live permanent keeps its chosen type"
    );
    let live = w.live_links();
    assert_eq!(live.len(), 1, "only the keeper's mark is live: {live:?}");
    assert_eq!(live[0], (keeper.to_u32(), CHOSEN_TYPE_LINK, GOBLIN));
}

/// CR 101.4, 614.12a: the simultaneous entry choices of one batch are asked
/// in APNAP order — the active player's first — even when no `repl_index`
/// entry hears the batch, so the order does not depend on a listener.
#[test]
fn simultaneous_entry_choices_ask_in_apnap_order_without_repl_index_listener() {
    use gx_core::legal::{class, code};
    let mut w = W::new(11);
    // Seat 1's turn; seat 0's permanent has the lower slot, so without APNAP
    // ordering it would be asked first.
    w.g.turn_plan.active = 1;
    let low = w.card(FLAG, 0, zone::library(0));
    let high = w.card(FLAG, 1, zone::library(1));
    assert!(low.slot < high.slot, "seat 0's card is the lower slot");
    let bf = zone::battlefield(w.g.regions().n);
    let evs = [
        Event::zone_move(0, low.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect),
        Event::zone_move(0, high.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect),
    ];
    assert!(matches!(w.act_batch(&evs), Acted::Suspended { .. }));

    let first = decision(w.step());
    assert_eq!(first.kind, DecisionKind::Choose);
    assert_eq!(first.count, 2, "a creature-type choice");
    assert_eq!(
        (first.seat, first.answerer),
        (1, 1),
        "the active player chooses first (CR 101.4)"
    );
    let second = w.answer(&first, |c| c == code(class::CHOOSE, u32::from(GOBLIN)));
    let second = decision(second);
    assert_eq!(second.kind, DecisionKind::Choose);
    assert_eq!(
        (second.seat, second.answerer),
        (0, 0),
        "then each other seat in turn order"
    );
    let _ = w.answer(&second, |c| c == code(class::CHOOSE, u32::from(MERFOLK)));
    let bf = zone::battlefield(w.g.regions().n);
    assert_eq!(w.g.slots[usize::from(high.slot)].zone, bf);
    assert_eq!(chosen_type(&mut *w.g, usize::from(high.slot)), Some(GOBLIN));
    assert_eq!(chosen_type(&mut *w.g, usize::from(low.slot)), Some(MERFOLK));
}

/// #1458 item 24 (CR 101.4, 614.12, 616.1): a follower (`AddCounters` or
/// `Attach`) of a `CreateToken` in a mixed APNAP batch must bind to its
/// creator's rank rather than the immediately preceding row's `last` rank, so
/// it never rotates ahead of the `ZoneMove(Create)` and fails commit with
/// `EmitError::Stale`.
#[test]
fn apnap_order_keeps_made_token_follower_after_its_creator_in_mixed_batch() {
    for use_attach in [false, true] {
        let mut w = W::new(13);
        w.g.turn_plan.active = 0;
        let bf = zone::battlefield(4);
        let equip = w.card(CARD, 0, bf);
        let p0 = w.card(FLAG, 0, zone::library(0));
        let p0_made = ObjRef {
            slot: p0.slot,
            incarnation: zone::next_incarnation(p0.incarnation),
        }
        .to_u32();
        let tok_slot = w.next;
        w.next += 1;
        let tok_made = ObjRef {
            slot: tok_slot,
            incarnation: zone::next_incarnation(w.g.slots[usize::from(tok_slot)].incarnation),
        }
        .to_u32();

        let create_tok = Event::zone_move(
            1,
            u32::from(tok_slot) | u32::from(CARD) << 16,
            pack_dest(bf, Pos::Top),
            Cause::Create,
        )
        .with_b(u32::from(CARD) | 1u32 << 24)
        .with_flags(CREATE_TOKEN);
        let enter_p0 = Event::zone_move(1, p0.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
        let mark_p0 = Event::new(K::LinkSet, 1)
            .with_a(p0_made)
            .with_b(u32::from(CHOSEN_TYPE_LINK) | u32::from(MARK_PENDING) << 16);
        let follower = if use_attach {
            Event::new(K::Attach, 1)
                .with_a(equip.to_u32())
                .with_b(tok_made)
        } else {
            Event::new(K::AddCounters, 1)
                .with_a(tok_made)
                .with_c(1 | (1 << 8))
        };

        let mut evs = [Event::ZERO; MAX_ROWS];
        let mut app: [Bits; MAX_ROWS] = [EMPTY; MAX_ROWS];
        let mut rows = Rows::over(gx_view::derive::ReplBuf {
            ev: &mut evs,
            applied: &mut app,
        });
        for ev in [create_tok, enter_p0, mark_p0, follower] {
            rows.push(ev).unwrap();
        }

        {
            let mut pcx = PullCx::new(&*BOOK, &mut *w.x);
            pcx.pull(&*w.g, &mut *w.d, ViewId::Chars).unwrap();
            apnap_order(&mut *w.g, &mut *w.d, &mut pcx, &mut rows).unwrap();
        }

        let ordered = rows.rows();
        let pos_create = ordered
            .iter()
            .position(|e| e.event_kind() == Some(K::ZoneMove) && e.cause == Cause::Create as u8)
            .expect("create token row present");
        let pos_follower = ordered
            .iter()
            .position(|e| {
                if use_attach {
                    e.event_kind() == Some(K::Attach)
                } else {
                    e.event_kind() == Some(K::AddCounters)
                }
            })
            .expect("follower row present");
        assert!(
            pos_follower > pos_create,
            "use_attach={use_attach}: follower (at {pos_follower}) must remain after CreateToken (at {pos_create})"
        );

        for ev in ordered {
            let mut ev = *ev;
            if ev.event_kind() == Some(K::LinkSet) {
                ev.b = u32::from(CHOSEN_TYPE_LINK) | u32::from(GOBLIN) << 16;
            }
            gx_state::event::emit::<Full, _, _>(&mut *w.g, &mut *w.d, &mut w.log, &ev, &[])
                .expect("ordered batch commits without EmitError::Stale");
        }
    }
}

/// #1458 item 24 (CR 101.4, 616.1): an `AddCounters` row on an existing
/// permanent controlled by Seat 0 (`SEAT_NONE`) does not reference an
/// uncommitted made object, so `apnap_order` must rank it by its own decider
/// (Seat 0 -> rank 0) rather than inheriting the preceding Seat 1 row's rank.
#[test]
fn apnap_order_ranks_existing_object_add_counters_by_own_decider() {
    let mut w = W::new(17);
    w.g.turn_plan.active = 0;
    let bf = zone::battlefield(4);
    let existing0 = w.card(CARD, 0, bf);
    let c1 = w.card(CARD, 1, zone::library(1));
    let p0 = w.card(FLAG, 0, zone::library(0));
    let p0_made = ObjRef {
        slot: p0.slot,
        incarnation: zone::next_incarnation(p0.incarnation),
    }
    .to_u32();

    let enter_c1 = Event::zone_move(1, c1.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
    let counters_existing0 = Event::new(K::AddCounters, 1)
        .with_a(existing0.to_u32())
        .with_c(1 | (1 << 8));
    let enter_p0 = Event::zone_move(1, p0.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
    let mark_p0 = Event::new(K::LinkSet, 1)
        .with_a(p0_made)
        .with_b(u32::from(CHOSEN_TYPE_LINK) | u32::from(MARK_PENDING) << 16);

    let mut evs = [Event::ZERO; MAX_ROWS];
    let mut app: [Bits; MAX_ROWS] = [EMPTY; MAX_ROWS];
    let mut rows = Rows::over(gx_view::derive::ReplBuf {
        ev: &mut evs,
        applied: &mut app,
    });
    for ev in [enter_c1, counters_existing0, enter_p0, mark_p0] {
        rows.push(ev).unwrap();
    }

    {
        let mut pcx = PullCx::new(&*BOOK, &mut *w.x);
        pcx.pull(&*w.g, &mut *w.d, ViewId::Chars).unwrap();
        apnap_order(&mut *w.g, &mut *w.d, &mut pcx, &mut rows).unwrap();
    }

    let ordered = rows.rows();
    let pos_c1 = ordered
        .iter()
        .position(|e| e.event_kind() == Some(K::ZoneMove) && e.a == c1.to_u32())
        .expect("Seat 1 move present");
    let pos_counters = ordered
        .iter()
        .position(|e| e.event_kind() == Some(K::AddCounters) && e.a == existing0.to_u32())
        .expect("existing Seat 0 AddCounters present");
    assert!(
        pos_counters < pos_c1,
        "existing Seat 0 permanent AddCounters (at {pos_counters}) must get rank 0 and sort ahead of Seat 1 move (at {pos_c1})"
    );
}

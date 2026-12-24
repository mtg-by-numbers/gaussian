//! `gx-core::act` and the `Replace` frame: the four-phase batch, CR 616.1
//! ordering by the affected player, self-replacement first, one application
//! per event, prevention, "can't", skips, "instead" children, the observe
//! hook, and an undo mark over a replacement choice rolling back byte-equal
//! (docs/hld/07-replacement.md "Flow", "Algorithms"; docs/hld/03-events-journal.md
//! "Event batches"; D2, D4, D6, D7). Every engine call runs armed and
//! asserts zero allocations.

gx_alloc::install!();

use gx_core::act::{self, Acted, Proposal, observe::Recorder};
use gx_core::control::replace as rframe;
use gx_core::control::{Ask, Ctx, DecisionKind, Flow, FrameKind, frame_size};
use gx_core::control::{Env, StoreRng};
use gx_core::replace::{OwnRepl, result};
use gx_state::event::{EmitDerived, Event, EventKind as K, emit, facet, open_mark, rollback};
use gx_state::journal::{Journal, NoJournal, Undo};
use gx_state::store::d07_replacement::Shield;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{NoProgram, PullCx};
use gx_view::repl_index::{self, routine, stub};

type St = n4::Store;
type Dv = n4::Derived;

struct Game {
    g: Box<St>,
    d: Box<Dv>,
    /// The derive walk's `Scratch` (D2).
    x: Box<gx_state::scratch::n4::Scratch>,
    next: u16,
}

impl Game {
    /// Two seats at 20 life, a base frame under the `Replace` frame (a
    /// reserved kind with no handler).
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.header.seat_fields[0] = 2;
        for s in 0..2 {
            g.seats[s].life = 20;
        }
        let mut t = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            next: 0,
        };
        let mut log = ();
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &NoProgram, &mut *t.x);
        let mut cx =
            Ctx::<NoJournal, (), St, StoreRng>::new(&mut t.g, &mut t.d, &mut log, &mut env);
        cx.push(FrameKind::Melee, 0, &[]).unwrap();
        t
    }

    /// Card `card` owned and controlled by `owner`, created in zone `to`.
    fn card(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, slot as u32, pack_dest(to, Pos::Bottom), Cause::Create)
            .with_b(card as u32 | (owner as u32) << 24);
        let r = emit::<NoJournal, (), St>(&mut self.g, &mut self.d, &mut (), &ev, &[]).unwrap();
        self.g.slots[r.slot as usize].set_controller(owner);
        r
    }

    fn bf(&mut self, card: u16, owner: u8) -> ObjRef {
        self.card(card, owner, zone::battlefield(4))
    }

    fn library(&mut self, owner: u8, n: usize) {
        for _ in 0..n {
            self.card(7, owner, zone::library(owner as usize));
        }
    }

    fn in_zone(&self, z: u8) -> usize {
        self.g.slots.iter().filter(|s| s.zone == z).count()
    }

    fn act<J: Journal>(&mut self, rows: &[Event], own: &[OwnRepl]) -> Acted {
        let armed = gx_alloc::check::arm();
        let r = act::act::<J, (), St>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut PullCx::new(&NoProgram, &mut *self.x),
            rows,
            own,
            &[],
        );
        assert_eq!(armed.disarm(), 0, "act allocated");
        r.unwrap()
    }

    /// [`Self::act`] with a per-game observer for phases 2 and 4.
    fn act_seen(&mut self, rows: &[Event], seen: &mut Recorder) -> Acted {
        let armed = gx_alloc::check::arm();
        let p = Proposal {
            events: rows,
            own: &[],
            payload: &[],
        };
        let r = act::act_observed::<NoJournal, (), St, _>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut PullCx::new(&NoProgram, &mut *self.x),
            p,
            seen,
        );
        assert_eq!(armed.disarm(), 0, "act allocated");
        r.unwrap()
    }

    /// A used shield row protecting `recipient`, with its `SHIELDS`
    /// generation bumped as its creating event would (F18).
    fn shield(&mut self, row: usize, recipient: u32, remaining: u16) {
        self.g.shields[row] = Shield {
            recipient,
            remaining,
            ..Shield::ZERO
        };
        self.g.shields_free[row / 32] &= !(1 << (row % 32));
        EmitDerived::regions(&mut *self.d).bump(facet::SHIELDS);
    }

    /// The open `Replace` frame's candidate entries, ascending, and the
    /// seat it asks (07 "Replace frame step").
    fn open(&mut self) -> ([usize; 8], usize, u8) {
        let mut log = ();
        let (f, flow) = {
            let mut src = StoreRng;
            let mut env = Env::new(&mut src, &NoProgram, &mut *self.x);
            let mut cx = Ctx::<NoJournal, (), St, StoreRng>::new(
                &mut self.g,
                &mut self.d,
                &mut log,
                &mut env,
            );
            let f = cx.top().unwrap();
            (f, rframe::run(&mut cx, f).unwrap())
        };
        assert_eq!(f.kind, FrameKind::Replace);
        let Flow::Decide(Ask {
            seat,
            answerer,
            kind,
        }) = flow
        else {
            panic!("the frame poses no choice");
        };
        assert_eq!((answerer, kind), (seat, DecisionKind::Choose));
        let mut m = rframe::choices(&mut *self.g, f);
        let (mut out, mut n) = ([0usize; 8], 0);
        while let Some(i) = repl_index::first(&m) {
            repl_index::remove(&mut m, i);
            out[n] = i;
            n += 1;
        }
        (out, n, seat)
    }

    /// Answers the open choice with its `nth` candidate.
    fn choose<J: Journal>(&mut self, nth: usize) -> Acted {
        let (c, n, _) = self.open();
        assert!(nth < n);
        let armed = gx_alloc::check::arm();
        let r = rframe::answer::<J, (), St, StoreRng>(
            &mut self.g,
            &mut self.d,
            &mut (),
            &mut Env::new(&mut StoreRng, &NoProgram, &mut *self.x),
            c[nth] as u16,
        );
        assert_eq!(armed.disarm(), 0, "answer allocated");
        r.unwrap()
    }

    fn clone(&self) -> Self {
        Self {
            g: Box::new(*self.g),
            d: Box::new(*self.d),
            // `Scratch` does not survive a decision (D2): a fork starts its own.
            x: Box::new(gx_state::scratch::n4::Scratch::ZERO),
            next: self.next,
        }
    }
}

fn counters(g: &St, r: ObjRef) -> u32 {
    let c = g.slots[r.slot as usize].counters_0;
    c >> 8
}

/// Two "if you would draw" replacements on one draw: the drawing player
/// orders them (CR 616.1, 616.1e). Draw-two first: each of the two draws is
/// then replaced by the life gain, once each (CR 614.5): 2 life. Life first:
/// the draw-two no longer applies to a life gain: 1 life. The batch waits in
/// the `Replace` frame, so a fork at the choice finishes it too (D2, D7).
#[test]
fn two_draw_replacements_the_player_orders_them() {
    let mut t = Game::new();
    t.library(0, 5);
    t.bf(stub::DRAW_TWO, 0);
    t.bf(stub::DRAW_TO_LIFE, 0);
    let a = t.act::<NoJournal>(&[Event::draw(0, 0, 0)], &[]);
    let Acted::Suspended { frame, .. } = a else {
        panic!("expected a choice, got {a:?}");
    };
    let top = Ctx::<NoJournal, (), St, StoreRng>::new(
        &mut t.g,
        &mut t.d,
        &mut (),
        &mut Env::new(&mut StoreRng, &NoProgram, &mut *t.x),
    )
    .top()
    .unwrap();
    assert_eq!((top.kind, top.at), (FrameKind::Replace, frame));
    assert_eq!(top.size as usize, frame_size(FrameKind::Replace, n4::S, 1));
    let (_, n, seat) = t.open();
    assert_eq!((n, seat), (2, 0));
    let mut fork = t.clone();
    // Candidate 0 is the lower entry id: the draw-two, on the earlier slot.
    let o = t.choose::<NoJournal>(0);
    assert!(matches!(o, Acted::Done { emitted: 2, .. }), "{o:?}");
    assert_eq!(t.g.seats[0].life, 22);
    assert_eq!(t.in_zone(zone::hand(0)), 0);
    let o = fork.choose::<NoJournal>(1);
    assert!(matches!(o, Acted::Done { emitted: 1, .. }), "{o:?}");
    assert_eq!(fork.g.seats[0].life, 21);
    assert_eq!(fork.in_zone(zone::library(0)), 5);
}

/// Two draw-two effects: draw 1 becomes 4, not an endless loop (CR 614.5,
/// 616.1f); "instead" children inherit the applied set. The two are one
/// ability twice over, so their order is not asked.
#[test]
fn each_replacement_applies_once_per_event() {
    let mut t = Game::new();
    t.library(0, 6);
    t.bf(stub::DRAW_TWO, 0);
    t.bf(stub::DRAW_TWO, 0);
    assert!(matches!(
        t.act::<NoJournal>(&[Event::draw(0, 0, 0)], &[]),
        Acted::Done { .. }
    ));
    assert_eq!(t.in_zone(zone::hand(0)), 4);
}

/// An order is asked for unless the candidates are one ability several times
/// over (CR 616.1; 07 "Replace frame step"): one card, one controller, mandatory,
/// with no state of its own. Each case breaks one of those. Equal shields for one source's
/// damage are no choice either: one of them is used up, and which does not matter (CR 615.7).
#[test]
fn only_one_ability_several_times_over_is_not_ordered() {
    let asks = |sources: &[(u16, u8)], shields: &[u16], ev: fn(ObjRef) -> Event| {
        let mut t = Game::new();
        t.library(0, 6);
        for &(card, seat) in sources {
            t.bf(card, seat);
        }
        let c = t.bf(7, 0);
        for (i, &n) in shields.iter().enumerate() {
            t.shield(i, c.to_u32(), n);
        }
        matches!(t.act::<NoJournal>(&[ev(c)], &[]), Acted::Suspended { .. })
    };
    let die = |c: ObjRef| {
        let to = pack_dest(zone::graveyard(0), Pos::Top);
        Event::zone_move(0, c.to_u32(), to, Cause::Destroy)
    };
    let draw = |_: ObjRef| Event::draw(0, 0, 0);
    let damage = |c: ObjRef| gx_core::exec::damage(0, c.to_u32(), 3, false);
    let exile = stub::DIE_TO_EXILE;
    assert!(!asks(&[(exile, 0), (exile, 0)], &[], die), "the same twice");
    assert!(asks(&[(exile, 0), (exile, 1)], &[], die), "two controllers");
    let other = stub::DIE_TO_EXILE_TOO;
    assert!(asks(&[(exile, 0), (other, 0)], &[], die), "two cards");
    assert!(
        asks(&[(exile, 0), (exile, 0), (other, 0)], &[], die),
        "a third effect in the choice"
    );
    let may = stub::MAY_DRAW_TWO;
    assert!(asks(&[(may, 0), (may, 0)], &[], draw), "optional");
    assert!(!asks(&[], &[2, 2], damage), "two equal shields");
    assert!(asks(&[], &[1, 2], damage), "two shields that differ");
}

/// Two counter doublers: one counter becomes four (CR 614.5, 616.1f).
#[test]
fn two_counter_doublers_make_four() {
    let mut t = Game::new();
    t.bf(stub::DOUBLE_COUNTERS, 0);
    t.bf(stub::DOUBLE_COUNTERS, 0);
    let c = t.bf(7, 0);
    let add = Event::new(K::AddCounters, 0)
        .with_a(c.to_u32())
        .with_c(1 | 1 << 8);
    assert!(matches!(
        t.act::<NoJournal>(&[add], &[]),
        Acted::Done { .. }
    ));
    assert_eq!(counters(&t.g, c), 4);
}

/// A self-replacement of the proposing effect applies before any indexed
/// replacement (CR 614.15, 616.1a): the draw becomes 3 life, so draw-two
/// never sees a draw.
#[test]
fn self_replacement_goes_first() {
    let mut t = Game::new();
    t.library(0, 3);
    t.bf(stub::DRAW_TWO, 0);
    let own = [OwnRepl {
        kind: K::Draw,
        routine: routine::code(routine::GAIN_INSTEAD, 3),
    }];
    let a = t.act::<NoJournal>(&[Event::draw(0, 0, 0)], &own);
    assert!(
        matches!(
            a,
            Acted::Done {
                emitted: 1,
                result: result::INSTEAD,
                ..
            }
        ),
        "{a:?}"
    );
    assert_eq!(t.g.seats[0].life, 23);
    assert_eq!(t.in_zone(zone::hand(0)), 0);
}

/// Prevention (CR 615.1): a creature's own "prevent all damage to it", and a
/// store shield row for another (CR 615.7, D1); a third takes the damage.
/// The shield's use is a `ShieldUse` row of the batch; an "all" shield
/// keeps its amount. Prevention acts on the damage (`DamageDealt`, 07
/// "Damage"), so the third's row and its marked damage are emitted.
#[test]
fn damage_is_prevented() {
    let mut t = Game::new();
    let p = t.bf(stub::PREVENT_SELF, 0);
    let s = t.bf(7, 1);
    let open = t.bf(7, 1);
    t.shield(0, s.to_u32(), 0xFFFF);
    let dmg = |o: ObjRef| gx_core::exec::damage(0, o.to_u32(), 3, false);
    let a = t.act::<NoJournal>(&[dmg(p), dmg(s), dmg(open)], &[]);
    assert!(
        matches!(
            a,
            Acted::Done {
                emitted: 3,
                result: result::PREVENTED,
                ..
            }
        ),
        "{a:?}"
    );
    assert_eq!(t.g.shields[0].remaining, 0xFFFF);
    assert_eq!(t.g.slots[p.slot as usize].damage, 0);
    assert_eq!(t.g.slots[s.slot as usize].damage, 0);
    assert_eq!(t.g.slots[open.slot as usize].damage, 3);
}

/// "Can't" wins over every replacement (CR 614.17c): an opponent's "can't
/// gain life" drops the gain before the plus-one replacement is offered.
#[test]
fn cant_wins_over_a_replacement() {
    let mut t = Game::new();
    t.bf(stub::OPPONENTS_CANT_GAIN, 1);
    t.bf(stub::GAIN_PLUS_ONE, 0);
    let a = t.act::<NoJournal>(&[Event::gain_life(0, 0, 2, 0)], &[]);
    assert!(
        matches!(
            a,
            Acted::Done {
                emitted: 0,
                result: result::SKIPPED,
                ..
            }
        ),
        "{a:?}"
    );
    assert_eq!(t.g.seats[0].life, 20);
    // Seat 1's gain: its own "can't" names only opponents, and the plus-one
    // only seat 0, so nothing applies.
    let a = t.act::<NoJournal>(&[Event::gain_life(0, 1, 2, 0)], &[]);
    assert!(
        matches!(
            a,
            Acted::Done {
                emitted: 1,
                result: 0,
                ..
            }
        ),
        "{a:?}"
    );
    assert_eq!(t.g.seats[1].life, 22);
}

/// A "would die" replacement sends the creature to exile instead (CR 614.1a,
/// 614.6); the move is observed in phase 2 with an LKI copy (D4, D17) and
/// again in phase 4, in one batch.
#[test]
fn a_dying_creature_is_exiled_instead() {
    let mut t = Game::new();
    t.bf(stub::DIE_TO_EXILE, 1);
    let c = t.bf(7, 0);
    let mut seen = Recorder::EMPTY;
    let die = Event::zone_move(
        0,
        c.to_u32(),
        pack_dest(zone::graveyard(0), Pos::Top),
        Cause::Destroy,
    );
    let a = t.act_seen(&[die], &mut seen);
    let Acted::Done { batch, result, .. } = a else {
        panic!("{a:?}");
    };
    assert_eq!(result, result::MODIFIED);
    assert_eq!(t.in_zone(zone::graveyard(0)), 0);
    assert_eq!(t.in_zone(zone::exile(4)), 1);
    assert_eq!((seen.look_back, seen.lki, seen.after_write), (1, 1, 1));
    let (p2, p4) = (seen.get(0).unwrap(), seen.get(1).unwrap());
    assert_eq!((p2.phase, p2.kind, p2.batch), (2, K::ZoneMove as u8, batch));
    assert_eq!((p4.phase, p4.kind, p4.batch), (4, K::ZoneMove as u8, batch));
}

/// A modifying replacement: "gain that much plus 1" (CR 614.1a).
#[test]
fn a_gain_is_modified() {
    let mut t = Game::new();
    t.bf(stub::GAIN_PLUS_ONE, 0);
    let a = t.act::<NoJournal>(&[Event::gain_life(0, 0, 2, 0)], &[]);
    assert!(
        matches!(
            a,
            Acted::Done {
                emitted: 1,
                result: result::MODIFIED,
                ..
            }
        ),
        "{a:?}"
    );
    assert_eq!(t.g.seats[0].life, 23);
}

/// A skip drops the event, so nothing of that step happens (CR 614.10,
/// 614.10a); the dropped row is never emitted.
#[test]
fn a_skip_drops_the_step() {
    let mut t = Game::new();
    t.bf(stub::SKIP_STEP, 0);
    let begin = Event::new(K::StepBegin, 0).with_seat(0);
    let a = t.act::<NoJournal>(&[begin], &[]);
    assert!(
        matches!(
            a,
            Acted::Done {
                emitted: 0,
                result: result::SKIPPED,
                ..
            }
        ),
        "{a:?}"
    );
}

/// An event nothing replaces is emitted as proposed, with the batch id in
/// every row (03 "Event batches"), seen by phases 2 and 4 (F18).
#[test]
fn an_unreplaced_batch_is_emitted_with_one_id() {
    let mut t = Game::new();
    let mut seen = Recorder::EMPTY;
    let a = t.act_seen(
        &[Event::gain_life(0, 0, 2, 0), Event::lose_life(0, 1, 3, 0)],
        &mut seen,
    );
    let Acted::Done { batch, .. } = a else {
        panic!("{a:?}");
    };
    assert_eq!(seen.recorded(), 4);
    for i in 0..4 {
        assert_eq!(seen.get(i).unwrap().batch, batch);
    }
    assert!(
        matches!(
            a,
            Acted::Done {
                emitted: 2,
                result: 0,
                ..
            }
        ),
        "{a:?}"
    );
    assert_eq!((t.g.seats[0].life, t.g.seats[1].life), (22, 17));
}

/// An undo mark opened before a batch that meets a choice: the frame push,
/// the answer and the final events all roll back to a byte-equal store (D6,
/// D7; CR 734.1).
#[test]
fn an_undo_mark_over_a_choice_rolls_back_byte_equal() {
    let mut t = Game::new();
    t.library(0, 4);
    t.bf(stub::DRAW_TWO, 0);
    t.bf(stub::DRAW_TO_LIFE, 0);
    let snap = *t.g;
    let armed = gx_alloc::check::arm();
    let h = open_mark::<Undo, (), St>(&mut t.g, &()).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(matches!(
        t.act::<Undo>(&[Event::draw(0, 0, 0)], &[]),
        Acted::Suspended { .. }
    ));
    t.choose::<Undo>(0);
    assert!(*t.g != snap);
    let armed = gx_alloc::check::arm();
    let mut keeps = [Event::ZERO; 4];
    rollback::<Undo, (), St>(&mut t.g, &mut t.d, &mut (), h, &mut keeps, &[]).unwrap();
    assert_eq!(armed.disarm(), 0);
    assert!(*t.g == snap, "store differs after rollback");
}

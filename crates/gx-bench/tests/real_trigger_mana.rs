// card-data: none (hand-written ability JSON; uses gx_bench::real::RealBook)
//! A triggered ability that adds mana (CR 605.1b, 605.5) on invented card
//! data: "at the beginning of your precombat main phase, add {G}{G}". It is
//! not a mana ability (it triggers from a turn step, never from activating or
//! resolving a mana ability or from mana being added), so it uses the stack
//! and resolves like any other triggered ability, and its routine reads the
//! mana constants the compile puts in front of its words. Lowered from
//! hand-written ability JSON; no release needed.

gx_alloc::install!();

use core::mem::offset_of;

use gx_bench::real::RealBook;
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{class, class_of};
use gx_front::ir::card::Card;
use gx_front::json;
use gx_front::lower::{self, Lowered};
use gx_state::event::{EmitStore, Event, mana};
use gx_state::journal::NoJournal;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::store::{ObjRef as Ref, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::Program;

type St = n4::Store;
type Dv = n4::Derived;
type J = NoJournal;

/// The mana word of two green (WUBRG index 4), as `RealBook` builds it.
fn two_green() -> u32 {
    mana::word(mana::key(0, 4, mana::GENERIC), 2)
}

/// The `AddMana` instruction of the trigger's body: two green.
const ADD: &str = r#"{"kind": "Effect", "args": {"operation": {
    "kind": "AddMana", "args": {
        "players": {"kind": "One", "args": {"kind": "AbilityController"}},
        "restriction": null,
        "mana": {"Amount": {
            "amount": {"kind": "Constant", "args": 2},
            "color": "Green"
        }}
    }
}}}"#;

/// "Then destroy all creatures": a routine with an encoded filter word after
/// the mana words.
const DESTROY: &str = r#"{"kind": "Effect", "args": {"operation": {
    "kind": "Destroy", "args": {
        "objects": {"kind": "Zone", "args": {"scope": {"Shared": "Battlefield"},
            "kind": "Permanent", "filter": {"kind": "CardType", "args": "Creature"}}},
        "regeneration": false
    }
}}}"#;

/// A 2/2 creature whose one ability is "at the beginning of your precombat
/// main phase, add {G}{G}" and then, when `extra` names one, another effect,
/// lowered from card JSON.
fn mana_trigger(id: &str, extra: &str) -> Lowered {
    let card = format!(
        r#"{{
            "characteristics": {{
                "card_types": ["Creature"],
                "supertypes": [],
                "subtypes": [],
                "mana_cost": [{{"Generic": 2}}],
                "power_toughness": [2, 2]
            }},
            "abilities": [
                {{"kind": "Triggered", "args": {{
                    "intervening_if": null,
                    "limits": {{"per_turn": null, "total": null}},
                    "event": {{"Turn": {{"point": "FirstMainPhaseBegins",
                        "players": {{"kind": "One", "args": {{"kind": "AbilityController"}}}}}}}},
                    "announcement": {{"modes": null, "targets": []}},
                    "body": {{"instructions": [{ADD}{comma}{extra}]}}
                }}}}
            ]
        }}"#,
        comma = if extra.is_empty() { "" } else { "," }
    );
    let f = gx_front::ogram::FaceRec {
        oracle_id: id.to_owned(),
        name: String::new(),
        pool: true,
        layout: "normal".into(),
        status: "unique".into(),
        readings: 1,
        face_index: 0,
        printed_pt: "Known".into(),
        meld: None,
        card: json::parse(card.as_bytes()).expect("card JSON parses"),
    };
    let mut l = Lowered {
        oracle_id: id.to_owned(),
        name: String::new(),
        kinds: Default::default(),
        card: Card::default(),
        ..Default::default()
    };
    l.card = lower::lower(&f).expect("the trigger lowers");
    l
}

/// A two-seat game of the book's cards, passing every decision as the
/// harness in `real_flow` does.
struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    book: RealBook,
    next: u16,
}

impl W {
    fn new(book: RealBook) -> Self {
        let mut w = Self {
            g: Box::new(St::EMPTY),
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            book,
            next: 400,
        };
        w.g.set_rng(&Xoshiro256::from_seed(23));
        let ids = w.book.len() as u16;
        let deck: Vec<u16> = (0..40).map(|i| 1 + (i % ids)).collect();
        let decks: [&[u16]; 2] = [&deck, &deck];
        w.with(|cx| {
            gx_core::control::game::start(
                cx,
                &gx_core::control::game::Setup {
                    decks: &decks,
                    life: 20,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }
    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, (), St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut log = ();
        let mut cx =
            Ctx::<J, (), St, StoreRng>::new(&mut *self.g, &mut *self.d, &mut log, &mut env);
        f(&mut cx)
    }
    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        step::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env).unwrap()
    }
    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        apply::<J, (), St, StoreRng>(&mut self.g, &mut self.d, &mut (), &mut env, d.tag, i).unwrap()
    }
    fn list(&mut self, d: &Decision) -> ([u32; 256], usize) {
        let mut out = [0u32; 256];
        let n = self.with(|cx| {
            let f = cx.frame(d.frame).unwrap();
            let mut sink = gx_core::legal::Sink::all(&mut out);
            gx_core::legal::enumerate(cx, f, d.kind, &mut sink);
            sink.count() as usize
        });
        (out, n.min(256).min(u32::from(d.count) as usize))
    }
    /// The entry this harness answers `d` with: keep a hand, else the first.
    fn plain(&mut self, d: &Decision) -> u16 {
        let (l, n) = self.list(d);
        match d.kind {
            DecisionKind::Mulligan => l[..n]
                .iter()
                .position(|&x| class_of(x) == class::KEEP)
                .unwrap_or(0) as u16,
            DecisionKind::DeclareAttackers | DecisionKind::DeclareBlockers => l[..n]
                .iter()
                .position(|&x| class_of(x) == class::DONE)
                .unwrap_or(0)
                as u16,
            _ => 0,
        }
    }
    /// Steps to the first priority decision.
    fn first_priority(&mut self) -> Decision {
        let mut o = self.step();
        for _ in 0..400 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if d.kind == DecisionKind::Priority {
                return d;
            }
            let at = self.plain(&d);
            o = self.apply(&d, at);
        }
        panic!("no priority");
    }
    /// Answers entry 0 until `stop` holds at a decision (returned).
    fn until(
        &mut self,
        mut o: Outcome,
        mut stop: impl FnMut(&mut W, &Decision) -> bool,
    ) -> Outcome {
        for _ in 0..4000 {
            let Outcome::Decision(d) = o else {
                panic!("{o:?}")
            };
            if stop(self, &d) {
                return Outcome::Decision(d);
            }
            let at = self.plain(&d);
            o = self.apply(&d, at);
        }
        panic!("no stop");
    }
    fn active(&mut self) -> u8 {
        self.g.regions().header.seat_fields[offset_of!(SeatHeader, active)]
    }
    fn stack_len(&self) -> u32 {
        self.g.zones[zone::stack(4) as usize].len.into()
    }
    /// The mana in `seat`'s pool: (green units, units of any type).
    fn pool(&self, seat: u8) -> (u32, u32) {
        let mut green = 0;
        let mut all = 0;
        for i in 0..mana::CELLS {
            let cell = mana::cell(&self.g.seats[usize::from(seat)].mana_pool, i);
            let n = u32::from(mana::count(cell));
            all += n;
            if mana::ty(mana::key_of(cell)) == 4 {
                green += n;
            }
        }
        (green, all)
    }
    /// Puts card `card` onto the battlefield under `owner`, not sick.
    fn create(&mut self, card: u16, owner: u8) -> Ref {
        let slot = self.next;
        self.next += 1;
        let r = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(
                b,
                u32::from(slot),
                pack_dest(zone::battlefield(n4::N), Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card) | u32::from(owner) << 24);
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(r.slot)].set_controller(owner);
        self.g.slots[usize::from(r.slot)].status &= !status::SICK;
        r
    }
}

/// The mana words are the routine's constants, in front of its words.
#[test]
fn the_trigger_reads_its_mana_words_before_its_filter_words() {
    let mana_only = mana_trigger("00000000-0000-0000-0000-000000060511", "");
    let both = mana_trigger("00000000-0000-0000-0000-000000060512", DESTROY);
    let book = RealBook::of(&[&mana_only, &both]).expect("the invented cards compile");
    let t = book.trigger(1, 0, 0).expect("card 1's trigger");
    assert_eq!(t.effect.consts, [two_green()], "one mana word, two green");
    let t = book.trigger(2, 0, 0).expect("card 2's trigger");
    assert_eq!(t.effect.consts[0], two_green(), "the mana word comes first");
    let words = &book.row(2).expect("card 2").triggers[0].words;
    assert!(!words.is_empty(), "the routine carries a filter word");
    assert_eq!(
        &t.effect.consts[1..],
        words.as_slice(),
        "the routine's words follow the mana words"
    );
}

/// The trigger uses the stack and its resolution adds two green to the
/// controller's pool (CR 605.5, 106.4), on the controller's own turn.
#[test]
fn the_trigger_resolves_and_adds_two_green_to_the_pool() {
    let a = mana_trigger("00000000-0000-0000-0000-000000060521", "");
    let b = mana_trigger("00000000-0000-0000-0000-000000060522", "");
    let mut w = W::new(RealBook::of(&[&a, &b]).expect("the invented cards compile"));
    let armed = gx_alloc::check::arm();
    let d = w.first_priority();
    let me = w.active();
    w.create(1, me);
    assert_eq!(w.pool(me), (0, 0), "the pool starts empty");
    let at = w.plain(&d);
    let o = w.apply(&d, at);
    // Nothing else of this program ever goes on the stack: the first stack
    // entry is the trigger.
    let o = w.until(o, |w, _| w.stack_len() > 0);
    assert_eq!(w.active(), me, "its controller's turn");
    assert_eq!(w.stack_len(), 1, "the trigger is on the stack");
    assert_eq!(w.pool(me), (0, 0), "it has not resolved yet");
    // Pass both seats' priority: the trigger resolves.
    w.until(o, |w, d| {
        d.kind == DecisionKind::Priority && w.stack_len() == 0
    });
    assert_eq!(w.pool(me), (2, 2), "two green, of no other type");
    assert_eq!(armed.disarm(), 0, "zero allocations");
}

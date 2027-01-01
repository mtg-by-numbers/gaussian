//! Reading the choice a permanent made as it entered (M1L-4b; CR 607.2,
//! 613.1d, 614.12, 205.3m, 105.1): the chosen-type and chosen-colour filter
//! atoms read the source's mark through `FilterCx`, a layer-4 "is the chosen
//! type" part adds it, the first `chars` build after the entry already sees
//! it, and a source that left the game matches nothing. Four seats; every
//! engine call runs armed and allocates nothing.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::act::{self, Acted};
use gx_core::chosen::{self, Marks, chosen_type};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, step};
use gx_core::legal;
use gx_prog::chosen::kind;
use gx_prog::enter::Entry;
use gx_prog::filter::{self as pf, Atom, Candidate, FilterCx, atom, cmp};
use gx_prog::subtype_kinds::ty;
use gx_state::event::{EmitStore, Event};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter as PartFilter, Op, Part, Program, Static, layer};
use gx_view::chars;
use gx_view::derive::{Buffer, PullCx};

type St = n4::Store;
type Dv = n4::Derived;

/// Every card the deck names: a 2/2 creature with no subtype.
const CARD: u16 = 301;
/// "Stand-in Type Flag": an artifact whose entry chooses a creature type.
const FLAG: u16 = 320;
/// "Stand-in Mimic": a creature whose own static adds its chosen type
/// (CR 613.1d).
const MIMIC: u16 = 321;
/// "Stand-in Prism": a green creature whose own static sets its colour to its
/// chosen colour (CR 105.3, 613.1e).
const PRISM: u16 = 322;
/// "Stand-in Tint": a green creature whose own static adds its chosen colour
/// (CR 105.3, 613.1e).
const TINT: u16 = 323;
/// The mimic's static routine.
const MIMIC_ROUTINE: u16 = 0x5100;
const PRISM_ROUTINE: u16 = 0x5101;
const TINT_ROUTINE: u16 = 0x5102;

/// The subtype ids the program numbers: a creature type and a non-creature
/// one (CR 205.3m).
const GOBLIN: u16 = 1;
const TRINKET: u16 = 2;
const SUBTYPES_END: u16 = 3;

const MIMIC_STATICS: [Static; 1] = [Static {
    routine: MIMIC_ROUTINE,
    parts: 1,
    zones: 0,
}];
const PRISM_STATICS: [Static; 1] = [Static {
    routine: PRISM_ROUTINE,
    parts: 1,
    zones: 0,
}];
const TINT_STATICS: [Static; 1] = [Static {
    routine: TINT_ROUTINE,
    parts: 1,
    zones: 0,
}];

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let (types, pt, colours) = match card {
            FLAG => (gx_compile::layout::types::ARTIFACT, 0, 0),
            MIMIC => (gx_compile::layout::types::CREATURE, 1, 0),
            PRISM | TINT => (gx_compile::layout::types::CREATURE, 2, 1 << 4),
            _ => (gx_compile::layout::types::CREATURE, 2, 0),
        };
        Face {
            types,
            colours,
            power: pt,
            toughness: pt,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            MIMIC => &MIMIC_STATICS,
            PRISM => &PRISM_STATICS,
            TINT => &TINT_STATICS,
            _ => &[],
        }
    }
    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if part != 0 {
            return None;
        }
        let (layer, op, arg) = match routine {
            MIMIC_ROUTINE => (layer::L4, Op::AddChosenType, 0),
            PRISM_ROUTINE => (layer::L5, Op::SetColors, Part::CHOSEN_COLOUR),
            TINT_ROUTINE => (layer::L5, Op::AddColors, Part::CHOSEN_COLOUR),
            _ => return None,
        };
        Some(Part {
            ext: 0,
            layer,
            op,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: PartFilter::SELF,
        })
    }
    fn has_entries(&self) -> bool {
        true
    }
    fn entry(&self, card: u16, _face: u8) -> Entry {
        let kind = match card {
            FLAG | MIMIC => kind::TYPE,
            PRISM | TINT => kind::COLOUR,
            _ => return Entry::NONE,
        };
        Entry {
            choose: [kind, 0],
            ..Entry::NONE
        }
    }
    fn subtype_types(&self, id: u16) -> u16 {
        match id {
            GOBLIN => ty::CREATURE | ty::KINDRED,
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
struct Log(Box<[Event; 4096]>, usize);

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

impl W {
    /// A four-seat game, dealt and ready to enter its first turn.
    fn new(seed: u64) -> W {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = W {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: Log(Box::new([Event::ZERO; 4096]), 0),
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

    /// Proposes `events` with self-replacements `own` through `act`, armed.
    fn act_with(&mut self, events: &[Event], own: &[gx_core::replace::OwnRepl]) -> Acted {
        let mut pcx = PullCx::new(&*BOOK, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let r = act::act::<Full, dyn FullLog, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            events,
            own,
            &[],
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "act allocated");
        r
    }

    /// Proposes `o` onto the battlefield as an effect does; the entry stage
    /// suspends the batch when the face's entry poses a choice.
    fn move_to_bf(&mut self, o: ObjRef) -> Acted {
        let bf = zone::battlefield(self.g.regions().n);
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
        self.act_with(&[ev], &[])
    }

    /// Moves `o` to seat 0's graveyard as an effect does (CR 400.7: the
    /// object that is there after is a new one).
    fn move_to_graveyard(&mut self, o: ObjRef) -> Acted {
        let gy = zone::graveyard(0);
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(gy, Pos::Top), Cause::Effect);
        self.act_with(&[ev], &[])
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

    /// Pulls `chars` once, armed: the first build after an entry.
    fn pull_chars(&mut self) {
        let armed = gx_alloc::check::arm();
        chars::pull(&*self.g, &mut *self.d, &*BOOK, &mut *self.x).expect("chars pull");
        assert_eq!(armed.disarm(), 0, "chars pull allocated");
    }

    /// The `chars` entry of `slot` after a pull.
    fn chars_entry(&mut self, slot: usize) -> gx_state::store::d06_layers::ChEntry {
        let v = self.d.view();
        chars::get(&v, slot).expect("a chars entry")
    }

    /// `o` with its slot's current incarnation (the object that is there now).
    fn now(&mut self, o: ObjRef) -> ObjRef {
        ObjRef {
            slot: o.slot,
            incarnation: self.g.regions().slots[o.slot as usize].incarnation,
        }
    }

    /// Runs `f` over a filter context filled from `source`'s marks, as the
    /// static-scope tester does (CR 607.2).
    fn with_cx<R>(&mut self, source: u32, f: impl FnOnce(&FilterCx) -> R) -> R {
        let mut cx = FilterCx {
            source,
            ..FilterCx::EMPTY
        };
        chosen::fill_cx(&mut *self.g, &mut cx);
        f(&cx)
    }
}

/// The filter "is the creature type the source chose" (CR 607.2): one
/// chosen-type atom, `EQ`.
fn chosen_type_filter() -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::CHOSEN_TYPE,
        cmp: cmp::EQ,
        value: 1,
        clauses: 0,
    };
    f.atoms_n = 1;
    f
}

/// The same atom, `NE` ("is not the chosen type").
fn not_chosen_type_filter() -> pf::Filter {
    let mut f = chosen_type_filter();
    f.atoms[0].cmp = cmp::NE;
    f
}

/// A candidate that is a Goblin and nothing else (CR 205.3).
fn goblin() -> Candidate {
    Candidate {
        subtypes: [GOBLIN, 0, 0, 0, 0, 0, 0, 0],
        ..Candidate::default()
    }
}

/// A helper that runs a proposed move to the battlefield and answers the
/// entry's type choice with `id`, returning the object the move made.
fn enter_choosing(w: &mut W, card: u16, id: u16) -> ObjRef {
    use gx_core::legal::{class, code};
    let lib = zone::library(0);
    let o = w.card(card, 0, lib);
    let acted = w.move_to_bf(o);
    assert!(
        matches!(acted, Acted::Suspended { .. }),
        "the entry stage waits for the choice"
    );
    let d = decision(w.step());
    let i = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(id)))
        .expect("the type is offered");
    let _ = w.apply(&d, i);
    assert_eq!(
        w.g.regions().slots[o.slot as usize].zone,
        zone::battlefield(4)
    );
    w.now(o)
}

/// CR 613.1d, 607.2, 614.12: the layer-4 part that adds the source's chosen
/// creature type reads the mark the entry wrote, and the first `chars` build
/// after the entry already has it, because the mark is one row of the same
/// batch as the move.
#[test]
fn the_first_build_after_the_entry_reads_the_mark() {
    let mut w = W::new(11);
    let mimic = enter_choosing(&mut w, MIMIC, GOBLIN);
    assert_eq!(chosen_type(&mut *w.g, mimic.slot as usize), Some(GOBLIN));
    let e = w.chars_entry(mimic.slot as usize);
    assert!(
        chars::subtypes(&*BOOK, &e).contains(&GOBLIN),
        "layer 4 added the chosen type: {:?}",
        chars::subtypes(&*BOOK, &e)
    );
    assert!(chars::has_subtype(&*BOOK, &e, GOBLIN));
    // A subtype of another kind is not added, and the mark is not one
    // (CR 205.3d: a layer-4 add skips an id whose kind fits no card type).
    assert!(!chars::has_subtype(&*BOOK, &e, TRINKET));

    // The part reads the mark each walk: a second creature that chose nothing
    // adds nothing (it is on the battlefield without an entry choice, as a
    // token is made).
    let plain = w.card(MIMIC, 0, zone::battlefield(4));
    assert_eq!(
        chosen_type(&mut *w.g, plain.slot as usize),
        None,
        "no choice, no mark"
    );
    w.pull_chars();
    let e = w.chars_entry(plain.slot as usize);
    assert!(
        !chars::subtypes(&*BOOK, &e).contains(&GOBLIN),
        "a source with no mark adds nothing"
    );
}

/// CR 607.2, 400.7: the atom reads the source's mark. A source that left the
/// game has no mark, so "is the chosen type" matches nothing and "is not the
/// chosen type" matches everything, never a guessed type.
#[test]
fn a_departed_sources_atom_matches_nothing() {
    let mut w = W::new(5);
    let flag = enter_choosing(&mut w, FLAG, GOBLIN);
    let source = flag.to_u32();
    assert_eq!(
        w.with_cx(source, |cx| (cx.chosen_type, cx.chosen_colour)),
        (GOBLIN, pf::NO_CHOSEN_COLOUR),
        "the mark the entry wrote"
    );
    assert!(
        w.with_cx(source, |cx| pf::test(&chosen_type_filter(), &goblin(), cx)),
        "a Goblin is the chosen type"
    );

    // It leaves the battlefield: the object that is there now is a new one
    // (CR 400.7) and carries no choice, so a context built for it reads no
    // mark. The dead row belongs to the object that left; the turn's sweep
    // frees it (CR 400.7, `gx_core::control::activate::clear_turn_marks`).
    let _ = w.move_to_graveyard(flag);
    let live = w.now(flag);
    assert_ne!(live, flag, "the move made a new object");
    assert_eq!(chosen::marks(&mut *w.g, live.to_u32()), Marks::EMPTY);
    for src in [live.to_u32(), 0] {
        assert_eq!(
            w.with_cx(src, |cx| (cx.chosen_type, cx.chosen_colour)),
            (0, pf::NO_CHOSEN_COLOUR)
        );
        assert!(
            !w.with_cx(src, |cx| pf::test(&chosen_type_filter(), &goblin(), cx)),
            "a departed source matches nothing"
        );
        assert!(
            w.with_cx(src, |cx| pf::test(&not_chosen_type_filter(), &goblin(), cx)),
            "and NE matches everything"
        );
    }
    w.with(|cx| gx_core::control::activate::clear_turn_marks(cx).expect("the sweep"));
    assert_eq!(
        chosen::marks(&mut *w.g, source),
        Marks::EMPTY,
        "the sweep frees the departed object's row"
    );

    // CR 702.136a: riot's mark and its haste answer, read by `gx_view::ce::riot`.
    assert_eq!(gx_view::ce::riot::RIOT_LINK, chosen::RIOT_LINK);
    assert_eq!(
        gx_view::ce::riot::ENTERED_LINK,
        gx_core::marks::link::ENTERED_KEYWORD
    );
    assert_eq!(gx_view::ce::riot::RIOT_HASTE, chosen::RIOT_HASTE);
    // CR 105.3, 607.2d, 613.1e: the chosen-colour mask bit shared by compile and view.
    assert_eq!(
        u64::from(gx_compile::cda::CHOSEN_COLOUR),
        gx_view::ce::part::Part::CHOSEN_COLOUR
    );
}

/// CR 105.3, 607.2d, 613.1e, 614.12: a layer-5 chosen-colour static reads the
/// source's `CHOSEN_COLOUR_LINK` mark; `SetColors` replaces printed colours,
/// `AddColors` adds to them, and a source with no mark leaves printed colours
/// unchanged (never colourless).
#[test]
fn layer5_chosen_colour_static_reads_the_entry_choice() {
    let red = u16::from(chosen::colour::RED);
    let mut w = W::new(17);
    let prism = enter_choosing(&mut w, PRISM, red);
    assert_eq!(
        chosen::chosen_colour(&mut *w.g, prism.slot as usize),
        Some(chosen::colour::RED)
    );
    let e = w.chars_entry(prism.slot as usize);
    assert_eq!(
        chars::colours(&e) & 0x1F,
        1 << chosen::colour::RED,
        "SetColors replaces printed green with red only"
    );

    // No entry choice made: printed green stays untouched (not colourless).
    let plain = w.card(PRISM, 0, zone::battlefield(4));
    assert_eq!(chosen::chosen_colour(&mut *w.g, plain.slot as usize), None);
    w.pull_chars();
    let e = w.chars_entry(plain.slot as usize);
    assert_eq!(
        chars::colours(&e) & 0x1F,
        1 << chosen::colour::GREEN,
        "a source with no mark changes nothing"
    );

    let mut w2 = W::new(18);
    let tint = enter_choosing(&mut w2, TINT, red);
    let e = w2.chars_entry(tint.slot as usize);
    assert_eq!(
        chars::colours(&e) & 0x1F,
        (1 << chosen::colour::GREEN) | (1 << chosen::colour::RED),
        "AddColors keeps printed green and adds red"
    );
}

/// CR 607.2: every kind of kept value reads the same through the engine and
/// through the view, and a value kept for one object is no other object's.
#[test]
fn each_kind_reads_alike_in_the_engine_and_in_the_view() {
    use gx_prog::chosen::{MARK_NONE, Marks, ROWS, link, one, row};
    use gx_state::event::EventKind;
    use gx_view::derive::Source as _;
    let mut w = W::new(13);
    let keeper = w.card(CARD, 0, zone::battlefield(4));
    let other = w.card(CARD, 1, zone::battlefield(4));
    for k in 1..=ROWS.len() as u8 {
        let ev = Event::new(EventKind::LinkSet, 0)
            .with_a(keeper.to_u32())
            .with_b(u32::from(link(k)) | 1 << 16);
        w.with(|cx| cx.emit(&ev).map(|_| ())).unwrap();
        assert_eq!(row(k).and_then(|r| r.ask.read(1)), Some(1), "kind {k}");
    }
    for o in [keeper, other] {
        let kinds = 1..=ROWS.len() as u8;
        let all = kinds.clone().fold(0, |set, k| set | one(k));
        let engine = chosen::choices(&w.g.regions()).linked(o.to_u32(), all);
        let view = chars::chosen::Choices::from(&w.g.facts()).linked(o.to_u32(), all);
        assert_eq!(engine, view);
        let want = (o == keeper).then_some(1);
        for k in kinds {
            assert_eq!(engine.get(k), want, "kind {k}");
            // A reader of one kind gets that kind and no other.
            let alone = chosen::choices(&w.g.regions()).kept(o.to_u32(), one(k));
            assert_eq!(alone, Marks::EMPTY.with(k, want.unwrap_or(MARK_NONE)), "kind {k}");
        }
    }
}

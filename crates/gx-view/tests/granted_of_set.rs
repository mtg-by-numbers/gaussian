//! CR 113.10, 613.1f, 611.3a: an object that has all activated abilities of a set of cards has
//! those of the cards in it now, the oldest card's first; a face-down card gives none (CR 406.3),
//! nor does an ability that works from another zone (CR 113.6), and an ability linked to another
//! of its card is a stall, not a wrong pool (CR 607.5).

gx_alloc::install!();

use gx_compile::layout::types;
use gx_prog::count::{COUNT_YARD, REL_YOU, set_arg};
use gx_prog::keyword_set::{COUNTER_SHIFT, EXILED};
use gx_prog::op::Opcode;
use gx_prog::op::d02_ir_program_filters::Op as Word;
use gx_prog::spell::{Ability, Spell};
use gx_state::event::{Event, EventKind, emit};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::n4::{Derived as Dv, N, Store as St};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Static, layer};
use gx_view::chars::{self, kw};
use gx_view::derive::{Buffer, DeriveError};

/// Has the abilities of the creature cards exiled with it.
const KEEPER: u16 = 1;
/// Has the abilities of the creature cards in its controller's graveyard.
const GRAVE: u16 = 2;
/// Creature cards whose routine is 100 plus the card.
const BEAR: u16 = 3;
const WURM: u16 = 4;
/// An artifact card with an ability.
const URN: u16 = 5;
/// A creature card whose one ability works from a graveyard.
const GHOST: u16 = 6;
/// A creature card whose ability links what it exiles.
const JAILER: u16 = 7;
/// Has the keywords of a list that creature cards in graveyards have.
const HERALD: u16 = 8;
/// Has those that creature cards in exile with a counter of kind [`MARK`] have.
const WARDEN: u16 = 9;
const MARK: u8 = 3;
/// The list; a creature card that is a [`WURM`] has the second of it and a keyword not of it.
const LIST: u64 = kw::FLYING | kw::HASTE;

const STATICS: [[Static; 1]; 4] = [
    [Static {
        routine: 60,
        parts: 1,
        zones: 0,
    }],
    [Static {
        routine: 61,
        parts: 1,
        zones: 0,
    }],
    [Static {
        routine: 62,
        parts: 1,
        zones: 0,
    }],
    [Static {
        routine: 63,
        parts: 1,
        zones: 0,
    }],
];

struct Prog {
    link: [Word; 1],
}

impl Program for Prog {
    fn face(&self, card: u16, _face: u8) -> Face {
        Face {
            types: if card == URN {
                types::ARTIFACT
            } else {
                types::CREATURE
            },
            keywords: match card {
                BEAR | URN => kw::FLYING,
                WURM => kw::HASTE | kw::TRAMPLE,
                _ => 0,
            },
            power: 1,
            toughness: 1,
            ..Face::default()
        }
    }
    fn ability(&self, card: u16, _face: u8, i: u8) -> Option<Ability<'_>> {
        (i == 0 && (BEAR..HERALD).contains(&card)).then(|| self.ability_by_routine(100 + card))?
    }
    fn ability_by_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let card = routine.checked_sub(100)?;
        Some(Ability {
            cost: [0; 8],
            tap: true,
            mana: false,
            effect: Spell {
                routine,
                ops: if card == JAILER { &self.link } else { &[] },
                ..Spell::EMPTY
            },
            costs: &[],
            identity: 0,
            zone: u8::from(card == GHOST),
            any_player: false,
        })
    }
    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            KEEPER => &STATICS[0],
            GRAVE => &STATICS[1],
            HERALD => &STATICS[2],
            WARDEN => &STATICS[3],
            _ => &[],
        }
    }
    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let arg = match (routine, i) {
            (60, 0) => set_arg(types::CREATURE, 0),
            (61, 0) => COUNT_YARD | REL_YOU | u64::from(types::CREATURE),
            (62, 0) => LIST,
            (63, 0) => LIST | EXILED | u64::from(MARK) << COUNTER_SHIFT,
            _ => return None,
        };
        Some(Part {
            layer: layer::L6,
            op: if routine < 62 {
                Op::GrantActivatedOf
            } else {
                Op::GrantKeywordsOf
            },
            arg,
            ext: 0,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter::SELF,
        })
    }
}

struct World(Box<St>, Box<Dv>, Box<Scratch>, Prog);

impl World {
    fn new(card: u16) -> Self {
        let link = [Word {
            opcode: Opcode::Link as u8,
            modes: 0,
            a: 0,
            b: 0,
            c: 0,
        }];
        let mut w = World(
            Box::new(St::EMPTY),
            Box::new(Dv::ZERO),
            Box::new(Scratch::ZERO),
            Prog { link },
        );
        w.create(0, card, zone::battlefield(N));
        w
    }

    fn emit(&mut self, ev: &Event) {
        emit::<NoJournal, (), St>(&mut self.0, &mut self.1, &mut (), ev, &[]).expect("emit");
    }

    fn create(&mut self, slot: u32, card: u16, zone: u8) {
        let to = pack_dest(zone, Pos::Bottom);
        let owner = u32::from(zone == zone::graveyard(1));
        let what = u32::from(card) | owner << 24;
        self.emit(&Event::zone_move(0, slot, to, Cause::Create).with_b(what));
    }

    /// Writes the row that links the card in `slot` to the source in slot 0.
    fn link(&mut self, slot: u16) {
        let o = self.0.obj(slot).expect("live").to_u32();
        let src = self.0.obj(0).expect("live");
        let tag = (src.slot & 0x0FFF) | ((src.incarnation & 0x000F) << 12);
        let ev = Event::new(EventKind::LinkSet, 0).with_a(o);
        self.emit(&ev.with_b(u32::from(tag) << 16));
    }

    fn leave(&mut self, slot: u16, to: u8) {
        let o = self.0.obj(slot).expect("live").to_u32();
        self.emit(&Event::zone_move(
            0,
            o,
            pack_dest(to, Pos::Top),
            Cause::Effect,
        ));
    }

    /// The keywords of the source, after a pull that allocates nothing and equals a rebuild.
    fn keywords(&mut self) -> u64 {
        self.given().expect("no stall");
        chars::keywords(&chars::get(&self.1.view(), 0).expect("live"))
    }

    fn mark(&mut self, slot: u16, kind: EventKind) {
        let o = self.0.obj(slot).expect("live").to_u32();
        self.emit(
            &Event::new(kind, 0)
                .with_a(o)
                .with_c(u32::from(MARK) | 1 << 8),
        );
    }

    /// The routines given to the source, after a pull that allocates nothing and equals a rebuild.
    fn given(&mut self) -> Result<Vec<u16>, DeriveError> {
        let armed = gx_alloc::check::arm();
        let done = chars::pull(&*self.0, &mut *self.1, &self.3, &mut *self.2).map(|_| ());
        assert_eq!(armed.disarm(), 0);
        done?;
        let (mut fresh, mut work) = (Box::new(Dv::ZERO), Box::new(Scratch::ZERO));
        chars::pull(&*self.0, &mut *fresh, &self.3, &mut *work).expect("rebuild");
        let read = |d: &Dv| -> Vec<u16> {
            let v = d.view();
            let (head, count) = chars::grants_at(v.chars, 0);
            chars::granted_routines(v.chars_spill, head, count).collect()
        };
        let now = read(&self.1);
        assert_eq!(now, read(&fresh), "an incremental walk equals a rebuild");
        let has = |d: &Dv| chars::keywords(&chars::get(&d.view(), 0).expect("live"));
        assert_eq!(has(&self.1), has(&fresh), "and in its keywords");
        Ok(now)
    }
}

/// A row written after a pull that saw the card enter exile is read at the next pull; an artifact
/// card is not of the set, and a card that leaves takes its ability away at once.
#[test]
fn the_cards_exiled_with_the_source_give_their_abilities_while_they_are_there() {
    let mut w = World::new(KEEPER);
    w.create(1, BEAR, zone::exile(N));
    assert_eq!(w.given(), Ok(vec![]), "not exiled with the source");
    w.link(1);
    assert_eq!(w.given(), Ok(vec![103]));
    w.create(2, URN, zone::exile(N));
    w.link(2);
    w.create(3, WURM, zone::exile(N));
    w.link(3);
    assert_eq!(w.given(), Ok(vec![103, 104]), "the older card's first");
    w.leave(1, zone::graveyard(0));
    assert_eq!(w.given(), Ok(vec![104]));
}

/// CR 406.3: a card that is face down in exile gives nothing.
#[test]
fn a_face_down_card_gives_nothing() {
    let mut w = World::new(KEEPER);
    w.create(1, BEAR, zone::exile(N));
    w.link(1);
    assert_eq!(w.given(), Ok(vec![103]));
    let o = w.0.obj(1).expect("live").to_u32();
    w.emit(&Event::new(EventKind::TurnFaceDown, 0).with_a(o));
    assert_eq!(w.given(), Ok(vec![]));
}

/// Graveyard cards: one card that takes the place of another changes the list though its length
/// stays; two like abilities with no limit are one; what works from the graveyard is not given.
#[test]
fn the_cards_in_a_graveyard_give_their_abilities_while_they_are_there() {
    let mut w = World::new(GRAVE);
    w.create(1, BEAR, zone::graveyard(0));
    w.create(2, GHOST, zone::graveyard(0));
    w.create(3, WURM, zone::graveyard(1));
    assert_eq!(w.given(), Ok(vec![103]));
    w.create(4, BEAR, zone::graveyard(0));
    assert_eq!(w.given(), Ok(vec![103]), "a second like it adds nothing");
    w.leave(1, zone::exile(N));
    w.leave(4, zone::exile(N));
    w.create(5, WURM, zone::graveyard(0));
    assert_eq!(w.given(), Ok(vec![104]), "one for another");
}

/// CR 607.5: an ability that links cards to its source is linked to the pair of its own card, so two
/// cards that have it give it twice, where any other ability alike is given once.
#[test]
fn a_linked_ability_is_given_by_each_card_that_has_it() {
    let mut w = World::new(GRAVE);
    w.create(1, JAILER, zone::graveyard(0));
    assert_eq!(w.given(), Ok(vec![107]));
    w.create(2, JAILER, zone::graveyard(0));
    assert_eq!(w.given(), Ok(vec![107, 107]));
    w.leave(1, zone::exile(N));
    assert_eq!(w.given(), Ok(vec![107]));
}

/// CR 611.3a: the keywords of the list that creature cards in any graveyard have, as cards come and
/// go; an artifact card gives none, and no keyword past the list is given.
#[test]
fn the_cards_in_every_graveyard_give_the_keywords_of_a_list() {
    let mut w = World::new(HERALD);
    w.create(1, URN, zone::graveyard(0));
    assert_eq!(w.keywords(), 0);
    w.create(2, WURM, zone::graveyard(1));
    assert_eq!(w.keywords(), kw::HASTE);
    w.create(3, BEAR, zone::graveyard(0));
    assert_eq!(w.keywords(), LIST);
    w.leave(2, zone::exile(N));
    assert_eq!(w.keywords(), kw::FLYING);
}

/// A counter put on a card in exile, or taken off, changes what is given at the next pull.
#[test]
fn the_cards_in_exile_give_keywords_while_they_have_the_counter() {
    let mut w = World::new(WARDEN);
    w.create(1, BEAR, zone::exile(N));
    w.create(2, WURM, zone::exile(N));
    assert_eq!(w.keywords(), 0);
    w.mark(1, EventKind::AddCounters);
    assert_eq!(w.keywords(), kw::FLYING);
    w.mark(2, EventKind::AddCounters);
    w.mark(1, EventKind::RemoveCounters);
    assert_eq!(w.keywords(), kw::HASTE);
}

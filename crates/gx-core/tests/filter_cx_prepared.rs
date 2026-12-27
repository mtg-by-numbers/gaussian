//! A target scan prepares its filter context once (FILT-4): the candidate
//! list for a filter that reads the source's attached host and one that reads
//! the source's chosen creature type is what the per-candidate build gave
//! before. Four seats; invented cards.

gx_alloc::install!();

use std::sync::LazyLock;

use gx_core::act::{self, Acted};
use gx_core::control::cast::candidates::candidates;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, Env, Outcome, StoreRng, apply, step};
use gx_core::legal;
use gx_prog::chosen::kind;
use gx_prog::enter::Entry;
use gx_prog::filter::{Atom, Clause, Filter, SUBTYPE_CELLS, Subtypes, atom, cmp, sig};
use gx_prog::spell::Target;
use gx_prog::subtype_kinds::ty;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::{Full, FullLog, FullLogError, FullMark};
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Part, Program, Static};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;

/// A creature with no subtype.
const PLAIN: u16 = 301;
/// A creature of the chosen type.
const GOBLIN_CARD: u16 = 302;
/// An artifact whose entry chooses a creature type (the scan's source).
const FLAG: u16 = 320;
const GOBLIN: u16 = 1;
const SUBTYPES_END: u16 = 2;

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let types = if card == FLAG {
            gx_compile::layout::types::ARTIFACT
        } else {
            gx_compile::layout::types::CREATURE
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }
    fn subtypes(&self, card: u16, _face: u8) -> Subtypes {
        let mut s = [0; SUBTYPE_CELLS];
        if card == GOBLIN_CARD {
            s[0] = GOBLIN;
        }
        s
    }
    fn statics(&self, _card: u16, _face: u8) -> &[Static] {
        &[]
    }
    fn part(&self, _routine: u16, _part: u8) -> Option<Part> {
        None
    }
    fn has_entries(&self) -> bool {
        true
    }
    fn entry(&self, card: u16, _face: u8) -> Entry {
        if card == FLAG {
            Entry {
                choose: [kind::TYPE, 0],
                ..Entry::NONE
            }
        } else {
            Entry::NONE
        }
    }
    fn subtype_types(&self, id: u16) -> u16 {
        if id == GOBLIN {
            ty::CREATURE | ty::KINDRED
        } else {
            0
        }
    }
    fn subtype_id_end(&self) -> u16 {
        SUBTYPES_END
    }
}

static BOOK: LazyLock<Book> = LazyLock::new(|| Book);

const DECK: [u16; 12] = [PLAIN; 12];

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("{other:?}"),
    }
}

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

    /// `o` with its slot's current incarnation (the object that is there now).
    fn now(&mut self, o: ObjRef) -> ObjRef {
        ObjRef {
            slot: o.slot,
            incarnation: self.g.regions().slots[o.slot as usize].incarnation,
        }
    }
}

impl W {
    /// Puts `card` on the battlefield for `seat`.
    fn bf(&mut self, card: u16, seat: u8) -> ObjRef {
        self.card(card, seat, zone::battlefield(4))
    }

    /// Enters the flag, answering its type choice with the goblin type.
    fn flag(&mut self) -> ObjRef {
        let o = self.card(FLAG, 0, zone::library(0));
        let r = self.move_to_bf(o);
        assert!(matches!(r, Acted::Suspended { .. }));
        let d = decision(self.step());
        let i = self
            .index_where(&d, |c| {
                c == legal::code(legal::class::CHOOSE, u32::from(GOBLIN))
            })
            .expect("the type is offered");
        let _ = self.apply(&d, i);
        self.now(o)
    }

    /// The candidate objects of `spec` for a source `source` controlled by seat 0.
    fn scan(&mut self, spec: &Target, source: ObjRef) -> Vec<u32> {
        let mut out = Vec::new();
        self.with(|cx| {
            candidates(cx, spec, u16::MAX, (0, source.to_u32()), |c| {
                out.push(c);
                true
            })
            .unwrap()
        });
        out
    }
}

fn creature_spec(mut f: Filter, atom: Atom) -> Target {
    f.clauses[0] = Clause {
        mask: u128::from(gx_compile::layout::types::CREATURE) << sig::TYPES,
        want: u128::from(gx_compile::layout::types::CREATURE) << sig::TYPES,
        patch: 0,
    };
    f.n = 1;
    f.atoms[0] = atom;
    f.atoms_n = 1;
    Target {
        zones: 1 << gx_core::exec::zone_code::BATTLEFIELD,
        types: gx_compile::layout::types::CREATURE,
        players: false,
        filter: f.with_reads(),
        gift_only: false,
        kicked_only: false,
        unkicked_only: false,
    }
}

fn atom_of(kind: u8, c: u8) -> Atom {
    Atom {
        kind,
        cmp: c,
        value: 1,
        clauses: 1,
    }
}

/// CR 115.1, 607.2: "creature other than the one this is attached to" lists
/// every creature but the host, and "creature of the chosen type" lists the
/// goblins, one filter context per scan.
#[test]
fn a_scan_lists_what_the_per_candidate_context_listed() {
    let mut w = W::new(7);
    let flag = w.flag();
    let plain = w.bf(PLAIN, 0);
    let goblin = w.bf(GOBLIN_CARD, 1);
    let host = w.bf(GOBLIN_CARD, 2);
    w.with(|cx| {
        let ev = Event::new(K::Attach, 2)
            .with_a(flag.to_u32())
            .with_b(host.to_u32());
        cx.emit(&ev).unwrap();
    });
    let base = w.scan(
        &creature_spec(Filter::ANY, atom_of(atom::ATTACHED, cmp::NE)),
        flag,
    );
    let attached: Vec<u16> = base
        .iter()
        .map(|c| (c - gx_core::legal::operand::OBJECT_BASE) as u16)
        .collect();
    assert_eq!(attached, vec![plain.slot, goblin.slot], "all but the host");
    let chosen = w.scan(
        &creature_spec(Filter::ANY, atom_of(atom::CHOSEN_TYPE, cmp::EQ)),
        flag,
    );
    let chosen: Vec<u16> = chosen
        .iter()
        .map(|c| (c - gx_core::legal::operand::OBJECT_BASE) as u16)
        .collect();
    assert_eq!(
        chosen,
        vec![goblin.slot, host.slot],
        "the chosen type's creatures"
    );
}

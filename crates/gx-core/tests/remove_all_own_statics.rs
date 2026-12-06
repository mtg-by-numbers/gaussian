//! CR 614.12: the prospective characteristics of an entering permanent include
//! the continuous effects of its own static abilities, so a layer-4 static of
//! its own can make it match an existing layer-6 `RemoveAll` and it enters
//! without its own entry modifiers (issue #1630). Invented cards only.

gx_alloc::install!();

use gx_compile::layout::types as ty_bits;
use gx_core::act::{self, Acted};
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Env, StoreRng};
use gx_log::log::FullRing;
use gx_prog::enter::{Entry, flags};
use gx_state::event::Event;
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::{Face, Filter, Op as CeOp, Part, Program, Rel, Static, layer};
use gx_view::derive::PullCx;

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const FILLER: u16 = 401;
/// An enchantment that enters tapped and is itself an artifact.
const SELF_ART: u16 = 410;
/// An enchantment that enters tapped and makes enchantments you control artifacts.
const LORD: u16 = 411;
/// An enchantment that enters tapped and has no static of its own.
const PLAIN: u16 = 412;
/// "Artifacts lose all abilities."
const ART_HUSH: u16 = 420;

const SELF_ART_R: u16 = 60;
const LORD_R: u16 = 61;
const HUSH_R: u16 = 62;

const fn one_static(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const SELF_ART_S: [Static; 1] = one_static(SELF_ART_R);
const LORD_S: [Static; 1] = one_static(LORD_R);
const HUSH_S: [Static; 1] = one_static(HUSH_R);

struct Book;

impl Program for Book {
    fn face(&self, card: u16, _face: u8) -> Face {
        let types = match card {
            FILLER => ty_bits::CREATURE,
            _ => ty_bits::ENCHANTMENT,
        };
        Face {
            types,
            power: 2,
            toughness: 2,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            SELF_ART => &SELF_ART_S,
            LORD => &LORD_S,
            ART_HUSH => &HUSH_S,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        if part != 0 {
            return None;
        }
        let mk = |l, op, arg, self_only, types_any, ctl| Part {
            ext: 0,
            layer: l,
            op,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only,
                types_any,
                ctl,
                other: false,
                attached: false,
            },
        };
        let art = u64::from(ty_bits::ARTIFACT);
        match routine {
            SELF_ART_R => Some(mk(layer::L4, CeOp::AddTypes, art, true, 0, Rel::Any)),
            LORD_R => Some(mk(
                layer::L4,
                CeOp::AddTypes,
                art,
                false,
                ty_bits::ENCHANTMENT,
                Rel::You,
            )),
            HUSH_R => Some(mk(
                layer::L6,
                CeOp::RemoveAll,
                0,
                false,
                ty_bits::ARTIFACT,
                Rel::Any,
            )),
            _ => None,
        }
    }

    fn has_entries(&self) -> bool {
        true
    }

    fn entry(&self, card: u16, face: u8) -> Entry {
        match (card, face) {
            (SELF_ART | LORD | PLAIN, 0) => Entry {
                flags: flags::TAPPED,
                ..Entry::NONE
            },
            _ => Entry::NONE,
        }
    }
}

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: FullRing,
    next: u16,
}

impl W {
    fn new() -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(7));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: FullRing::new(),
            next: 500,
        };
        let deck = [FILLER; 12];
        let decks: [&[u16]; 4] = [&deck; 4];
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Book, &mut *w.x);
        let mut cx =
            Ctx::<J, FullRing, St, StoreRng>::new(&mut *w.g, &mut *w.d, &mut w.log, &mut env);
        let setup = Setup {
            decks: &decks,
            life: 40,
            format: 0,
        };
        game::start(&mut cx, &setup).unwrap();
        w
    }

    fn card(&mut self, card: u16, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Book, &mut *self.x);
        let mut cx = Ctx::<J, FullRing, St, StoreRng>::new(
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
        .with_b(u32::from(card));
        cx.emit(&ev).unwrap()
    }

    /// Moves `o` to the battlefield; whether it entered tapped.
    fn enters_tapped(&mut self, o: ObjRef) -> bool {
        let bf = zone::battlefield(4);
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect);
        let mut pcx = PullCx::new(&Book, &mut *self.x);
        let r = act::act::<J, FullRing, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            &[ev],
            &[],
            &[],
        )
        .unwrap();
        assert!(matches!(r, Acted::Done { .. }), "got {r:?}");
        self.g.slots[usize::from(o.slot)].status & status::TAPPED != 0
    }
}

/// CR 614.12: a permanent whose own layer-4 static makes it an artifact
/// matches "Artifacts lose all abilities", so it enters untapped.
#[test]
fn own_self_only_layer4_static_projects_before_remove_all() {
    let mut w = W::new();
    w.card(ART_HUSH, zone::battlefield(4));
    let o = w.card(SELF_ART, zone::library(0));
    assert!(!w.enters_tapped(o), "own entry modifier must be suppressed");
}

/// CR 614.12: the same for an own static that is not self-only but applies to
/// the entering permanent through its filter.
#[test]
fn own_filtered_layer4_static_projects_before_remove_all() {
    let mut w = W::new();
    w.card(ART_HUSH, zone::battlefield(4));
    let o = w.card(LORD, zone::library(0));
    assert!(!w.enters_tapped(o), "own entry modifier must be suppressed");
}

/// Guard: with no static of its own the permanent is no artifact and keeps its
/// own entry modifier under the same effect.
#[test]
fn a_permanent_without_the_static_still_enters_tapped() {
    let mut w = W::new();
    w.card(ART_HUSH, zone::battlefield(4));
    let o = w.card(PLAIN, zone::library(0));
    assert!(w.enters_tapped(o));
}

/// Guard: with no layer-6 effect, a permanent with the static enters tapped.
#[test]
fn without_remove_all_the_own_static_changes_nothing() {
    let mut w = W::new();
    let o = w.card(SELF_ART, zone::library(0));
    assert!(w.enters_tapped(o));
}

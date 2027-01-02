//! CR 614.12 prospective characteristic projection, CR 114.4 emblem sources,
//! entering tapped status, and CR 712.6d DFC back-face mana value in
//! `act/entering/remove_all.rs` (#1458 item 26).
//!
//! Four seats; every engine call runs armed and allocates nothing.

gx_alloc::install!();

use gx_compile::layout::types as ty_bits;
use gx_core::act::{self, Acted};
use gx_core::chosen::chosen_type;
use gx_core::control::game::{self, Setup};
use gx_core::control::{Ctx, Decision, DecisionKind, Env, Outcome, StoreRng, apply, step};
use gx_core::legal::{self, class, code};
use gx_log::log::FullRing;
use gx_prog::chosen::kind;
use gx_prog::enter::{Entry, flags};
use gx_prog::filter::{self as pf, Atom, Clause, Filter as ProgFilter, Subtypes};
use gx_prog::subtype_kinds::ty as sub_ty;
use gx_state::event::emit::{RECORD_WORDS, ce_scope, dur, enter_face, record_to_words};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::journal::Full;
use gx_state::rng::Xoshiro256;
use gx_state::scratch::n4::Scratch;
use gx_state::store::d06_layers::CeRecord;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest, status};
use gx_view::ce::part::features::Features;
use gx_view::ce::part::{Face, Filter, Op as CeOp, Part, Program, Rel, Static, layer, layout};
use gx_view::chars::kw;
use gx_view::derive::PullCx;
use gx_view::sba_cand::{counter, counters_in};

type St = n4::Store;
type Dv = n4::Derived;
type J = Full;

const FILLER: u16 = 401;
const RELIC_ENTRY: u16 = 410; // non-creature artifact: CHOOSE_TYPE | TAPPED | +1/+1
const BEAST_ENTRY: u16 = 411; // Merfolk creature: CHOOSE_TYPE
const SHIFT_DFC: u16 = 412; // transforming DFC: front MV 4, back printed MV 0 + CHOOSE_TYPE
const HUSH_AURA: u16 = 420; // "Creatures lose all abilities."
const ANIMATOR_AURA: u16 = 421; // "Artifacts are creatures."
const RUNE_AURA: u16 = 422; // "Creatures are Enchantments."
const KIN_AURA: u16 = 423; // "Creatures are Goblins."
const GOBLIN_HUSH: u16 = 424; // "Goblin creatures lose all abilities."
const TINT_AURA: u16 = 425; // "Creatures are red."
const RED_HUSH: u16 = 426; // "Red creatures lose all abilities."
const HUSH_EMBLEM: u16 = 427; // Command-zone emblem (types == 0): "Creatures lose all abilities."
const TAPPED_HUSH: u16 = 428; // "Tapped creatures lose all abilities."
const BIG_MV_HUSH: u16 = 429; // "Creatures with mana value >= 4 lose all abilities."
const SEIZE_AURA: u16 = 430; // "Seat 1 controls all creatures."
const FOE_HUSH: u16 = 431; // "Creatures your opponents control lose all abilities."
const WING_AURA: u16 = 432; // "Creatures have flying."
const WING_HUSH: u16 = 433; // "Creatures with flying lose all abilities."
const MULTI_HUSH: u16 = 434; // Multi-part: "Creatures become Enchantments and lose all abilities."

const HUSH_R: u16 = 60;
const ANIMATOR_R: u16 = 61;
const RUNE_R: u16 = 62;
const KIN_R: u16 = 63;
const GOBLIN_HUSH_R: u16 = 64;
const TINT_R: u16 = 65;
const RED_HUSH_R: u16 = 66;
const TAPPED_HUSH_R: u16 = 67;
const BIG_MV_HUSH_R: u16 = 68;
const SEIZE_R: u16 = 69;
const FOE_HUSH_R: u16 = 70;
const WING_R: u16 = 71;
const WING_HUSH_R: u16 = 72;
const MULTI_HUSH_R: u16 = 73;

const GOBLIN: u16 = 1;
const MERFOLK: u16 = 2;
const SUBTYPES_END: u16 = 3;
const RED_BIT: u64 = 1 << 3;

const fn one_static(routine: u16) -> [Static; 1] {
    [Static {
        routine,
        parts: 1,
        zones: 0,
    }]
}

const fn atom_filter(kind: u8, cmp: u8, value: i16) -> ProgFilter {
    let mut f = ProgFilter::ANY;
    f.atoms[0] = Atom {
        kind,
        cmp,
        value,
        clauses: 0xff,
    };
    f.atoms_n = 1;
    f.with_needs()
}

const fn clause_filter(mask: u128, want: u128) -> ProgFilter {
    let mut f = ProgFilter::ANY;
    f.clauses[0] = Clause {
        mask,
        want,
        patch: pf::patch::NONE,
    };
    f.n = 1;
    f
}

const HUSH_S: [Static; 1] = one_static(HUSH_R);
const ANIMATOR_S: [Static; 1] = one_static(ANIMATOR_R);
const RUNE_S: [Static; 1] = one_static(RUNE_R);
const KIN_S: [Static; 1] = one_static(KIN_R);
const GOBLIN_HUSH_S: [Static; 1] = one_static(GOBLIN_HUSH_R);
const TINT_S: [Static; 1] = one_static(TINT_R);
const RED_HUSH_S: [Static; 1] = one_static(RED_HUSH_R);
const TAPPED_HUSH_S: [Static; 1] = one_static(TAPPED_HUSH_R);
const BIG_MV_HUSH_S: [Static; 1] = one_static(BIG_MV_HUSH_R);
const SEIZE_S: [Static; 1] = one_static(SEIZE_R);
const FOE_HUSH_S: [Static; 1] = one_static(FOE_HUSH_R);
const WING_S: [Static; 1] = one_static(WING_R);
const WING_HUSH_S: [Static; 1] = one_static(WING_HUSH_R);
const MULTI_HUSH_S: [Static; 1] = [Static {
    routine: MULTI_HUSH_R,
    parts: 2,
    zones: 0,
}];

const GOBLIN_FILTER: ProgFilter = atom_filter(pf::atom::SUBTYPE, pf::cmp::EQ, GOBLIN as i16);
const BIG_MV_FILTER: ProgFilter = atom_filter(pf::atom::MANA_VALUE, pf::cmp::GE, 4);
const RED_FILTER: ProgFilter = clause_filter(
    (RED_BIT as u128) << pf::sig::COLOURS,
    (RED_BIT as u128) << pf::sig::COLOURS,
);
const TAPPED_FILTER: ProgFilter = clause_filter(
    (1u128 << pf::status::TAPPED) << pf::sig::STATUS,
    (1u128 << pf::status::TAPPED) << pf::sig::STATUS,
);
const FLYING_FILTER: ProgFilter = clause_filter(
    (kw::FLYING as u128) << pf::sig::KEYWORDS,
    (kw::FLYING as u128) << pf::sig::KEYWORDS,
);

struct Book;

impl Program for Book {
    fn face(&self, card: u16, face: u8) -> Face {
        if card == SHIFT_DFC {
            let (pt, mv, name) = if face == 0 {
                (2, 4, u32::from(card))
            } else {
                (4, 0, u32::from(card) + 1000)
            };
            return Face {
                types: ty_bits::CREATURE,
                power: pt,
                toughness: pt,
                mana_value: mv,
                name,
                ..Face::default()
            };
        }
        let (types, pt) = match card {
            RELIC_ENTRY => (ty_bits::ARTIFACT, 0),
            HUSH_EMBLEM => (0, 0),
            HUSH_AURA | ANIMATOR_AURA | RUNE_AURA | KIN_AURA | GOBLIN_HUSH | TINT_AURA
            | RED_HUSH | TAPPED_HUSH | BIG_MV_HUSH | SEIZE_AURA | FOE_HUSH | WING_AURA
            | WING_HUSH | MULTI_HUSH => (ty_bits::ENCHANTMENT, 0),
            _ => (ty_bits::CREATURE, 2),
        };
        Face {
            types,
            power: pt,
            toughness: pt,
            name: u32::from(card),
            ..Face::default()
        }
    }

    fn layout(&self, card: u16) -> u8 {
        if card == SHIFT_DFC {
            layout::TRANSFORMING
        } else {
            layout::NORMAL
        }
    }

    fn features(&self) -> Features {
        Features {
            faces: true,
            ..Features::NONE
        }
    }

    fn subtypes(&self, card: u16, _face: u8) -> Subtypes {
        if card == BEAST_ENTRY {
            [MERFOLK, 0, 0, 0, 0, 0]
        } else {
            [0; gx_prog::filter::SUBTYPE_CELLS]
        }
    }

    fn statics(&self, card: u16, _face: u8) -> &[Static] {
        match card {
            HUSH_AURA | HUSH_EMBLEM => &HUSH_S,
            ANIMATOR_AURA => &ANIMATOR_S,
            RUNE_AURA => &RUNE_S,
            KIN_AURA => &KIN_S,
            GOBLIN_HUSH => &GOBLIN_HUSH_S,
            TINT_AURA => &TINT_S,
            RED_HUSH => &RED_HUSH_S,
            TAPPED_HUSH => &TAPPED_HUSH_S,
            BIG_MV_HUSH => &BIG_MV_HUSH_S,
            SEIZE_AURA => &SEIZE_S,
            FOE_HUSH => &FOE_HUSH_S,
            WING_AURA => &WING_S,
            WING_HUSH => &WING_HUSH_S,
            MULTI_HUSH => &MULTI_HUSH_S,
            _ => &[],
        }
    }

    fn part(&self, routine: u16, part: u8) -> Option<Part> {
        let mk = |l: u8, op: CeOp, arg: u64, types_any: u16, ctl: Rel| Part {
            ext: 0,
            layer: l,
            op,
            arg,
            p: 0,
            t: 0,
            from_regs: false,
            cda: false,
            filter: Filter {
                self_only: false,
                types_any,
                ctl,
                other: false,
                attached: false,
            },
        };
        if routine == MULTI_HUSH_R {
            return match part {
                0 => Some(mk(
                    layer::L4,
                    CeOp::SetTypes,
                    u64::from(ty_bits::ENCHANTMENT),
                    ty_bits::CREATURE,
                    Rel::Any,
                )),
                1 => Some(mk(
                    layer::L6,
                    CeOp::RemoveAll,
                    0,
                    ty_bits::CREATURE,
                    Rel::Any,
                )),
                _ => None,
            };
        }
        if part != 0 {
            return None;
        }
        let c = ty_bits::CREATURE;
        let (l, op, arg, ty, ctl) = match routine {
            HUSH_R | GOBLIN_HUSH_R | RED_HUSH_R | TAPPED_HUSH_R | BIG_MV_HUSH_R | WING_HUSH_R => {
                (layer::L6, CeOp::RemoveAll, 0, c, Rel::Any)
            }
            FOE_HUSH_R => (layer::L6, CeOp::RemoveAll, 0, c, Rel::Opponent),
            ANIMATOR_R => (
                layer::L4,
                CeOp::AddTypes,
                u64::from(c),
                ty_bits::ARTIFACT,
                Rel::Any,
            ),
            RUNE_R => (
                layer::L4,
                CeOp::SetTypes,
                u64::from(ty_bits::ENCHANTMENT),
                c,
                Rel::Any,
            ),
            KIN_R => (layer::L4, CeOp::AddSubtypes, u64::from(GOBLIN), c, Rel::Any),
            TINT_R => (layer::L5, CeOp::SetColors, RED_BIT, c, Rel::Any),
            SEIZE_R => (layer::L2, CeOp::Control, 1, c, Rel::Any),
            WING_R => (layer::L6, CeOp::AddKeywords, kw::FLYING, c, Rel::Any),
            _ => return None,
        };
        Some(mk(l, op, arg, ty, ctl))
    }

    fn has_part_filters(&self) -> bool {
        true
    }

    fn part_filter(&self, routine: u16, part: u8) -> Option<&ProgFilter> {
        if part != 0 {
            return None;
        }
        match routine {
            GOBLIN_HUSH_R => Some(&GOBLIN_FILTER),
            RED_HUSH_R => Some(&RED_FILTER),
            TAPPED_HUSH_R => Some(&TAPPED_FILTER),
            BIG_MV_HUSH_R => Some(&BIG_MV_FILTER),
            WING_HUSH_R => Some(&FLYING_FILTER),
            _ => None,
        }
    }

    fn has_entries(&self) -> bool {
        true
    }

    fn entry(&self, card: u16, face: u8) -> Entry {
        match (card, face) {
            (RELIC_ENTRY, 0) => Entry {
                flags: flags::TAPPED,
                choose: [kind::TYPE, 0],
                counters: [(counter::PLUS_ONE, 1), (0, 0)],
                ..Entry::NONE
            },
            (BEAST_ENTRY, 0) | (SHIFT_DFC, 1) => Entry {
                choose: [kind::TYPE, 0],
                ..Entry::NONE
            },
            _ => Entry::NONE,
        }
    }

    fn subtype_types(&self, id: u16) -> u16 {
        match id {
            GOBLIN | MERFOLK => sub_ty::CREATURE | sub_ty::KINDRED,
            _ => 0,
        }
    }

    fn subtype_id_end(&self) -> u16 {
        SUBTYPES_END
    }
}

const DECK: [u16; 12] = [FILLER; 12];

struct W {
    g: Box<St>,
    d: Box<Dv>,
    x: Box<Scratch>,
    log: FullRing,
    next: u16,
}

fn decision(o: Outcome) -> Decision {
    match o {
        Outcome::Decision(d) => d,
        other => panic!("expected decision, got {other:?}"),
    }
}

impl W {
    fn new(seed: u64) -> Self {
        let mut g = Box::new(St::EMPTY);
        g.set_rng(&Xoshiro256::from_seed(seed));
        let mut w = Self {
            g,
            d: Box::new(Dv::ZERO),
            x: Box::new(Scratch::ZERO),
            log: FullRing::new(),
            next: 500,
        };
        let decks: [&[u16]; 4] = [&DECK; 4];
        w.with(|cx| {
            game::start(
                cx,
                &Setup {
                    decks: &decks,
                    life: 40,
                    format: 0,
                },
            )
            .unwrap();
        });
        w
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Ctx<'_, '_, J, FullRing, St, StoreRng>) -> R) -> R {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Book, &mut *self.x);
        let mut cx = Ctx::<J, FullRing, St, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut self.log,
            &mut env,
        );
        f(&mut cx)
    }

    fn step(&mut self) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Book, &mut *self.x);
        step::<J, FullRing, St, StoreRng>(&mut self.g, &mut self.d, &mut self.log, &mut env)
            .unwrap()
    }

    fn apply(&mut self, d: &Decision, i: u16) -> Outcome {
        let mut src = StoreRng;
        let mut env = Env::new(&mut src, &Book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        let o = apply::<J, FullRing, St, StoreRng>(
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

    fn card(&mut self, card: u16, owner: u8, to: u8) -> ObjRef {
        let slot = self.next;
        self.next += 1;
        self.with(|cx| {
            let ev = Event::zone_move(
                0,
                u32::from(slot),
                pack_dest(to, Pos::Bottom),
                Cause::Create,
            )
            .with_b(u32::from(card) | u32::from(owner) << 24);
            cx.emit(&ev).unwrap()
        })
    }

    fn move_to_bf_with(&mut self, o: ObjRef, b: u32) -> Acted {
        let bf = zone::battlefield(self.g.regions().n);
        let ev = Event::zone_move(0, o.to_u32(), pack_dest(bf, Pos::Top), Cause::Effect).with_b(b);
        let mut pcx = PullCx::new(&Book, &mut *self.x);
        let armed = gx_alloc::check::arm();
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
        assert_eq!(armed.disarm(), 0, "act allocated");
        r
    }

    fn move_to_bf(&mut self, o: ObjRef) -> Acted {
        self.move_to_bf_with(o, 0)
    }

    /// Creates `card` straight onto the battlefield through `act::act` (a
    /// `Cause::Create` move with `flags`), so its entry replacements run.
    fn create_on_bf(&mut self, card: u16, flags: u8) -> (ObjRef, Acted) {
        let bf = zone::battlefield(self.g.regions().n);
        let slot = self.next;
        self.next += 1;
        let ev = Event::zone_move(0, u32::from(slot), pack_dest(bf, Pos::Top), Cause::Create)
            .with_b(u32::from(card))
            .with_flags(flags);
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
        let inc = self.g.regions().slots[usize::from(slot)].incarnation;
        (
            ObjRef {
                slot,
                incarnation: inc,
            },
            r,
        )
    }

    fn add_dynamic_ce(&mut self, routine: u16, ctl: u8) {
        let k = (0..self.g.ce.len())
            .find(|&k| self.g.ce_free[k / 32] & (1 << (k % 32)) != 0)
            .expect("free ce record");
        let mut rec = CeRecord {
            src: 0,
            scope: ce_scope::NONE,
            routine,
            dur_kind: dur::END_OF_TURN,
            ..CeRecord::ZERO
        };
        rec.set_controller(ctl);
        let mut payload = [0u16; RECORD_WORDS];
        assert!(record_to_words(&rec, &mut payload));
        let ev = Event::new(K::CeAdd, 0).with_a(0).with_c(k as u32);
        let mut pcx = PullCx::new(&Book, &mut *self.x);
        let armed = gx_alloc::check::arm();
        act::act::<J, FullRing, St>(
            &mut self.g,
            &mut self.d,
            &mut self.log,
            &mut pcx,
            &[ev],
            &[],
            &payload,
        )
        .unwrap();
        assert_eq!(armed.disarm(), 0, "CeAdd allocated");
    }

    fn index_where(&mut self, d: &Decision, want: impl Fn(u32) -> bool) -> Option<u16> {
        let (posing, kind, count) = (d.frame, d.kind, d.count);
        self.with(|cx| {
            let f = cx.frame(posing)?;
            (0..u32::from(count))
                .find(|&i| legal::nth(cx, f, kind, i).is_some_and(&want))
                .map(|i| i as u16)
        })
    }

    fn counters(&mut self, si: usize, kind: u8) -> u32 {
        let r = self.g.regions();
        counters_in(r.counter_spill, &r.slots[si], kind)
    }
}

/// CR 614.12 + CR 613.1d/f: "Artifacts are creatures" (Layer 4 `AddTypes`) +
/// "Creatures lose all abilities" (Layer 6 `RemoveAll`) suppresses an entering
/// non-creature Artifact's `CHOOSE_TYPE`, `TAPPED`, and own entry counters.
#[test]
fn layer4_add_creature_causes_creatures_lose_all_to_suppress_artifact_entry() {
    let mut w = W::new(101);
    let bf = zone::battlefield(4);
    let lib = zone::library(0);
    let _anim = w.card(ANIMATOR_AURA, 0, bf);
    let _hush = w.card(HUSH_AURA, 0, bf);

    let relic = w.card(RELIC_ENTRY, 0, lib);
    let acted = w.move_to_bf(relic);
    assert!(
        matches!(acted, Acted::Done { .. }),
        "Layer 4 AddTypes(CREATURE) + RemoveAll must suppress Artifact CHOOSE_TYPE (got {acted:?})"
    );
    let s = &w.g.slots[relic.slot as usize];
    assert_eq!(s.zone, bf);
    assert_eq!(
        s.status & status::TAPPED,
        0,
        "own TAPPED must be suppressed"
    );
    assert_eq!(
        w.counters(relic.slot as usize, counter::PLUS_ONE),
        0,
        "own entry counter must be suppressed"
    );
    assert_eq!(chosen_type(&mut *w.g, relic.slot as usize), None);
}

/// CR 614.12 + CR 613.1d/f: "Creatures are Enchantments" (Layer 4 `SetTypes`) +
/// "Creatures lose all abilities" (Layer 6 `RemoveAll`) preserves an entering
/// printed Creature's `CHOOSE_TYPE` entry choice.
#[test]
fn layer4_set_enchantment_prevents_creatures_lose_all_from_suppressing_creature_entry() {
    let mut w = W::new(103);
    let bf = zone::battlefield(4);
    let lib = zone::library(0);
    let _rune = w.card(RUNE_AURA, 0, bf);
    let _hush = w.card(HUSH_AURA, 0, bf);

    let beast = w.card(BEAST_ENTRY, 0, lib);
    let acted = w.move_to_bf(beast);
    assert!(
        matches!(acted, Acted::Suspended { .. }),
        "Layer 4 SetTypes(ENCHANTMENT) must prevent creature RemoveAll from suppressing entry (got {acted:?})"
    );
    let d = decision(w.step());
    assert_eq!((d.kind, d.seat), (DecisionKind::Choose, 0));
    let i = w
        .index_where(&d, |c| c == code(class::CHOOSE, u32::from(GOBLIN)))
        .expect("Goblin offered");
    let _ = w.apply(&d, i);
    assert_eq!(chosen_type(&mut *w.g, beast.slot as usize), Some(GOBLIN));
}

/// CR 614.12 + CR 613.1d/e/f: Layer 4 subtype additions ("Creatures are Goblins")
/// and Layer 5 colour changes ("Creatures are red") project before Layer 6
/// `RemoveAll` filters.
#[test]
fn layer4_subtype_and_layer5_colour_projection_applies_before_remove_all() {
    let bf = zone::battlefield(4);
    let lib = zone::library(0);

    let mut w = W::new(107);
    let _kin = w.card(KIN_AURA, 0, bf);
    let _goblin_hush = w.card(GOBLIN_HUSH, 0, bf);
    let beast = w.card(BEAST_ENTRY, 0, lib);
    let acted = w.move_to_bf(beast);
    assert!(
        matches!(acted, Acted::Done { .. }),
        "Layer 4 AddSubtypes(GOBLIN) + Goblin RemoveAll must suppress Merfolk entry (got {acted:?})"
    );
    assert_eq!(chosen_type(&mut *w.g, beast.slot as usize), None);

    let mut w2 = W::new(109);
    let _tint = w2.card(TINT_AURA, 0, bf);
    let _red_hush = w2.card(RED_HUSH, 0, bf);
    let beast2 = w2.card(BEAST_ENTRY, 0, lib);
    let acted2 = w2.move_to_bf(beast2);
    assert!(
        matches!(acted2, Acted::Done { .. }),
        "Layer 5 SetColors(RED) + Red RemoveAll must suppress colourless creature entry (got {acted2:?})"
    );
    assert_eq!(chosen_type(&mut *w2.g, beast2.slot as usize), None);
}

/// CR 114.4 + CR 614.12: a command-zone emblem carrying Layer-6 `Op::RemoveAll`
/// suppresses an entering creature's own entry choice.
#[test]
fn command_zone_emblem_remove_all_suppresses_entering_ability() {
    let mut w = W::new(113);
    let cmd = zone::command(4);
    let lib = zone::library(0);
    let _emblem = w.card(HUSH_EMBLEM, 0, cmd);

    let beast = w.card(BEAST_ENTRY, 0, lib);
    let acted = w.move_to_bf(beast);
    assert!(
        matches!(acted, Acted::Done { .. }),
        "command-zone emblem RemoveAll must suppress entering creature entry (got {acted:?})"
    );
    assert_eq!(chosen_type(&mut *w.g, beast.slot as usize), None);
}

/// CR 614.12 + CR 712.6d: (a) `enter_face::TAPPED` matches "Tapped creatures
/// lose all abilities", and (b) a transforming DFC entering transformed
/// (`face == 1`, front face MV = 4, back printed MV = 0) matches "Creatures
/// with mana value 4 or greater lose all abilities".
#[test]
fn entering_tapped_and_dfc_back_face_mana_value_checked_by_remove_all() {
    let bf = zone::battlefield(4);
    let lib = zone::library(0);

    let mut w = W::new(127);
    let _tapped_hush = w.card(TAPPED_HUSH, 0, bf);
    let beast = w.card(BEAST_ENTRY, 0, lib);
    let acted = w.move_to_bf_with(beast, enter_face::TAPPED);
    assert!(
        matches!(acted, Acted::Done { .. }),
        "enter_face::TAPPED must match Tapped RemoveAll (got {acted:?})"
    );
    assert_eq!(chosen_type(&mut *w.g, beast.slot as usize), None);

    let beast_untapped = w.card(BEAST_ENTRY, 0, lib);
    assert!(
        matches!(w.move_to_bf(beast_untapped), Acted::Suspended { .. }),
        "untapped entering creature must still prompt under Tapped RemoveAll"
    );

    let mut w2 = W::new(131);
    let _big_hush = w2.card(BIG_MV_HUSH, 0, bf);
    let dfc = w2.card(SHIFT_DFC, 0, lib);
    let acted2 = w2.move_to_bf_with(dfc, 1 | enter_face::TRANSFORMED);
    assert!(
        matches!(acted2, Acted::Done { .. }),
        "transforming DFC back face must use front face MV 4 for RemoveAll (got {acted2:?})"
    );
    assert_eq!(chosen_type(&mut *w2.g, dfc.slot as usize), None);
}

/// CR 614.12: a created permanent that enters tapped (`CREATE_TAPPED`) is
/// projected tapped, so "Tapped creatures lose all abilities" removes its own
/// entry choice; an untapped creation still gets it.
#[test]
fn created_tapped_permanent_matches_tapped_remove_all() {
    let mut w = W::new(137);
    let _tapped_hush = w.card(TAPPED_HUSH, 0, zone::battlefield(4));
    let (beast, acted) = w.create_on_bf(BEAST_ENTRY, enter_face::CREATE_TAPPED);
    assert!(
        matches!(acted, Acted::Done { .. }),
        "a created-tapped permanent must match Tapped RemoveAll (got {acted:?})"
    );
    assert_eq!(chosen_type(&mut *w.g, beast.slot as usize), None);

    let (_, acted) = w.create_on_bf(BEAST_ENTRY, 0);
    assert!(
        matches!(acted, Acted::Suspended { .. }),
        "an untapped creation must still prompt (got {acted:?})"
    );
}

/// CR 614.12 + CR 613.1b/f + CR 613.6: Layer 2 control change + controller-scoped
/// `RemoveAll`, earlier Layer 6 keyword grant + keyword-scoped `RemoveAll`,
/// dynamic non-static `CeRecord` (`scope == NONE`), and multi-part CR 613.6 static.
#[test]
fn layer2_control_layer6_keyword_dynamic_ce_and_multipart_project_before_remove_all() {
    let bf = zone::battlefield(4);
    let lib = zone::library(0);

    let mut w = W::new(137);
    let _seize = w.card(SEIZE_AURA, 0, bf);
    let _foe_hush = w.card(FOE_HUSH, 0, bf);
    let beast = w.card(BEAST_ENTRY, 0, lib);
    let acted = w.move_to_bf(beast);
    assert!(
        matches!(acted, Acted::Done { .. }),
        "Layer 2 control change to Seat 1 must make Seat 0's creature match FOE_HUSH (got {acted:?})"
    );
    assert_eq!(chosen_type(&mut *w.g, beast.slot as usize), None);

    let mut w2 = W::new(139);
    let _wing = w2.card(WING_AURA, 0, bf);
    let _wing_hush = w2.card(WING_HUSH, 0, bf);
    let beast2 = w2.card(BEAST_ENTRY, 0, lib);
    let acted2 = w2.move_to_bf(beast2);
    assert!(
        matches!(acted2, Acted::Done { .. }),
        "earlier Layer 6 AddKeywords(FLYING) + flying RemoveAll must suppress entry (got {acted2:?})"
    );
    assert_eq!(chosen_type(&mut *w2.g, beast2.slot as usize), None);

    let mut w3 = W::new(149);
    let _hush = w3.card(HUSH_AURA, 0, bf);
    w3.add_dynamic_ce(ANIMATOR_R, 0);
    let relic = w3.card(RELIC_ENTRY, 0, lib);
    let acted3 = w3.move_to_bf(relic);
    assert!(
        matches!(acted3, Acted::Done { .. }),
        "dynamic CeRecord AddTypes(CREATURE) + RemoveAll must suppress Artifact entry (got {acted3:?})"
    );
    assert_eq!(chosen_type(&mut *w3.g, relic.slot as usize), None);

    let mut w4 = W::new(151);
    let _multi = w4.card(MULTI_HUSH, 0, bf);
    let beast4 = w4.card(BEAST_ENTRY, 0, lib);
    let acted4 = w4.move_to_bf(beast4);
    assert!(
        matches!(acted4, Acted::Done { .. }),
        "multi-part CR 613.6 SetTypes(ENCHANTMENT)+RemoveAll must still suppress creature entry (got {acted4:?})"
    );
    assert_eq!(chosen_type(&mut *w4.g, beast4.slot as usize), None);
}

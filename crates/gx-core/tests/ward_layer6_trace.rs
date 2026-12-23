//! Ward read by tracing the real layer-6 walk, not replaying it (#1577,
//! #1578, CR 613.1f, 613.6, 613.8a): a grant's filter sees the characteristics
//! the walk holds when it applies, a multi-part effect applies to the member
//! set it fixed in its first layer, and a source the replay would strip is
//! only a loss of ward while it really applies (a command-zone emblem's grant
//! outlives a newer battlefield remove-all).

gx_alloc::install!();

use gx_compile::layout::types::{ARTIFACT, CREATURE, ENCHANTMENT};
use gx_core::control::{Ctx, Env, StepError, StoreRng};
use gx_core::trigger::keyword::{is_ward, ward_on_targets, ward_pips};
use gx_prog::filter::{self as pf, Atom, atom, cmp};
use gx_prog::spell::{GENERIC, Pips};
use gx_state::event::emit::stack_word;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::NoJournal;
use gx_state::scratch::n4::Scratch;
use gx_state::store::{ObjRef, n4};
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::ce::part::{Face, Filter, Op, Part, Program, Rel, Static, layer};
use gx_view::chars::{WARD_ARG, kw};

/// The compact ward {n} cost (CR 702.21a).
fn ward(n: u8) -> Pips {
    let mut p = [0u8; 8];
    p[GENERIC] = n;
    p
}

const PLAIN_CREATURE: u16 = 1;
const WARD2_CREATURE: u16 = 2;
const POWER4_CREATURE: u16 = 3;
const GRANT_WARD1: u16 = 10;
const GRANT_BIG: u16 = 11;
const SHRINK: u16 = 12;
const GRANT_FLYERS: u16 = 13;
const FLY_GRANT: u16 = 14;
const EMBLEM_GRANT: u16 = 15;
const MASS_STRIP: u16 = 16;
const MULTI_ARTIFACT: u16 = 17;
const UNARTIFACT: u16 = 18;
const REMOVE_ALL_CREATURES: u16 = 19;
const STACK_BOLT: u16 = 20;
const FLYER_CREATURE: u16 = 21;
const LOSE_FLYING: u16 = 22;

const R_GRANT1: u16 = 100;
const R_GRANT_BIG: u16 = 101;
const R_SHRINK: u16 = 102;
const R_GRANT_FLYERS: u16 = 103;
const R_FLY_GRANT: u16 = 104;
const R_EMBLEM: u16 = 105;
const R_MULTI: u16 = 106;
const R_UNARTIFACT: u16 = 107;
const R_REM_ALL: u16 = 108;
const R_LOSE_FLYING: u16 = 109;

const fn st(routine: u16, parts: u8) -> [Static; 1] {
    [Static {
        routine,
        parts,
        zones: 0,
    }]
}

const S_GRANT1: [Static; 1] = st(R_GRANT1, 1);
const S_GRANT_BIG: [Static; 1] = st(R_GRANT_BIG, 1);
const S_SHRINK: [Static; 1] = st(R_SHRINK, 1);
const S_GRANT_FLYERS: [Static; 1] = st(R_GRANT_FLYERS, 1);
const S_FLY_GRANT: [Static; 1] = st(R_FLY_GRANT, 1);
const S_EMBLEM: [Static; 1] = st(R_EMBLEM, 1);
const S_MULTI: [Static; 1] = st(R_MULTI, 2);
const S_UNARTIFACT: [Static; 1] = st(R_UNARTIFACT, 1);
const S_LOSE_FLYING: [Static; 1] = st(R_LOSE_FLYING, 1);
const S_REM_ALL: [Static; 1] = st(R_REM_ALL, 1);

fn power_is(cmp: u8, value: i16) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    f.atoms[0] = Atom {
        kind: atom::POWER,
        cmp,
        value,
        clauses: 0,
    };
    f.atoms_n = 1;
    f.with_reads()
}

fn has_keyword(k: u64) -> pf::Filter {
    let mut f = pf::Filter::ANY;
    let m = 1u128 << (pf::sig::KEYWORDS + k.trailing_zeros());
    f.clauses[0] = pf::Clause {
        mask: m,
        want: m,
        patch: pf::patch::NONE,
    };
    f.n = 1;
    f.with_reads()
}

struct Book {
    big: pf::Filter,
    flyers: pf::Filter,
}

impl Book {
    fn new() -> Self {
        Self {
            big: power_is(cmp::GE, 4),
            flyers: has_keyword(kw::FLYING),
        }
    }
}

const fn filter(types_any: u16, ctl: Rel) -> Filter {
    Filter {
        self_only: false,
        types_any,
        ctl,
        other: false,
        attached: false,
    }
}

fn ward_part(n: u64, filter: Filter) -> Part {
    Part {
        ext: 0,
        layer: layer::L6,
        op: Op::AddKeywords,
        arg: kw::WARD | (n << WARD_ARG),
        p: 0,
        t: 0,
        from_regs: false,
        cda: false,
        filter,
    }
}

impl Program for Book {
    fn face(&self, card: u16, _: u8) -> Face {
        let creature = |power, toughness, keywords| Face {
            types: CREATURE,
            power,
            toughness,
            keywords,
            ..Face::default()
        };
        match card {
            PLAIN_CREATURE => creature(2, 2, 0),
            WARD2_CREATURE => creature(2, 2, kw::WARD),
            POWER4_CREATURE => creature(4, 4, 0),
            FLYER_CREATURE => creature(2, 2, kw::FLYING),
            // An emblem: a command-zone object with no card types (CR 114.3).
            EMBLEM_GRANT => Face::default(),
            GRANT_WARD1 | GRANT_BIG | SHRINK | GRANT_FLYERS | FLY_GRANT | MASS_STRIP
            | MULTI_ARTIFACT | UNARTIFACT | REMOVE_ALL_CREATURES | LOSE_FLYING => Face {
                types: ENCHANTMENT,
                ..Face::default()
            },
            _ => Face::default(),
        }
    }

    fn ward_cost(&self, card: u16, _: u8) -> Pips {
        if card == WARD2_CREATURE {
            ward(2)
        } else {
            [0; 8]
        }
    }

    fn statics(&self, card: u16, _: u8) -> &[Static] {
        match card {
            GRANT_WARD1 => &S_GRANT1,
            GRANT_BIG => &S_GRANT_BIG,
            SHRINK => &S_SHRINK,
            GRANT_FLYERS => &S_GRANT_FLYERS,
            FLY_GRANT => &S_FLY_GRANT,
            EMBLEM_GRANT => &S_EMBLEM,
            MULTI_ARTIFACT => &S_MULTI,
            UNARTIFACT => &S_UNARTIFACT,
            LOSE_FLYING => &S_LOSE_FLYING,
            MASS_STRIP => &S_REM_ALL,
            _ => &[],
        }
    }

    fn has_part_filters(&self) -> bool {
        true
    }

    fn part_filter(&self, routine: u16, part: u8) -> Option<&pf::Filter> {
        match (routine, part) {
            (R_GRANT_BIG, 0) => Some(&self.big),
            (R_GRANT_FLYERS, 0) => Some(&self.flyers),
            _ => None,
        }
    }

    fn part(&self, routine: u16, i: u8) -> Option<Part> {
        let yours = filter(CREATURE, Rel::You);
        let all = filter(CREATURE, Rel::Any);
        Some(match (routine, i) {
            (R_GRANT1, 0) => ward_part(1, yours),
            (R_GRANT_BIG, 0) => ward_part(1, yours),
            (R_GRANT_FLYERS, 0) => ward_part(1, yours),
            (R_EMBLEM, 0) => ward_part(1, filter(CREATURE, Rel::Opponent)),
            (R_SHRINK, 0) => Part {
                ext: 0,
                layer: layer::L7C,
                op: Op::ModPt,
                arg: 0,
                p: -2,
                t: -2,
                from_regs: false,
                cda: false,
                filter: all,
            },
            (R_FLY_GRANT, 0) => Part {
                ext: 0,
                layer: layer::L6,
                op: Op::AddKeywords,
                arg: kw::FLYING,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: yours,
            },
            // CR 613.6: the effect's member set is fixed by its first part
            // (layer 4), and its later part (layer 6) applies to that set.
            (R_MULTI, 0) => Part {
                ext: 0,
                layer: layer::L4,
                op: Op::AddTypes,
                arg: u64::from(ARTIFACT),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: yours,
            },
            (R_MULTI, 1) => ward_part(
                1,
                Filter {
                    types_any: ARTIFACT,
                    ..filter(ARTIFACT, Rel::You)
                },
            ),
            (R_UNARTIFACT, 0) => Part {
                ext: 0,
                layer: layer::L4,
                op: Op::RemoveTypes,
                arg: u64::from(ARTIFACT),
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: all,
            },
            (R_LOSE_FLYING, 0) => Part {
                ext: 0,
                layer: layer::L6,
                op: Op::RemoveKeywords,
                arg: kw::FLYING,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: all,
            },
            (R_REM_ALL, 0) => Part {
                ext: 0,
                layer: layer::L6,
                op: Op::RemoveAll,
                arg: 0,
                p: 0,
                t: 0,
                from_regs: false,
                cda: false,
                filter: filter(0, Rel::You),
            },
            _ => return None,
        })
    }
}

struct World {
    g: Box<n4::Store>,
    d: Box<n4::Derived>,
    x: Box<Scratch>,
    book: Book,
    next_slot: u32,
}

impl World {
    fn new() -> Self {
        Self {
            g: Box::new(n4::Store::EMPTY),
            d: Box::new(n4::Derived::ZERO),
            x: Box::new(Scratch::ZERO),
            book: Book::new(),
            next_slot: 0,
        }
    }

    fn with<R>(
        &mut self,
        f: impl FnOnce(&mut Ctx<'_, '_, NoJournal, (), n4::Store, StoreRng>) -> R,
    ) -> R {
        let mut src = StoreRng;
        let mut log = ();
        let mut env = Env::new(&mut src, &self.book, &mut *self.x);
        let mut cx = Ctx::<NoJournal, (), n4::Store, StoreRng>::new(
            &mut *self.g,
            &mut *self.d,
            &mut log,
            &mut env,
        );
        f(&mut cx)
    }

    fn put_zone(&mut self, card: u16, seat: u8, to: u8) -> ObjRef {
        let slot = self.next_slot;
        self.next_slot += 1;
        let o = self.with(|cx| {
            let b = cx.batch().unwrap();
            let ev = Event::zone_move(b, slot, pack_dest(to, Pos::Bottom), Cause::Create)
                .with_b(u32::from(card));
            cx.emit_with(&ev, &[]).unwrap()
        });
        self.g.slots[usize::from(o.slot)].set_controller(seat);
        o
    }

    fn put_bf(&mut self, card: u16, seat: u8) -> ObjRef {
        let bf = zone::battlefield(n4::N);
        self.put_zone(card, seat, bf)
    }

    fn trigger_ward_on(&mut self, target: ObjRef, caster: u8) -> Result<Vec<Pips>, StepError> {
        self.trigger_ward_on_all(&[target], caster)
    }

    fn trigger_ward_on_all(
        &mut self,
        targets: &[ObjRef],
        caster: u8,
    ) -> Result<Vec<Pips>, StepError> {
        let slot = self.next_slot;
        self.next_slot += 1;
        self.with(|cx| {
            let b = cx.batch().unwrap();
            let to = pack_dest(zone::stack(4), Pos::Top);
            let ev = Event::zone_move(b, slot, to, Cause::Create).with_b(u32::from(STACK_BOLT));
            let o = cx.emit_with(&ev, &[]).unwrap();
            for (i, target) in targets.iter().enumerate() {
                let tw = Event::new(K::StackWord, b)
                    .with_a(o.to_u32())
                    .with_b(target.to_u32())
                    .with_c(stack_word::c(stack_word::TARGETS, i as u8, targets.len() as u8));
                cx.emit_with(&tw, &[]).unwrap();
            }
            ward_on_targets(cx, o, caster)
        })?;
        Ok((0..self.g.pending.len())
            .filter(|&i| self.g.pending_free[i / 32] & (1 << (i % 32)) == 0)
            .map(|i| {
                let ab = self.g.pending[i].ability;
                assert!(is_ward(ab), "expected ward trigger, got {ab:#x}");
                ward_pips(&self.book, ab)
            })
            .collect())
    }
}

/// CR 613.1f, 613.7: a layer-6 grant's power filter reads the power the walk
/// holds at layer 6, before a layer-7c -2/-2 (#1577). A printed 4/4 under a
/// -2/-2 is still 4 power at layer 6, so it gets ward {1}.
#[test]
fn power_filter_grant_reads_layer6_power() {
    let mut w = World::new();
    let big = w.put_bf(POWER4_CREATURE, 1);
    w.put_bf(GRANT_BIG, 1);
    w.put_bf(SHRINK, 1);
    assert_eq!(w.trigger_ward_on(big, 0), Ok(vec![ward(1)]));
}

/// CR 613.1f, 613.7: the converse. A printed 2/2 with ward {2} pumped to 4/4
/// in layer 7c is still 2 power at layer 6, so the same grant never applies
/// (#1577): no phantom ward {1}.
#[test]
fn power_pump_after_layer6_fires_no_phantom() {
    let mut w = World::new();
    let cat = w.put_bf(WARD2_CREATURE, 1);
    w.put_bf(GRANT_BIG, 1);
    w.put_bf(SHRINK, 1);
    // -2/-2 leaves the printed 2/2 at 0/0, still 2 power at layer 6.
    assert_eq!(w.trigger_ward_on(cat, 0), Ok(vec![ward(2)]));
}

/// CR 613.1f, 613.8a: a layer-6 grant whose filter reads flying depends on a
/// newer layer-6 flying grant (it changes the objects the ward grant reaches),
/// so the flying grant applies first and the ward grant reaches the creature
/// (#1577). A timestamp-order replay reads no flying and misses the ward.
#[test]
fn flying_filter_grant_waits_for_a_newer_flying_grant() {
    let mut w = World::new();
    let cat = w.put_bf(PLAIN_CREATURE, 1);
    w.put_bf(GRANT_FLYERS, 1);
    w.put_bf(FLY_GRANT, 1);
    assert_eq!(w.trigger_ward_on(cat, 0), Ok(vec![ward(1)]));
}

/// CR 613.1f, 613.8a: the "creatures with flying have ward" grant depends on
/// the newer flying loss (it changes who the grant reaches), so the loss
/// applies first and the grant never fires, whatever the timestamps.
#[test]
fn flying_filter_grant_after_a_newer_flying_loss_is_not_applied() {
    let mut w = World::new();
    let flyer = w.put_bf(FLYER_CREATURE, 1);
    w.put_bf(GRANT_FLYERS, 1);
    w.put_bf(LOSE_FLYING, 1);
    assert_eq!(w.trigger_ward_on(flyer, 0), Ok(Vec::new()));
}

/// CR 613.6: a multi-part effect's member set is fixed by its first part
/// (layer 4), so its layer-6 ward part applies to that set even when a later
/// layer-4 effect has taken the type away (#1577). The final entry is no
/// artifact, so a replay that re-tests the part's filter misses the ward.
#[test]
fn multi_part_member_set_fixed_in_layer4() {
    let mut w = World::new();
    let cat = w.put_bf(PLAIN_CREATURE, 1);
    w.put_bf(MULTI_ARTIFACT, 1);
    w.put_bf(UNARTIFACT, 1);
    assert_eq!(w.trigger_ward_on(cat, 0), Ok(vec![ward(1)]));
}

/// CR 114.4, 611.3a: a static's scope reaches battlefield objects only, so a
/// "your permanents lose all abilities" remove-all does not strip a
/// command-zone emblem's ward grant (#1578). The emblem grants an opponent's
/// creature ward {1} and survives the removal, which reaches only its own
/// controller's battlefield permanents.
#[test]
fn emblem_grant_survives_battlefield_remove_all() {
    let mut w = World::new();
    let cat = w.put_bf(PLAIN_CREATURE, 0);
    w.put_zone(EMBLEM_GRANT, 1, zone::command(n4::N));
    w.put_bf(MASS_STRIP, 1);
    assert_eq!(w.trigger_ward_on(cat, 1), Ok(vec![ward(1)]));
}

/// #1578: seventeen granting sources must fire seventeen triggers or stall,
/// never silently drop one at sixteen.
#[test]
fn seventeen_granting_sources_fire_or_stall_never_drop() {
    let mut w = World::new();
    let cat = w.put_bf(PLAIN_CREATURE, 1);
    for _ in 0..17 {
        w.put_bf(GRANT_WARD1, 1);
    }
    match w.trigger_ward_on(cat, 0) {
        Ok(v) => assert_eq!(v.len(), 17, "every grant fires"),
        Err(e) => assert!(
            matches!(e, StepError::Stall(_)),
            "a full ward list is a counted stall, got {e:?}"
        ),
    }
}

/// CR 702.21a, 113.7, #6576: a spell with as many targets as a run holds fires the ward
/// of each of them, its source that permanent. One list for all targets was full at the
/// seventeenth, and the game ended as the spell was cast.
#[test]
fn every_one_of_thirty_two_targets_fires_its_ward() {
    for n in [1, 16, 17, 32] {
        let mut w = World::new();
        let cats: Vec<ObjRef> = (0..n).map(|_| w.put_bf(WARD2_CREATURE, 1)).collect();
        assert_eq!(w.trigger_ward_on_all(&cats, 0), Ok(vec![ward(2); n]), "{n} targets");
        let sources: Vec<u32> = (0..n).map(|i| w.g.pending[i].source).collect();
        let want: Vec<u32> = cats.iter().map(|c| c.to_u32()).collect();
        assert_eq!(sources, want, "{n} targets: each trigger's source");
    }
}

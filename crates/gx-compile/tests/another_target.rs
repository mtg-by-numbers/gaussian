//! "Another target" (CR 115.3, 601.2c): a later target's filter that excludes an
//! earlier target of the same spell compiles to the `TARGET_REF` atom, and every
//! shape that is not "an earlier target" keeps its refusal. Invented cards only.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile_with, compile_x, fills};
use gx_compile::layout;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_prog::filter::{atom, cmp, needs};

const SAME: &str = "engine:filter same object relation";
const SITE: &str = "engine:filter same object site";
const FORWARD: &str = "engine:filter same object forward target";

fn another(i: u8) -> Filter {
    Filter::Not(Box::new(Filter::SameObject(ObjRef::Target(i))))
}

fn creature(extra: Option<Filter>) -> Target {
    let mut parts = vec![Filter::Type(CardType::Creature)];
    parts.extend(extra);
    Target {
        kind: TargetKind::Object(Zone::Battlefield),
        filter: Filter::AllOf(parts),
        players: Players::All,
    }
}

fn sorcery(targets: Vec<Target>) -> Card {
    Card {
        lights: 0,
        stickers: None,
        types: vec![CardType::Sorcery],
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        cost: Some(ManaCost {
            pips: [0, 0, 1, 0, 0, 0],
            generic: 1,
            ..ManaCost::default()
        }),
        pt: None,
        abilities: vec![Ability::Spell(Body {
            targets,
            effects: vec![
                Effect::Destroy(ObjSet::One(ObjRef::Target(0))),
                Effect::Destroy(ObjSet::One(ObjRef::Target(1))),
            ],
            ..Default::default()
        })],
        paragraphs: Vec::new(),
    }
}

fn compiled(targets: Vec<Target>) -> Result<layout::Row, String> {
    layout::compile(&sorcery(targets), &Subtypes::default())
}

/// CR 115.3: "target creature ... another target creature" excludes the first
/// target from the second's candidates: one `NE` atom on target 0, and the first
/// target's filter reads nothing.
#[test]
fn the_second_target_excludes_the_first() {
    let row = compiled(vec![creature(None), creature(Some(another(0)))]).expect("compiles");
    let (a, b) = (&row.targets[0].filter, &row.targets[1].filter);
    assert_eq!(a.needs & needs::TARGETS, 0);
    assert_ne!(b.needs & needs::TARGETS, 0);
    let atoms = &b.atoms[..usize::from(b.atoms_n)];
    assert!(
        atoms
            .iter()
            .any(|x| (x.kind, x.cmp, x.value) == (atom::TARGET_REF, cmp::NE, 0)),
        "{atoms:?}"
    );
}

/// The third target may exclude either earlier one: the value names which.
#[test]
fn the_third_target_excludes_the_second() {
    let row = compiled(vec![
        creature(None),
        creature(Some(another(0))),
        creature(Some(another(1))),
    ])
    .expect("compiles");
    let c = &row.targets[2].filter;
    let atoms = &c.atoms[..usize::from(c.atoms_n)];
    assert!(
        atoms
            .iter()
            .any(|x| (x.kind, x.cmp, x.value) == (atom::TARGET_REF, cmp::NE, 1))
    );
}

/// CR 601.2c: targets are announced in order, so a filter names only an earlier
/// one. Itself, and a later target nested in anything but a top-level
/// `Not(SameObject)` conjunct, still refuse, by their own reason.
#[test]
fn a_target_that_is_not_earlier_refuses() {
    let own = compiled(vec![creature(None), creature(Some(another(1)))]);
    assert_eq!(own.err().as_deref(), Some(FORWARD));
    let nested = Filter::AnyOf(vec![another(1), Filter::Type(CardType::Land)]);
    let later = compiled(vec![creature(Some(nested)), creature(None)]);
    assert_eq!(later.err().as_deref(), Some(FORWARD));
    let bare = Filter::SameObject(ObjRef::Target(1));
    let later = compiled(vec![creature(Some(bare)), creature(None)]);
    assert_eq!(later.err().as_deref(), Some(FORWARD));
}

/// CR 115.3, 601.2c: the release may write the distinctness of two target words
/// on the earlier one ("another" excludes a later target). It is the same rule
/// as the later one's exclusion of the earlier, tested once at the later choice:
/// the earlier target reads nothing, the later one gets the `NE` atom.
#[test]
fn a_forward_exclusion_moves_to_the_later_target() {
    let row = compiled(vec![creature(Some(another(1))), creature(None)]).expect("compiles");
    let (a, b) = (&row.targets[0].filter, &row.targets[1].filter);
    assert_eq!(a.needs & needs::TARGETS, 0);
    let atoms = &b.atoms[..usize::from(b.atoms_n)];
    assert_eq!(
        atoms
            .iter()
            .filter(|x| (x.kind, x.cmp, x.value) == (atom::TARGET_REF, cmp::NE, 0))
            .count(),
        1,
        "{atoms:?}"
    );
    // Written on both, it is still one atom on the later target.
    let both =
        compiled(vec![creature(Some(another(1))), creature(Some(another(0)))]).expect("compiles");
    let b = &both.targets[1].filter;
    let atoms = &b.atoms[..usize::from(b.atoms_n)];
    let n = atoms.iter().filter(|x| x.kind == atom::TARGET_REF).count();
    assert_eq!(n, 1, "{atoms:?}");
}

/// Only the first four targets can be read back (`FilterCx::targets` holds four).
#[test]
fn a_fifth_or_later_target_cannot_be_named() {
    let f = another(4);
    let site = Site::Other;
    let r = compile_with(&f, site, &Subtypes::default(), fills::TARGET);
    assert_eq!(r.err().as_deref(), Some(SAME));
    let mut ts = vec![creature(None); 6];
    ts[5] = creature(Some(another(4)));
    assert_eq!(compiled(ts).err().as_deref(), Some(SAME));
}

/// A site whose engine does not fill the earlier targets refuses, whatever the
/// index: `compile` fills none. A routine's filter operand ([`compile_x`]) fills
/// them from the resolving object (CR 608.2b), so "each other than target 0"
/// compiles there to the `TARGET_REF` atom.
#[test]
fn a_site_that_fills_no_targets_refuses() {
    let f = another(0);
    let st = Subtypes::default();
    for site in [Site::SpellTarget, Site::Other, Site::Routine, Site::Combat] {
        let r = gx_compile::filter::compile(&f, site, &st);
        assert_eq!(r.err().as_deref(), Some(SITE), "{site:?}");
    }
    let pf = compile_x(&f, Site::Routine, &st).expect("a routine reads the targets");
    assert_ne!(pf.needs & needs::TARGETS, 0);
    let atoms = &pf.atoms[..usize::from(pf.atoms_n)];
    assert!(
        atoms
            .iter()
            .any(|x| (x.kind, x.cmp, x.value) == (atom::TARGET_REF, cmp::NE, 0)),
        "{atoms:?}"
    );
    // A fifth target still cannot be read back.
    assert_eq!(
        compile_x(&another(4), Site::Routine, &st).err().as_deref(),
        Some(SAME)
    );
}

/// "Its controller sacrifices a land other than it" (CR 115.3, 701.21a): a
/// sacrifice over a set that excludes target 0 compiles, the choice's filter
/// reading the resolving object's target.
#[test]
fn a_sacrifice_set_that_excludes_a_target_compiles() {
    use gx_ir::filter::{PlayerRef, PlayerSet};
    let set = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Permanent,
            Filter::AllOf(vec![Filter::Type(CardType::Land), another(0)]),
        ]),
    };
    let mut card = sorcery(vec![creature(None)]);
    card.abilities = vec![Ability::Spell(Body {
        targets: vec![creature(None)],
        effects: vec![
            Effect::Destroy(ObjSet::One(ObjRef::Target(0))),
            Effect::Sacrifice {
                players: PlayerSet::One(PlayerRef::ControllerOf(ObjRef::Target(0))),
                set,
                one: true,
            },
        ],
        ..Default::default()
    })];
    layout::compile(&card, &Subtypes::default()).expect("compiles");
}

//! Compilation of `Filter::AttachedTo(ObjRef)` (CR 301.5, 303.4, 115.3,
//! 608.2c): source and target forms, negation, site gating, forward-ref
//! refusal, static program scopes, and routine target-read tracking.

gx_alloc::install!();

use gx_compile::filter::{Site, Subtypes, compile, compile_with, fills, type_bit};
use gx_compile::{layout, statics};
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::change::Change;
use gx_ir::cost::ManaCost;
use gx_ir::effect::{Body, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope as IrScope, StaticAbility};
use gx_prog::filter::{self as pf, Candidate, FilterCx, atom, atom::host, cmp, needs, sig};
use gx_prog::op::spec::facet;

fn aura_cand(attached_to: u32) -> Candidate {
    Candidate {
        sig: 1u128 << (sig::TYPES + type_bit(CardType::Enchantment)),
        attached_to,
        ..Candidate::default()
    }
}

#[test]
fn attached_to_source_compiles_pos_and_neg_and_evaluates() {
    let st = Subtypes::default();
    let (host, other) = (0x0001_0005, 0x0001_0006);
    let cx = FilterCx { source: host, ..FilterCx::default() };

    let pos_ir = Filter::AllOf(vec![Filter::Type(CardType::Enchantment), Filter::AttachedTo(ObjRef::Source)]);
    let pos = compile_with(&pos_ir, Site::Other, &st, fills::SCOPE).expect("positive compiles");
    assert_eq!((pos.atoms_n, pos.atoms[0].kind, pos.atoms[0].cmp, pos.needs), (1, atom::ATTACHED_TO_SOURCE, cmp::EQ, needs::ATTACHED));
    assert_ne!(pos.self_reads & facet::ATTACH, 0);
    assert_ne!(pos.ctx_reads & facet::ZONE, 0);
    assert!(pf::test(&pos, &aura_cand(host), &cx));
    assert!(!pf::test(&pos, &aura_cand(other), &cx));
    assert!(!pf::test(&pos, &aura_cand(0), &cx));

    let neg_ir = Filter::AllOf(vec![Filter::Type(CardType::Enchantment), Filter::Not(Box::new(Filter::AttachedTo(ObjRef::Source)))]);
    let neg = compile_with(&neg_ir, Site::Other, &st, fills::SCOPE).expect("negated compiles");
    assert_eq!((neg.atoms[0].kind, neg.atoms[0].cmp), (atom::ATTACHED_TO_SOURCE, cmp::NE));
    assert!(!pf::test(&neg, &aura_cand(host), &cx));
    assert!(pf::test(&neg, &aura_cand(other), &cx));
    assert!(pf::test(&neg, &aura_cand(0), &cx));
}

#[test]
fn attached_to_target_compiles_at_target_and_routine_and_refuses_elsewhere() {
    let st = Subtypes::default();
    let ir = Filter::AttachedTo(ObjRef::Target(0));

    let at_target = compile_with(&ir, Site::SpellTarget, &st, fills::TARGET).expect("target site");
    assert_eq!((at_target.atoms[0].kind, at_target.atoms[0].cmp, at_target.atoms[0].value), (atom::ATTACHED_TO_TARGET, cmp::EQ, 0));
    assert_eq!(at_target.needs, needs::ATTACHED | needs::TARGETS);
    assert_eq!(compile_with(&ir, Site::Routine, &st, fills::ROUTINE).unwrap().atoms[0].kind, atom::ATTACHED_TO_TARGET);

    let cx = FilterCx { targets: [0x0001_0009, 0, 0, 0], ..FilterCx::default() };
    assert!(pf::test(&at_target, &aura_cand(0x0001_0009), &cx));
    assert!(!pf::test(&at_target, &aura_cand(0x0001_000a), &cx));
    assert!(!pf::test(&at_target, &aura_cand(0), &cx));

    assert_eq!(compile(&ir, Site::Other, &st).unwrap_err(), "engine:filter same object site");
    assert_eq!(compile_with(&ir, Site::Static, &st, fills::SCOPE).unwrap_err(), "engine:filter same object site");
    assert_eq!(
        compile_with(&Filter::AttachedTo(ObjRef::Target(4)), Site::Routine, &st, fills::ROUTINE).unwrap_err(),
        "engine:filter attached to target"
    );
    assert_eq!(compile(&Filter::AttachedTo(ObjRef::SourceCard), Site::Other, &st).unwrap_err(), "engine:filter attached to atom");
}

#[test]
fn static_scope_and_spell_targets_handle_attached_to() {
    let st = Subtypes::default();
    let ab = StaticAbility {
        scope: IrScope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![Filter::Type(CardType::Enchantment), Filter::AttachedTo(ObjRef::Source)]),
        }),
        changes: vec![Change::GrantKeyword(Keyword::Hexproof)],
        cond: None,
    };
    let mut checks = Vec::new();
    let row = statics::row(&ab, &st, &mut checks).expect("static compiles");
    let pf = row.parts[0].scope.prog.expect("uses program filter");
    assert!(pf.reads_attached());
    assert_eq!(pf.atoms[0].kind, atom::ATTACHED_TO_SOURCE);

    let bf = |filter: Filter| Target { kind: TargetKind::Object(Zone::Battlefield), filter, players: Players::All };
    let spell = |targets: Vec<Target>, filter: Filter| Card { lights: 0, stickers: None, paragraphs: Vec::new(),
        types: vec![CardType::Sorcery],
        supertypes: Vec::new(),
        subtypes: Vec::new(),
        cost: Some(ManaCost { pips: [0, 0, 0, 0, 1, 0], generic: 1, ..ManaCost::default() }),
        pt: None,
        abilities: vec![Ability::Spell(Body {
            targets,
            effects: vec![Effect::Destroy(ObjSet::Zone { zone: Zone::Battlefield, players: None, filter })],
            ..Body::default()
        })],
    };

    // Routine reads Target(0) solely via Filter::AttachedTo(Target(0)).
    let ok = spell(
        vec![bf(Filter::Type(CardType::Creature))],
        Filter::AllOf(vec![Filter::Type(CardType::Enchantment), Filter::AttachedTo(ObjRef::Target(0))]),
    );
    assert_eq!(layout::compile(&ok, &st).expect("destroys attached").targets.len(), 1);

    // Target 1 attached to target 0 compiles; forward ref target 0 -> target 0 refuses.
    let pair = spell(
        vec![
            bf(Filter::Type(CardType::Creature)),
            bf(Filter::AllOf(vec![Filter::Type(CardType::Enchantment), Filter::AttachedTo(ObjRef::Target(0))])),
        ],
        Filter::SameObject(ObjRef::Target(1)),
    );
    let t1 = &layout::compile(&pair, &st).expect("pair compiles").targets[1].filter;
    assert_eq!((t1.atoms[0].kind, t1.atoms[0].value), (atom::ATTACHED_TO_TARGET, 0));

    let fwd = spell(vec![bf(Filter::AttachedTo(ObjRef::Target(0)))], Filter::SameObject(ObjRef::Target(0)));
    assert!(layout::compile(&fwd, &st).is_err());
}

/// CR 301.5, 303.4, 613: `AttachedToMatching` is one `HOST` atom over the host's
/// fact bits (types, control, attacking): an Aura on a creature you control
/// matches only a host with all of them; the negation is the complement.
#[test]
fn attached_to_matching_compiles_to_one_host_atom() {
    let st = Subtypes::default();
    let cx = FilterCx::default();
    let on = |h: u8| Candidate { host: h, ..Candidate::default() };
    let creature_you = Filter::AllOf(vec![
        Filter::Permanent,
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::You),
    ]);
    let ir = Filter::AttachedToMatching(Box::new(creature_you));
    let f = compile_with(&ir, Site::SpellTarget, &st, fills::TARGET).expect("target site");
    let a = f.atoms[0];
    let want = host::CREATURE | host::YOU;
    assert_eq!((f.atoms_n, a.kind, a.cmp, a.value), (1, atom::HOST, cmp::EQ, i16::from(want)));
    assert_eq!(f.needs, needs::COUNTERS);
    assert!(f.reads_host());
    assert!(pf::test(&f, &on(want | host::ATTACKING), &cx));
    assert!(!pf::test(&f, &on(host::CREATURE | host::OPPONENT), &cx), "another seat's creature");
    assert!(!pf::test(&f, &on(host::LAND | host::YOU), &cx), "a land");
    assert!(!pf::test(&f, &on(0), &cx), "not attached");
    let neg = Filter::Not(Box::new(ir));
    let n = compile_with(&neg, Site::SpellTarget, &st, fills::TARGET).expect("negated");
    assert_eq!(n.atoms[0].cmp, cmp::NE);
    assert!(pf::test(&n, &on(host::LAND | host::YOU), &cx));
    assert!(!pf::test(&n, &on(want), &cx));
    // "An attacking creature an opponent controls".
    let opp = Filter::AttachedToMatching(Box::new(Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::Opponent),
        Filter::Attacking,
    ])));
    let o = compile_with(&opp, Site::SpellTarget, &st, fills::TARGET).expect("opponent");
    assert_eq!(o.atoms[0].value, i16::from(host::CREATURE | host::OPPONENT | host::ATTACKING));
}

/// A host filter outside the fact bits (a subtype, a disjunction, no test at
/// all) refuses `engine:host filter`; a site that does not fill the host
/// byte refuses by the counters' site name.
#[test]
fn attached_to_matching_refuses_what_the_host_bits_cannot_say() {
    let st = Subtypes::default();
    let creature = || Filter::Type(CardType::Creature);
    for host_filter in [
        Filter::Subtype("Elf".into()),
        Filter::AnyOf(vec![creature(), Filter::Type(CardType::Land)]),
        Filter::AllOf(vec![creature(), Filter::Tapped]),
    ] {
        let ir = Filter::AttachedToMatching(Box::new(host_filter.clone()));
        let e = compile_with(&ir, Site::SpellTarget, &st, fills::TARGET).unwrap_err();
        assert_eq!(e, "engine:host filter", "{host_filter:?}");
    }
    let ir = Filter::AttachedToMatching(Box::new(creature()));
    assert_eq!(
        compile_with(&ir, Site::Other, &st, fills::COMBAT).unwrap_err(),
        "engine:counter filter site"
    );
}

/// CR 509.3a, 603.2, 303.4, 608.2h: "attached to" the event's object or the source's host is one
/// atom each; a candidate attached to a third object matches neither, and the host form only
/// compiles in a routine (the host is read from the resolving ability's context).
#[test]
fn attached_to_a_named_object_compiles_to_one_atom() {
    let st = Subtypes::default();
    let ev = Filter::AttachedTo(ObjRef::EventSubject);
    let f = compile_with(&ev, Site::Routine, &st, fills::ROUTINE).expect("event object");
    assert_eq!((f.atoms_n, f.atoms[0].kind, f.atoms[0].cmp), (1, atom::ATTACHED_TO_EVENT_OBJECT, cmp::EQ));
    assert!(f.needs & needs::ATTACHED != 0);
    let cx = FilterCx { event_object: 0x0001_0009, ..FilterCx::default() };
    assert!(pf::test(&f, &aura_cand(0x0001_0009), &cx));
    assert!(!pf::test(&f, &aura_cand(0x0001_000a), &cx), "attached to a third creature");
    assert!(!pf::test(&f, &aura_cand(0), &cx));

    let host = Filter::AttachedTo(ObjRef::AttachedToSourceLki);
    let h = compile_with(&host, Site::Routine, &st, fills::ROUTINE).expect("host");
    assert_eq!((h.atoms[0].kind, h.atoms[0].cmp, h.atoms[0].value), (atom::HOST_REF, cmp::EQ, pf::host_ref::ATTACHED_TO_HOST));
    assert!(h.reads_host_ref() && h.needs & needs::ATTACHED != 0);
    let hx = FilterCx { host: pf::host_ref::HostRef { obj: 0x0001_0009, ..pf::host_ref::HostRef::EMPTY }, ..FilterCx::default() };
    assert!(pf::test(&h, &aura_cand(0x0001_0009), &hx));
    assert!(!pf::test(&h, &aura_cand(0x0001_000a), &hx));
    let n = compile_with(&Filter::Not(Box::new(host.clone())), Site::Routine, &st, fills::ROUTINE).unwrap();
    assert!(pf::test(&n, &aura_cand(0x0001_000a), &hx));
    assert_eq!(compile_with(&host, Site::SpellTarget, &st, fills::TARGET).unwrap_err(), "engine:filter attached to atom");
}

/// CR 301.5, 303.4: "attached to a permanent" holds for a permanent host of any
/// controller (both control bits), not for an unattached candidate or a player host.
#[test]
fn attached_to_a_permanent_takes_a_host_of_either_side() {
    let st = Subtypes::default();
    let cx = FilterCx::default();
    let on = |h: u8| Candidate { host: h, ..Candidate::default() };
    let ir = Filter::AttachedToMatching(Box::new(Filter::Permanent));
    let f = compile_with(&ir, Site::SpellTarget, &st, fills::TARGET).expect("any permanent");
    assert_eq!(f.atoms[0].value, i16::from(host::CONTROL));
    assert!(pf::test(&f, &on(host::YOU | host::LAND), &cx));
    assert!(pf::test(&f, &on(host::OPPONENT | host::CREATURE), &cx));
    assert!(!pf::test(&f, &on(0), &cx), "attached to a player or nothing");
}

/// CR 301.5, 303.4, 608.2h, 115.3: "a permanent other than the one target `i` is
/// attached to" is one `TARGET_HOST` atom, at a routine and at a later target; a forward
/// reference refuses like any other.
#[test]
fn the_host_of_a_target_compiles_to_one_atom() {
    let st = Subtypes::default();
    let ir = Filter::AllOf(vec![
        Filter::Type(CardType::Creature),
        Filter::Not(Box::new(Filter::SameObject(ObjRef::HostOfTarget(0)))),
    ]);
    let f = compile_with(&ir, Site::Routine, &st, fills::ROUTINE).expect("routine");
    let a = f.atoms.iter().take(usize::from(f.atoms_n)).find(|a| a.kind == atom::TARGET_HOST);
    let a = a.expect("a TARGET_HOST atom");
    assert_eq!((a.cmp, a.value), (cmp::NE, 0));
    assert_ne!(f.needs & needs::TARGETS, 0);
    let mut cx = FilterCx::default();
    cx.target_hosts[0] = 9;
    let cand = |obj| Candidate {
        obj,
        sig: 1u128 << (sig::TYPES + type_bit(CardType::Creature)),
        ..Candidate::default()
    };
    assert!(!pf::test(&f, &cand(9), &cx), "the current host is not offered");
    assert!(pf::test(&f, &cand(10), &cx), "another creature is");
}

/// CR 301.5, 303.4: what is attached to the source's own host is counted by a static's size alone
/// (`counted_statics`); as a test of an object it is refused by name at every site, negated or not,
/// so no other ability of a card may read it.
#[test]
fn attached_to_the_sources_host_is_refused_at_every_site() {
    let sites = [
        Site::SpellTarget,
        Site::Routine,
        Site::Cost,
        Site::Static,
        Site::TriggerSubject,
        Site::Combat,
        Site::SpellCost,
        Site::TriggerTarget,
        Site::CastWatch,
        Site::Other,
    ];
    let on = Filter::AttachedTo(ObjRef::AttachedToSource);
    for f in [on.clone(), Filter::Not(Box::new(on))] {
        for site in sites {
            assert_eq!(
                compile(&f, site, &Subtypes::default()).unwrap_err(),
                "engine:filter attached to atom",
                "{site:?} {f:?}"
            );
        }
    }
}

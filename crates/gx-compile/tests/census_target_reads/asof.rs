//! The as-of census (#6643; CR 608.2h, 608.2c, 400.7, 601.2c): every object reference of the
//! bodies listed below has a tag of `gx_compile::routine::asof`, the one pass that decides when
//! a reference is read. The references are the ones `census_target_reads`' own walker meets.
//!
//! What it covers, exactly: the `Spell`, `Activated` and `Triggered` bodies of each pool card's
//! front face that `routine` compiles (`bodies`), and the reflexive bodies inside them; `ObjRef`
//! only. What it does not: other faces, the bodies of delayed triggers, of token and granted
//! abilities and of class levels (they reach `routine` through other entry points), the moved
//! sets (`ObjSet::Moved*`), and whether a tag's time is the right one. The time comes from
//! `asof::decide` over the same masks the prologue reads, so comparing the two here would
//! prove nothing; the hand-built test below states the rule, and `census_rows_digest` shows
//! that a change left every compiled row as it was.

use super::*;

/// The object references of `b`'s own routine, as this file's walk meets them, and the bodies
/// of the reflexive triggers it makes: each is a routine of its own (CR 603.12).
fn refs_of(b: &Body) -> (Vec<ObjRef>, Vec<Body>) {
    let mut seen = Seen {
        targets: b.targets.len(),
        split: true,
        ..Seen::default()
    };
    effects(&b.effects, &mut seen);
    (seen.refs, seen.inner)
}

/// #6643 (CR 608.2h, 608.2c, 400.7, 601.2c): the compiler decides when each reference of a
/// body is read in one pass, `routine::asof`. Every object reference this file's own walk
/// meets in a covered body (the module doc lists them) has one tag there, and the pass tags
/// nothing else; a new IR position one walk reads and the other does not fails here. Prints
/// `census: as-of <time> <n>`, a count and not a check: a release may leave a time unread.
#[test]
fn every_reference_of_a_compiled_body_has_an_as_of_tag() {
    use routine::asof::{AsOf, Plan};
    let Some(dir) = ogram::default_dir() else {
        println!("census: SKIP: {}", ogram::ABSENT);
        return;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let cards = lower::cached_shared(&rel).expect("the faces decode");
    let st = Subtypes::default();
    let mut all = Vec::new();
    for c in cards.iter() {
        st.next_judged();
        bodies(&c.card, &st, &mut all);
    }
    let mut times = std::collections::BTreeMap::<AsOf, usize>::new();
    let mut untagged = Vec::new();
    let mut at = 0;
    while at < all.len() {
        let b = all[at].clone();
        let b = &b;
        at += 1;
        let plan = Plan::of(b);
        let ((mut want, inner), mut have) = (refs_of(b), Vec::new());
        all.extend(inner);
        for t in plan.tags() {
            have.push(t.what);
            *times.entry(t.as_of).or_default() += 1;
        }
        want.sort();
        have.sort();
        if want != have {
            untagged.push(format!("want {want:?} have {have:?} in {:?}", b.effects));
        }
    }
    for (t, n) in &times {
        println!("census: as-of {t:?} {n}");
    }
    println!("census: as-of bodies {}", all.len());
    assert!(
        untagged.is_empty(),
        "{} compiled bodies have an object reference with no as-of tag (or a tag for none): \
         `routine::asof` must decide when every reference is read. First: {}",
        untagged.len(),
        untagged[0]
    );
}

/// The rule of `routine::asof` on bodies built by hand (CR 608.2h, 608.2c, 601.2c, 400.7), the
/// expectations written from the rule: a target is acted on as announced; its controller is
/// read as the op runs, or as it was before the move when the body moves it, wherever the read
/// stands, and the prologue's mask names that target; a target whose control the body changes
/// has its controller read as the body began; the source is read as the op runs, the object
/// it became after the move, and its host as last attached. All six times are met here.
#[test]
fn the_time_of_a_read_follows_what_the_body_does_to_the_object() {
    use routine::asof::{AsOf, Plan, Read, Tag};
    let tag = |what, read, as_of| Tag { what, read, as_of };
    let body = |effects| Body {
        effects,
        ..Body::default()
    };
    let target = ObjRef::Target(0);
    let gain = Effect::GainLife(
        PlayerSet::One(PlayerRef::ControllerOf(target)),
        Value::Fixed(3),
    );
    let destroy = Effect::Destroy(ObjSet::One(target));
    let kept = Plan::of(&body(vec![gain.clone()]));
    assert_eq!(kept.tags(), [tag(target, Read::Controller, AsOf::Now)]);
    assert_eq!((kept.before(), kept.start()), (0, 0));
    for effects in [
        vec![destroy.clone(), gain.clone()],
        vec![gain.clone(), destroy.clone()],
    ] {
        let moved = Plan::of(&body(effects));
        let mut tags = moved.tags().to_vec();
        tags.sort_by_key(|t| t.read);
        assert_eq!(
            tags,
            [
                tag(target, Read::Act, AsOf::Announced),
                tag(target, Read::Controller, AsOf::Before)
            ]
        );
        assert_eq!((moved.before(), moved.start()), (1, 0));
    }
    // CR 608.2c: the body changes who controls the target and names its controller.
    let steal = Effect::Continuous(gx_ir::continuous::Continuous {
        duration: gx_ir::continuous::Duration::EndOfTurn,
        changes: vec![gx_ir::change::Change::Control],
        on: Recipient::Target(0),
    });
    let taken = Plan::of(&body(vec![steal, gain.clone()]));
    let of_controller: Vec<Tag> = taken
        .tags()
        .iter()
        .copied()
        .filter(|t| t.read == Read::Controller)
        .collect();
    assert_eq!(of_controller, [tag(target, Read::Controller, AsOf::Start)]);
    assert_eq!((taken.before(), taken.start()), (0, 1));
    // CR 608.2h: "that card's mana value" once the card is back is the card's own; its controller is the permanent's.
    let back = Effect::Library(Box::new(Library::Put {
        from: Chosen::Set(ObjSet::One(target)),
        to: gx_ir::library::Dest::Battlefield,
        tapped: false,
        controller: PlayerRef::You,
    }));
    let size = Value::Expr(Box::new(Expr::Of(gx_ir::filter::Prop::ManaValue, target)));
    let pay = Effect::LoseLife(PlayerSet::One(PlayerRef::You), size);
    let returned = Plan::of(&body(vec![back.clone(), pay]));
    assert_eq!(returned.before(), 1);
    assert!(
        returned
            .tags()
            .contains(&tag(target, Read::Info, AsOf::Before))
    );
    assert_eq!(Plan::of(&body(vec![back, gain.clone()])).before(), 0);
    let tap = |o| Effect::Tap(ObjSet::One(o));
    let source = Plan::of(&body(vec![
        tap(ObjRef::Source),
        tap(ObjRef::SourceBecame),
        tap(ObjRef::AttachedToSourceLki),
    ]));
    assert_eq!(
        source.tags(),
        [
            tag(ObjRef::Source, Read::Act, AsOf::Now),
            tag(ObjRef::SourceBecame, Read::Act, AsOf::After),
            tag(ObjRef::AttachedToSourceLki, Read::Act, AsOf::LastKnown)
        ]
    );
}

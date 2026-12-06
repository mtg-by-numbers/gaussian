//! "The number of cards you've drawn this turn" (sb-run16; CR 121.2 each card
//! drawn is one draw, CR 500.4 "this turn" ends with the turn): an
//! `EventHistory` of one player's `Draws` events this turn lowers to that
//! player's `Draws` tally, `Expr::TurnHistory(One(p), History::Draws)`
//! (`gx-front::lower::lanes::sb_draws`). Another measure, window, player set
//! or an object filter refuses by shape. Real faces: a spell counting the
//! controller's draws (Oracle id e05abb6b), one counting a target player's
//! (c68b4003), and an end-step trigger whose intervening if compares the
//! controller's draws (d9060fff).

gx_alloc::install!();

use gx_front::census::Schema;
use gx_front::json;
use gx_front::lower;
use gx_front::ogram;
use gx_ir::ability::Ability;
use gx_ir::arith::{Expr, History};
use gx_ir::effect::Effect;
use gx_ir::filter::{PlayerRef, PlayerSet};
use gx_ir::flow::Cond;
use gx_ir::value::{Cmp, Value as Num};

/// The controller's draws this turn, as the release spells it.
const YOURS: &str = r#"{"args":{"event":{"Player":{"event":"Draws","objects":null,"players":{"args":{"kind":"AbilityController"},"kind":"One"}}},"measure":"Occurrences","window":"ThisTurn"},"kind":"EventHistory"}"#;

/// The number `s` lowers to.
fn lower(s: &str) -> Result<Num, String> {
    let v = json::parse(s.as_bytes()).expect("parses");
    lower::filter::number(&v)
}

/// `p`'s draws this turn as a number.
fn draws(p: PlayerRef) -> Num {
    Num::Expr(Box::new(Expr::TurnHistory(
        PlayerSet::One(p),
        History::Draws,
    )))
}

/// CR 121.2, 500.4: the controller's draws this turn are its `Draws` tally.
#[test]
fn the_controllers_draws_lower_to_its_tally() {
    assert_eq!(lower(YOURS), Ok(draws(PlayerRef::You)));
}

/// Another measure, window, player set or an object filter refuses by shape.
#[test]
fn every_other_draw_history_refuses() {
    for (from, to) in [
        (r#""Occurrences""#, r#""TotalAmount""#),
        (r#""ThisTurn""#, r#""ThisCombat""#),
        (r#""kind":"One"}"#, r#""kind":"OpponentsOf"}"#),
        (r#""objects":null"#, r#""objects":{"kind":"Any"}"#),
    ] {
        assert!(YOURS.contains(from), "{from}");
        assert!(
            lower(&YOURS.replacen(from, to, 1)).is_err(),
            "{to} must refuse"
        );
    }
}

/// The census verdict of the release's own face for Oracle id prefix `id`,
/// or `None` with no release.
fn real(id: &str) -> Option<lower::Lowered> {
    let Some(dir) = ogram::default_dir() else {
        println!("draw_history: SKIP: {}", ogram::ABSENT);
        return None;
    };
    let rel = ogram::Release::open(&dir).expect("the pinned release checks");
    let schema = Schema::new(&rel.schema).expect("schema");
    let mut got = None;
    rel.faces(|f, _| {
        if f.oracle_id.starts_with(id) && got.is_none() {
            got = Some(lower::judge(&schema, f));
        }
    })
    .expect("faces");
    Some(
        got.expect("the face is in the release")
            .expect("the face lowers"),
    )
}

/// Whether the lowered face's debug form names `want`.
fn names(l: &lower::Lowered, want: &Num) -> bool {
    format!("{:?}", l.card.abilities).contains(&format!("{want:?}"))
}

/// CR 121.2: the real spells count the controller's draws, and a target
/// player's (Oracle ids e05abb6b, c68b4003).
#[test]
fn the_real_spells_lower() {
    if let Some(l) = real("e05abb6b") {
        assert!(names(&l, &draws(PlayerRef::You)), "{:?}", l.card.abilities);
    }
    if let Some(l) = real("c68b4003") {
        let s = format!("{:?}", l.card.abilities);
        assert!(names(&l, &draws(PlayerRef::Target(0))), "{s}");
    }
}

/// CR 121.2, 603.4 (Oracle id d9060fff): "if you've drawn three or more cards
/// this turn" is the controller's draws, at least three, as the intervening
/// if.
#[test]
fn the_real_end_step_if_lowers() {
    let Some(l) = real("d9060fff") else {
        return;
    };
    let want = Effect::Intervening(Cond::Compare(draws(PlayerRef::You), Cmp::Ge, Num::Fixed(3)));
    let led = l.card.abilities.iter().any(
        |a| matches!(a, Ability::Triggered { body, .. } if body.effects.first() == Some(&want)),
    );
    assert!(led, "{:?}", l.card.abilities);
}

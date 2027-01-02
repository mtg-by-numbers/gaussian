//! Cascade (CR 702.85a): on cast, exile from the top of the library to the
//! first nonland card of lesser mana value, which may be cast free; the rest
//! of the exiled cards go to the bottom at random.
//!
//! One cast trigger of the spell itself (`TriggerEvent::Cast` of
//! `SameObject(Source)`, which functions on the stack, CR 113.6c) whose
//! effect is discover's `Library::RevealUntilRest` loop: every card is exiled
//! as it is taken, the found card may be cast free with a mana value cap of
//! one less than the spell's, read as the ability resolves (the spell as it
//! last existed if it has left the stack, CR 608.2h), and a found card not
//! cast goes to the bottom with the rest (`to: LibraryBottom`). Each instance
//! triggers on its own (CR 702.85c). The wrong compiles (`cr_compile_kw2b`)
//! put the found card into the hand as discover does, or compare "at most"
//! instead of "less than".
//!
//! Ripple (CR 702.60a) is a cast trigger of the same form: its controller may reveal the top N cards
//! ([`Library::RevealTops`], which leaves them in the library), then casts any number of those that
//! have the spell's name, free, and puts the others on the bottom in the order they choose (CR
//! 401.4). Each instance triggers on its own (CR 702.60b).

use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop, Zone};
use gx_ir::library::{Dest, Library, Rest};
use gx_ir::play::PlayCards;
use gx_ir::value::{Cmp, Value as Num};

/// CR 702.85a: the cascade trigger.
pub(super) fn cascade() -> Ability {
    as_cast(body(ObjRef::Source))
}

/// CR 702.60a: the ripple trigger for `n` cards.
pub(super) fn ripple(n: i32) -> Ability {
    as_cast(ripple_body(n, ObjRef::Source))
}

/// "When you cast this spell", a trigger of the spell itself (CR 113.6c).
pub(super) fn as_cast(body: Body) -> Ability {
    Ability::Triggered {
        event: TriggerEvent::Cast {
            players: PlayerSet::One(PlayerRef::You),
            spells: Filter::SameObject(ObjRef::Source),
        },
        body,
    }
}

/// The ripple body of the spell `of`, named as [`body`] names it (CR 702.60a).
pub(super) fn ripple_body(n: i32, of: ObjRef) -> Body {
    let named = if toggle::on("ripple-casts-any-name") {
        Filter::Any
    } else {
        Filter::SharesNameWith(of)
    };
    let shown = |f| ObjSet::MovedWhere(0, Box::new(f));
    let mut effects = vec![
        Effect::Library(Box::new(Library::RevealTops {
            players: PlayerSet::One(PlayerRef::You),
            n: Num::Fixed(n),
        })),
        Effect::PlayCards(Box::new(PlayCards {
            set: shown(named),
            copies: None,
            by: gx_ir::filter::PlayerRef::You,
            free: true,
            instead: None,
            count: u8::MAX,
            into_exile: None,
            plays: false,
            any_mana_type: false,
            spell_filter: None,
        })),
    ];
    if !toggle::on("ripple-leaves-the-rest-on-top") {
        effects.push(Effect::Move(
            shown(Filter::Zone(Zone::Library)),
            Destination::LibraryBottom,
        ));
    }
    Body {
        targets: Vec::new(),
        effects: vec![Effect::May(effects)],
        ..Default::default()
    }
}

/// The cascade body of the spell `of`: the source for the spell's own trigger,
/// the event's spell for one a permanent gives (CR 702.85a, 608.2h).
pub(super) fn body(of: ObjRef) -> Body {
    let spell = || Num::Expr(Box::new(Expr::Of(Prop::ManaValue, of)));
    let cmp = if toggle::on("cascade-at-most") {
        Cmp::Le
    } else {
        Cmp::Lt
    };
    let found = Filter::AllOf(vec![
        Filter::Not(Box::new(Filter::Type(CardType::Land))),
        Filter::Compare(Prop::ManaValue, cmp, spell()),
    ]);
    // "Less than this spell's mana value": the cast's cap is "at most" one less.
    let cap = Num::Expr(Box::new(Expr::Sub(spell(), Num::Fixed(1))));
    let to = if toggle::on("cascade-uncast-to-hand") {
        Destination::Hand
    } else {
        Destination::LibraryBottom
    };
    Body {
        targets: Vec::new(),
        effects: vec![Effect::Library(Box::new(Library::RevealUntilRest {
            player: PlayerRef::You,
            filter: found,
            to: Dest::Zone(to),
            rest: Rest::Bottom,
            cast_free: Some(cap),
            into: 0,
        }))],
        ..Default::default()
    }
}

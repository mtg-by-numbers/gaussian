//! Cascade (CR 702.85a): "When you cast this spell, exile cards from the top
//! of your library until you exile a nonland card whose mana value is less
//! than this spell's mana value. You may cast that card without paying its
//! mana cost if the resulting spell's mana value is less than this spell's
//! mana value. Then put all cards exiled this way that weren't cast on the
//! bottom of your library in a random order."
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

use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, PlayerRef, PlayerSet, Prop};
use gx_ir::library::{Dest, Library, Rest};
use gx_ir::value::{Cmp, Value as Num};

/// CR 702.85a: the cascade trigger.
pub(super) fn cascade() -> Ability {
    Ability::Triggered {
        event: TriggerEvent::Cast {
            players: PlayerSet::One(PlayerRef::You),
            spells: Filter::SameObject(ObjRef::Source),
        },
        body: body(ObjRef::Source),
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

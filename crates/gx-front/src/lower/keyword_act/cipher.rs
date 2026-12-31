//! `gx-front::lower::keyword_act::cipher`: "cipher" (CR 702.99a), what the spell does last.
//!
//! | `KeywordEach { action: Cipher, objects: One(Source) }` by "you" | Lowers to |
//! |---|---|
//! | the test that the spell is a card and no copy | `Effect::If(Is(Source, Card))` around the rest |
//! | the choice of one of your creatures for the card to go into exile with | `Effect::May([ChoosePermanent, Move(Source, Exile), ..])`: one pick list with a "done", no target |
//! | what the creature has while the card is encoded on it | `Effect::Continuous` on the pick, `GrantAbility`, for `Duration::WhileSourceInExile` |
//! | the free copy of the card its trigger offers | `Effect::PlayCards` of a copy of `ObjRef::GrantingObject` |
//!
//! The effect lasts while the card stays in exile and the creature on the battlefield, whoever
//! controls the creature and whatever it becomes (CR 702.99c). The trigger names the card as the object that
//! gave it (CR 113.10), and its controller, the creature's, casts the copy.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::{Refusal, shape};
use crate::toggle::on;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::dmgtrig::{DamageEvent, DamageKind, Per, Recipients, Subject};
use gx_ir::effect::{Body, Destination, Effect, Recipient};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::play::PlayCards;
use gx_ir::value::Value;

/// The effects of "cipher" on `objects`, the spell itself.
pub(super) fn lower(objects: &[ObjSet]) -> Result<Vec<Effect>, Refusal> {
    let [this @ ObjSet::One(ObjRef::Source)] = objects else {
        return Err(shape("cipher object"));
    };
    let yours = ObjSet::Zone {
        zone: Zone::Battlefield,
        players: None,
        filter: Filter::AllOf(vec![
            Filter::Type(CardType::Creature),
            Filter::Controller(Relation::You),
        ]),
    };
    // The body's one pick: with another, the compiler refuses the body.
    let encode = Effect::May(vec![
        Effect::ChoosePermanent(PlayerRef::You, yours),
        Effect::Move(this.clone(), Destination::Exile),
        Effect::Continuous(Continuous {
            duration: Duration::WhileSourceInExile,
            changes: vec![Change::GrantAbility(Box::new(trigger()))],
            on: Recipient::Objects(ObjSet::One(ObjRef::Picked(0))),
        }),
    ]);
    // Wrong lowering (scenario mutant, CR 702.99a): a copy of the spell is encoded too.
    if on("cipher-encodes-a-copy") {
        return Ok(vec![encode]);
    }
    Ok(vec![Effect::If {
        cond: Cond::Is(ObjRef::Source, Filter::Card),
        then: vec![encode],
        otherwise: Vec::new(),
    }])
}

/// The trigger an encoded creature has: its combat damage to a player offers a free copy of the card.
fn trigger() -> Ability {
    let copy = PlayCards {
        set: ObjSet::One(ObjRef::GrantingObject),
        // Wrong lowering (scenario mutant, CR 702.99a): the encoded card itself is cast.
        copies: (!on("cipher-casts-the-card")).then_some(Value::Fixed(1)),
        by: PlayerRef::You,
        free: true,
        instead: None,
        count: 1,
        into_exile: None,
        plays: false,
        any_mana_type: false,
        spell_filter: None,
    };
    Ability::Triggered {
        event: TriggerEvent::Damage(Box::new(DamageEvent {
            sources: Filter::SameObject(ObjRef::Source),
            recipients: Recipients::Players(PlayerSet::All),
            kind: DamageKind::Combat,
            subject: Subject::Source,
            per: Per::SourceRecipient,
        })),
        body: Body {
            effects: vec![Effect::May(vec![Effect::PlayCards(Box::new(copy))])],
            ..Default::default()
        },
    }
}

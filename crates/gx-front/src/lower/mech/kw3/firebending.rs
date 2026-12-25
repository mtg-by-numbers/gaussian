//! Firebending N (CR 702.189a): one attack trigger of the creature itself that
//! adds N red mana its controller does not lose as steps and phases end until
//! end of combat (`Effect::AddManaPersists` with `Duration::EndOfCombat`). It
//! is no mana ability (CR 605.1b: it triggers from no mana ability), so it uses the stack. N
//! is read as the ability resolves, from the creature as it last existed when
//! it has left (CR 608.2h). Each instance triggers by itself (CR 113.2c). A
//! cost or a filter refuses by name.

use crate::json::Value;
use crate::lower::filter::number;
use crate::lower::{Refusal, null};
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::continuous::Duration;
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{Filter, ObjRef};
use gx_ir::value::Value as Num;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: &[&str] = &["Firebending"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None`
/// when this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    (name == "Firebending").then(|| firebending(x))
}

fn firebending(x: &Value) -> Result<Ability, Refusal> {
    let refused = || "engine:mechanic Firebending".to_owned();
    if !null(x.get("cost")) || !null(x.get("filter")) {
        return Err(refused());
    }
    let n = number(x.get("amount").unwrap_or(&Value::Null)).map_err(|_| refused())?;
    // Wrong lowering: N is never read, one mana is added.
    let n = if toggle::on("firebending-adds-one") {
        Num::Fixed(1)
    } else {
        n
    };
    let made = match n {
        Num::Fixed(k) => {
            let k = u8::try_from(k).ok().filter(|&k| k > 0);
            Effect::AddMana(vec![(Mana::R, k.ok_or_else(refused)?)])
        }
        count => Effect::AddManaCounted {
            mana: Mana::R,
            per: 1,
            count,
        },
    };
    let made = Effect::AddManaPersists(Box::new(made), Duration::EndOfCombat);
    Ok(Ability::Triggered {
        event: TriggerEvent::Attacks(Filter::SameObject(ObjRef::Source)),
        body: Body {
            effects: vec![made],
            ..Default::default()
        },
    })
}

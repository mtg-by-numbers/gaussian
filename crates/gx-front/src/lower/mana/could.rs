//! `gx-front::lower::mana::could`: "one mana of any colour (or type) that a permanent could
//! produce" (CR 106.7, 602.5b), lowered inside the scope of an activated ability's body.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".

use super::super::shape;
use super::{FIVE, Refusal, field};
use crate::json::Value;
use gx_ir::ability::ActCond;
use gx_ir::effect::{Effect, Mana};
use gx_ir::filter::Filter;
use gx_ir::filter::Zone;

thread_local! {
    /// While an activated ability lowers: `Some(None)` before its "could
    /// produce" production is met, `Some(Some(c))` after (what it
    /// reads); `None` anywhere else, where the production refuses.
    static COULD: std::cell::RefCell<Option<Option<ActCond>>> =
        const { std::cell::RefCell::new(None) };
}

/// Allows a "could produce" production while an activated ability lowers
/// (CR 106.7, 602.5b); [`CouldGuard::take`] ends it and gives the condition.
pub struct CouldGuard(Option<Option<ActCond>>);

/// Opens the scope of an activated ability's body (see [`CouldGuard`]).
pub fn could_scope() -> CouldGuard {
    CouldGuard(COULD.with(|c| c.replace(Some(None))))
}

impl CouldGuard {
    /// What the body's production reads, if it had one.
    pub fn take(&self) -> Option<ActCond> {
        COULD.with(|c| c.borrow_mut().as_mut().and_then(Option::take))
    }
}

impl Drop for CouldGuard {
    fn drop(&mut self) {
        COULD.with(|c| *c.borrow_mut() = self.0.take());
    }
}

/// Records what the ability's choice of a type depends on; refused where no activated ability lowers, and for a
/// second one.
pub(super) fn gate(c: ActCond) -> Result<(), Refusal> {
    let open = COULD.with(|x| matches!(&*x.borrow(), Some(None)));
    if !open {
        return Err(shape("mana could produce"));
    }
    COULD.with(|x| *x.borrow_mut() = Some(Some(c)));
    Ok(())
}

/// CR 106.7: "any colour (any type) that a permanent could produce" as the
/// choice of types it names, and records the permanents read for the
/// ability's gate. `None` when `m` is another production.
pub(super) fn could_produce(m: &Value) -> Option<Result<Effect, Refusal>> {
    let c = m.get("CouldProduce")?;
    Some((|| {
        let colours_only = matches!(c.get("colors_only"), Some(Value::Bool(true)));
        let f = battlefield(field(c, "objects"))?;
        gate(ActCond::CouldProduce(f))?;
        let mut colours = FIVE.to_vec();
        if !colours_only {
            colours.push(Mana::C);
        }
        Ok(Effect::AddManaChoice {
            colours,
            amount: 1,
            identity: false,
        })
    })())
}

/// The filter of a set of battlefield permanents, nothing else.
fn battlefield(v: &Value) -> Result<Filter, Refusal> {
    match crate::lower::filter::set(v)? {
        gx_ir::filter::ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter,
        } => Ok(filter),
        _ => Err(shape("mana could produce")),
    }
}

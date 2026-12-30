//! `gx-compile::routine::mana::among`: "for each colour among" some objects, one mana of that colour (CR
//! 105.2, 106.1).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Mana potential".
//!
//! Each colour is a counted production of its own, one unit if any object of the set has it, so the
//! mana potential reads the five amounts as it reads any count.

use gx_ir::arith::Expr;
use gx_ir::filter::{Colour, Filter, ObjSet};
use gx_ir::value::Value;

use crate::filter::Refusal;
use crate::routine::{Compiled, Text};

/// Compiles one mana of each colour among the objects of `set`.
pub(super) fn line(set: &ObjSet, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let ObjSet::Zone {
        zone,
        players,
        filter,
    } = set
    else {
        return Err("engine:mana colours among".into());
    };
    let colours = [Colour::W, Colour::U, Colour::B, Colour::R, Colour::G];
    // Wrong compile (CR 106.1): one mana for each object of the colour.
    let every = crate::toggle::on("colour-among-counts-objects");
    let mark = t.next;
    for (colour, mana) in colours.into_iter().zip(super::FIVE) {
        let of = Value::Count(Box::new(ObjSet::Zone {
            zone: *zone,
            players: *players,
            filter: Filter::AllOf(vec![filter.clone(), Filter::Colour(colour)]),
        }));
        let one = Value::Expr(Box::new(Expr::Min(of.clone(), Value::Fixed(1))));
        super::counted(mana, 1, if every { &of } else { &one }, 0, c, t)?;
        // The amount of one colour is of no use to the next.
        t.release(mark, c);
    }
    Ok(())
}

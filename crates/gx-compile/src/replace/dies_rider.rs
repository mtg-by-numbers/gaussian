//! `Repl::DiesExileInstead`'s row: "if a creature an opponent controls would
//! die, exile it instead and create a token" (CR 614.1a, 614.6, 111.1). A
//! token that dies is exiled too unless the text says nontoken (CR 700.4).

use super::{DIE, ReplDef, class, filter, kind, qual, routine};
use crate::filter::Refusal;
use gx_ir::filter::{CardType, Filter, Relation};

/// The row of a rider over `objects` (its token made by a reflexive trigger
/// when `reflexive`, CR 603.12), taking the next rider index of `out`.
pub(super) fn def(objects: &Filter, reflexive: bool, out: &[ReplDef]) -> Result<ReplDef, Refusal> {
    let mine = [
        Filter::Type(CardType::Creature),
        Filter::Controller(Relation::Opponent),
    ];
    let nontoken =
        Filter::AllOf([mine.to_vec(), vec![Filter::Not(Box::new(Filter::Token))]].concat());
    let spare = crate::toggle::on("dies-rider-spares-tokens");
    let affected = if *objects == nontoken || spare {
        filter::OPPONENT_NONTOKEN_CREATURE
    } else if *objects == Filter::AllOf(mine.to_vec()) {
        filter::OPPONENT_CREATURE
    } else {
        return Err("engine:replacement objects".into());
    };
    let rider = out
        .iter()
        .map(|d| routine::riders(d.routine))
        .sum::<usize>();
    let rider = u16::try_from(rider).map_err(|_| "engine:replacement riders")?;
    Ok(ReplDef {
        kind: kind::ZONE_MOVE,
        zq: DIE,
        qualifier: qual::ANY,
        class: class::OTHER,
        flags: 0,
        routine: routine::code(
            routine::EXILE_RIDER,
            rider
                | if reflexive {
                    gx_prog::repl::reflex::REFLEX
                } else {
                    0
                },
        ),
        affected,
        source: filter::ANY,
    })
}

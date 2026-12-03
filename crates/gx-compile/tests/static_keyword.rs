//! A keyword grant scoped by a keyword filter refuses (CR 613.8a: layer 6
//! reads and writes the keywords, and the dependency order is not built); a
//! pump scoped the same way compiles. Invented filters only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::statics::row;
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{Filter, ObjSet, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};

fn lord(change: Change) -> StaticAbility {
    StaticAbility {
        scope: Scope::Objects(ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::Keyword(Keyword::Flying),
        }),
        changes: vec![change],
        cond: None,
    }
}

#[test]
fn a_grant_scoped_by_keyword_refuses() {
    let e = row(
        &lord(Change::GrantKeyword(Keyword::Vigilance)),
        &Subtypes::default(),
        &mut Vec::new(),
    );
    assert_eq!(e.expect_err("refused"), "engine:static filter keyword");
}

#[test]
fn a_pump_scoped_by_keyword_compiles() {
    let pump = Change::Pump {
        power: Amount::Fixed(1),
        toughness: Amount::Fixed(1),
    };
    assert!(row(&lord(pump), &Subtypes::default(), &mut Vec::new()).is_ok());
}

//! A keyword grant scoped by a keyword filter compiles (CR 613.8a: layer 6
//! reads and writes the keywords, and the layer-6 dependency order orders the
//! pair); so does a pump scoped the same way. Invented filters only.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::statics::row;
use gx_ir::change::{Amount, Change};
use gx_ir::filter::{Filter, ObjSet, Zone};
use gx_ir::keyword::Keyword;
use gx_ir::statics::{Scope, StaticAbility};
use gx_prog::op::spec::chars_field as cf;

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
fn a_grant_scoped_by_keyword_compiles() {
    let r = row(
        &lord(Change::GrantKeyword(Keyword::Vigilance)),
        &Subtypes::default(),
        &mut Vec::new(),
    );
    let row = r.expect("compiles");
    let reads = row
        .parts
        .iter()
        .filter_map(|p| p.scope.prog.as_ref())
        .fold(0, |m, p| m | p.chars_reads);
    assert_ne!(reads & cf::CHARS_ABILITIES, 0, "the scope reads keywords");
}

#[test]
fn a_pump_scoped_by_keyword_compiles() {
    let pump = Change::Pump {
        power: Amount::Fixed(1),
        toughness: Amount::Fixed(1),
    };
    assert!(row(&lord(pump), &Subtypes::default(), &mut Vec::new()).is_ok());
}

//! `Effect::Meld` and `Filter::Named` have no compile yet: each refuses by
//! name rather than compile to something else. Invented IR.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjSet, Zone};

#[test]
fn meld_and_the_name_filter_refuse_by_name() {
    let named = Filter::Named("Left Half".into());
    let b = Body {
        effects: vec![Effect::Meld {
            objects: ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter: named,
            },
            into: "Whole Stand In".into(),
        }],
        ..Default::default()
    };
    assert_eq!(routine::compile(&b, &Subtypes::default()).err().as_deref(), Some("engine:meld"));
}

//! A search for "any number of" cards compiles to `SEARCH`'s count word 255
//! with no minimum (CR 701.23a, 701.23b): the searcher may find none, up to
//! every match.

gx_alloc::install!();

use gx_compile::filter::Subtypes;
use gx_compile::routine::{assemble_text, compile};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, PlayerRef, PlayerSet, Zone};
use gx_ir::library::{Chosen, Dest, Library};

#[test]
fn a_search_for_any_number_loads_count_255() {
    let lib = |l| Effect::Library(Box::new(l));
    let body = Body {
        targets: Vec::new(),
        effects: vec![
            lib(Library::Search {
                searcher: PlayerRef::You,
                owner: PlayerRef::You,
                filter: Filter::AllOf(vec![
                    Filter::Type(CardType::Land),
                    Filter::Zone(Zone::Library),
                ]),
                max: 255,
                exact: false,
                into: 0,
            }),
            lib(Library::Put {
                from: Chosen::Selected(0),
                to: Dest::Zone(Destination::Hand),
                tapped: false,
                controller: PlayerRef::You,
            }),
            lib(Library::Shuffle(PlayerSet::One(PlayerRef::You))),
        ],
        ..Default::default()
    };
    let c = compile(&body, &Subtypes::default()).expect("the body compiles");
    let want = assemble_text(
        &"LOAD r0, #255; SEARCH r0, #0, ctx.controller; MOVE_SET s0, #1, #0; SHUFFLE ctx.controller; RET"
            .replace("; ", "\n"),
    )
    .expect("ops");
    assert_eq!(format!("{:?}", c.ops), format!("{want:?}"));
}

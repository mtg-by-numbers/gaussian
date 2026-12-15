//! Unit tests for `gx-server::shadow` staging, stubbing and hidden-zone redeal.

gx_alloc::install!();

use std::sync::Arc;

use gx_core::control::DecisionKind;
use gx_front::json::parse;
use gx_server::sbagent::msg::{parse_choose, parse_game_start};
use gx_server::shadow::{ShadowCatalog, stage};
use gx_state::event::EmitStore;
use gx_state::zone;
use gx_view::ce::part::{NoProgram, Program};

#[test]
fn stage_stubs_and_hidden_redeal() {
    let cat = ShadowCatalog::custom(Arc::new(NoProgram), Vec::new());
    let gs = parse_game_start(
        &parse(br#"{"game_id":"s1","seat":"p0","agent_seed":11,"own_deck":{"deck_id":"d0","name":"S","decklist":[{"name":"Grove","count":20},{"name":"Sprite","count":20}]},"opponent_deck":{"deck_id":"d1","name":"O","decklist":[{"name":"Meadow","count":20},{"name":"Golem","count":20}]}}"#).unwrap(),
    );
    let sess = cat.build_session(&gs, 7);
    assert_eq!(sess.stubbed_cards, 4);

    let req = parse_choose(
        &parse(br#"{"game_id":"s1","decision":{"acting_seat":"p0","seat_step":1,"context":{"kind":"priority"},"observation":{"viewer":"p0","turn":2,"phase_step":"precombat_main","active_seat":"p0","priority_seat":"p0","passed_seats":[],"players":[{"seat":"p0","life":18,"hand_count":1,"library_count":38,"hand":[{"object_id":"h1","card_name":"Grove","owner_seat":"p0","controller_seat":"p0","zone":"hand","characteristics":{"types":["land"],"mana_value":0}}],"battlefield":[{"object_id":"b1","card_name":"Sprite","owner_seat":"p0","controller_seat":"p0","zone":"battlefield","characteristics":{"types":["creature"],"keywords":["flying"],"mana_value":2,"power":3,"toughness":2},"permanent":{"tapped":false,"summoning_sick":false,"damage":0}}],"graveyard":[],"exile":[]},{"seat":"p1","life":20,"hand_count":6,"library_count":34,"hand":[],"battlefield":[],"graveyard":[],"exile":[]}],"stack":[],"known":[]},"candidates":[{"candidate_id":0,"semantic":{"kind":"pass"}},{"candidate_id":1,"semantic":{"kind":"play_land","source":{"object_id":"h1"}}}]}}"#).unwrap(),
    );
    let mut a = stage::stage_observation(&sess, &req, 42).unwrap();
    let mut b = stage::stage_observation(&sess, &req, 42).unwrap();
    assert_eq!(a.decision.kind, DecisionKind::Priority);
    let slot = usize::from(a.v2_to_obj["b1"].slot);
    let face = a.prog.face(a.buf.0.regions().slots[slot].card, 0);
    assert_eq!((face.power, face.toughness), (3, 2));
    assert_ne!(face.keywords, 0);
    let (ra, rb) = (a.buf.0.regions(), b.buf.0.regions());
    assert_eq!(ra.seats[0].life, 18);
    assert_eq!(
        zone::segment(ra.order, ra.zones, ra.index, zone::hand(1)).len(),
        6
    );
    assert_eq!(
        zone::segment(ra.order, ra.zones, ra.index, zone::library(0)).len(),
        38
    );
    assert_eq!(
        zone::segment(ra.order, ra.zones, ra.index, zone::library(1)).len(),
        34
    );
    assert_eq!(
        zone::segment(ra.order, ra.zones, ra.index, zone::hand(1)),
        zone::segment(rb.order, rb.zones, rb.index, zone::hand(1)),
    );
}

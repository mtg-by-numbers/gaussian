// card-data: the pinned oracle-grammar release (the last test skips, saying so, when absent)
//! A dungeon face in the real-card program is a dungeon of `Program::dungeons`
//! with its room graph, and trigger `i` of its face is room `i`'s ability
//! (CR 309.2, 309.4); a program with no dungeon face lists none. Hand-built
//! faces: no release is read.

gx_alloc::install!();

mod pinned_cards;

use gx_bench::real::RealBook;
use gx_front::ir::ability::{Ability, TriggerEvent};
use gx_front::ir::card::{Card, Layout};
use gx_front::ir::effect::{Body, Effect};
use gx_front::ir::filter::{CardType, PlayerRef};
use gx_front::lower::Lowered;
use gx_prog::spell::On;
use gx_view::ce::part::Program;

fn lowered(card: Card) -> Lowered {
    Lowered {
        oracle_id: String::new(),
        name: String::new(),
        kinds: Default::default(),
        card,
        layout: Layout::Normal,
        faces: Vec::new(),
        face_names: Vec::new(),
        levels: Vec::new(),
        case: None,
        meld: None,
    }
}

fn room(name: &str, leads: &[&str]) -> Ability {
    Ability::Triggered {
        event: TriggerEvent::Room {
            name: name.into(),
            leads_to: leads.iter().map(|s| (*s).into()).collect(),
        },
        body: Body {
            effects: vec![Effect::Venture(PlayerRef::You)],
            ..Body::default()
        },
    }
}

#[test]
fn a_dungeon_face_is_a_program_dungeon_with_a_trigger_per_room() {
    let plain = lowered(Card {
        types: vec![CardType::Sorcery],
        ..Card::default()
    });
    let dungeon = lowered(Card {
        types: vec![CardType::Dungeon],
        abilities: vec![room("A", &["B", "C"]), room("B", &[]), room("C", &[])],
        ..Card::default()
    });
    let book = RealBook::of(&[&plain, &dungeon]).expect("both compile");
    let ds = book.dungeons();
    assert_eq!(ds.len(), 1);
    // Card ids are rows' index plus one: the dungeon is the second card.
    assert_eq!(ds[0].card, 2);
    assert_eq!((ds[0].rooms, ds[0].arrows(0)), (3, 0b110));
    assert!(ds[0].bottom(1) && ds[0].bottom(2));
    for room in 0..3 {
        let t = book.trigger(2, 0, room).expect("a trigger per room");
        assert_eq!(t.on, On::Room);
    }
    assert!(book.trigger(2, 0, 3).is_none());
    // The spell is no dungeon.
    let alone = RealBook::of(&[&plain]).expect("compiles");
    assert!(alone.dungeons().is_empty());
}

/// The release's venture sorcery (a stand-in id, CR 701.49a).
const VENTURE_SPELL: &str = "8cd88e87-6585-437a-bcad-b494fffc0544";

#[test]
fn a_venture_card_compiles_beside_the_release_dungeons() {
    let Some(rel) = pinned_cards::release("real_dungeon") else {
        return;
    };
    let ds = gx_front::lower::dungeon::cards(&rel).expect("dungeons read");
    assert!(ds.left_out.is_empty(), "left out: {:?}", ds.left_out);
    assert_eq!(ds.cards.len(), 4);
    let mut cards = pinned_cards::lower_ids(&rel, &[VENTURE_SPELL]);
    cards.extend(ds.cards.iter().cloned());
    let refs: Vec<&Lowered> = cards.iter().collect();
    let book = RealBook::of(&refs).expect("venture card and all four dungeons compile");
    let prog_ds = book.dungeons();
    assert_eq!(prog_ds.len(), 4);
    assert_eq!(prog_ds.iter().filter(|d| !d.named).count(), 3);
    assert_eq!(prog_ds.iter().filter(|d| d.named).count(), 1);
}

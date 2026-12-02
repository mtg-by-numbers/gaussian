//! Fallback (in-memory) mode of `gx-front::lower::index::Index`:
//! `byte_range` returns `None` because entries have no backing cache file,
//! while lookup and lowering continue to serve the in-memory cards.

gx_alloc::install!();

use gx_front::lower::Lowered;
use gx_front::lower::index::Index;
use std::sync::Arc;

#[test]
fn fallback_index_returns_none_for_byte_range() {
    let cards = Arc::new(vec![
        Lowered {
            oracle_id: "id-a".to_owned(),
            name: "Standin Alpha".to_owned(),
            ..Lowered::default()
        },
        Lowered {
            oracle_id: "id-b".to_owned(),
            name: "Standin Beta".to_owned(),
            ..Lowered::default()
        },
    ]);
    let idx = Index::from_cards(cards);

    assert_eq!(idx.len(), 2);
    assert_eq!(idx.position("id-a"), Some(0));
    assert_eq!(idx.name_of("id-b"), Some("Standin Beta"));
    assert_eq!(idx.byte_range("id-a"), None);
    assert_eq!(idx.byte_range("id-b"), None);
    assert_eq!(idx.byte_range("missing"), None);

    let lowered = idx.lower(["id-b", "id-a"]).expect("lower from fallback");
    assert_eq!(lowered.len(), 2);
    assert_eq!(lowered[0].oracle_id, "id-b");
    assert_eq!(lowered[1].oracle_id, "id-a");
}

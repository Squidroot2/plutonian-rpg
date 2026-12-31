use bevy::{
    prelude::{Commands, Component, Entity},
    ui::{ComputedNode, ScrollPosition, UiGlobalTransform},
};
use std::collections::BTreeMap;

use super::{scroll_range_y, scroll_row_into_view};

/// The key of a row that its scroll pane still has to bring into view.
/// The owning screen drops the key once its row stops being the target.
#[derive(Component)]
pub(crate) struct PendingReveal<K>(pub(crate) Option<K>);

/// Scroll the pane just far enough to show the row,
/// aligning the top of a row taller than the pane.
/// Call after UI layout.
/// Returns `false`, to be retried, while the pane or row has no size.
pub(crate) fn reveal_row(
    pane: &ComputedNode,
    pane_transform: &UiGlobalTransform,
    position: &mut ScrollPosition,
    row: &ComputedNode,
    row_transform: &UiGlobalTransform,
) -> bool {
    let (pane_height, row_height) = (pane.size().y, row.size().y);
    if pane_height <= 0.0 || row_height <= 0.0 {
        return false;
    }
    if row_height > pane_height {
        let offset = row_transform.translation.y - pane_transform.translation.y;
        let top_overflow = offset - row_height * 0.5 + pane_height * 0.5;
        position.0.y = (pane.scroll_position.y + top_overflow) * pane.inverse_scale_factor();
    } else {
        scroll_row_into_view(pane, pane_transform, position, row, row_transform);
    }
    position.0.y = position.0.y.clamp(0.0, scroll_range_y(pane));
    true
}

/// Reuse row handles by key and apply the caller's display order to a parent.
///
/// `desired` must contain unique keys. When its order matches `rows`, the
/// hierarchy and handles are left untouched. Otherwise, matching handles are
/// retained, missing rows are spawned, and departed row roots are despawned.
pub(crate) fn sync_rows<K, H, P, Spawn, Root>(
    commands: &mut Commands,
    parent: Entity,
    rows: &mut Vec<(K, H)>,
    desired: Vec<K>,
    fixed_children: P,
    mut spawn: Spawn,
    root_entity: Root,
) where
    K: Ord,
    P: IntoIterator<Item = Entity>,
    Spawn: FnMut(&mut Commands, &K) -> H,
    Root: Fn(&H) -> Entity,
{
    if rows.iter().map(|(key, _)| key).eq(desired.iter()) {
        return;
    }

    let mut old = BTreeMap::new();
    for (key, handle) in std::mem::take(rows) {
        if let Some(duplicate) = old.insert(key, handle) {
            commands.entity(root_entity(&duplicate)).despawn();
        }
    }

    rows.extend(desired.into_iter().map(|key| {
        if let Some((old_key, handle)) = old.remove_entry(&key) {
            (old_key, handle)
        } else {
            let handle = spawn(commands, &key);
            (key, handle)
        }
    }));

    let children: Vec<_> = fixed_children
        .into_iter()
        .chain(rows.iter().map(|(_, handle)| root_entity(handle)))
        .collect();
    commands.entity(parent).replace_children(&children);
    for handle in old.into_values() {
        commands.entity(root_entity(&handle)).despawn();
    }
}

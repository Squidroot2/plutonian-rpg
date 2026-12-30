use bevy::prelude::{Commands, Entity};
use std::collections::BTreeMap;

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

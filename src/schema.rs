//! Core-facing schema versions shared with optional adapters.
//! Port of `keystone.schema`.

pub const WEB_API_VERSION: i32 = 1;
pub const SCENE_SCHEMA_VERSION: i32 = 5;
pub const EDITOR_SCHEMA_VERSION: i32 = 66;
pub const PREFAB_SCHEMA_VERSION: i32 = 2;

pub const EDITOR_ACTIONS: &[&str] = &[
    "select", "select_many", "set_layer_visible", "set_nodes_locked",
    "transform", "transform_selection", "toggle_selection_visible",
    "delete_selection", "set_node", "set_selection_properties",
    "set_selection_transform", "set_scene", "batch", "assign_asset",
    "assign_asset_selection", "set_component", "remove_component",
    "play_start", "play_step", "play_pause", "play_resume", "play_stop",
    "preview_animation", "preview_blend_space", "preview_blend_space2d",
    "inspect_tilemap", "build_tilemap", "inspect_navgrid", "bake_navgrid",
    "route_navgrid", "trace_navgrid", "save_animation", "delete_animation",
    "restore_animation", "set_animation_key", "remove_animation_key",
    "save_state_machine", "load_state_machine", "rename_state_machine",
    "duplicate_state_machine", "delete_state_machine", "restore_state_machine",
    "preview_state_machine", "save_camera_path", "load_camera_path",
    "rename_camera_path", "duplicate_camera_path", "delete_camera_path",
    "restore_camera_path", "preview_camera_path", "set_camera_path_key",
    "remove_camera_path_key", "save_material", "assign_material",
    "delete_material", "restore_material", "create_node", "delete_node",
    "duplicate_node", "copy_selection", "paste_nodes", "reparent_node",
    "save_prefab", "edit_prefab", "save_prefab_edit", "close_prefab_edit",
    "refresh_prefab_instances", "insert_prefab", "revert_prefab",
    "apply_prefab", "revert_prefab_override", "apply_prefab_override",
    "rename_prefab", "duplicate_prefab", "delete_prefab", "restore_prefab",
    "save_scene", "load_scene", "revert_scene", "add_scene", "unload_scene",
    "save_scene_group", "diff_scene", "validate_scene", "set_startup_scene",
    "import_asset", "import_gltf", "reload_assets", "forget_asset",
    "asset_usages", "build_project", "rename_scene", "duplicate_scene",
    "delete_scene", "restore_scene", "undo", "redo",
];

pub fn is_editor_action(name: &str) -> bool {
    EDITOR_ACTIONS.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_actions_match_python() {
        assert_eq!((WEB_API_VERSION, SCENE_SCHEMA_VERSION, EDITOR_SCHEMA_VERSION, PREFAB_SCHEMA_VERSION), (1, 5, 66, 2));
        assert_eq!(EDITOR_ACTIONS.len(), 97);
        assert!(is_editor_action("diff_scene"));
        assert!(is_editor_action("redo"));
        assert!(!is_editor_action("nope"));
    }
}

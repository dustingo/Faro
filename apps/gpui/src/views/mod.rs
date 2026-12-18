pub mod chain_stage;
pub mod command_palette;
pub mod compare;
pub mod delivery;
pub mod follow_up;
pub mod inbox;
pub mod inspector;
pub mod markdown_view;
pub mod modals;
pub mod model_picker;
pub mod overview;
pub mod rail;
pub mod schedules;
pub mod settings;
pub mod studio_view;
pub mod timeline;
pub mod toolbar;

pub fn rail_width(viewport_w: f32) -> f32 {
    (viewport_w * 0.23).clamp(234.0, 284.0)
}

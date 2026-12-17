//! Pixel Watchroom ("studio") diorama: pure logic ported 1:1 from `apps/gui/src/studio/*.ts`.

pub mod animal_sprites;
pub mod canvas_view;
pub mod floors;
pub mod layout;
pub mod pixel_art;
pub mod pixel_props;
pub mod sim;
pub mod types;

pub use animal_sprites::{
    parse_color, render_animal_avatar_rgba, resolve_animal_species, ANIMAL_SPECIES,
};
pub use floors::partition_studio_floors;
pub use sim::DioramaWorld;
pub use types::ActorState;

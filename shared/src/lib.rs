mod app;
pub mod capabilities;
pub mod defaults;
pub mod domain;
pub mod effect;
mod feed_parser;
pub mod ffi;
mod html;
mod library_stats;
pub mod model;
mod player;
mod playlist_advance;
mod playlist_editor;
pub mod playlist_resolver;
mod playlist_view;
mod playlists;
pub mod settings;
pub mod theme;
pub mod view_model;

pub use app::*;
pub use capabilities::http::{HttpOperation, HttpResult};
pub use capabilities::storage::{StorageOperation, StorageResult};
pub use crux_core::Core;
pub use domain::*;
pub use settings::{SavedSettings, SettingChange, SettingsScope};
pub use theme::{Base16Palette, ThemeId, ThemeMode, ThemeView};
pub use view_model::{
    EditorRuleView, EditorSourceKind, EditorSourceView, LibraryView, PlaylistDetailView,
    PlaylistEditorView, PlaylistNoticeView, PlaylistRowView, PlaylistStats, PlaylistSummary,
    PlaylistViewStatus, SettingValue, SettingsView, SubscriptionSummary, ViewModel,
};

#[cfg(feature = "uniffi")]
const _: () = assert!(
    uniffi::check_compatible_version("0.29.4"),
    "please use uniffi v0.29.4"
);
#[cfg(feature = "uniffi")]
uniffi::setup_scaffolding!();

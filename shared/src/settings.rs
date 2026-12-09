//! Settings and how a value is resolved from them.
//!
//! A [`Settings`] holds only the values the user has *overridden* at one level: every field
//! is an `Option`, and `None` means "not set here, use the next level up". Resetting a
//! setting is therefore just setting it back to `None`. The app's own defaults are the
//! constants in [`crate::defaults`], and [`ResolvedSettings`] is what you get once the
//! layers have been walked and every field has a concrete value.
//!
//! The levels are global → subscription → playlist(s) → episode, and an episode's chain is
//! the context it is played from (ADR-0044). That is the caller's business: [`resolve`]
//! only takes the layers that apply, most local first, and the first one that sets a value
//! wins. Adding a level is adding a layer to the list, not a change here.
//!
//! The global, subscription and playlist levels exist. Each is saved as one JSON document, written
//! by the core and kept opaque by the shell (ADR-0045). `resolve_for_route` builds the layers for
//! an episode played by a route: the playlists on it, then its show, then global.

use std::ops::RangeInclusive;

use crux_core::{render::render, Command};
use facet::Facet;
use serde::{Deserialize, Serialize};

use crate::capabilities::storage::{StorageOperation, StorageResult};
use crate::defaults::{RESUME_REWIND_SECS, SKIP_BACKWARD_SECS, SKIP_FORWARD_SECS};
use crate::domain::{EpisodeSortOrder, PlaybackRoute, RouteStep};
use crate::effect::Effect;
use crate::model::Model;
use crate::playlists::find_playlist;
use crate::view_model::{
    EpisodeOrderSettingView, NextEpisodeSettingView, SettingValue, SettingsView,
};
use crate::Event;

type Cmd = Command<Effect, Event>;

/// The settings overridden at one level. Every field is `None` until the user sets it.
///
/// All levels share this one shape so the resolution is uniform (see `docs/DATA_MODEL.md`).
/// Whether a given setting is *offered* at a level is the UI's concern, not this type's.
///
/// Serialized as JSON holding only the values that are set, so a setting added later needs
/// no migration and an unset one follows the app default (and any change to it). Each key is
/// read on its own: a key that is missing or has a bad value is unset, and the others are
/// kept, so one bad setting doesn't cost the user the rest. Keys this build doesn't know are
/// kept in `unknown` and written back unchanged, so a newer build's settings survive a save
/// by an older one.
/// This type never crosses the FFI boundary (bincode can't skip fields); the shell sees the
/// JSON as an opaque string.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    /// Seconds the forward skip button jumps.
    pub skip_forward_secs: Option<u32>,
    /// Seconds the back skip button jumps.
    pub skip_back_secs: Option<u32>,
    /// Seconds playback rewinds when it resumes, so the listener hears what they missed.
    pub resume_rewind_secs: Option<u32>,
    /// How a playlist chooses the episode that follows the one that finished. Only the active
    /// playlist's own value and the global one count: it does not follow the route of the playing
    /// episode (ADR-0044).
    pub next_episode: Option<NextEpisode>,
    /// Whether to show the advanced settings all the time (US-0176). A preference of the global
    /// level only: it is read from there and does not cascade (`show_advanced`).
    pub show_advanced: Option<bool>,
    /// The order a show's episodes are listed and played in, as its implicit playlist (ADR-0028).
    /// Applies to shows and the global default only: a user-made playlist's order comes from its
    /// own rules.
    pub episode_order: Option<EpisodeSortOrder>,
    /// Keys in the saved document that this build has no setting for, kept as read.
    pub(crate) unknown: serde_json::Map<String, serde_json::Value>,
}

/// The keys this build knows. Anything else in a document is kept in `Settings::unknown`.
const KNOWN_KEYS: [&str; 6] = [
    "skip_forward_secs",
    "skip_back_secs",
    "resume_rewind_secs",
    "next_episode",
    "show_advanced",
    "episode_order",
];

/// How playback moves on when a playlist episode ends (ADR-0049).
#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub enum NextEpisode {
    /// The episode that follows the finished one in the list as it is then.
    #[default]
    PlayNext,
    /// The first episode of the list that is not played, the finished one counting as played; it
    /// ends when every episode is played.
    FromTheTop,
}

impl NextEpisode {
    /// How the value is written in a saved document.
    fn key(self) -> &'static str {
        match self {
            Self::PlayNext => "play_next",
            Self::FromTheTop => "from_the_top",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        match key {
            "play_next" => Some(Self::PlayNext),
            "from_the_top" => Some(Self::FromTheTop),
            _ => None,
        }
    }
}

/// The seconds a skip setting accepts. A skip of 0 would do nothing, and a skip past an hour is
/// not a skip, so a saved value outside this is treated as a bad value (unset) rather than
/// obeyed, as from a hand-edited document or a build with different limits.
pub(crate) const SKIP_SECS_RANGE: RangeInclusive<u32> = 1..=3600;

/// The seconds the rewind on resume accepts. 0 is valid, and means no rewind.
pub(crate) const REWIND_SECS_RANGE: RangeInclusive<u32> = 0..=600;

/// How an episode order is written in a saved document.
fn order_key(order: EpisodeSortOrder) -> &'static str {
    match order {
        EpisodeSortOrder::PubDateDesc => "newest_first",
        EpisodeSortOrder::PubDateAsc => "oldest_first",
        EpisodeSortOrder::TitleAsc => "title_a_z",
    }
}

fn order_from_key(key: &str) -> Option<EpisodeSortOrder> {
    match key {
        "newest_first" => Some(EpisodeSortOrder::PubDateDesc),
        "oldest_first" => Some(EpisodeSortOrder::PubDateAsc),
        "title_a_z" => Some(EpisodeSortOrder::TitleAsc),
        _ => None,
    }
}

/// The level a [`Settings`] belongs to: the global one, or one subscription's or playlist's.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum SettingsScope {
    Global,
    Subscription(String),
    Playlist(String),
}

/// One level's saved settings JSON, as the shell stores and returns it (ADR-0045).
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SavedSettings {
    pub scope: SettingsScope,
    pub json: String,
}

/// One setting changed at one level: `Some` sets it, `None` resets it to the next level up
/// (or the app default). A setting added later is a variant here and a field on [`Settings`].
#[derive(Facet, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum SettingChange {
    SkipForwardSecs(Option<u32>),
    SkipBackSecs(Option<u32>),
    ResumeRewindSecs(Option<u32>),
    NextEpisode(Option<NextEpisode>),
    /// Show the advanced settings all the time (global only).
    ShowAdvanced(Option<bool>),
    EpisodeOrder(Option<EpisodeSortOrder>),
}

impl SettingChange {
    /// Whether the new value is one the setting accepts (the same ranges as a saved value, see
    /// `SKIP_SECS_RANGE` and `REWIND_SECS_RANGE`). A reset (`None`) always is. The shell's
    /// presets are all inside the ranges, but this is the core's own interface, so it doesn't
    /// rely on that.
    pub(crate) fn is_valid(self) -> bool {
        match self {
            Self::SkipForwardSecs(v) | Self::SkipBackSecs(v) => {
                v.is_none_or(|n| SKIP_SECS_RANGE.contains(&n))
            }
            Self::ResumeRewindSecs(v) => v.is_none_or(|n| REWIND_SECS_RANGE.contains(&n)),
            Self::NextEpisode(_) | Self::ShowAdvanced(_) | Self::EpisodeOrder(_) => true,
        }
    }
}

impl Settings {
    /// The JSON the shell stores: the values that are set, plus any keys this build doesn't
    /// know, so nothing set is `{}`. A known key that is unset is left out.
    pub(crate) fn to_json(&self) -> String {
        let mut map = self.unknown.clone();
        for (key, value) in [
            ("skip_forward_secs", self.skip_forward_secs),
            ("skip_back_secs", self.skip_back_secs),
            ("resume_rewind_secs", self.resume_rewind_secs),
        ] {
            if let Some(value) = value {
                map.insert(key.to_string(), value.into());
            }
        }
        if let Some(next) = self.next_episode {
            map.insert("next_episode".to_string(), next.key().into());
        }
        if let Some(show) = self.show_advanced {
            map.insert("show_advanced".to_string(), show.into());
        }
        if let Some(order) = self.episode_order {
            map.insert("episode_order".to_string(), order_key(order).into());
        }
        serde_json::Value::Object(map).to_string()
    }

    /// Reads stored JSON, keeping what it can. `None` only when the document isn't a JSON
    /// object at all. Within an object each key is read alone: a known one that is null, not a
    /// whole number that fits, or outside the range its setting accepts is unset, and the
    /// others still count. Keys that aren't known are kept as they are. It doesn't try to
    /// repair anything, so a truncated document is unreadable as a whole.
    pub(crate) fn from_json(json: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(json).ok()?;
        let map = value.as_object()?;
        let secs = |key: &str, accepts: &RangeInclusive<u32>| {
            map.get(key)
                .and_then(serde_json::Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .filter(|n| accepts.contains(n))
        };
        Some(Self {
            skip_forward_secs: secs("skip_forward_secs", &SKIP_SECS_RANGE),
            skip_back_secs: secs("skip_back_secs", &SKIP_SECS_RANGE),
            resume_rewind_secs: secs("resume_rewind_secs", &REWIND_SECS_RANGE),
            next_episode: map
                .get("next_episode")
                .and_then(serde_json::Value::as_str)
                .and_then(NextEpisode::from_key),
            show_advanced: map
                .get("show_advanced")
                .and_then(serde_json::Value::as_bool),
            episode_order: map
                .get("episode_order")
                .and_then(serde_json::Value::as_str)
                .and_then(order_from_key),
            unknown: map
                .iter()
                .filter(|(key, _)| !KNOWN_KEYS.contains(&key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        })
    }

    /// The changes that turn `saved` into `self`, one for each setting that differs: what a level
    /// saved from an editor writes. `show_advanced` is left out: it is a preference of the global
    /// level, which no editor edits.
    pub(crate) fn changes_from(&self, saved: &Settings) -> Vec<SettingChange> {
        let mut changes = Vec::new();
        if self.skip_forward_secs != saved.skip_forward_secs {
            changes.push(SettingChange::SkipForwardSecs(self.skip_forward_secs));
        }
        if self.skip_back_secs != saved.skip_back_secs {
            changes.push(SettingChange::SkipBackSecs(self.skip_back_secs));
        }
        if self.resume_rewind_secs != saved.resume_rewind_secs {
            changes.push(SettingChange::ResumeRewindSecs(self.resume_rewind_secs));
        }
        if self.next_episode != saved.next_episode {
            changes.push(SettingChange::NextEpisode(self.next_episode));
        }
        changes
    }

    pub(crate) fn apply(&mut self, change: SettingChange) {
        match change {
            SettingChange::SkipForwardSecs(v) => self.skip_forward_secs = v,
            SettingChange::SkipBackSecs(v) => self.skip_back_secs = v,
            SettingChange::ResumeRewindSecs(v) => self.resume_rewind_secs = v,
            SettingChange::NextEpisode(v) => self.next_episode = v,
            SettingChange::ShowAdvanced(v) => self.show_advanced = v,
            SettingChange::EpisodeOrder(v) => self.episode_order = v,
        }
    }
}

/// Every setting with a concrete value: the result of [`resolve`].
///
/// `Default` is the app's own defaults, which is also what an empty list of layers resolves
/// to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedSettings {
    pub skip_forward_secs: u32,
    pub skip_back_secs: u32,
    pub resume_rewind_secs: u32,
    pub next_episode: NextEpisode,
    pub episode_order: EpisodeSortOrder,
}

impl Default for ResolvedSettings {
    fn default() -> Self {
        Self {
            skip_forward_secs: SKIP_FORWARD_SECS,
            skip_back_secs: SKIP_BACKWARD_SECS,
            resume_rewind_secs: RESUME_REWIND_SECS,
            next_episode: NextEpisode::default(),
            episode_order: EpisodeSortOrder::default(),
        }
    }
}

/// Resolves every setting from `layers`, which must be ordered most local first. For each
/// setting the first layer that sets it wins, and a setting no layer sets takes the app
/// default. Settings resolve independently, so one layer can win some and lose others.
///
/// Cheap, a few comparisons per setting, so it is called wherever a value is needed, including
/// from the player view on every render. Nothing is cached: a change applies on the next call.
pub fn resolve<'a>(layers: impl IntoIterator<Item = &'a Settings> + Clone) -> ResolvedSettings {
    let defaults = ResolvedSettings::default();
    let first = |field: fn(&Settings) -> Option<u32>, default: u32| {
        layers
            .clone()
            .into_iter()
            .find_map(field)
            .unwrap_or(default)
    };
    ResolvedSettings {
        skip_forward_secs: first(|s| s.skip_forward_secs, defaults.skip_forward_secs),
        skip_back_secs: first(|s| s.skip_back_secs, defaults.skip_back_secs),
        resume_rewind_secs: first(|s| s.resume_rewind_secs, defaults.resume_rewind_secs),
        next_episode: layers
            .clone()
            .into_iter()
            .find_map(|s| s.next_episode)
            .unwrap_or(defaults.next_episode),
        episode_order: layers
            .clone()
            .into_iter()
            .find_map(|s| s.episode_order)
            .unwrap_or(defaults.episode_order),
    }
}

/// Projects one level's settings for its page. `is_set` is whether the level overrides the
/// setting, `value` is what is in effect there, and `reset_value` is what it would be if
/// reset: what the level above gives (`inherited`), which for the global level is the app
/// default.
pub(crate) fn settings_view(
    level: &Settings,
    inherited: &ResolvedSettings,
    page: PageLevel,
) -> SettingsView {
    let value = |kind: SettingKind, set: Option<u32>, reset_value: u32| SettingValue {
        value: set.unwrap_or(reset_value),
        reset_value,
        is_set: set.is_some(),
        advanced: is_advanced(page, kind),
    };
    SettingsView {
        skip_forward_secs: value(
            SettingKind::SkipForward,
            level.skip_forward_secs,
            inherited.skip_forward_secs,
        ),
        skip_back_secs: value(
            SettingKind::SkipBack,
            level.skip_back_secs,
            inherited.skip_back_secs,
        ),
        resume_rewind_secs: value(
            SettingKind::ResumeRewind,
            level.resume_rewind_secs,
            inherited.resume_rewind_secs,
        ),
        next_episode: NextEpisodeSettingView {
            advanced: is_advanced(page, SettingKind::NextEpisode),
            value: level.next_episode.unwrap_or(inherited.next_episode),
            reset_value: inherited.next_episode,
            is_set: level.next_episode.is_some(),
        },
        episode_order: EpisodeOrderSettingView {
            advanced: is_advanced(page, SettingKind::EpisodeOrder),
            value: level.episode_order.unwrap_or(inherited.episode_order),
            reset_value: inherited.episode_order,
            is_set: level.episode_order.is_some(),
        },
    }
}

/// The order a show's episodes are listed and played in: its own setting, else the global one,
/// else newest first (ADR-0028).
pub(crate) fn episode_order_for(model: &Model, subscription_id: &str) -> EpisodeSortOrder {
    resolve(
        model
            .subscription_settings
            .get(subscription_id)
            .into_iter()
            .chain([&model.global_settings]),
    )
    .episode_order
}

/// Whether the advanced settings are shown all the time: the listener's permanent opt-in, kept in
/// the global settings. Off until it is set (US-0176).
pub(crate) fn show_advanced(model: &Model) -> bool {
    model.global_settings.show_advanced == Some(true)
}

/// The settings pages there are, by the level each edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PageLevel {
    Global,
    Subscription,
    Playlist,
}

/// The settings a page can show, as the Advanced declaration names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SettingKind {
    SkipForward,
    SkipBack,
    ResumeRewind,
    NextEpisode,
    EpisodeOrder,
}

/// Whether a setting is behind the **Advanced** switch on the page for `page` (US-0233). It
/// depends on what is being edited: the skip and rewind settings are the everyday playback
/// settings on the global page and a show's, where they are shown, but on a playlist they are the
/// less common override (a playlist's episodes otherwise follow their own show), so they sit
/// behind the switch there. Next episode belongs to the playlist and is always shown.
pub(crate) fn is_advanced(page: PageLevel, setting: SettingKind) -> bool {
    matches!(
        (page, setting),
        (
            PageLevel::Playlist,
            SettingKind::SkipForward | SettingKind::SkipBack | SettingKind::ResumeRewind
        )
    )
}

/// The global settings page: a reset gives the app default.
pub(crate) fn global_view(model: &Model) -> SettingsView {
    settings_view(
        &model.global_settings,
        &ResolvedSettings::default(),
        PageLevel::Global,
    )
}

/// One subscription's settings page: a reset gives the global value, so that is what an unset
/// setting shows. A subscription that has set nothing has no entry.
pub(crate) fn subscription_view(model: &Model, subscription_id: &str) -> SettingsView {
    let none = Settings::default();
    let level = model
        .subscription_settings
        .get(subscription_id)
        .unwrap_or(&none);
    settings_view(
        level,
        &resolve([&model.global_settings]),
        PageLevel::Subscription,
    )
}

/// Asks the shell for every saved settings document, at launch; the answer is
/// `Event::SettingsLoaded`. They are few, and the player needs a subscription's settings the
/// moment an episode starts, so all of them are read up front rather than on demand.
pub(crate) fn load_all(model: &mut Model) -> Cmd {
    model.settings_load_in_flight = true;
    Command::request_from_shell(StorageOperation::LoadAllSettings)
        .then_send(|r| Event::SettingsLoaded(Box::new(r)))
}

/// The app came to the foreground. If the launch read failed, ask again: a database error is
/// often brief, and until a read succeeds every change stays in memory only (US-0235). Does
/// nothing once a read has succeeded, or while one is already on its way, and never holds
/// playback (that is the launch read's job). A retry that succeeds replays and saves what the
/// user changed meanwhile, as at launch (see `on_loaded`).
pub(crate) fn retry_load(model: &mut Model) -> Cmd {
    if model.settings_loaded || model.settings_load_in_flight {
        return Command::done();
    }
    load_all(model)
}

/// The settings of one level, created empty if nothing has been set there yet.
fn level_mut<'a>(model: &'a mut Model, scope: &SettingsScope) -> &'a mut Settings {
    match scope {
        SettingsScope::Global => &mut model.global_settings,
        SettingsScope::Subscription(id) => {
            model.subscription_settings.entry(id.clone()).or_default()
        }
        SettingsScope::Playlist(id) => model.playlist_settings.entry(id.clone()).or_default(),
    }
}

/// Asks the shell to store one level's settings as they are now.
fn save(model: &mut Model, scope: SettingsScope) -> Cmd {
    let json = level_mut(model, &scope).to_json();
    let answered = scope.clone();
    Command::request_from_shell(StorageOperation::SaveSettings { scope, json }).then_send(
        move |result| Event::SettingsSaved {
            scope: answered.clone(),
            result: Box::new(result),
        },
    )
}

/// The saved settings arrived at launch. Nothing saved, a failed read or a document that
/// can't be read all leave that level's settings at their defaults: the player works either
/// way, and refusing to start over a preference would be worse.
///
/// What was saved is only treated as answered when the shell actually answered. A document
/// that can't be parsed stays where it is until the user changes a setting at that level,
/// which replaces it. A failed read is different: the saved documents may be fine, so saving
/// is held for every level and a change stays in memory only, rather than overwriting them
/// (US-0235).
///
/// Changes made while the load was pending are replayed, in order, over what was saved (resets
/// included), and each level they touched is saved once. They are not lost to the saved
/// document replacing the level, and are saved even when nothing had been saved before.
pub(crate) fn on_loaded(model: &mut Model, result: StorageResult) -> Cmd {
    model.settings_load_in_flight = false;
    let StorageResult::AllSettings(saved) = result else {
        return render();
    };
    for SavedSettings { scope, json } in saved {
        if let Some(settings) = Settings::from_json(&json) {
            *level_mut(model, &scope) = settings;
        }
    }
    model.settings_loaded = true;

    let mut touched: Vec<SettingsScope> = Vec::new();
    for (scope, change) in std::mem::take(&mut model.pending_settings) {
        level_mut(model, &scope).apply(change);
        if !touched.contains(&scope) {
            touched.push(scope);
        }
    }
    // An editor that opened before they were read takes them now, with any change made before
    // they arrived already in them.
    crate::playlist_editor::on_settings_loaded(model);
    // What was read may change the settings of an episode restored before it arrived.
    refresh_active(model);
    let mut cmd = render();
    for scope in touched {
        cmd = cmd.and(save(model, scope));
    }
    cmd
}

/// The user set, or reset, one setting at one level. It takes effect at once, then is saved.
/// A value outside the setting's range is ignored.
/// While the saved settings haven't been read yet it is kept to be saved when they have been
/// (see `on_loaded`); if that read fails it stays in memory only.
///
/// A subscription id isn't checked against the subscriptions, so a change for one that has been
/// removed would create a document for it. Nothing sends that today (there is no unsubscribe);
/// see "Effect on settings" in `subscription-unsubscribe`.
pub(crate) fn set(model: &mut Model, scope: SettingsScope, change: SettingChange) -> Cmd {
    set_many(model, scope, vec![change])
}

/// Several settings changed at one level together (an editor saving the playlist's settings):
/// each valid one takes effect at once and the level is saved once.
pub(crate) fn set_many(
    model: &mut Model,
    scope: SettingsScope,
    changes: Vec<SettingChange>,
) -> Cmd {
    let valid: Vec<SettingChange> = changes.into_iter().filter(|c| c.is_valid()).collect();
    if valid.is_empty() {
        return Command::done();
    }
    for change in &valid {
        level_mut(model, &scope).apply(*change);
    }
    refresh_active(model);
    if !model.settings_loaded {
        model
            .pending_settings
            .extend(valid.into_iter().map(|change| (scope.clone(), change)));
        return render();
    }
    save(model, scope).and(render())
}

/// The settings in effect for an episode played by `route`, most local first: each playlist on
/// the route from the one playback started from down to the one the episode came through, then the
/// episode's own show, then the global level (ADR-0044). A playlist that has set nothing, one that
/// is gone, and a queue step contribute nothing, so an unset value falls through to the next level.
pub(crate) fn resolve_for_route(
    model: &Model,
    subscription_id: &str,
    route: &PlaybackRoute,
) -> ResolvedSettings {
    let playlists = route.origin().iter().filter_map(|step| match step {
        RouteStep::Playlist { playlist_id, .. } => model.playlist_settings.get(playlist_id),
        RouteStep::Queue => None,
    });
    resolve(
        playlists
            .chain(model.subscription_settings.get(subscription_id))
            .chain([&model.global_settings]),
    )
}

/// Whether every step of `route` still exists: its playlist, and the source entry the episode
/// came through. Before the playlists have been read it is not known to be gone, so it counts as
/// there.
pub(crate) fn route_intact(model: &Model, route: &PlaybackRoute) -> bool {
    route.origin().iter().all(|step| match step {
        RouteStep::Playlist {
            playlist_id,
            entry_id,
        } => {
            !model.playlists_loaded
                || find_playlist(model, playlist_id)
                    .is_some_and(|p| p.sources.iter().any(|e| e.id == *entry_id))
        }
        RouteStep::Queue => true,
    })
}

/// Resolves the playing episode's settings again, after a setting changed. The values are taken
/// when an episode starts and kept with it; one that is edited at a level on its route applies
/// at once, but only while every step of the route still exists. With a playlist or a source gone
/// the episode keeps the values it has until it ends, because the one resolved copy cannot be
/// worked out again (ADR-0044).
pub(crate) fn refresh_active(model: &mut Model) {
    let Some(active) = model.active_playback.as_ref() else {
        return;
    };
    if !route_intact(model, &active.route) {
        return;
    }
    let resolved = resolve_for_route(model, &active.episode.subscription_id, &active.route);
    if let Some(active) = model.active_playback.as_mut() {
        active.settings = resolved;
    }
}

/// What the user is told while a settings write has failed (US-0236). The change is in effect for
/// this run, so it says what that means: it may be gone the next time the app opens.
pub const COULDNT_SAVE: &str =
    "A setting couldn't be saved. It works for now, but may revert the next time you open the app.";

/// The settings write for `scope` resolved. A failure leaves the change in effect for this run but
/// unsaved, and the user is told (`save_error`); a later write of the same level that works
/// clears it, because a level is saved whole and so carries every change made to it since.
pub(crate) fn on_saved(model: &mut Model, scope: &SettingsScope, result: &StorageResult) -> Cmd {
    if matches!(result, StorageResult::Error(_)) {
        if !model.settings_save_failed.contains(scope) {
            model.settings_save_failed.push(scope.clone());
        }
    } else {
        model.settings_save_failed.retain(|s| s != scope);
    }
    render()
}

/// The user asked to try again: every level whose write failed is written again, as it is now.
/// Each answer clears or keeps its own notice.
pub(crate) fn retry_failed_saves(model: &mut Model) -> Cmd {
    let failed = model.settings_save_failed.clone();
    let mut cmd = Command::done();
    for scope in failed {
        cmd = cmd.and(save(model, scope));
    }
    cmd
}

/// The notice for the shell, in words ready to show, while any settings write has failed.
pub(crate) fn save_error(model: &Model) -> Option<String> {
    (!model.settings_save_failed.is_empty()).then(|| COULDNT_SAVE.to_string())
}

/// A playlist was deleted: its settings document went with it, so a failed write of it is moot.
pub(crate) fn forget_playlist(model: &mut Model, playlist_id: &str) {
    model
        .settings_save_failed
        .retain(|s| !matches!(s, SettingsScope::Playlist(id) if id == playlist_id));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A document the test expects to be readable.
    fn parsed(json: &str) -> Settings {
        Settings::from_json(json).expect("the test document is a JSON object")
    }

    fn skip_forward(secs: u32) -> Settings {
        Settings {
            skip_forward_secs: Some(secs),
            ..Settings::default()
        }
    }

    #[test]
    fn a_new_settings_overrides_nothing() {
        let s = Settings::default();
        assert_eq!(s.skip_forward_secs, None);
        assert_eq!(s.skip_back_secs, None);
        assert_eq!(s.resume_rewind_secs, None);
    }

    #[test]
    fn no_layers_resolve_to_the_app_defaults() {
        assert_eq!(resolve([]), ResolvedSettings::default());
        assert_eq!(resolve([&Settings::default()]), ResolvedSettings::default());
    }

    #[test]
    fn the_app_defaults_are_the_constants() {
        let d = ResolvedSettings::default();
        assert_eq!(d.skip_forward_secs, SKIP_FORWARD_SECS);
        assert_eq!(d.skip_back_secs, SKIP_BACKWARD_SECS);
        assert_eq!(d.resume_rewind_secs, RESUME_REWIND_SECS);
    }

    #[test]
    fn a_set_value_overrides_the_default() {
        let global = skip_forward(60);
        assert_eq!(resolve([&global]).skip_forward_secs, 60);
    }

    #[test]
    fn zero_is_a_value_not_unset() {
        // A rewind of 0 turns the rewind off; it must not be mistaken for "not set".
        let global = Settings {
            resume_rewind_secs: Some(0),
            ..Settings::default()
        };
        assert_eq!(resolve([&global]).resume_rewind_secs, 0);
    }

    #[test]
    fn the_most_local_layer_wins() {
        let local = skip_forward(20);
        let global = skip_forward(60);
        assert_eq!(resolve([&local, &global]).skip_forward_secs, 20);
    }

    #[test]
    fn an_unset_local_value_falls_through_to_the_next_layer() {
        let local = Settings::default();
        let middle = skip_forward(45);
        let global = skip_forward(60);
        assert_eq!(resolve([&local, &middle, &global]).skip_forward_secs, 45);
    }

    #[test]
    fn settings_resolve_independently() {
        // The local layer wins skip-back, the global layer wins skip-forward, and rewind
        // is set nowhere so it takes the default.
        let local = Settings {
            skip_back_secs: Some(10),
            ..Settings::default()
        };
        let global = Settings {
            skip_forward_secs: Some(60),
            skip_back_secs: Some(45),
            ..Settings::default()
        };
        let resolved = resolve([&local, &global]);
        assert_eq!(resolved.skip_back_secs, 10);
        assert_eq!(resolved.skip_forward_secs, 60);
        assert_eq!(resolved.resume_rewind_secs, RESUME_REWIND_SECS);
    }

    #[test]
    fn resetting_a_value_returns_it_to_the_next_layer() {
        let mut local = skip_forward(20);
        let global = skip_forward(60);
        local.skip_forward_secs = None;
        assert_eq!(resolve([&local, &global]).skip_forward_secs, 60);
    }

    // -- Saving and loading --

    use crux_core::App;

    use crate::Pollux;

    fn send(model: &mut Model, event: Event) -> Vec<Effect> {
        Pollux.update(event, model).effects().collect()
    }

    fn storage_ops(effects: &[Effect]) -> Vec<StorageOperation> {
        effects
            .iter()
            .filter_map(|e| match e {
                Effect::Storage(r) => Some(r.operation.clone()),
                _ => None,
            })
            .collect()
    }

    fn nothing_saved() -> Event {
        Event::SettingsLoaded(Box::new(StorageResult::AllSettings(vec![])))
    }

    fn read_failed() -> Event {
        Event::SettingsLoaded(Box::new(StorageResult::Error("db locked".into())))
    }

    fn saved(scope: SettingsScope, json: &str) -> SavedSettings {
        SavedSettings {
            scope,
            json: json.to_string(),
        }
    }

    fn loaded_all(saved: Vec<SavedSettings>) -> Event {
        Event::SettingsLoaded(Box::new(StorageResult::AllSettings(saved)))
    }

    /// Only the global document was saved.
    fn loaded(json: &str) -> Event {
        loaded_all(vec![saved(SettingsScope::Global, json)])
    }

    #[test]
    fn nothing_set_is_an_empty_json_object() {
        assert_eq!(Settings::default().to_json(), "{}");
    }

    #[test]
    fn only_the_values_that_are_set_are_written() {
        let s = Settings {
            skip_forward_secs: Some(60),
            resume_rewind_secs: Some(0),
            ..Settings::default()
        };
        assert_eq!(
            s.to_json(),
            r#"{"resume_rewind_secs":0,"skip_forward_secs":60}"#
        );
    }

    #[test]
    fn json_round_trips() {
        let s = Settings {
            skip_forward_secs: Some(45),
            skip_back_secs: Some(10),
            resume_rewind_secs: Some(5),
            ..Settings::default()
        };
        assert_eq!(parsed(&s.to_json()), s);
    }

    #[test]
    fn one_bad_value_does_not_cost_the_others() {
        let s =
            parsed(r#"{"skip_forward_secs":"sixty","skip_back_secs":20,"resume_rewind_secs":-3}"#);
        assert_eq!(
            s,
            Settings {
                skip_back_secs: Some(20),
                ..Settings::default()
            }
        );
        for bad in ["null", "1.5", "99999999999", "true", "[]"] {
            let doc = format!(r#"{{"skip_forward_secs":{bad},"skip_back_secs":20}}"#);
            let s = parsed(&doc);
            assert_eq!(s.skip_forward_secs, None, "{bad}");
            assert_eq!(s.skip_back_secs, Some(20), "{bad}");
        }
    }

    #[test]
    fn a_value_outside_what_a_setting_accepts_is_unset_and_the_others_stay() {
        // A skip of 0 does nothing, and a huge one isn't a skip.
        for bad in [0, 3601, u32::MAX] {
            let doc = format!(
                r#"{{"skip_forward_secs":{bad},"skip_back_secs":{bad},"resume_rewind_secs":5}}"#
            );
            let s = parsed(&doc);
            assert_eq!(s.skip_forward_secs, None, "{bad}");
            assert_eq!(s.skip_back_secs, None, "{bad}");
            assert_eq!(s.resume_rewind_secs, Some(5), "{bad}");
        }
        let s = parsed(r#"{"resume_rewind_secs":601,"skip_back_secs":20}"#);
        assert_eq!(s.resume_rewind_secs, None);
        assert_eq!(s.skip_back_secs, Some(20));
    }

    #[test]
    fn the_edges_of_what_a_setting_accepts_are_kept() {
        let s = parsed(r#"{"skip_forward_secs":1,"skip_back_secs":3600,"resume_rewind_secs":0}"#);
        assert_eq!(s.skip_forward_secs, Some(1));
        assert_eq!(s.skip_back_secs, Some(3600));
        // Zero is a value for the rewind: it turns the rewind off.
        assert_eq!(s.resume_rewind_secs, Some(0));
        let s = parsed(r#"{"resume_rewind_secs":600}"#);
        assert_eq!(s.resume_rewind_secs, Some(600));
    }

    #[test]
    fn an_out_of_range_value_is_dropped_when_saved_again() {
        let s = parsed(r#"{"skip_forward_secs":0,"other":1}"#);
        assert_eq!(s.to_json(), r#"{"other":1}"#);
    }

    #[test]
    fn the_presets_the_app_offers_are_all_accepted() {
        // The shell's presets (skip 10..90, rewind 0..10) and the app defaults.
        for secs in [
            10,
            15,
            30,
            45,
            60,
            90,
            SKIP_FORWARD_SECS,
            SKIP_BACKWARD_SECS,
        ] {
            assert!(SKIP_SECS_RANGE.contains(&secs), "{secs}");
        }
        for secs in [0, 3, 5, 10, RESUME_REWIND_SECS] {
            assert!(REWIND_SECS_RANGE.contains(&secs), "{secs}");
        }
    }

    #[test]
    fn a_document_that_is_not_an_object_is_unreadable() {
        for bad in [
            "not json",
            r#"{"skip_back_secs":20"#,
            "[1,2]",
            "60",
            "null",
            "",
        ] {
            assert_eq!(Settings::from_json(bad), None, "{bad}");
        }
    }

    #[test]
    fn missing_keys_are_unset() {
        let s = parsed(r#"{"skip_back_secs":20}"#);
        assert_eq!(
            s,
            Settings {
                skip_back_secs: Some(20),
                ..Settings::default()
            }
        );
        assert_eq!(parsed("{}"), Settings::default());
    }

    #[test]
    fn unknown_keys_are_kept_when_saved_again() {
        let mut s =
            parsed(r#"{"skip_back_secs":20,"from_a_newer_version":{"on":true},"another":3}"#);
        assert_eq!(s.skip_back_secs, Some(20));
        s.apply(SettingChange::SkipForwardSecs(Some(60)));
        let saved: serde_json::Value =
            serde_json::from_str(&s.to_json()).expect("to_json writes valid JSON");
        assert_eq!(
            saved,
            serde_json::json!({
                "skip_forward_secs": 60,
                "skip_back_secs": 20,
                "from_a_newer_version": {"on": true},
                "another": 3,
            })
        );
    }

    #[test]
    fn resetting_a_known_key_removes_it_but_keeps_the_unknown_ones() {
        let mut s = parsed(r#"{"skip_back_secs":20,"other":1}"#);
        s.apply(SettingChange::SkipBackSecs(None));
        assert_eq!(s.to_json(), r#"{"other":1}"#);
    }

    #[test]
    fn a_bad_known_value_is_dropped_when_saved_but_unknown_keys_stay() {
        let s = parsed(r#"{"skip_back_secs":"x","other":1}"#);
        assert_eq!(s.to_json(), r#"{"other":1}"#);
    }

    #[test]
    fn launch_asks_for_all_the_saved_settings() {
        let mut model = Model::default();
        let effects = send(&mut model, Event::Started);
        assert!(storage_ops(&effects)
            .iter()
            .any(|op| matches!(op, StorageOperation::LoadAllSettings)));
    }

    #[test]
    fn loaded_settings_take_effect() {
        let mut model = Model::default();
        send(&mut model, loaded(r#"{"skip_forward_secs":60}"#));
        assert_eq!(model.global_settings.skip_forward_secs, Some(60));
        assert_eq!(resolve([&model.global_settings]).skip_forward_secs, 60);
    }

    #[test]
    fn nothing_saved_leaves_the_defaults() {
        let mut model = Model::default();
        send(&mut model, nothing_saved());
        assert_eq!(model.global_settings, Settings::default());
        assert!(model.subscription_settings.is_empty());
    }

    #[test]
    fn unreadable_settings_leave_the_defaults() {
        for event in [
            loaded("not json"),
            loaded("[1,2]"),
            Event::SettingsLoaded(Box::new(StorageResult::Error("db locked".into()))),
        ] {
            let mut model = Model::default();
            send(&mut model, event);
            assert_eq!(model.global_settings, Settings::default());
        }
    }

    #[test]
    fn changing_a_setting_takes_effect_and_saves_only_what_is_overridden() {
        let mut model = Model::default();
        send(&mut model, nothing_saved());
        let effects = send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(60))),
        );
        assert_eq!(model.global_settings.skip_forward_secs, Some(60));
        assert!(matches!(
            storage_ops(&effects).as_slice(),
            [StorageOperation::SaveSettings { scope: SettingsScope::Global, json }]
                if json == r#"{"skip_forward_secs":60}"#
        ));
        assert!(effects.iter().any(|e| matches!(e, Effect::Render(_))));
    }

    #[test]
    fn a_change_keeps_the_other_overrides() {
        let mut model = Model::default();
        send(&mut model, loaded(r#"{"skip_back_secs":10}"#));
        let effects = send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::ResumeRewindSecs(Some(5))),
        );
        let ops = storage_ops(&effects);
        let [StorageOperation::SaveSettings { json, .. }] = ops.as_slice() else {
            panic!("expected one save, got {ops:?}");
        };
        assert_eq!(
            parsed(json),
            Settings {
                skip_back_secs: Some(10),
                resume_rewind_secs: Some(5),
                ..Settings::default()
            }
        );
    }

    #[test]
    fn resetting_a_setting_removes_it_from_what_is_saved() {
        let mut model = Model::default();
        send(&mut model, loaded(r#"{"skip_forward_secs":60}"#));
        let effects = send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(None)),
        );
        assert_eq!(model.global_settings, Settings::default());
        assert!(matches!(
            storage_ops(&effects).as_slice(),
            [StorageOperation::SaveSettings { json, .. }] if json == "{}"
        ));
    }

    #[test]
    fn a_change_is_not_saved_before_the_load_answers() {
        let mut model = Model::default();
        let effects = send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(60))),
        );
        assert_eq!(model.global_settings.skip_forward_secs, Some(60));
        assert!(storage_ops(&effects).is_empty());
    }

    #[test]
    fn a_failed_read_holds_saving_so_the_saved_settings_are_not_overwritten() {
        let mut model = Model::default();
        send(&mut model, read_failed());
        let effects = send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(60))),
        );
        assert_eq!(model.global_settings.skip_forward_secs, Some(60));
        assert!(storage_ops(&effects).is_empty());
        assert!(effects.iter().any(|e| matches!(e, Effect::Render(_))));
    }

    #[test]
    fn an_unparseable_document_is_replaced_by_the_next_change() {
        let mut model = Model::default();
        send(&mut model, loaded("not json"));
        let effects = send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(60))),
        );
        assert!(matches!(
            storage_ops(&effects).as_slice(),
            [StorageOperation::SaveSettings { json, .. }]
                if json == r#"{"skip_forward_secs":60}"#
        ));
    }

    #[test]
    fn a_settings_write_that_works_changes_nothing_the_user_sees() {
        let mut model = Model::default();
        let effects = send(
            &mut model,
            Event::SettingsSaved {
                scope: SettingsScope::Global,
                result: Box::new(StorageResult::Success),
            },
        );
        assert!(storage_ops(&effects).is_empty());
        assert!(save_error(&model).is_none());
    }

    // -- The settings page --

    #[test]
    fn nothing_set_shows_every_setting_at_its_app_default() {
        let view = settings_view(
            &Settings::default(),
            &ResolvedSettings::default(),
            PageLevel::Global,
        );
        let defaults = ResolvedSettings::default();
        for (shown, default) in [
            (view.skip_forward_secs, defaults.skip_forward_secs),
            (view.skip_back_secs, defaults.skip_back_secs),
            (view.resume_rewind_secs, defaults.resume_rewind_secs),
        ] {
            assert_eq!(
                shown,
                SettingValue {
                    value: default,
                    reset_value: default,
                    is_set: false,
                    advanced: false
                }
            );
        }
    }

    #[test]
    fn a_set_value_shows_as_set_and_remembers_what_a_reset_would_give() {
        let view = settings_view(
            &skip_forward(60),
            &ResolvedSettings::default(),
            PageLevel::Global,
        );
        assert_eq!(
            view.skip_forward_secs,
            SettingValue {
                value: 60,
                reset_value: ResolvedSettings::default().skip_forward_secs,
                is_set: true,
                advanced: false
            }
        );
        assert!(!view.skip_back_secs.is_set);
    }

    #[test]
    fn a_value_set_to_the_default_still_counts_as_set() {
        let default = ResolvedSettings::default().skip_forward_secs;
        let view = settings_view(
            &skip_forward(default),
            &ResolvedSettings::default(),
            PageLevel::Global,
        );
        assert!(view.skip_forward_secs.is_set);
    }

    #[test]
    fn the_view_model_carries_the_settings_and_follows_changes() {
        let mut model = Model::default();
        assert!(!Pollux.view(&model).settings.skip_back_secs.is_set);
        send(&mut model, nothing_saved());
        send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipBackSecs(Some(10))),
        );
        let shown = Pollux.view(&model).settings.skip_back_secs;
        assert_eq!((shown.value, shown.is_set), (10, true));
        send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipBackSecs(None)),
        );
        assert!(!Pollux.view(&model).settings.skip_back_secs.is_set);
    }

    #[test]
    fn the_default_view_is_every_setting_at_its_default() {
        let view = SettingsView::default();
        assert_eq!(view.skip_forward_secs.value, SKIP_FORWARD_SECS);
        assert!(!view.skip_forward_secs.is_set);
    }

    // -- Subscription settings --

    fn sub(id: &str) -> SettingsScope {
        SettingsScope::Subscription(id.to_string())
    }

    fn set_sub(id: &str, change: SettingChange) -> Event {
        Event::SetSubscriptionSetting {
            subscription_id: id.to_string(),
            change,
        }
    }

    #[test]
    fn each_level_loads_into_its_own_settings() {
        let mut model = Model::default();
        send(
            &mut model,
            loaded_all(vec![
                saved(SettingsScope::Global, r#"{"skip_forward_secs":45}"#),
                saved(sub("a"), r#"{"skip_forward_secs":60}"#),
                saved(sub("b"), r#"{"skip_back_secs":10}"#),
            ]),
        );
        assert_eq!(model.global_settings.skip_forward_secs, Some(45));
        assert_eq!(model.subscription_settings["a"].skip_forward_secs, Some(60));
        assert_eq!(model.subscription_settings["a"].skip_back_secs, None);
        assert_eq!(model.subscription_settings["b"].skip_back_secs, Some(10));
        assert!(!model.subscription_settings.contains_key("c"));
    }

    #[test]
    fn an_unreadable_document_only_affects_its_own_level() {
        let mut model = Model::default();
        send(
            &mut model,
            loaded_all(vec![
                saved(SettingsScope::Global, r#"{"skip_forward_secs":45}"#),
                saved(sub("a"), "not json"),
                saved(sub("b"), r#"{"skip_back_secs":10}"#),
            ]),
        );
        assert_eq!(model.global_settings.skip_forward_secs, Some(45));
        assert!(!model.subscription_settings.contains_key("a"));
        assert_eq!(model.subscription_settings["b"].skip_back_secs, Some(10));
    }

    #[test]
    fn a_subscription_change_saves_only_that_subscriptions_document() {
        let mut model = Model::default();
        send(
            &mut model,
            loaded_all(vec![
                saved(SettingsScope::Global, r#"{"skip_forward_secs":45}"#),
                saved(sub("a"), r#"{"skip_back_secs":10}"#),
            ]),
        );
        let effects = send(
            &mut model,
            set_sub("a", SettingChange::SkipForwardSecs(Some(60))),
        );
        let ops = storage_ops(&effects);
        let [StorageOperation::SaveSettings { scope, json }] = ops.as_slice() else {
            panic!("expected one save, got {ops:?}");
        };
        assert_eq!(scope, &sub("a"));
        assert_eq!(json, r#"{"skip_back_secs":10,"skip_forward_secs":60}"#);
        // The global level is untouched.
        assert_eq!(model.global_settings.skip_forward_secs, Some(45));
        assert!(effects.iter().any(|e| matches!(e, Effect::Render(_))));
    }

    #[test]
    fn a_subscription_with_nothing_set_can_be_changed() {
        let mut model = Model::default();
        send(&mut model, nothing_saved());
        let effects = send(
            &mut model,
            set_sub("new", SettingChange::SkipBackSecs(Some(5))),
        );
        assert_eq!(model.subscription_settings["new"].skip_back_secs, Some(5));
        assert!(matches!(
            storage_ops(&effects).as_slice(),
            [StorageOperation::SaveSettings { scope, json }]
                if scope == &sub("new") && json == r#"{"skip_back_secs":5}"#
        ));
    }

    #[test]
    fn resetting_a_subscription_setting_removes_it_from_what_is_saved() {
        let mut model = Model::default();
        send(
            &mut model,
            loaded_all(vec![saved(sub("a"), r#"{"skip_forward_secs":60}"#)]),
        );
        let effects = send(
            &mut model,
            set_sub("a", SettingChange::SkipForwardSecs(None)),
        );
        assert_eq!(model.subscription_settings["a"], Settings::default());
        assert!(matches!(
            storage_ops(&effects).as_slice(),
            [StorageOperation::SaveSettings { json, .. }] if json == "{}"
        ));
    }

    #[test]
    fn subscription_changes_are_held_like_global_ones_until_the_load_answers() {
        for load in [None, Some(read_failed())] {
            let mut model = Model::default();
            if let Some(load) = load {
                send(&mut model, load);
            }
            let effects = send(
                &mut model,
                set_sub("a", SettingChange::SkipBackSecs(Some(5))),
            );
            assert_eq!(model.subscription_settings["a"].skip_back_secs, Some(5));
            assert!(storage_ops(&effects).is_empty());
        }
    }

    // -- The subscription settings page --

    fn select(model: &mut Model, id: &str) {
        model.selected_subscription = Some(crate::domain::Subscription {
            id: id.to_string(),
            feed_url: "https://example.com/f.rss".into(),
            title: "Feed".into(),
            artwork_url: None,
            description: None,
            last_refreshed: None,
            created_at: 0,
            etag: None,
            last_modified: None,
            last_refresh_error: None,
            retry_after_until: None,
        });
    }

    #[test]
    fn a_subscription_that_set_nothing_shows_the_global_values() {
        let mut model = Model::default();
        model.global_settings.skip_forward_secs = Some(45);
        let view = subscription_view(&model, "a");
        assert_eq!(
            view.skip_forward_secs,
            SettingValue {
                value: 45,
                reset_value: 45,
                is_set: false,
                advanced: false
            }
        );
        // Not set anywhere: the app default.
        assert_eq!(view.skip_back_secs.value, SKIP_BACKWARD_SECS);
        assert!(!view.skip_back_secs.is_set);
    }

    #[test]
    fn a_subscription_override_shows_as_set_and_resets_to_the_global_value() {
        let mut model = Model::default();
        model.global_settings.skip_forward_secs = Some(45);
        model
            .subscription_settings
            .insert("a".into(), skip_forward(60));
        let view = subscription_view(&model, "a");
        assert_eq!(
            view.skip_forward_secs,
            SettingValue {
                value: 60,
                reset_value: 45,
                is_set: true,
                advanced: false
            }
        );
        // Another subscription is unaffected.
        assert!(!subscription_view(&model, "b").skip_forward_secs.is_set);
    }

    #[test]
    fn the_global_page_is_not_affected_by_a_subscription() {
        let mut model = Model::default();
        model
            .subscription_settings
            .insert("a".into(), skip_forward(60));
        assert!(!global_view(&model).skip_forward_secs.is_set);
    }

    #[test]
    fn the_detail_view_carries_the_selected_subscriptions_settings() {
        let mut model = Model::default();
        // Nothing selected: the defaults.
        assert!(
            !Pollux
                .view(&model)
                .subscription_detail
                .settings
                .skip_back_secs
                .is_set
        );

        select(&mut model, "a");
        send(&mut model, nothing_saved());
        send(
            &mut model,
            set_sub("a", SettingChange::SkipBackSecs(Some(10))),
        );
        let shown = Pollux
            .view(&model)
            .subscription_detail
            .settings
            .skip_back_secs;
        assert_eq!((shown.value, shown.is_set), (10, true));
        // The global page is unchanged.
        assert!(!Pollux.view(&model).settings.skip_back_secs.is_set);

        send(&mut model, set_sub("a", SettingChange::SkipBackSecs(None)));
        assert!(
            !Pollux
                .view(&model)
                .subscription_detail
                .settings
                .skip_back_secs
                .is_set
        );
    }

    #[test]
    fn a_global_change_shows_through_an_unset_subscription_setting() {
        let mut model = Model::default();
        select(&mut model, "a");
        send(&mut model, nothing_saved());
        send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipBackSecs(Some(5))),
        );
        let shown = Pollux
            .view(&model)
            .subscription_detail
            .settings
            .skip_back_secs;
        assert_eq!(
            shown,
            SettingValue {
                value: 5,
                reset_value: 5,
                is_set: false,
                advanced: false
            }
        );
    }

    // -- Changes made while the launch load is pending --

    fn saves(effects: &[Effect]) -> Vec<(SettingsScope, String)> {
        storage_ops(effects)
            .into_iter()
            .filter_map(|op| match op {
                StorageOperation::SaveSettings { scope, json } => Some((scope, json)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_change_made_before_the_load_answers_is_kept_over_what_was_saved_and_saved() {
        let mut model = Model::default();
        let before = send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(60))),
        );
        assert!(storage_ops(&before).is_empty());

        let effects = send(
            &mut model,
            loaded(r#"{"skip_forward_secs":45,"skip_back_secs":10}"#),
        );
        assert_eq!(model.global_settings.skip_forward_secs, Some(60));
        // What was saved besides the change is kept.
        assert_eq!(model.global_settings.skip_back_secs, Some(10));
        assert_eq!(
            saves(&effects),
            vec![(
                SettingsScope::Global,
                r#"{"skip_back_secs":10,"skip_forward_secs":60}"#.to_string()
            )]
        );
        assert!(effects.iter().any(|e| matches!(e, Effect::Render(_))));
        assert!(model.pending_settings.is_empty());
    }

    #[test]
    fn a_change_made_before_the_load_is_saved_even_when_nothing_was_saved() {
        let mut model = Model::default();
        send(
            &mut model,
            set_sub("a", SettingChange::SkipBackSecs(Some(5))),
        );
        let effects = send(&mut model, nothing_saved());
        assert_eq!(
            saves(&effects),
            vec![(sub("a"), r#"{"skip_back_secs":5}"#.to_string())]
        );
    }

    #[test]
    fn a_reset_made_before_the_load_removes_what_was_saved() {
        let mut model = Model::default();
        send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(None)),
        );
        let effects = send(
            &mut model,
            loaded(r#"{"skip_forward_secs":45,"skip_back_secs":10}"#),
        );
        assert_eq!(model.global_settings.skip_forward_secs, None);
        assert_eq!(
            saves(&effects),
            vec![(
                SettingsScope::Global,
                r#"{"skip_back_secs":10}"#.to_string()
            )]
        );
    }

    #[test]
    fn several_changes_before_the_load_apply_in_order_and_save_each_level_once() {
        let mut model = Model::default();
        for event in [
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(60))),
            set_sub("a", SettingChange::SkipBackSecs(Some(5))),
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(90))),
        ] {
            send(&mut model, event);
        }
        let effects = send(&mut model, nothing_saved());
        assert_eq!(model.global_settings.skip_forward_secs, Some(90));
        assert_eq!(
            saves(&effects),
            vec![
                (
                    SettingsScope::Global,
                    r#"{"skip_forward_secs":90}"#.to_string()
                ),
                (sub("a"), r#"{"skip_back_secs":5}"#.to_string()),
            ]
        );
    }

    #[test]
    fn a_change_before_a_failed_read_stays_in_memory_and_is_not_saved() {
        let mut model = Model::default();
        send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(60))),
        );
        let effects = send(&mut model, read_failed());
        assert!(storage_ops(&effects).is_empty());
        assert_eq!(model.global_settings.skip_forward_secs, Some(60));
        assert!(!model.settings_loaded);
        assert_eq!(model.pending_settings.len(), 1);
    }

    #[test]
    fn changes_after_the_load_save_at_once_and_queue_nothing() {
        let mut model = Model::default();
        send(&mut model, nothing_saved());
        let effects = send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(60))),
        );
        assert_eq!(saves(&effects).len(), 1);
        assert!(model.pending_settings.is_empty());
    }

    // -- Retrying a failed launch read --

    fn load_requests(effects: &[Effect]) -> usize {
        storage_ops(effects)
            .iter()
            .filter(|op| matches!(op, StorageOperation::LoadAllSettings))
            .count()
    }

    #[test]
    fn a_failed_launch_read_is_asked_again_when_the_app_next_comes_forward() {
        let mut model = Model::default();
        send(&mut model, Event::Started);
        send(&mut model, read_failed());

        let effects = send(&mut model, Event::RetrySettingsLoad);
        assert_eq!(load_requests(&effects), 1);
    }

    #[test]
    fn nothing_is_asked_again_once_a_read_has_succeeded() {
        let mut model = Model::default();
        send(&mut model, Event::Started);
        send(&mut model, nothing_saved());

        let effects = send(&mut model, Event::RetrySettingsLoad);
        assert_eq!(load_requests(&effects), 0);
    }

    #[test]
    fn nothing_is_asked_again_while_the_launch_read_is_still_on_its_way() {
        let mut model = Model::default();
        send(&mut model, Event::Started);
        // The first activation arrives right after launch, before the read has answered.
        let effects = send(&mut model, Event::RetrySettingsLoad);
        assert_eq!(load_requests(&effects), 0);
    }

    #[test]
    fn two_activations_before_the_retry_answers_send_one_request() {
        let mut model = Model::default();
        send(&mut model, Event::Started);
        send(&mut model, read_failed());

        let first = send(&mut model, Event::RetrySettingsLoad);
        let second = send(&mut model, Event::RetrySettingsLoad);
        assert_eq!(load_requests(&first), 1);
        assert_eq!(load_requests(&second), 0);
    }

    #[test]
    fn a_retry_that_fails_again_is_tried_at_the_next_activation() {
        let mut model = Model::default();
        send(&mut model, Event::Started);
        send(&mut model, read_failed());
        send(&mut model, Event::RetrySettingsLoad);
        send(&mut model, read_failed());

        let effects = send(&mut model, Event::RetrySettingsLoad);
        assert_eq!(load_requests(&effects), 1);
    }

    #[test]
    fn a_retry_that_succeeds_saves_what_was_changed_meanwhile_over_what_was_saved() {
        let mut model = Model::default();
        send(&mut model, Event::Started);
        send(&mut model, read_failed());
        // Changed after the failed read: in effect, but not saved.
        let held = send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(60))),
        );
        assert!(storage_ops(&held).is_empty());
        send(&mut model, Event::RetrySettingsLoad);

        let effects = send(&mut model, loaded(r#"{"skip_back_secs":10}"#));
        assert!(model.settings_loaded);
        assert_eq!(model.global_settings.skip_forward_secs, Some(60));
        assert_eq!(model.global_settings.skip_back_secs, Some(10));
        assert_eq!(
            saves(&effects),
            vec![(
                SettingsScope::Global,
                r#"{"skip_back_secs":10,"skip_forward_secs":60}"#.to_string()
            )]
        );
        assert!(model.pending_settings.is_empty());

        // Saving works as normal from here, and nothing is asked again.
        let later = send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipBackSecs(Some(15))),
        );
        assert_eq!(saves(&later).len(), 1);
        assert_eq!(
            load_requests(&send(&mut model, Event::RetrySettingsLoad)),
            0
        );
    }

    // -- Changes outside what a setting accepts are ignored --

    #[test]
    fn a_change_outside_what_a_setting_accepts_is_ignored() {
        let mut model = Model::default();
        send(&mut model, nothing_saved());
        for change in [
            SettingChange::SkipForwardSecs(Some(0)),
            SettingChange::SkipForwardSecs(Some(3601)),
            SettingChange::SkipBackSecs(Some(0)),
            SettingChange::SkipBackSecs(Some(u32::MAX)),
            SettingChange::ResumeRewindSecs(Some(601)),
            SettingChange::ResumeRewindSecs(Some(u32::MAX)),
        ] {
            for event in [Event::SetGlobalSetting(change), set_sub("a", change)] {
                let effects = send(&mut model, event);
                assert!(storage_ops(&effects).is_empty(), "{change:?} was saved");
            }
        }
        // Nothing took effect, at either level, and nothing was created for the subscription.
        assert_eq!(model.global_settings, Settings::default());
        assert!(model.subscription_settings.is_empty());
    }

    #[test]
    fn an_ignored_change_is_not_queued_while_the_launch_read_is_pending() {
        let mut model = Model::default();
        send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(0))),
        );
        assert!(model.pending_settings.is_empty());
        assert_eq!(model.global_settings, Settings::default());
        // So nothing is saved when the read answers.
        let effects = send(&mut model, nothing_saved());
        assert!(saves(&effects).is_empty());
    }

    #[test]
    fn the_edges_of_what_a_setting_accepts_and_a_reset_are_applied_and_saved() {
        let mut model = Model::default();
        send(&mut model, nothing_saved());
        for change in [
            SettingChange::SkipForwardSecs(Some(1)),
            SettingChange::SkipBackSecs(Some(3600)),
            SettingChange::ResumeRewindSecs(Some(0)),
            SettingChange::ResumeRewindSecs(Some(600)),
            SettingChange::SkipForwardSecs(None),
        ] {
            let effects = send(&mut model, Event::SetGlobalSetting(change));
            assert_eq!(saves(&effects).len(), 1, "{change:?} was not saved");
        }
        assert_eq!(model.global_settings.skip_forward_secs, None);
        assert_eq!(model.global_settings.skip_back_secs, Some(3600));
        assert_eq!(model.global_settings.resume_rewind_secs, Some(600));
    }

    // --- Next episode, the playlist level's one setting so far ---

    #[test]
    fn next_episode_is_saved_by_name_and_read_back() {
        let mut level = Settings::default();
        level.apply(SettingChange::NextEpisode(Some(NextEpisode::FromTheTop)));
        let saved: serde_json::Value =
            serde_json::from_str(&level.to_json()).expect("to_json writes valid JSON");
        assert_eq!(saved, serde_json::json!({ "next_episode": "from_the_top" }));
        assert_eq!(parsed(&level.to_json()), level);

        level.apply(SettingChange::NextEpisode(Some(NextEpisode::PlayNext)));
        assert_eq!(
            parsed(&level.to_json()).next_episode,
            Some(NextEpisode::PlayNext)
        );
        // Reset removes the key.
        level.apply(SettingChange::NextEpisode(None));
        assert_eq!(level.to_json(), "{}");
    }

    #[test]
    fn a_bad_next_episode_is_unset_and_the_other_keys_are_kept() {
        let level = parsed(r#"{"next_episode": "sideways", "skip_back_secs": 20}"#);
        assert_eq!(level.next_episode, None);
        assert_eq!(level.skip_back_secs, Some(20));
        assert_eq!(parsed(r#"{"next_episode": 3}"#).next_episode, None);
    }

    #[test]
    fn the_playlist_value_wins_over_the_global_one_and_play_next_is_the_default() {
        let from_the_top = Settings {
            next_episode: Some(NextEpisode::FromTheTop),
            ..Settings::default()
        };
        let play_next = Settings {
            next_episode: Some(NextEpisode::PlayNext),
            ..Settings::default()
        };
        let none = Settings::default();
        assert_eq!(resolve([&none]).next_episode, NextEpisode::PlayNext);
        assert_eq!(
            resolve([&none, &from_the_top]).next_episode,
            NextEpisode::FromTheTop
        );
        assert_eq!(
            resolve([&play_next, &from_the_top]).next_episode,
            NextEpisode::PlayNext
        );
        assert_eq!(
            resolve([&from_the_top, &play_next]).next_episode,
            NextEpisode::FromTheTop
        );
    }

    #[test]
    fn a_playlists_setting_is_a_document_of_its_own_level() {
        let mut model = Model::default();
        let _ = set(
            &mut model,
            SettingsScope::Playlist("p".into()),
            SettingChange::NextEpisode(Some(NextEpisode::FromTheTop)),
        );
        assert_eq!(
            model.playlist_settings["p"].next_episode,
            Some(NextEpisode::FromTheTop)
        );
        assert!(model.global_settings.next_episode.is_none());
        // Saved documents at launch fill the level back in.
        let mut fresh = Model::default();
        let _ = on_loaded(
            &mut fresh,
            StorageResult::AllSettings(vec![SavedSettings {
                scope: SettingsScope::Playlist("p".into()),
                json: r#"{"next_episode":"from_the_top"}"#.into(),
            }]),
        );
        assert_eq!(
            fresh.playlist_settings["p"].next_episode,
            Some(NextEpisode::FromTheTop)
        );
    }

    // --- Resolving along a route (ADR-0044) ---

    use crate::domain::{Playlist, PlaylistSource, PlaylistSourceEntry};

    fn skip(secs: u32) -> Settings {
        Settings {
            skip_forward_secs: Some(secs),
            ..Settings::default()
        }
    }

    /// A includes B, and B has show s. Returns the model and the route of an episode of s played
    /// from A (through A's entry for B and B's entry for s).
    fn a_includes_b() -> (Model, PlaybackRoute) {
        let b_entry = PlaylistSourceEntry::new(PlaylistSource::Subscription { id: "s".into() });
        let a_entry = PlaylistSourceEntry::new(PlaylistSource::Playlist { id: "b".into() });
        let route = PlaybackRoute::from_playlist_steps([
            ("a".to_string(), a_entry.id.clone()),
            ("b".to_string(), b_entry.id.clone()),
        ]);
        let model = Model {
            playlists: vec![
                Playlist {
                    id: "a".into(),
                    name: "A".into(),
                    sources: vec![a_entry],
                    rules: vec![],
                },
                Playlist {
                    id: "b".into(),
                    name: "B".into(),
                    sources: vec![b_entry],
                    rules: vec![],
                },
            ],
            playlists_loaded: true,
            ..Model::default()
        };
        (model, route)
    }

    fn forward(model: &Model, route: &PlaybackRoute) -> u32 {
        resolve_for_route(model, "s", route).skip_forward_secs
    }

    #[test]
    fn the_playlist_playback_started_from_is_the_most_local() {
        let (mut model, route) = a_includes_b();
        model.playlist_settings.insert("a".into(), skip(60));
        model.playlist_settings.insert("b".into(), skip(20));
        // From A, A's 60 wins over B's 20.
        assert_eq!(forward(&model, &route), 60);
        // From B, the route is only B's step, so B's 20.
        let from_b = PlaybackRoute::from_playlist_steps([("b".to_string(), {
            model.playlists[1].sources[0].id.clone()
        })]);
        assert_eq!(forward(&model, &from_b), 20);
    }

    #[test]
    fn an_unset_value_falls_through_the_route_then_the_show_then_global() {
        let (mut model, route) = a_includes_b();
        // A sets nothing, so B's applies.
        model.playlist_settings.insert("b".into(), skip(20));
        assert_eq!(forward(&model, &route), 20);
        // Neither: the show's own.
        model.playlist_settings.clear();
        model.subscription_settings.insert("s".into(), skip(45));
        assert_eq!(forward(&model, &route), 45);
        // A playlist's value beats the show's.
        model.playlist_settings.insert("a".into(), skip(60));
        assert_eq!(forward(&model, &route), 60);
        // None: global, else the app default.
        model.playlist_settings.clear();
        model.subscription_settings.clear();
        model.global_settings = skip(75);
        assert_eq!(forward(&model, &route), 75);
        model.global_settings = Settings::default();
        assert_eq!(forward(&model, &route), SKIP_FORWARD_SECS);
    }

    #[test]
    fn settings_resolve_one_at_a_time_along_the_route() {
        let (mut model, route) = a_includes_b();
        model.playlist_settings.insert("a".into(), skip(60));
        model.playlist_settings.insert(
            "b".into(),
            Settings {
                skip_back_secs: Some(10),
                resume_rewind_secs: Some(5),
                ..Settings::default()
            },
        );
        let resolved = resolve_for_route(&model, "s", &route);
        assert_eq!(resolved.skip_forward_secs, 60);
        assert_eq!(resolved.skip_back_secs, 10);
        assert_eq!(resolved.resume_rewind_secs, 5);
    }

    #[test]
    fn a_queue_step_and_a_missing_playlist_add_nothing() {
        let (mut model, route) = a_includes_b();
        model.playlist_settings.insert("a".into(), skip(60));
        let mut steps: Vec<RouteStep> = vec![RouteStep::Queue];
        steps.extend(route.steps().iter().cloned());
        let queued = PlaybackRoute::try_from(steps).expect("a queue step at the head is valid");
        assert_eq!(forward(&model, &queued), 60);
        // A playlist that is gone has no settings: the next level up answers.
        model.playlist_settings.remove("a");
        model.playlist_settings.insert("b".into(), skip(20));
        assert_eq!(forward(&model, &route), 20);
        // No route at all (a show or the library): the show, then global.
        model.playlist_settings.clear();
        model.global_settings = skip(75);
        assert_eq!(forward(&model, &PlaybackRoute::default()), 75);
    }

    #[test]
    fn a_route_is_intact_while_every_playlist_and_entry_is_there() {
        let (mut model, route) = a_includes_b();
        assert!(route_intact(&model, &route));
        assert!(route_intact(&model, &PlaybackRoute::default()));
        // An entry removed from B.
        model.playlists[1].sources.clear();
        assert!(!route_intact(&model, &route));
        // A playlist removed.
        let (mut model, route) = a_includes_b();
        model.playlists.remove(0);
        assert!(!route_intact(&model, &route));
        // Before the playlists are read nothing is known to be gone.
        model.playlists_loaded = false;
        assert!(route_intact(&model, &route));
    }

    // --- The Advanced switch (US-0233) ---

    #[test]
    fn which_settings_are_advanced_depends_on_the_level_being_edited() {
        use SettingKind::{NextEpisode, ResumeRewind, SkipBack, SkipForward};
        // On a playlist the skip and rewind overrides are behind the switch; Next episode is not.
        for kind in [SkipForward, SkipBack, ResumeRewind] {
            assert!(is_advanced(PageLevel::Playlist, kind));
            // They are the everyday settings on the global page and a show's.
            assert!(!is_advanced(PageLevel::Global, kind));
            assert!(!is_advanced(PageLevel::Subscription, kind));
        }
        for page in [
            PageLevel::Global,
            PageLevel::Subscription,
            PageLevel::Playlist,
        ] {
            assert!(!is_advanced(page, NextEpisode));
        }
    }

    #[test]
    fn the_pages_carry_the_declaration_for_the_shell_to_follow() {
        let mut model = Model::default();
        let global = global_view(&model);
        let show = subscription_view(&model, "s");
        for view in [&global, &show] {
            assert!(!view.skip_forward_secs.advanced);
            assert!(!view.skip_back_secs.advanced);
            assert!(!view.resume_rewind_secs.advanced);
        }
        assert!(!SettingsView::default().skip_forward_secs.advanced);
        // A setting being set does not change where it is: it is still advanced on a playlist.
        model.playlist_settings.insert("p".into(), skip_forward(60));
        let level = model.playlist_settings["p"].clone();
        let playlist = settings_view(
            &level,
            &resolve([&model.global_settings]),
            PageLevel::Playlist,
        );
        assert!(playlist.skip_forward_secs.advanced && playlist.skip_forward_secs.is_set);
    }

    // --- The global page: Next episode, and the permanent Advanced opt-in ---

    #[test]
    fn the_global_page_has_a_next_episode_choice_that_follows_the_app_default() {
        let mut model = Model::default();
        let view = global_view(&model);
        assert_eq!(view.next_episode.value, NextEpisode::PlayNext);
        assert_eq!(view.next_episode.reset_value, NextEpisode::PlayNext);
        assert!(!view.next_episode.is_set && !view.next_episode.advanced);

        let _ = set(
            &mut model,
            SettingsScope::Global,
            SettingChange::NextEpisode(Some(NextEpisode::FromTheTop)),
        );
        let view = global_view(&model);
        assert_eq!(view.next_episode.value, NextEpisode::FromTheTop);
        assert!(view.next_episode.is_set);
        // A reset gives the app default.
        let _ = set(
            &mut model,
            SettingsScope::Global,
            SettingChange::NextEpisode(None),
        );
        assert!(!global_view(&model).next_episode.is_set);
        assert_eq!(
            global_view(&model).next_episode.value,
            NextEpisode::PlayNext
        );
    }

    #[test]
    fn a_show_page_shows_the_global_next_episode_it_follows() {
        let mut model = Model::default();
        model.global_settings.next_episode = Some(NextEpisode::FromTheTop);
        let view = subscription_view(&model, "s");
        assert_eq!(view.next_episode.value, NextEpisode::FromTheTop);
        assert_eq!(view.next_episode.reset_value, NextEpisode::FromTheTop);
        assert!(!view.next_episode.is_set);
    }

    #[test]
    fn showing_advanced_settings_all_the_time_is_a_saved_preference_that_starts_off() {
        let mut model = Model::default();
        assert!(!show_advanced(&model));
        let _ = set(
            &mut model,
            SettingsScope::Global,
            SettingChange::ShowAdvanced(Some(true)),
        );
        assert!(show_advanced(&model));
        // It is saved in the global document, by name, and read back.
        let saved = model.global_settings.to_json();
        let value: serde_json::Value = serde_json::from_str(&saved).expect("valid JSON");
        assert_eq!(value, serde_json::json!({ "show_advanced": true }));
        assert_eq!(parsed(&saved).show_advanced, Some(true));
        // Turning it off by reset, or by choosing off, shows them behind the switch again.
        let _ = set(
            &mut model,
            SettingsScope::Global,
            SettingChange::ShowAdvanced(Some(false)),
        );
        assert!(!show_advanced(&model));
        let _ = set(
            &mut model,
            SettingsScope::Global,
            SettingChange::ShowAdvanced(None),
        );
        assert_eq!(model.global_settings.to_json(), "{}");
    }

    #[test]
    fn only_the_global_level_decides_whether_advanced_settings_are_always_shown() {
        let mut model = Model::default();
        // A playlist or show document that somehow names the key does not turn it on.
        model.playlist_settings.insert(
            "p".into(),
            Settings {
                show_advanced: Some(true),
                ..Settings::default()
            },
        );
        assert!(!show_advanced(&model));
        // A bad value is read as unset, and the other keys are kept.
        let level = parsed(r#"{"show_advanced": "yes", "skip_back_secs": 20}"#);
        assert_eq!(level.show_advanced, None);
        assert_eq!(level.skip_back_secs, Some(20));
    }

    #[test]
    fn the_view_model_carries_the_preference_for_every_page_to_follow() {
        use crux_core::App;
        let mut model = Model::default();
        assert!(!crate::Pollux.view(&model).show_advanced);
        let _ = crate::Pollux
            .update(
                crate::Event::SetGlobalSetting(SettingChange::ShowAdvanced(Some(true))),
                &mut model,
            )
            .effects()
            .count();
        assert!(crate::Pollux.view(&model).show_advanced);
    }

    // --- A settings write that fails (US-0236) ---

    fn write_answered(scope: SettingsScope, result: StorageResult) -> Event {
        Event::SettingsSaved {
            scope,
            result: Box::new(result),
        }
    }

    fn failed() -> StorageResult {
        StorageResult::Error("disk full".into())
    }

    fn ready_model() -> Model {
        Model {
            settings_loaded: true,
            ..Model::default()
        }
    }

    fn save_ops(effects: &[Effect]) -> Vec<(SettingsScope, String)> {
        storage_ops(effects)
            .into_iter()
            .filter_map(|op| match op {
                StorageOperation::SaveSettings { scope, json } => Some((scope, json)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_failed_write_tells_the_user_and_the_change_stays_in_effect() {
        let mut model = ready_model();
        send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(60))),
        );
        assert!(
            save_error(&model).is_none(),
            "nothing is wrong until it fails"
        );

        send(&mut model, write_answered(SettingsScope::Global, failed()));
        assert_eq!(save_error(&model).as_deref(), Some(COULDNT_SAVE));
        // The change is still what the app uses, and what the page shows.
        assert_eq!(global_view(&model).skip_forward_secs.value, 60);
        assert_eq!(resolve([&model.global_settings]).skip_forward_secs, 60);
    }

    #[test]
    fn a_failed_write_of_the_show_pages_sort_tells_the_user_and_the_order_stays() {
        use crate::domain::{EpisodeSortOrder, Subscription};
        let mut model = ready_model();
        model.selected_subscription = Some(Subscription {
            id: "a".into(),
            feed_url: "https://example.com/a.rss".into(),
            title: "A".into(),
            artwork_url: None,
            description: None,
            last_refreshed: None,
            created_at: 0,
            etag: None,
            last_modified: None,
            last_refresh_error: None,
            retry_after_until: None,
        });
        send(
            &mut model,
            Event::SetEpisodeSort(EpisodeSortOrder::PubDateAsc),
        );
        send(
            &mut model,
            write_answered(SettingsScope::Subscription("a".into()), failed()),
        );
        // The page that made the change is still the one open, and it is told.
        assert_eq!(save_error(&model).as_deref(), Some(COULDNT_SAVE));
        assert_eq!(episode_order_for(&model, "a"), EpisodeSortOrder::PubDateAsc);
    }

    #[test]
    fn the_view_model_carries_the_notice() {
        use crux_core::App;
        let mut model = ready_model();
        assert!(crate::Pollux.view(&model).settings_save_error.is_none());
        send(&mut model, write_answered(SettingsScope::Global, failed()));
        assert_eq!(
            crate::Pollux.view(&model).settings_save_error.as_deref(),
            Some(COULDNT_SAVE)
        );
    }

    #[test]
    fn a_later_write_of_the_same_level_that_works_clears_it_and_other_levels_are_left() {
        let mut model = ready_model();
        let show = SettingsScope::Subscription("s".into());
        send(&mut model, write_answered(SettingsScope::Global, failed()));
        send(&mut model, write_answered(show.clone(), failed()));
        // Failing twice is one notice, not two.
        send(&mut model, write_answered(show.clone(), failed()));
        assert_eq!(model.settings_save_failed.len(), 2);

        send(
            &mut model,
            write_answered(SettingsScope::Global, StorageResult::Success),
        );
        assert!(
            save_error(&model).is_some(),
            "the show's is still not saved"
        );
        send(&mut model, write_answered(show, StorageResult::Success));
        assert!(save_error(&model).is_none());
    }

    #[test]
    fn another_change_after_a_failure_saves_the_whole_level_again() {
        let mut model = ready_model();
        send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(60))),
        );
        send(&mut model, write_answered(SettingsScope::Global, failed()));
        // The next change writes the level whole, so it carries the first one too.
        let effects = send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipBackSecs(Some(10))),
        );
        let writes = save_ops(&effects);
        assert_eq!(writes.len(), 1);
        let json: serde_json::Value = serde_json::from_str(&writes[0].1).expect("valid JSON");
        assert_eq!(
            json,
            serde_json::json!({ "skip_forward_secs": 60, "skip_back_secs": 10 })
        );
        send(
            &mut model,
            write_answered(SettingsScope::Global, StorageResult::Success),
        );
        assert!(save_error(&model).is_none());
    }

    #[test]
    fn trying_again_writes_only_the_failed_levels_as_they_are_now() {
        let mut model = ready_model();
        let show = SettingsScope::Subscription("s".into());
        send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(60))),
        );
        send(
            &mut model,
            Event::SetSubscriptionSetting {
                subscription_id: "s".into(),
                change: SettingChange::SkipBackSecs(Some(10)),
            },
        );
        // Only the global write fails.
        send(&mut model, write_answered(SettingsScope::Global, failed()));
        send(&mut model, write_answered(show, StorageResult::Success));

        let effects = send(&mut model, Event::RetrySettingsSave);
        let writes = save_ops(&effects);
        assert_eq!(
            writes.len(),
            1,
            "the show's level was saved and is left alone"
        );
        assert_eq!(writes[0].0, SettingsScope::Global);
        assert_eq!(writes[0].1, r#"{"skip_forward_secs":60}"#);
        // The notice stays until the retry is answered, and clears when it works.
        assert!(save_error(&model).is_some());
        send(
            &mut model,
            write_answered(SettingsScope::Global, StorageResult::Success),
        );
        assert!(save_error(&model).is_none());
        // With nothing failed, trying again writes nothing.
        assert!(save_ops(&send(&mut model, Event::RetrySettingsSave)).is_empty());
    }

    #[test]
    fn a_retry_that_fails_again_keeps_the_notice() {
        let mut model = ready_model();
        send(
            &mut model,
            Event::SetGlobalSetting(SettingChange::SkipForwardSecs(Some(60))),
        );
        send(&mut model, write_answered(SettingsScope::Global, failed()));
        send(&mut model, Event::RetrySettingsSave);
        send(&mut model, write_answered(SettingsScope::Global, failed()));
        assert!(save_error(&model).is_some());
        assert_eq!(model.settings_save_failed.len(), 1);
    }

    #[test]
    fn a_playlist_that_is_deleted_takes_its_failed_write_with_it() {
        let mut model = ready_model();
        let playlist = SettingsScope::Playlist("p".into());
        send(&mut model, write_answered(playlist, failed()));
        assert!(save_error(&model).is_some());
        forget_playlist(&mut model, "p");
        assert!(save_error(&model).is_none());
        // Another playlist's failure is not forgotten.
        send(
            &mut model,
            write_answered(SettingsScope::Playlist("q".into()), failed()),
        );
        forget_playlist(&mut model, "p");
        assert!(save_error(&model).is_some());
    }

    // --- Episode order (ADR-0028) ---

    #[test]
    fn episode_order_is_saved_by_name_and_a_bad_value_is_unset() {
        for (order, key) in [
            (EpisodeSortOrder::PubDateDesc, "newest_first"),
            (EpisodeSortOrder::PubDateAsc, "oldest_first"),
            (EpisodeSortOrder::TitleAsc, "title_a_z"),
        ] {
            let level = Settings {
                episode_order: Some(order),
                ..Settings::default()
            };
            let saved: serde_json::Value =
                serde_json::from_str(&level.to_json()).expect("valid JSON");
            assert_eq!(saved, serde_json::json!({ "episode_order": key }));
            assert_eq!(parsed(&level.to_json()), level);
        }
        let level = parsed(r#"{"episode_order": "sideways", "skip_back_secs": 20}"#);
        assert_eq!(level.episode_order, None);
        assert_eq!(level.skip_back_secs, Some(20));
        assert_eq!(parsed(r#"{"episode_order": 2}"#).episode_order, None);
    }

    #[test]
    fn a_shows_order_beats_the_global_one_and_newest_first_is_the_default() {
        let mut model = Model::default();
        assert_eq!(
            episode_order_for(&model, "a"),
            EpisodeSortOrder::PubDateDesc
        );
        model.global_settings.episode_order = Some(EpisodeSortOrder::PubDateAsc);
        assert_eq!(episode_order_for(&model, "a"), EpisodeSortOrder::PubDateAsc);
        model.subscription_settings.insert(
            "a".into(),
            Settings {
                episode_order: Some(EpisodeSortOrder::TitleAsc),
                ..Settings::default()
            },
        );
        assert_eq!(episode_order_for(&model, "a"), EpisodeSortOrder::TitleAsc);
        // Another show follows the global value.
        assert_eq!(episode_order_for(&model, "b"), EpisodeSortOrder::PubDateAsc);
    }

    #[test]
    fn the_pages_show_the_order_in_effect_what_a_reset_gives_and_whether_it_is_set() {
        let mut model = Model::default();
        let global = global_view(&model).episode_order;
        assert_eq!(global.value, EpisodeSortOrder::PubDateDesc);
        assert_eq!(global.reset_value, EpisodeSortOrder::PubDateDesc);
        assert!(!global.is_set && !global.advanced);

        model.global_settings.episode_order = Some(EpisodeSortOrder::PubDateAsc);
        let show = subscription_view(&model, "a").episode_order;
        // A show that sets none follows the global value, and a reset goes back to it.
        assert_eq!(show.value, EpisodeSortOrder::PubDateAsc);
        assert_eq!(show.reset_value, EpisodeSortOrder::PubDateAsc);
        assert!(!show.is_set);

        let _ = set(
            &mut model,
            SettingsScope::Subscription("a".into()),
            SettingChange::EpisodeOrder(Some(EpisodeSortOrder::TitleAsc)),
        );
        let show = subscription_view(&model, "a").episode_order;
        assert_eq!(show.value, EpisodeSortOrder::TitleAsc);
        assert_eq!(show.reset_value, EpisodeSortOrder::PubDateAsc);
        assert!(show.is_set);
    }

    #[test]
    fn the_show_pages_sort_is_the_shows_stored_order_and_each_show_has_its_own() {
        use crate::domain::Subscription;
        fn show(id: &str) -> Subscription {
            Subscription {
                id: id.into(),
                feed_url: format!("https://example.com/{id}.rss"),
                title: id.into(),
                artwork_url: None,
                description: None,
                last_refreshed: None,
                created_at: 0,
                etag: None,
                last_modified: None,
                last_refresh_error: None,
                retry_after_until: None,
            }
        }
        let mut model = ready_model();
        // Nothing open: the sort has nothing to apply to.
        let effects = send(
            &mut model,
            Event::SetEpisodeSort(EpisodeSortOrder::TitleAsc),
        );
        assert!(save_ops(&effects).is_empty());

        model.selected_subscription = Some(show("a"));
        let effects = send(
            &mut model,
            Event::SetEpisodeSort(EpisodeSortOrder::PubDateAsc),
        );
        // It is saved with the show's settings, so it outlasts the screen.
        assert_eq!(
            save_ops(&effects),
            vec![(
                SettingsScope::Subscription("a".into()),
                r#"{"episode_order":"oldest_first"}"#.to_string()
            )]
        );
        assert_eq!(episode_order_for(&model, "a"), EpisodeSortOrder::PubDateAsc);
        // Another show is not affected, and shows its own order when opened.
        assert_eq!(
            episode_order_for(&model, "b"),
            EpisodeSortOrder::PubDateDesc
        );
        model.selected_subscription = Some(show("b"));
        assert_eq!(
            crate::Pollux.view(&model).subscription_detail.sort_order,
            EpisodeSortOrder::PubDateDesc
        );
        model.selected_subscription = Some(show("a"));
        assert_eq!(
            crate::Pollux.view(&model).subscription_detail.sort_order,
            EpisodeSortOrder::PubDateAsc
        );
    }
}

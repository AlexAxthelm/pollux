//! The rule stack of the editor's draft (`playlists-editor`, "Rules"): add a rule of a kind,
//! remove, move, and change one rule's values. The stack is one ordered list applied top to
//! bottom ([[ADR-0047]]), so a rule is named by its place in it. The core says in words what each
//! rule does (`summary`), so every shell reads the stack the same way.

use crux_core::{render::render, Command};

use super::{counts, draft_mut, to_u32, Cmd};
use crate::domain::{AgeEnd, PlaylistRule, PlaylistStatus, Polarity, RuleKind, SortDirection};
use crate::model::Model;
use crate::playlist_resolver::RuleCounts;
use crate::view_model::EditorRuleView;

/// Adds a rule of `kind` at the bottom with its starting values. A playlist has at most one
/// Deduplicate, so adding a second does nothing.
pub(crate) fn add(model: &mut Model, kind: RuleKind) -> Cmd {
    let Some(editor) = draft_mut(model) else {
        return Command::done();
    };
    if kind == RuleKind::Deduplicate
        && editor
            .draft
            .rules
            .iter()
            .any(|r| r.kind() == RuleKind::Deduplicate)
    {
        return Command::done();
    }
    editor.draft.rules.push(kind.starting_rule());
    counts::after_edit(model)
}

/// Removes the rule at `index`.
pub(crate) fn remove(model: &mut Model, index: usize) -> Cmd {
    let Some(editor) = draft_mut(model) else {
        return Command::done();
    };
    if index >= editor.draft.rules.len() {
        return Command::done();
    }
    editor.draft.rules.remove(index);
    counts::after_edit(model)
}

/// Moves the rule at `index` so that it ends up at `to` (clamped to the end).
pub(crate) fn move_to(model: &mut Model, index: usize, to: usize) -> Cmd {
    let Some(editor) = draft_mut(model) else {
        return Command::done();
    };
    let rules = &mut editor.draft.rules;
    if index >= rules.len() {
        return Command::done();
    }
    let rule = rules.remove(index);
    rules.insert(to.min(rules.len()), rule);
    counts::after_edit(model)
}

/// Replaces the values of the rule at `index`. A rule keeps its kind (to change the kind, remove
/// it and add another), and a count is at least 1.
///
/// Unlike the other changes this does **not** work out the counts: values are typed and stepped
/// quickly, and counting on every keystroke is wasted work. The draft is changed at once, the
/// counts are blanked, and the shell sends `ResolvePlaylistDraft` when the listener pauses (or
/// at once for a switch or a choice).
pub(crate) fn set(model: &mut Model, index: usize, rule: PlaylistRule) -> Cmd {
    let Some(editor) = draft_mut(model) else {
        return Command::done();
    };
    let Some(current) = editor.draft.rules.get_mut(index) else {
        return Command::done();
    };
    if current.kind() != rule.kind() {
        return Command::done();
    }
    *current = clean(rule);
    // `counts_seq` is left as it is: an answer already on its way for the earlier values is used,
    // and is right, because it resolves the draft as it is when it arrives.
    editor.counts = None;
    render()
}

fn clean(rule: PlaylistRule) -> PlaylistRule {
    match rule {
        PlaylistRule::FirstN { count, polarity } => PlaylistRule::FirstN {
            count: count.max(1),
            polarity,
        },
        PlaylistRule::NPerSource {
            count,
            direction,
            polarity,
        } => PlaylistRule::NPerSource {
            count: count.max(1),
            direction,
            polarity,
        },
        other => other,
    }
}

pub(super) fn views(rules: &[PlaylistRule], counts: Option<&RuleCounts>) -> Vec<EditorRuleView> {
    rules
        .iter()
        .enumerate()
        .map(|(index, rule)| EditorRuleView {
            rule: rule.clone(),
            summary: summary(rule),
            count: counts
                .and_then(|c| c.after_rule.get(index))
                .map(|n| to_u32(*n)),
        })
        .collect()
}

fn polarity_word(polarity: Polarity) -> &'static str {
    match polarity {
        Polarity::Include => "Include",
        Polarity::Exclude => "Exclude",
    }
}

fn status_word(status: PlaylistStatus) -> &'static str {
    match status {
        PlaylistStatus::NotPlayed => "not played",
        PlaylistStatus::InProgress => "in progress",
        PlaylistStatus::Played => "played",
    }
}

/// What a rule does, in a line.
fn summary(rule: &PlaylistRule) -> String {
    match rule {
        PlaylistRule::Deduplicate => "Remove duplicates".to_string(),
        PlaylistRule::FirstN { count, polarity } => {
            let noun = if *count == 1 { "episode" } else { "episodes" };
            format!("{} · first {count} {noun}", polarity_word(*polarity))
        }
        PlaylistRule::NPerSource {
            count,
            direction,
            polarity,
        } => {
            let end = match direction {
                AgeEnd::Newest => "newest",
                AgeEnd::Oldest => "oldest",
            };
            format!("{} · {end} {count} per source", polarity_word(*polarity))
        }
        PlaylistRule::PlaybackStatus { statuses, polarity } => {
            let words: Vec<&str> = statuses.iter().map(|s| status_word(*s)).collect();
            let list = if words.is_empty() {
                "nothing chosen".to_string()
            } else {
                words.join(", ")
            };
            format!("{} · playback status · {list}", polarity_word(*polarity))
        }
        PlaylistRule::Title {
            text,
            case_sensitive,
            polarity,
        } => {
            let case = if *case_sensitive { " (match case)" } else { "" };
            format!(
                "{} · title contains \"{text}\"{case}",
                polarity_word(*polarity)
            )
        }
        PlaylistRule::SortByAge { direction } => match direction {
            SortDirection::Asc => "Sort · oldest first".to_string(),
            SortDirection::Desc => "Sort · newest first".to_string(),
        },
        PlaylistRule::SortBySource => "Sort · by source".to_string(),
    }
}

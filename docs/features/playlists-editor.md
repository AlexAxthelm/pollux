---
type: feature
status: accepted
priority: high
area: playlists
parent: "[[playlists]]"
depends:
  - "[[playlists]]"
  - "[[playlists-rules]]"
  - "[[subscription]]"
  - "[[library]]"
---
# Playlist Editor

The playlist editor is the interface for creating and editing a playlist. It combines the
sources, a stack of rules and a live preview of the resulting episode list.

*Built, in the core and on screens: create, rename and delete, sources, rules with counts, the preview, the playlist's settings, the loop confirmation, and undo and redo. Not built: the starting points other than Blank, the hand-picked list and pins, and the preview's order buttons and details menu (see each section).* The layout below comes from the user's sketch (November 2026).

**As built (core only; `shared/src/playlist_editor.rs`).** The draft lives in the core, as a whole copy of the playlist that the editor's actions change; the saved playlists do not change until Save lands. Events: `NewPlaylist` (blank: no name, no sources, Deduplicate on top), `EditPlaylist { playlist_id }` (a saved, readable playlist; convenience and unreadable ones, and any before the playlists have loaded, do nothing), `RenamePlaylistDraft`, `DiscardPlaylistDraft`, `SavePlaylistDraft`. The view (`PlaylistEditorView`, present while a draft is open) has the name, `is_new`, `dirty` (the shell asks before leaving when it is set), `can_save` (named, changed, no save out), `saving` and `error`. Save trims the name, stores the playlist whole, and when storage confirms updates the saved list in place (a new playlist goes last), closes the editor, and counts the library's rows again and resolves an open page again. A failed save keeps the draft and says "This playlist could not be saved"; Save can be pressed again. While a save is out the draft cannot be changed, replaced or discarded. 

**Delete.** `DeletePlaylist { playlist_id }` is for the user's own readable playlists (a convenience playlist, an unreadable one or an unknown id does nothing). The core's copies change when storage confirms, not before, so a failure leaves everything and shows "This playlist could not be deleted" on that playlist. On success the playlist leaves the saved list and every playlist's sources (storage removes it as a source in the same transaction; the first version drops it without asking, as the section on removing things other playlists depend on says); a draft of it is dropped (unless it is being saved: that write was asked for after the delete, so it comes back, as it does in storage), other drafts lose it as a source in both the draft and the saved copy so nothing shows as unsaved; the open page is closed if it is this playlist and resolved again otherwise; the library's numbers are counted again. A playlist being played from stays the active one until its episode ends, and then playback ends ([[playlists-playback]]). The confirmation dialog is the shell's.

**Sources (core; `playlist_editor.rs`).**

- *Events.* `ChoosePlaylistSources { picker, chosen }` is a picker being confirmed: the draft's sources of that picker's kind (the shows picker owns shows and All shows, the playlists picker owns playlists) become exactly `chosen`. An entry whose source stays keeps its id and place, one no longer chosen goes, and a newly chosen one is added at the end with an id of its own; a choice that does not belong to the picker is ignored, and a source twice in one choice is added once. `RemovePlaylistSource { entry_id }` and `MovePlaylistSource { entry_id, to }` (`to` is the place the entry ends up at, clamped to the end; it keeps its id, so a route naming it still holds, [[ADR-0044 An episode's settings come from the context it is played from]]) do the rest. All three are refused while a save is out and clear a failed save's message.
- *The view.* `PlaylistEditorView.sources` lists the rows in order: the entry id, the kind (show, playlist, All shows), the target's id (the pickers pre-check by it), the title, and `missing` for a show or playlist that is no longer there (unsubscribed, deleted, unreadable; the row stays so it can be removed). A convenience playlist can be a source.
- *Not offered to itself.* The core drops a playlist from its own choice, and the playlists picker leaves it out. That was left as it is when the loop confirmation was built, because a playlist that includes itself would be left out by the first resolution anyway, so it only adds a row that does nothing.

**The confirmation before a loop (core `playlist_editor/loops.rs`; the question is in `PlaylistEditorScreen.swift`; [[ADR-0048 Resolution leaves out a playlist already on the path, and the editor asks before a loop is made]], [[US-0244 Be asked before making a playlist loop]]).**

- *When it asks.* When a picker is confirmed with a playlist **newly** chosen that already includes the one being edited, directly or through other playlists (`includes_playlist`, a walk over the saved playlists), the choice is **held, not applied**. `PlaylistEditorView.loop_prompt` carries the question in words (`message`, and the `playlist_names` it is about) and the draft is unchanged. `ConfirmPlaylistLoop` applies the choice exactly as it was made, and is a step in Undo; `CancelPlaylistLoop` drops it.
- *What is held and said.* The held choice is the whole picker choice, so a clean playlist chosen with a looping one waits with it, and the message names only the ones that loop (one: "“Shared” already includes this playlist. Adding it makes a loop, and its copy of this playlist is left out."; several: "“A” and “B” already include this playlist. Adding them makes loops, and their copies of this playlist are left out.").
- *Edge cases.* A choice made again replaces a held one; a source already in the draft is not asked about again; a playlist never saved is in no other, so nothing it chooses loops; the shows picker never asks; nothing is confirmed while a save is out; and the held choice goes with the editor. A confirmed loop is saved like any source, and resolves: the source's copy of this playlist is left out by the path cut, so the counts and the preview show what the playlist would give.
- *On the screen.* A "Make a loop?" confirmation with **Add anyway**, shown over the editor once the picker has closed; dismissing it any other way counts as no.
- *Checked.* In the simulator, with L1 including Mix, adding L1 to Mix: the question appears with that wording, **Add anyway** adds L1 (Save turns on, and the sources total stays at 1,446 because L1's copy of Mix is the part left out), and dismissing the question adds nothing and leaves Save off. Adding Mix2, which also includes Mix, and dismissing it left the sources unchanged. A wiring test saves a loop through the real core.
- *Not built.* The link to documentation on loops that the story asks for (the app has no documentation pages to link to, so the message says what happens in words), and the marking of an existing loop for playlists that arrive by import or sync ([[playlists-circular-dependencies]], "Marking existing loops").

**Rules (core, `playlist_editor/rules.rs`).** Four events change the draft's stack: `AddPlaylistRule { kind }` adds a rule of that kind at the bottom with its starting values (first N: 20 included; N per source: newest 1; playback status: not played; title: empty; sort by age: newest first), and does nothing for a second Deduplicate; `RemovePlaylistRule { index }`; `MovePlaylistRule { index, to }` (`to` is where it ends up, clamped to the end); `SetPlaylistRule { index, rule }`, which replaces one rule's values whole. A rule keeps its kind (to change the kind, remove it and add another), and a count below 1 becomes 1. A rule is named by its place in the stack, since the stack is one ordered list ([[ADR-0047 A playlist's rules are one ordered stack of operations on the list]]). `PlaylistEditorView.rules` lists them top to bottom, each as the rule itself (the shell edits it and sends it back) with a `summary` line the core words ("Exclude · oldest 2 per source", "Include · playback status · not played, in progress", "Sort · newest first"), so every shell reads the stack the same way. All four are refused while a save is out. *Not built yet:* Manual ordering (it comes with pins).

**Counts under each rule (core `playlist_editor/counts.rs`).**

- *What is counted.* Whenever the draft's sources or rules change (not its name, and not a rule's values, see below), the core resolves the draft with a trace (`playlist_resolver::trace_counts`). The view carries `sources_count` (what the sources give before any rule) and, on each rule, `count` (episodes left after it). The last count is the length of the list the playlist would have, and each is per occurrence, as the list plays. A playlist the draft includes counts as what it contributes, not rule by rule.
- *When they arrive.* The numbers for a changed draft are dropped at once (`None`, "…" on screen) and come back when worked out: at once if the episodes are held, else after one read of the shows now needed (`ListEpisodesForResolution`, the same read the page uses). The episodes are held while the editor is open, so a rule change reads nothing, and only a source change that names a show not read yet reads again. An answer for a draft that has since changed is dropped, and a read that fails leaves the counts blank while the editor works.
- *Value edits are not counted on every change.* `SetPlaylistRule` changes the draft at once (so what is typed is what would be saved, and the summary line is current) but blanks the counts and does not resolve. `ResolvePlaylistDraft` works them out (and the preview's list) once, and does nothing if they are already known, so a spare one is free. The shell sends it straight away for a switch or a choice, and after a pause (400 ms) for typing in the Title field and for the steppers, and again when the rule's screen is left so the editor behind never keeps showing "…". Adding, removing and moving rules and choosing sources still count at once.
- *Where it runs.* In the core's update, on the same path as opening a page (the user's decision for now; move it if it is slow, using the page-open numbers in [[ADR-0058 The library and an open playlist are filled by reads when shown, and a playlist loads in batches]] as the guide).
- *Can be stale until the next edit.* A feed refresh while the editor is open does not update the counts until the next change, and a show subscribed or removed meanwhile is not in them until an edit needs a show that is not held (the counts and preview can then differ from what Save would produce).
- *Cost, measured (run by hand).* On 100 shows × 1,000 episodes in the simulator (`PlaylistScaleTests`), the first source change, which reads the episodes and resolves, takes about 1.2 s, and each later rule change about 0.1 s. On 100,000 episodes in 200 shows (`measure_an_edit_with_the_preview_open` in `preview_tests.rs`), an edit that changes sources or rules, and the settle after typing, takes about 10 ms in a release build and about 100 ms in a debug build, which is what the simulator runs. It is the same with the preview closed: the preview only adds the list of an id and a route for each place, about 1 to 5 ms on the first resolve after it is shown. Typing a value takes microseconds, a rename counts nothing, and the editor view is about 20 µs to build and 1 KB, since the rows are read in batches. So the cost is the resolve and not the preview, the pause keeps typing smooth, and only a very large library in a debug build feels it. Fine on the main path for now.
- *Checked.* In the simulator: typing "Nvidia" into a Title rule settles at 11 episodes.

**Rules on the screen (`PlaylistRulesSection.swift`, `PlaylistRuleEditorScreen.swift`).** The Rules section shows "Sources give N episodes", then a row per rule: the core's summary line and "→ N episodes" under it ("→ …" while the count is being worked out), with a drag handle and a remove button. A rule with values (every kind but Remove duplicates and Sort by source) opens its editor, pushed like the pickers (not a sheet): Include/Exclude, a stepper for a count, Newest/Oldest, the three statuses as switches, the title text and Match case, or Newest first/Oldest first. Every change is sent as the whole rule (`SetPlaylistRule`) and the screen shows what the core holds, so the summary and counts under it are the core's. **Add filter** offers Playback status, Title, First N episodes, N per source and (while the stack has none) Remove duplicates; **Add sort** offers By age and By source. A new rule with values opens its editor at once. The helper text from the spec sits under the section. Checked in the simulator: the counts on All shows (1,949, as All subscriptions says), a playback status rule set to in progress leaving 2 episodes (as the In progress playlist says), Exclude giving 0, and the wiring test `a rule's values are set through the core and counted`. *Not checked on screen:* dragging a rule, removing one, the other rule kinds' editors, and saving a playlist with rules.

**Preview (core `playlist_editor/preview.rs`, screen `PlaylistPreviewScreen.swift`).**

- *How it works.* The editor holds a second open playlist, the preview, that reuses the page's machinery: `OpenPlaylist` gained `set_list`, `next_request`, `store_rows` and `want_rows`, which the page and the preview both call, and `rows_view` builds the rows for both. `ShowPlaylistPreview` starts it (the shell sends it when the preview screen appears) and `HidePlaylistPreview` ends it; nothing is resolved for a list nobody is showing. While it is open, the trace that gives the counts also returns the list (`trace(..., want_list)`), so a change to sources or rules resolves the draft **once** for both. Rows are read in batches as for a page (`PlaylistPreviewRowsNeeded`, `PlaylistPreviewRowsFetched`), the old rows stay on screen until the new ones arrive, and an answer for an older list is dropped.
- *The view.* `PlaylistEditorView.preview` is a `PlaylistDetailView` (status, total, rows, message) with no play state; if resolution fails it says "This playlist could not be loaded".
- *On the screen.* The editor ends with a **Preview** row ("1949 episodes ›", the count after the last rule) that pushes the preview: a row per episode (the page's row, without the play button) and a placeholder for each whose row has not arrived, asking for its rows as it scrolls into view. An empty list says why ("Add a show or a playlist to see its episodes here." or "No episodes match these rules."). *Decided: the preview stays a pushed screen from the last row.* The spec has it inside the editor's one scrolling screen, but a list of thousands in a Form is awkward; putting it in the form is future work.
- *Cost.* What an edit costs with the preview open is under "Counts under each rule": the preview adds little to the resolve.
- *Checked.* In the simulator on the real library: All shows lists 1,949 newest first with no play buttons, and a scroll far down loads its rows. *Not checked:* the preview following a rule change while it is on screen (it does in the core's tests; the screen has no way to change a rule while it is shown, so it is seen on going back and in again).
- *Not built.* The order buttons and pins (they come with the hand-picked list and Manual ordering, [[US-0242 Order a playlist by hand with top and end pools]]), the details menu (**Show source**, **Show excluded**, [[US-0246 Choose what the playlist preview shows]]), and the Remove button.

**Settings (core `playlist_editor.rs`, `settings.rs`; screen `PlaylistSettingsSection.swift`).**

- *What a playlist has.* **Skip forward**, **Skip back** and **Rewind on resume**, which an episode played from the playlist uses over its show's and the global ones ("Settings along the route" in [[settings-cascade]]), and **Next episode**, Play next or From the top, whose effect when an episode ends is in [[playlists-playback]]. The other settings a playlist's page could hold (refresh interval, download rules) are requests, not context lookups, and are not built.
- *Where they live.* A playlist is a settings scope, `SettingsScope::Playlist(id)`, saved as its own JSON document ([[ADR-0045 Settings are saved as one JSON document per level]]). Storage removes it with the playlist and the core drops its copy too.
- *In the editor.* The draft holds the playlist's own `Settings`, where `None` follows the level above. `SetPlaylistDraftSetting(SettingChange)` changes one (`None` resets it; a value the setting does not accept is ignored), and a change is a step in Undo. `PlaylistEditorView.settings` shows each setting as every settings page does: the value in effect, what a reset gives, whether it is set here. A playlist cannot show one inherited value, since it varies by source, so an unset value reads "Follows each source" (the global value is the one shown) and a set one has "Reset to follow each source".
- *Saving.* The settings are written after the playlist, as one write. `on_saved` sends only what differs from what was saved, through `settings::set_many`, so a playlist that did not save leaves no document behind, an unchanged setting is not written, and the write is held and replayed if the saved settings have not been read yet (US-0235). A write that fails is shown by the notice with **Try again** ([[settings]], US-0236); the editor has closed by then, so it shows on the playlist's page and the library.
- *On the screen.* The Settings section is collapsed until opened. Its header has the **Advanced** switch: the three playback rows are behind it, and Next episode is always shown with its status line, reset and a sentence on the two choices. The core says which settings are advanced for the level being edited ([[US-0233 Advanced settings depend on what is being edited]]): `SettingValue::advanced` comes from `settings::is_advanced(page, setting)`, true for the three playback settings on a playlist and false on the global page and a show's, where they are everyday settings. The shell shows an advanced row only while its switch is on, and offers the switch only when the page has one. The switch starts off, and on when an advanced setting is already set, so a customised value is never hidden; it is the screen's own state and is not saved. With **Show advanced settings** on in the global Settings ([[US-0176 Advanced settings always available]]) they are always shown and the switch is not offered.
- *Checked.* In the simulator: the section opens collapsed with "Follows each source" under the playback rows; Skip forward 60 s shows "Reset to follow each source"; after saving a playlist with All shows and playing from it the player says "From: Run" and its buttons read -15 (the global value) and +60 (the playlist's); Next episode set to From the top survived a restart. The wiring and storage tests cover the writes and the delete. *Not checked:* From the top playing on a device (the core tests cover the choice), and playlists in playlists on screen (the core tests cover the order).
- *Not built.* The warning about settings that make a playlist replay ([[US-0254 Be warned about settings that make a playlist replay]]), and showing one value when every source agrees.

**Walked through in the simulator (after the editor was built).** On the real library (about 1,950 episodes): a new playlist with a name, two shows added in the picker (counts 1,352), a First N filter that opened its own screen, stepped to 23 (the count settled to 23) and went back to the editor with the counts under each rule, the preview in source order, Undo taking the whole stepped run back to 20 as one step with Redo appearing, the Settings section with the Advanced switch revealing Skip forward, Skip back and Rewind ("Follows each source") and Next episode following the library, and Cancel asking "Discard this playlist?". On an existing playlist (Mix): adding a playlist that already includes it raised "Make a loop?" naming it, and dismissing the question left the sources unchanged. *Not tried:* drag to reorder, because AXe's swipe did not start the press-and-hold drag (nothing moved, which says nothing about the app), and saving, deleting and playing from the editor's result.

**Settings read after the editor opens.** An editor opened before the saved settings were read (the launch read failed, or is still out) cannot edit the playlist's settings: `settings_known` is false, `SetPlaylistDraftSetting` is ignored, and the Settings section is shown with a note and its controls held (the section still opens, so the note can be read), since the draft would otherwise be measured against a guess and a reset could be lost. When the read succeeds (a retry at the next foreground) `on_settings_loaded` gives the open editor the real settings, as its draft, its baseline and every step of its history, which could not have been edited. If the read keeps failing, the playlist itself still saves and its settings document is left alone. A new playlist has none to read and is never locked.

**Undo and redo (core `playlist_editor/history.rs`; the buttons are in `PlaylistEditorScreen.swift`; [[US-0245 Undo and redo in the playlist editor]]).**

- *What it holds.* A stack of snapshots of what the editor edits: the draft playlist (name, sources, rules) and the playlist's settings. An edit that **changes** the draft pushes the state from before it, so `UndoPlaylistEdit` goes back one edit at a time, repeatedly, and `RedoPlaylistEdit` comes forward; an edit made after an undo ends what could be redone. Only the last 100 steps are kept.
- *What is a step.* Every kind of edit: a rename, a picker choice, removing or moving a source, a confirmed loop, adding, removing, moving or changing a rule, and any of the playlist's settings. An edit that changes nothing (a rule that is not there, the same value, a held loop question) is not a step.
- *Typing and stepping are one step.* Consecutive edits to the name, or to one rule's values, merge, so Undo takes back the whole run and not one letter. Any other edit, an undo or a redo ends the run; there is no notion of a pause.
- *Not in the history.* The preview, the counts and a held loop question are worked out again from the draft after an undo or redo (so undoing a source change counts again, and drops a question that was waiting). Undo and redo do nothing while a save is out. A new editor starts with an empty history, and putting the draft back to what is saved makes it clean again (Save turns off). `PlaylistEditorView` has `can_undo` and `can_redo`.
- *On the screen.* The top bar has **Undo** (disabled until there is something to undo) and, once something has been undone, **Redo**, beside Save. The name field keeps its own text so typing is never interrupted, so Undo and Redo put the name the core went back to into it.
- *Checked.* In the simulator: after typing a name and choosing All shows, Undo removed All shows, then took back the whole name, with Redo appearing; two Redos brought both back (the counts followed) and Redo went away. After stepping a rule's count up three times, one Undo took back the whole run. Wiring and core tests cover each kind of edit, the merging, the cap and the cases above. *Not checked on screen:* undo of a loop or of a setting (the core tests cover them), and keyboard or shake-to-undo, which are not built.

**Sources on the screen (`PlaylistSourcesSection.swift`).** The Sources section lists the rows with a drag handle and a remove button (the form is always in edit mode so both show), an empty-state line, and **Add show** and **Add playlist**. Each opens its picker, a multi-select list with checkmarks: the shows picker has **All shows** at the top, sources already in the playlist start checked and float up, and the playlists picker leaves out the playlist being edited. Done sends `ChoosePlaylistSources`; a source that is gone from the library stays unless removed from its row. *The picker is pushed inside the editor's navigation stack, not presented as a sheet:* a sheet over the editor's own sheet made that sheet report itself dismissed, which discarded the draft (seen in the simulator). Checked: the pickers, checkmarks and the rows after Done in the simulator, and the events through the real core in `PlaylistEditorWiringTests`. Also checked in the simulator: dragging a row reorders it and turns Save on, the remove button reveals Delete and removes the row, and Save stores it (the page went from 1,446 to 598 episodes once 99% Invisible was removed). *Not checked on screen:* the playlists picker.

**The screen (`PlaylistEditorScreen.swift`, `PlaylistScreen.swift`, `ContentView.swift`).** A **+** in the library's Playlists section starts a blank playlist (Blank only; the starting points come later). The editor is a sheet, shown for as long as the core holds a draft, with Cancel, Save (disabled until named and changed; a spinner while saving) and a Name field that is focused for a new playlist. It closes by itself when a save lands, and shows the core's message if one fails. Cancel with changes asks "Discard this playlist?"; a swipe down is allowed only when there are none. A saved playlist's page has an options menu (hidden for the convenience playlists and unreadable ones) with **Edit** and **Delete**; Delete asks first, and the page closes when the playlist has gone from the library. Checked in the simulator: creating a playlist (Save off until named, it appears in the library as "Empty"), opening it, editing the name (Save off until changed), Cancel with changes asking first, saving a rename, and deleting it from the menu (confirmation, then back to the library with it gone). Also covered by Swift tests that drive the real core against a temporary database (`PlaylistEditorWiringTests`). *Not checked:* a failed save's message, and Undo/Redo and the other parts of the screen, which are not built. *Not built (as of slice 1; the sources, rules, counts, preview and settings are the paragraphs around this one):* undo and redo.

## Layout

One scrolling screen with four parts. Sources, Rules and Settings are collapsible; the preview
follows them.

```
[‹ Back]  Playlist name  [Save]  [↶ Undo] [↷ Redo]
────────────────────────────────────────────────
▾ Sources
   ≡ Playlist A
   ≡ Show B
   ≡ Playlist C
   ≡ 12 other episodes  (tap to edit)
  [+ Playlist] [+ Show] [+ Episode]

▾ Rules
   ≡ Deduplicate                    ⊖
   ≡ filter: not played              ⊖
   ≡ filter: duration < 2h          ⊖
   ≡ sort: oldest first             ⊖
  [+ Filter] [+ Sort]

▾ Settings                 [Advanced ◯]
   Next episode: Play next

Preview                    [⋯ details]
   Episode 1            [↑][↓]
     from A
   Episode 2            [↑][↓]
     from A
   Episode 3            [↑][↓]
     from B
   Episode 4            [↺][≡]   pinned to end
   Episode 5            [↺][≡]
```

The **Advanced** switch and the **Next episode** selector were first disabled (a development choice), and both are now built and enabled: the Settings section holds the playlist's four settings, Skip forward, Skip back and Rewind on resume behind the Advanced switch, and Next episode ([[settings-cascade]]). **Undo** and **Redo** are built too, in the top bar. The sketch shows a fuller design; still not built are **+ Episode**, the hand-picked row, pinned rows and the **⋯ details** menu; see the MVP slice in [[playlists]].

## Creating a playlist

A **+** in the library's Playlists section starts a new playlist ([[US-0196 Create playlist]]). It first offers starting points: **Blank**, or a template (later), with **Archive binge** as the first one ([[playlists-archive]]).

- **Blank** opens the editor with an empty name, no sources and Deduplicate at the top. Save is disabled until it is named.
- **A template** opens the same editor with its rules filled in as an ordinary, editable playlist and a blank sources list. It does not ask which shows to use. The first template is **Archive** (one playlist, [[playlists-archive]]); the composite with a Latest playlist is specified once the components are built.
- Duplicating a playlist, system ones included, is the other way to start from something that exists ([[US-0255 Duplicate a playlist]]).
- **MVP:** the **+** and Blank only. Templates come later.

## Top bar

- **Back** on the left. Leaving with unsaved changes warns first.
- Tapping the playlist name renames it.
- **Save** saves the playlist. It is disabled until the playlist has a name. A playlist with no sources, or with no rules, is valid: no sources is an empty playlist, no rules is source order. Edits take effect on Save; how they reach an episode that is playing is in [[ADR-0049 Playback moves on to whatever follows the finished episode in the re-resolved playlist]].
- **Undo** reverts the last editor action, repeatedly (a stack). Once something has been undone, **Redo**
  appears. See [[US-0245 Undo and redo in the playlist editor]].

## Sources

Each source is a row with a drag handle. Sources are ordered: the order is what the "by source" sort
and Deduplicate's "first" use ([[playlists-rules]]).

- **Playlists and shows:** added with **+ Playlist** and **+ Show**, each opening a multi-select
  picker (the Feed Selector below). The shows picker has an **All shows** item at the top, one source that follows the library
  ([[ADR-0050 A playlist with no sources is empty]]). If an added playlist already includes this one, the editor asks (later)
  first ([[US-0244 Be asked before making a playlist loop]]).
- **Hand-picked episodes:** shown as one row ("12 other episodes") that is ordered among the other
  sources like any of them, with a hint that it can be tapped to edit. **+ Episode** (later) and the
  episode context menu's **Add to playlist** add an episode to it. This is the playlist's own hand-picked list
  ([[ADR-0042 A playlist owns an ordered list of hand-picked episodes as a source]]).

## Rules

One list of operations on the playlist, applied top to bottom: Deduplicate, filters and sorts, in any
order ([[ADR-0047 A playlist's rules are one ordered stack of operations on the list]]). Each
row has a drag handle and a remove button. **+ Filter** and **+ Sort** add a row at the bottom.

- **Deduplicate:** present and on for a new playlist, at the top; it takes no criteria ([[playlists-rules]]). There is at most one: **+ Filter** does not offer it while it is in the stack.
- **Filters:** `include` or `exclude`, a criterion and a value ([[ADR-0043 Every filter can include or exclude]]).
  Example rows: `include · playback status · not played`, `exclude · duration · > 2:00:00`,
  `include · "first N episodes" · 20`.
- **Sorts:** a direction, a key and, for some keys, parameters. Each sort orders the list as it stands at
  that point ([[ADR-0047 A playlist's rules are one ordered stack of operations on the list]]).
- **Manual ordering:** a sort row that appears by itself once the user has pinned episodes (see the
  preview). It can be moved like the others, and removed once nothing is pinned. When a sort is below it, the row says so ("Sorts below this will reorder pinned episodes"), and when First N episodes is below it, that pins apply before the cut. Fixed at the bottom is the fallback if this confuses ([[ADR-0051 Pinned episodes are a per-playlist list that the Manual ordering sort uses]]).

**Order matters.** Deduplicate keeps the first occurrence in the order the list has at that point,
which is the result of the rules above it. Example: "first 2, then not played" gives the first 2 episodes if they are not played;
"not played, then first 2" gives the first 2 of the not-played set.

Two aids make the order readable (they are part of the MVP editor):

- **Count under each rule:** every rule row shows how many episodes are left after it ("→ 37 episodes"), so the effect of a rule and of moving it is visible. The full preview at any point in the stack is later ([[US-0247 Preview the rules at any point in the stack]]).
- **Helper text on the Rules section:** "Rules apply top to bottom. With several sorts, the last one is the main order and the ones above it break ties."

## Settings

Collapsed by default, using the standard settings interface ([[settings-cascade]]). Settings take effect when the playlist is saved; unsaved controls change only the editor's draft. The **Advanced**
switch in its header shows the less common settings, when there are any.
**Next episode** (**Play next** or **From the top**, the first episode not played) is the per-playlist setting from [[playlists-playback]].

## Preview

A scrollable episode list showing the result of the current rules as if the playlist were saved now.
It updates as sources and rules change. The rows are the same as in the full playlist view, except that there is no Play button (the preview is not playable)
([[playlists-ui]]), not a simplified list. If nothing matches, an empty state says why (for example
"No episodes match these filters").

- **Order buttons:** an unpinned row has up and down buttons that send the episode to the top or the
  end of the list. A pinned row has a drag handle to order it within its group, and a reset button
  that unpins it and returns it to its natural place. A group at the top only shows when something is
  pinned to the top. ([[US-0242 Order a playlist by hand with top and end pools]])
- **Details menu:** the preview has its own options. **Show source** adds the `from A` line to each
  row (optional, off or on as the user chooses). **Show excluded** includes episodes that the rules
  have removed, marked as excluded, with no reason shown
  ([[US-0243 See when a filter hides a hand-picked episode]]). See
  [[US-0246 Choose what the playlist preview shows]].
- **Remove button:** a row from the hand-picked list can show a **Remove** button, which can be hidden ([[US-0252 Remove a hand-picked episode from the preview]]). Later, with the hand-picked list.
- **Work-bound failure:** if the work bound is passed, the preview shows "This playlist could not be loaded" and no episodes ([[ADR-0053 Resolution is bounded by the work it does, and playlists have no episode limit]]).

## Removing things other playlists depend on

*Later. The first version uses the ordinary delete and unsubscribe confirmations and drops the source from the playlists that use it.*

Deleting a playlist that other playlists include, and unsubscribing from a show that playlists use as a source, both confirm first with a message such as "This playlist is included in 5 other playlists", with a preview of those playlists ([[US-0251 See which playlists use a show or playlist before removing it]]). On confirm the source is dropped from each of them. A pin stays unless no other source still provides its episode ([[ADR-0051 Pinned episodes are a per-playlist list that the Manual ordering sort uses]]). "By source" needs nothing extra, because it reads the current Sources order.

## Pickers

The picker behind **+ Playlist** and **+ Show** is a reusable view with multi-select checkboxes. It is laid out like the library view. Items already
in the playlist are pre-checked and floated to the top. **+ Episode** is for later; it will probably open a search or a library-like view for finding episodes. It is the same action as **Add to playlist** in an episode's context menu ([[episode]]), reached from the other side. Hand-picked lists are not MVP, so neither entry point is.

---

## User stories

```base
views:
  - type: table
    name: User Stories
    filters:
      and:
        - file.hasLink(this.file)
        - type == "user-story"
    order:
      - file.name
      - status
    sort:
      - property: file.name
        direction: ASC
```

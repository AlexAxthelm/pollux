---
type: decision
status: accepted
feature: []
related: []
---
# The database schema is a single baseline until the first release

**Amended (accepted, not built yet):** the baseline freezes at the **first daily-driver install**, not at the first release. A build that is installed on the listener's own phone and used for real runs `v1_initial` against a database that must survive from then on, so from that install every schema change is an append-only migration. "Release" in this note's title and text means that install. The original decision is preserved below.

- **Before the freeze, the baseline absorbs what would be destructive to change later.** The rule is in [[ADR-0062 Logged and synced data is keyed by identities that agree across devices]]: only changes that cannot be made additively go in. Known so far: `removed_from_feed_at`, its storage-only publication-time column and the dropped `RemovedFromFeed` download state ([[ADR-0064 An episode that has left its feed is marked removed separately from its download state]]), and a nullable `deleted_at` on subscriptions ([[ADR-0066 Unsubscribing is soft, and a resubscribe within 30 days restores everything]]). Anything else the baseline needs is found by reading `v1_initial` against the decisions, and listed in [[DATA_MODEL]] before the freeze.
- **At the freeze:** `eraseDatabaseOnSchemaChange` is removed, the database is backed up before a migration runs, and each migration that alters a table that can hold rows is tested against a populated database.
- The open points before the freeze are in [[BASELINE_CHECKLIST]].
- Everything shaped by the log or by sync is an additive migration when its feature is built ([[ADR-0061 Listening is recorded as an append-only log of playback segments]], [[ADR-0062 Logged and synced data is keyed by identities that agree across devices]], [[ADR-0067 Moving on skips an episode whose audio is not available]]'s `audio_unavailable_at`).

## Context

Until the first release the database is disposable. (Moved from [[DATA_MODEL]].)

## Decision

Until the first release the database is disposable, so the schema is a single
baseline (`v1_initial`, in `iOS/Pollux/DatabaseMigrations.swift`) that is edited in
place rather than grown by appending migrations. In debug builds the migrator
erases and recreates the database whenever that definition changes, so an existing
simulator database never needs wiping by hand. Before the first release, remove
that erase-on-change and freeze the baseline; after that every schema change is a
new append-only migration, and each one that alters a table that can already hold
rows should be tested against a database that has some.

## Consequences

- The baseline and the debug-only erase-on-change live in `iOS/Pollux/DatabaseMigrations.swift`.
- Freezing the baseline is a task before the first daily-driver install; see the last two sentences of the Decision and the amendment above.

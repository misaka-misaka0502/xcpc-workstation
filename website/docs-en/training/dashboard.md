---
title: Dashboard Views & Manual Logging
---

# Dashboard Views & Manual Logging

Switching to the **Training** space in the desktop app presents six sub-views in the top toolbar, **Overview**, **Progression**, **Contests**, **Submissions**, **Editorials**, and **To Do**, alongside quick **Sync** and **Log Problem** actions. All core metrics and logging workflows are also exposed via the `xcpc training` CLI and MCP tools.

![XCPC Workstation Training Dashboard Overview](../assets/images/training.png)

---

## Six Sub-Views

### 1. Overview

The Overview is a panoramic dashboard, top to bottom: **header → progress band → heatmap → Difficulty & Tags → OJ section** (cross-platform numbers first, per-OJ data last; recent to long-term). Sections are separated by whitespace only.

- **Header**: three centered columns — **Solved** (all-time, with "+N in 30 days"), **Streak** (N days, with the longest streak), and **Today** (solved, with today's submission count). These numbers are fixed and never follow the time window; zero is shown like any other number.
- **Progress band**: **Lit x / y** with a progress bar opens the Skill Tree on the next node to light; **Next** (problem key, title, and topic) opens the problem on its OJ; **Achievements x / y** with the latest unlock opens the Achievements page.
- **Past-Year Heatmap**: a rolling 52–53 week grid ending today with Monday-start weeks. Shades adapt to your own P25 / P50 / P75 daily solve counts over the past year, with a "Less → More" legend. The readout row shows today by default and switches to the hovered or pinned day (`Solved N, Hardest: <Platform> <Native Difficulty>`).
- **Difficulty & Tags**: the time window on the right of the section title — **90 Days `90d`**, **Past Year `year`**, **All Time `all`** (default All) — **only affects the difficulty bars and the tag table**.
  - **Difficulty**: switch platforms on the right of the sub-title (only platforms with difficulty data are listed); each platform is shown in its native terms. `rating` platforms (Codeforces, AtCoder, …) share one set of bands, `<1200 / 1200–1599 / 1600–1999 / 2000–2399 / 2400–2799 / 2800+`, while `tiers` platforms (such as Luogu) use the plugin's native tiers. Bars use a single brand color and their length shows the count. Below, the trend has one point per month, each summarizing the **past 6 months** of solves as a **median line over a P25–P75 band**; the line is continuous across the full history, and values appear on hover.
  - **Tags**: solved count per tag across platforms; the list matches the height of the Difficulty block and scrolls inside to show every tag.
  - **Clicking any difficulty bar or tag row** opens **Submissions** with the matching filters.
- **OJ section**: one metric tab per platform with a rating (tier dot + platform name / current rating / max rating, sorted by current rating). Below it, the selected platform's rating curve uses a real-time axis with vertical ticks at the tier cutoffs declared in the plugin's `[rating]`; hover or click to read a contest's name, rank, and delta. The section is hidden when no platform has a rating.

### 2. Progression

Derived from full-history training data (independent of the Overview time-window filter), the Progression view brings together the **Algorithm Skill Tree** (10 domains, 110 nodes, unified 0–100 proficiency and single counting standard), **three-layer Problem Sheets** (built-in SFOI Luogu sheet + plugin sheets + workspace sheets), and **43 Milestone Achievements**.

See the dedicated guide for full details, workspace customization (`training/progression.toml`), and progression CLI commands: [Progression: Skill Tree, Sheets & Achievements](./progression.md).

### 3. Contests

Aggregates schedules synced from all enabled `oj_source` plugins and groups them by local time into **Today**, **This Week**, and **Later** (enabling the **Show finished** toggle appends a **Finished** group):

- Running contests show live remaining time; upcoming contests display a countdown and start time;
- A platform filter bar appears automatically when multiple platforms have contests;
- Clicking any row opens the contest page in your default browser.

### 4. Submissions & One-Click Library Ingestion

Searches external submissions from `oj_sync.db` together with local records in a compact single-row toolbar, ordered reverse-chronologically by submission time. Each record is one row: a gray problem-key column (such as `CF 165D`, `AT agc079_d`, `LG P5594`), the title, tags on the same line (shown through skill-tree aliases, or as the OJ wrote them), the native difficulty (dot + number), the verdict, and the time (the year is omitted within the current year):

- **Two modes**:
  - **Submissions (Raw)**: Lists all individual submissions in reverse chronological order;
  - **By Problem**: Aggregates by `(platform, problem_key)`, showing the latest verdict, total attempt count, and solve status.
- **Compact Single-Row Filter Bar**: Provides free-text search (problem key, title, or contest ID), platform dropdown, verdict dropdown (**All** / **AC** / **Non-AC**), and tag filters carried over from Overview drill-downs. A difficulty filter appears once a single platform is selected (the unified bands for `rating` platforms, native tiers for `tiers` platforms). (The desktop UI does not expose priority sorting or per-problem override controls; use `xcpc training submissions --unsolved` / `--sort-by` in the CLI when needed.)
- **One-click Add to Library**: Hover any external problem not yet in your workspace and click **Add to Library**. Core deduplicates by `[[source]]`, writes the platform-native difficulty to `[[source]].difficulty` (a numeric string for `rating` platforms or tier label such as `"入门"` for `tiers` platforms) instead of top-level `rating` (reserved for authors), populates the title and tags from `oj_sync.db` (using `[oj].slug_prefix` when declared), and calls the plugin's `fetchProblem` hook to atomically persist `statement.md` (rewriting site-relative links to absolute source URLs) and `samples/01.{in,ans}` into the workspace (gracefully degrading to metadata-only if offline or challenged), with a direct link in the confirmation toast to jump to the **Editorial** tab in Studio. Problems already in the workspace display an **Open** action directly.

### 5. Editorials

Displays a split-pane browser of every problem in the current workspace that has a non-empty `editorial.md`, designed for pre-contest review and topic revision:

- **Left list**: Filter by keyword (problem ID, title, tags, or editorial excerpt), algorithm tag, and difficulty range;
- **Right preview**: Renders a live Typst preview of the selected editorial (`book = "editorial"`), with an edit button to open `editorial.md` directly in Studio.

---

### 6. To Do

Use **Add Problem** to enter a title, paste a problem link, or pick a problem from the current workspace library. The list shows the title, problem ID, platform, available difficulty and tags, and the date added. Click a title to open its online statement or the local statement for a workspace-only problem.

The list uses synced OJ submissions and local training records to show **AC**, **Failed** for confirmed unsuccessful submissions, **Attempted** when only an attempt is recorded, or **Not attempted**. Each workspace stores its list in `training/todo.toml`. The remove button deletes the entry from that list.

## Manual Logging & `training/logs.jsonl`

For platforms without automated sync (such as campus OJs, Luogu, offline mock contests, or paper derivations), or when manually annotating upsolve status (such as marking an external AC as `upsolved` or adding a library problem to `todo`), use the **Log Problem** dialog in the top-right corner or the CLI to append records to `<workspace>/training/logs.jsonl`.

The desktop **Log Problem** dialog supports three input workflows:

1. **Link an existing library problem**: Search workspace problems by keyword and record a status update;
2. **Paste an external problem URL**: Enabled plugins parse the platform and problem key offline and enrich metadata from `oj_sync.db`;
3. **Create a standalone entry**: Enter a title, optional difficulty rating, tags, date, and note without creating a problem directory first. Choosing **Save & Write Editorial** automatically creates or links the problem in the library and opens the editorial editor.

---

## `xcpc training` CLI Reference

`xcpc training` provides 11 subcommands. All subcommands support the global `--json` flag for structured machine-readable output. This page covers the 7 dashboard, logging, and priority subcommands; the 4 progression subcommands (`progression`, `skill-set`, `domain-set`, `sheets`) are documented in [Progression: Skill Tree, Sheets & Achievements](./progression.md#progression-cli-reference).

### `xcpc training status` — Update a Workspace Problem's Training Status

Appends a status change record for an existing workspace problem to `training/logs.jsonl` and prints the resulting derived status after merging with external sync data.

```bash
# Mark library problems as upsolved / todo / attempted / ac
xcpc training status cf-1999a upsolved
xcpc training status tree-dp todo

# Clear the manual override (revert to external sync status or none)
xcpc training status cf-1999a clear
```

Valid status values: `todo`, `attempted`, `ac`, `upsolved`, `clear`.

### `xcpc training log` — Record a Manual Training Entry

Logs a status update for a workspace problem or a standalone external/offline practice entry. Pass `--create-in-library` to simultaneously create or link the problem in the workspace library.

```bash
# Log a standalone external or offline practice entry
xcpc training log \
  --title "P3805 manacher" \
  --platform luogu \
  --rating 1800 \
  --tags string,manacher \
  --status ac \
  --note "Watch sentinel boundary characters"

# Log via external URL and add to the workspace library
xcpc training log \
  --url "https://codeforces.com/problemset/problem/1999/A" \
  --status upsolved \
  --create-in-library

# Log an existing workspace problem with a backdated RFC 3339 timestamp
xcpc training log --problem cf-1999a --status ac --at "2026-11-20T14:30:00Z"
```

Common options:

| Option | Description |
| :--- | :--- |
| `--problem <ID>` | Associate with an existing workspace problem ID (omit for standalone entries) |
| `--title <TITLE>` | Problem title (required for standalone entries unless resolvable from `--url` or `--problem`) |
| `--status <STATUS>` | Training status: `ac` (default), `upsolved`, `attempted`, `todo`, `clear` |
| `--rating <INT>` | Unified difficulty rating |
| `--tags <T1,T2>` | Comma-separated list of tags |
| `--platform <NAME>` | Platform identifier (e.g., `codeforces`, `luogu`, `local`) |
| `--url <URL>` | External problem URL (parsed offline when recognized by an enabled plugin) |
| `--at <RFC3339>` | Record timestamp (defaults to current UTC time) |
| `--note <TEXT>` | Short note or takeaway |
| `--create-in-library` | Also create or link the problem in the workspace library |

### `xcpc training dashboard` — Query Dashboard Metrics

Outputs per-platform account summaries, KPIs, streak stats, heatmap data, rating curves (full history), the monthly difficulty trend (median and P25–P75 over a trailing 6-month window, full history), unified difficulty bands, and tag distribution.

```bash
# Default all-time window
xcpc training dashboard

# Inspect the last 90 days with tag stats filtered to rating >= 1900 (JSON output)
xcpc training dashboard --window 90d --min-rating 1900 --json

# Specify the calendar year for heatmap aggregation
xcpc training dashboard --year 2026
```

- `--window <30d|90d|year|all>`: Aggregation window (default `all`; `year` is the past 365 days) for in-window solves, difficulty bands, and the tag distribution.
- `--year <YYYY>`: Calendar year for the heatmap (defaults to the current year).
- `--min-rating <INT>`: Minimum unified rating threshold for tag distribution.

### `xcpc training contests` — Query Contest Schedule

```bash
# View upcoming and running contests across all enabled platforms
xcpc training contests

# View AtCoder contests only, including finished ones
xcpc training contests --platform atcoder --all
```

### `xcpc training submissions` — Search Submissions

```bash
# Deduplicate by problem and list unsolved Codeforces problems rated 1600–2100
xcpc training submissions \
  --by-problem \
  --unsolved \
  --platform codeforces \
  --min-rating 1600 \
  --max-rating 2100

# Filter by tag, verdict, and keyword, sorted by cross-platform priority descending
xcpc training submissions --tag dp --verdict AC --search "tree" --sort-by priority_desc --limit 50 --offset 0 --json
```

Common options: `--by-problem`, `--unsolved`, `--platform <ID>`, `--verdict <V>`, `--min-rating <INT>`, `--max-rating <INT>`, `--tag <TAG>`, `--search <TEXT>`, `--sort-by <submitted_at|priority_desc|priority_asc>`, `--limit <N>` (default `100`), `--offset <N>` (default `0`).

### `xcpc training editorials` — Search Workspace Editorials

Lists all problems in the current workspace that contain a non-empty `editorial.md` along with excerpts:

```bash
# Search editorials tagged dp with rating >= 1800
xcpc training editorials --tag dp --min-rating 1800

# Search by keyword (matches problem ID, title, tags, and editorial excerpt)
xcpc training editorials --search "convex hull trick" --max-rating 2400 --json
```

### `xcpc training priority` — Manage Platform & Per-Problem Difficulty Priorities

Inspect declared `[difficulty]` / `[rating]` / `[oj]` metadata across discovered `oj_source` plugins, customize platform-level default priorities (stored in `<dataDir>/sync_config.json`), or set per-problem priority overrides (stored in `<dataDir>/oj_sync.db`, never mutating workspace content files; write subcommands are blocked under `--read-only`). This capability powers Core / CLI / MCP cross-platform ordering and achievement difficulty thresholds; the desktop UI displays native difficulty only and does not expose priority settings:

```bash
# List OJ platforms' native difficulty scales and active platform-level overrides
xcpc training priority platforms
xcpc training priority platforms --json

# Customize discrete tier weights or apply a constant offset for rating platforms
xcpc training priority set-platform luogu --tier 5=2100 --tier 6=2450
xcpc training priority set-platform atcoder --offset 200
xcpc training priority reset-platform atcoder

# List, set, and reset per-problem priority overrides
xcpc training priority list --platform luogu
xcpc training priority set luogu P1001 900
xcpc training priority reset luogu P1001
```

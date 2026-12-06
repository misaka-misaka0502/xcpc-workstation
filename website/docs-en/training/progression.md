---
title: "Progression: Skill Tree, Sheets & Achievements"
---

# Progression: Skill Tree, Sheets & Achievements

Under **Training → Progression**, the second-level tab row at the top of the content area switches between **Skill Tree**, **Problem Sheets**, and **Achievements**. Progression is derived from your **full-history training data** (`oj_sync.db`, the workspace problem library, `training/logs.jsonl`, and verified Algorithm Snippets), independent of the Overview time-window filter, and is fully accessible via the `xcpc training` CLI and MCP tools.

![XCPC Workstation Progression View: Algorithm Skill Tree DAG canvas, domain progress sidebar, and node inspector](../assets/images/progression.png)

---

## Algorithm Skill Tree

Ships with the built-in `builtin:xcpc-default` **10-domain, 110-node** horizontal DAG reconstructed from StudyingFather's Luogu Problem List taxonomy, covering the full competitive programming curriculum from fundamentals to computational geometry.

### Unified 0–100 Proficiency & Single Counting Standard

- **Rating-independent dual-path scoring**:
  - **Path A (Problem Sheet Sections)**: When a node is bound to problem sheet sections, required/optional problem completion drives its proficiency score;
  - **Path B (Cross-Platform Tag Solves)**: Solved problems across all platforms accumulate proficiency by matching algorithm tags;
  - The higher path wins and receives a `+15` bonus from linked verified workspace **Algorithm Snippets** (`snippets/`), mapping to **5 proficiency levels**: `untouched` / `learning` / **`novice` / `familiar` / `proficient`**.
- **Single lit/proficient definition**: Proven progress, inferred proficiency (triggered when downstream skills reach `familiar`), and manual `proficient` overrides all share one consistent definition across the Skill Tree canvas, domain sidebar, Overview progress band, and Milestone Achievements.
- **Layered presentation**: Both the domain sidebar header and the Overview progress band show **Lit x / 110** with a progress bar. Canvas node cards convey level only, while provenance ("Solved N problems", "Inferred from X", or "Manually marked") appears exclusively in the right-hand inspector.

### Recommendations & Manual Overrides

- **Domain and node recommendations**: With no node selected, the inspector lists up to 3 concrete recommended problems (`recommended_problems`) for the current domain; selecting a node shows its prerequisites, linked sheet sections, verified snippets, and targeted practice problems.
- **Practice by platform**. Use the **Luogu / CF / AtCoder** switch above the skill tree to filter topic exercises, domain recommendations, and recent solves. Topic exercises show their own solve counts. Existing sheet sections keep their proficiency requirements.
- **Per-node and per-domain overrides**: Open the `⋯` menu on a node or domain inspector to mark a node as **Learning** or **Proficient**, use **Mark Domain Proficient** to batch-mark a domain, or **Reset to Auto** at any time.
- **Zero-pollution atomic storage**: All manual overrides are written atomically to `<workspace>/training/skill-states.toml` with RFC 3339 `marked_at` timestamps and never modify `problem.toml`.

---

## Problem Sheets

Problem Sheets unify three sources in ascending order of precedence:

1. **Built-in sheet `builtin:sfoi-luogu`**: Adapted from **StudyingFather**'s [SFOI-Team/luogu-problem-list](https://github.com/SFOI-Team/luogu-problem-list) v2.0 (110 sections, 725 problems), shared under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) and [SATA](https://github.com/zTrix/sata-license). Author attribution, source links, and license notices are displayed in both the desktop UI footer and CLI.
2. **Plugin sheets (`training_pack`)**: Declarative topic sheets shipped by installed `training_pack` plugins.
3. **Workspace editable sheets (`training/sheets/*.toml`)**: Personal or team sheets tracked in Git inside the workspace; matching IDs override lower-priority sources.

### Counting & Workflow

- **Strict solve counting**: The sheet sidebar, section headers, and overall progress always count **solved problems / total problems** (independent of skill-tree inference).
- **Runtime AC derivation**: Per-problem AC status is derived at runtime from `oj_sync.db`, the workspace library, and `training/logs.jsonl` — personal progress is never written into `training/sheets/*.toml`.
- **Streamlined practice loop**: Click a problem title to open its online statement or the local statement for a workspace-only problem. Click the plus beside a title to add the problem to the local library. Rows also show native difficulty and support toggling local AC.

---

## Milestone Achievements

Ships with **43** built-in declarative achievements powered by **27 declarative metric primitives**:

- **20 four-tier badges** (Bronze I / Silver II / Gold III / Max IV double-ring): Covering solve volume, active streaks, high-difficulty breakthroughs, multi-platform practice, domain mastery, problem-sheet completion, and verified snippets;
- **15 highlight milestones** and **8 hidden achievements** (including 3 problem-sheet milestones);
- **Deterministic date backtracking**: Evaluates full submission history, sheet records, inferred/manual `marked_at` timestamps, and workspace artifact timestamps in ascending chronological order to determine exact unlock dates and trigger problems;
- **Cross-platform difficulty thresholds**: Difficulty-threshold achievements (such as 1600+ / 1800+ / 2000+ / 2400+) evaluate `effective_priority` across all platforms and note `(CF xxxx+ equiv.)` in their descriptions.

---

## Workspace Customization (`training/progression.toml`)

Without writing a plugin, create `training/progression.toml` in your workspace to switch to a plugin-provided preset, disable built-in or plugin sheets, add custom tag aliases, or overlay custom nodes and declarative achievements onto the base graph:

```toml
# Switch to a preset provided by an installed training_pack plugin (defaults to "builtin:xcpc-default")
preset = "plugin:my-training-pack/icpc-sprint"

# Optional: hide built-in or plugin sheets and exclude them from proficiency/recommendations/achievements
disabled_sheets = ["builtin:sfoi-luogu"]

# Add custom tag aliases to existing nodes to match fine-grained library or OJ tags
[tag_aliases]
segtree = ["segment-tree", "zkw-segtree"]

# Overlay a custom node onto the base skill tree
[[nodes]]
id = "slope-trick"
domain = "dp"
name = { zh = "斜率维护（Slope Trick）", en = "Slope Trick" }
prereqs = ["dp-cht"]
tags = ["slope-trick"]
```

For the complete configuration schema and all 27 declarative achievement metrics, see [Training Pack Plugins](../plugins/training-packs.md) and [Configuration File Reference](../reference/workspace-files.md).

---

## Progression CLI Reference

All commands below belong to `xcpc training` and support the global `--json` flag; write operations are blocked under `--read-only`.

### `xcpc training progression` — Inspect Skill Tree, Sheets & Achievements

Computes and outputs full-history skill tree 0–100 proficiency, concrete recommended problems (`recommended_problems`), active problem sheets, linked verified Algorithm Snippets, and achievement progress with backtracked unlock dates:

```bash
# Inspect progression using the workspace's active preset
xcpc training progression

# Temporarily evaluate against a specific preset in JSON format
xcpc training progression --preset builtin:xcpc-default --json
```

### `xcpc training skill-set` — Set or Clear a Skill Node's Manual Status

Atomically updates `<workspace>/training/skill-states.toml` (recording `marked_at`) and prints the updated derived node state:

```bash
# Mark nodes as learning or proficient
xcpc training skill-set dsu proficient
xcpc training skill-set bbst learning

# Revert to automatic derivation
xcpc training skill-set bbst auto
```

### `xcpc training domain-set` — Batch-Set or Clear a Domain's Manual Status

Batch-updates manual overrides for all nodes in a skill domain that have not yet reached the target status, or clears all manual overrides in that domain (atomically updates `<workspace>/training/skill-states.toml`):

```bash
# Mark all nodes in a domain as proficient
xcpc training domain-set intro proficient

# Clear all manual overrides in the domain and revert to automatic derivation
xcpc training domain-set intro auto
```

### `xcpc training sheets` — Inspect & Manage Problem Sheets

List active built-in, plugin, and workspace problem sheets with completion progress and attribution metadata, or create and extend workspace sheets under `training/sheets/`:

```bash
# List all active problem sheets (with source, progress, and attribution summary)
xcpc training sheets list
xcpc training sheets list --json

# Show sections, per-problem AC status, and full attribution/license details
xcpc training sheets show builtin:sfoi-luogu

# Create a workspace sheet and append an item
xcpc training sheets create my-dp-sprint --name "动态规划专项" --name-en "DP Sprint"
xcpc training sheets add-item my-dp-sprint linear-dp \
  --platform luogu \
  --problem-key P1020 \
  --title "导弹拦截" \
  --url "https://www.luogu.com.cn/problem/P1020"
```

---

## Next Steps

- Explore the Overview dashboard, Contests calendar, Submissions search, and manual logging: [Dashboard Views & Manual Logging](./dashboard.md)
- Package and share custom skill tree presets, sheets, and achievements: [Training Pack Plugins](../plugins/training-packs.md)

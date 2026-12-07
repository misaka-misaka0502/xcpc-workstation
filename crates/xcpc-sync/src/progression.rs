//! Phase 8 Core Engine: Full-history training progression — skill tree attribution,
//! verified snippet bonus, 5-level mastery derivation, soft-prerequisite next-step
//! recommendations, declarative 16-metric achievement evaluator with ascending-timestamp
//! backtracking, and atomic `training/skill-states.toml` persistence.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use xcpc_domain::{
    AchievementDef, AchievementKind, AchievementMetric, AchievementRule, BUILTIN_DEFAULT_PRESET_ID,
    BUILTIN_SFOI_SHEET_ID, DEFAULT_FAMILIAR_PROFICIENCY, DEFAULT_PROFICIENT_PROFICIENCY,
    LocalizedText, MasteryLevel, NodeMasteryThresholds, PROGRESSION_CONFIG_REL_PATH, ProblemMeta,
    ProficiencySource, ProgressionConfig, SKILL_STATES_REL_PATH, SheetSourceKind, SkillDomainDef,
    SkillManualStatus, SkillNodeDef, SkillStatesFile, SkillTreeDef, SnippetVerifyReport,
    SnippetVerifyStatus, TrainingLogEntry, TrainingLogStatus, builtin_default_achievements,
    builtin_default_skill_tree, builtin_skill_practice_sheet, normalize_progression_tag,
    validate_achievements, validate_progression_config, validate_skill_tree,
};
use xcpc_storage::Workspace;

use crate::config::SyncConfig;
use crate::db::{CachedContest, CachedRatingChange, CachedSubmission, SyncDb};
use crate::difficulty::DifficultyResolver;
use crate::error::{ConfigFileIssue, Result, SyncError};
use crate::sheets::{
    BoundSheetSectionRef, LoadedProblemSheet, PluginProblemSheet, ProblemSheetItemState,
    ProblemSheetSectionState, ProblemSheetState, RecommendationReason, RecommendedProblem,
    load_active_problem_sheets,
};

const SECS_PER_DAY: i64 = 86_400;
const MAX_RECENT_PROBLEMS_PER_NODE: usize = 20;
const MAX_RECOMMENDED_PER_DOMAIN: usize = 3;
const MAX_RECOMMENDED_PER_NODE: usize = 2;
const VERIFIED_SNIPPET_BONUS: u8 = 15;

// ---- Public Input / Config Types -------------------------------------------------------

/// External plugin-provided skill tree preset (`mode = "preset"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginSkillTreePreset {
    pub id: String,
    pub name: LocalizedText,
    pub tree: SkillTreeDef,
}

/// External plugin-provided overlay (`mode = "overlay"` and/or `achievement_packs`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginProgressionOverlay {
    pub plugin_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tree_overlay: Option<SkillTreeDef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub achievements: Vec<AchievementDef>,
}

/// Verified algorithm snippet record fed into the progression engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedSnippetRecord {
    pub slug: String,
    pub title: String,
    #[serde(default)]
    pub tags: Vec<String>,
    /// Unix epoch seconds when verification last passed.
    pub verified_at: i64,
}

/// Options for [`compute_progression`].
#[derive(Debug, Clone, Default)]
pub struct ProgressionOptions {
    /// Optional preset override (e.g. CLI `--preset` or UI selector).
    pub preset_override: Option<String>,
    /// Optional workspace key for `training_achievement_seen` cursor (defaults to canonical workspace root).
    pub workspace_key: Option<String>,
    /// Available plugin skill tree presets.
    pub plugin_presets: Vec<PluginSkillTreePreset>,
    /// Enabled plugin overlays and achievement packs (sorted deterministically by `plugin_id`).
    pub plugin_overlays: Vec<PluginProgressionOverlay>,
    /// Enabled `training_pack` plugin problem sheets.
    pub plugin_sheets: Vec<PluginProblemSheet>,
    /// Optional local timezone offset in seconds east of UTC (used for `local_hour_ac` and daily bucketing; defaults to 0 / UTC).
    pub tz_offset_secs: Option<i32>,
    /// Optional wall-clock override in Unix seconds (for deterministic tests).
    pub now_unix: Option<i64>,
    /// Optional explicit verified snippets list (when `None`, auto-scanned from `workspace`).
    pub verified_snippets_override: Option<Vec<VerifiedSnippetRecord>>,
    /// Optional difficulty resolver (when `None`, defaults to built-in plugin specs + `oj_sync.db` overrides).
    pub difficulty_resolver: Option<DifficultyResolver>,
}

/// Resolved 3-tier definitions (base preset -> plugin overlays -> workspace `training/progression.toml`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedProgressionDefs {
    pub active_preset_id: String,
    pub active_preset_name: LocalizedText,
    pub available_presets: Vec<ProgressionPresetOption>,
    pub fallback_notice: Option<LocalizedText>,
    pub tree: SkillTreeDef,
    pub achievements: Vec<AchievementDef>,
}

// ---- Public Output Types ---------------------------------------------------------------

/// Selectable skill tree preset option.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressionPresetOption {
    pub id: String,
    pub name: LocalizedText,
}

/// Global summary of the skill tree.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillTreeSummary {
    pub total_nodes: usize,
    pub lit_nodes: usize,
    pub proficient_nodes: usize,
    pub familiar_nodes: usize,
    pub novice_nodes: usize,
    pub learning_nodes: usize,
    /// Nodes elevated to `proficient` because a downstream skill is already `familiar`+
    /// (counted in both `lit_nodes` and `proficient_nodes`).
    pub inferred_nodes: usize,
    pub untouched_nodes: usize,
    pub verified_snippets_total: usize,
}

/// Per-domain rollup in the skill tree (unidirectional summary invariant).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillDomainState {
    pub id: String,
    pub name: LocalizedText,
    pub order: u32,
    pub total_nodes: usize,
    pub lit_nodes: usize,
    pub proficient_nodes: usize,
    pub verified_snippets: usize,
    pub has_recommended_next: bool,
    pub unique_solves: u64,
}

/// Matched solved problem attached to a skill node inspector.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchedProblemRef {
    pub platform: String,
    pub problem_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effective_priority: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty_label_en: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub difficulty_color: Option<String>,
    pub solved_at: i64,
    pub solved_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_problem_id: Option<String>,
    pub has_editorial: bool,
}

/// Verified snippet attached to a skill node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchedSnippetRef {
    pub slug: String,
    pub title: String,
    pub verified_at: i64,
}

/// Gap hint toward the next proven proficiency level (Phase 8C §3.3, zero Rating dependency).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NextLevelGap {
    pub target_level: MasteryLevel,
    pub proficiency_needed: u8,
    pub required_items_remaining: usize,
}

/// Full derived state for one skill tree node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillNodeState {
    pub id: String,
    pub domain: String,
    pub name: LocalizedText,
    /// Left-to-right canvas layer: longest in-domain prerequisite chain length.
    pub layer: u32,
    #[serde(default)]
    pub prereqs: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub level: MasteryLevel,
    pub proven_level: MasteryLevel,
    pub manual_status: SkillManualStatus,
    pub self_assessed: bool,
    /// Untouched, but a downstream skill is already `familiar`+ (display/recommendation only).
    pub inferred: bool,
    /// The single per-domain "next step" node (untouched, prerequisites lit).
    pub recommended_next: bool,
    /// Unified 0–100 proficiency score (`max(sheet_proficiency, tag_proficiency)`).
    pub proficiency: u8,
    pub proficiency_source: ProficiencySource,
    pub solves: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_rating: Option<i64>,
    #[serde(default)]
    pub bound_sections: Vec<BoundSheetSectionRef>,
    #[serde(default)]
    pub verified_snippets: Vec<MatchedSnippetRef>,
    #[serde(default)]
    pub recent_problems: Vec<MatchedProblemRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_level_gap: Option<NextLevelGap>,
}

/// Exact historical unlock record for a single tier of an achievement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementTierUnlock {
    pub tier: u8,
    pub threshold: u64,
    pub unlocked_at: i64,
    pub unlocked_date: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_label: Option<String>,
}

/// Derived state for one achievement card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementState {
    pub id: String,
    pub title: LocalizedText,
    pub description: LocalizedText,
    pub icon: String,
    pub kind: AchievementKind,
    pub hidden_hint: LocalizedText,
    pub unit: LocalizedText,
    pub tiers: Vec<u64>,
    pub display_tier: u8,
    pub current_tier: u8,
    pub max_tier: u8,
    pub unlocked: bool,
    pub is_new: bool,
    pub current_value: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_threshold: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlocked_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlocked_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_label: Option<String>,
    #[serde(default)]
    pub tier_unlocks: Vec<AchievementTierUnlock>,
}

/// Summary of a newly unlocked achievement (for Toast & unread badge).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewlyUnlockedAchievement {
    pub id: String,
    pub title: LocalizedText,
    pub tier: u8,
    pub display_tier: u8,
    pub kind: AchievementKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trigger_label: Option<String>,
}

/// High-level summary of all achievements.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AchievementSummary {
    pub total_count: usize,
    pub unlocked_count: usize,
    pub earned_tiers: usize,
    pub total_tiers: usize,
    pub unread_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_unlocked_id: Option<String>,
}

/// Complete progression payload for GUI, CLI `--json`, and MCP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainingProgression {
    pub active_preset_id: String,
    pub active_preset_name: LocalizedText,
    pub available_presets: Vec<ProgressionPresetOption>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_notice: Option<LocalizedText>,
    pub tree_summary: SkillTreeSummary,
    pub domains: Vec<SkillDomainState>,
    pub nodes: Vec<SkillNodeState>,
    pub recommended_next_ids: Vec<String>,
    #[serde(default)]
    pub recommended_problems: Vec<RecommendedProblem>,
    /// Supplemental practice for the built-in tree, with the same AC and library state as sheets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill_practice: Option<ProblemSheetState>,
    /// Domain recommendations filtered to each skill-tree practice platform.
    #[serde(default)]
    pub skill_recommendations: BTreeMap<String, Vec<RecommendedProblem>>,
    #[serde(default)]
    pub sheets: Vec<ProblemSheetState>,
    pub achievement_summary: AchievementSummary,
    pub achievements: Vec<AchievementState>,
    pub newly_unlocked: Vec<NewlyUnlockedAchievement>,
    /// Non-fatal problems with optional files (e.g. an unreadable `training/skill-states.toml`
    /// that was ignored for this computation).
    #[serde(default)]
    pub warnings: Vec<ConfigFileIssue>,
}

// ---- Workspace TOML Read / Atomic Write Helpers ----------------------------------------

/// Reads and validates `training/progression.toml` from `workspace` (defaults when absent).
pub fn read_progression_config(workspace: &Workspace) -> Result<ProgressionConfig> {
    let raw = match workspace.read_text(PROGRESSION_CONFIG_REL_PATH) {
        Ok(text) => text,
        Err(xcpc_storage::Error::NotFound(_)) => return Ok(ProgressionConfig::default()),
        Err(e) => return Err(e.into()),
    };
    let config: ProgressionConfig = toml::from_str(&raw).map_err(|e| {
        SyncError::ConfigFile(ConfigFileIssue::from_toml(
            PROGRESSION_CONFIG_REL_PATH,
            &raw,
            &e,
        ))
    })?;
    validate_progression_config(&config).map_err(|e| {
        SyncError::ConfigFile(ConfigFileIssue::new(
            PROGRESSION_CONFIG_REL_PATH,
            e.to_string(),
        ))
    })?;
    Ok(config)
}

/// Reads `training/skill-states.toml` from `workspace` (defaults when absent).
///
/// Legacy entries missing a `marked_at` timestamp fall back to the file's mtime (UTC RFC 3339).
pub fn read_skill_states(workspace: &Workspace) -> Result<SkillStatesFile> {
    let raw = match workspace.read_text(SKILL_STATES_REL_PATH) {
        Ok(text) => text,
        Err(xcpc_storage::Error::NotFound(_)) => return Ok(SkillStatesFile::default()),
        Err(e) => return Err(e.into()),
    };
    let mut file = SkillStatesFile::from_toml_str(&raw).map_err(|e| {
        SyncError::ConfigFile(ConfigFileIssue::from_toml(SKILL_STATES_REL_PATH, &raw, &e))
    })?;
    let missing_any = file.states.keys().any(|k| {
        file.marked_at(k)
            .and_then(parse_rfc3339_to_unix_secs)
            .is_none()
    });
    if missing_any {
        let fallback_ts = fs::metadata(workspace.root().join(SKILL_STATES_REL_PATH))
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or_else(current_unix_secs);
        let fallback_str = crate::unix_secs_to_rfc3339_utc(fallback_ts);
        let keys: Vec<String> = file.states.keys().cloned().collect();
        for k in keys {
            if file
                .marked_at(&k)
                .and_then(parse_rfc3339_to_unix_secs)
                .is_none()
            {
                file.marked_at.insert(k, fallback_str.clone());
            }
        }
    }
    Ok(file)
}

/// Atomically writes `training/skill-states.toml` via `Workspace::write` (temp + rename,
/// enforcing read-only mode and workspace path boundaries). Never touches `problem.toml`.
pub fn write_skill_states(workspace: &Workspace, states: &SkillStatesFile) -> Result<()> {
    let content = states
        .to_toml_string()
        .map_err(|e| SyncError::InvalidInput(format!("failed to serialize skill states: {e}")))?;
    workspace.write(SKILL_STATES_REL_PATH, content.as_bytes())?;
    Ok(())
}

/// Atomically sets or clears (`auto`) one node's manual status in `training/skill-states.toml`,
/// recording `marked_at` (RFC 3339 UTC) for non-`auto` overrides.
pub fn set_skill_node_manual_status(
    workspace: &Workspace,
    node_id: &str,
    status: SkillManualStatus,
) -> Result<SkillStatesFile> {
    let node_id = node_id.trim();
    if node_id.is_empty() {
        return Err(SyncError::InvalidInput(
            "skill node_id must not be empty".to_owned(),
        ));
    }
    let mut states = read_skill_states(workspace)?;
    let ts = (status != SkillManualStatus::Auto).then(crate::now_rfc3339_utc);
    states.set_with_timestamp(node_id, status, ts);
    write_skill_states(workspace, &states)?;
    Ok(states)
}

/// Atomically batch-updates manual statuses for all nodes in `domain_id` inside
/// `training/skill-states.toml`:
///
/// - [`SkillManualStatus::Proficient`]: marks every node in `domain_id` whose current derived
///   `level` is not already [`MasteryLevel::Proficient`] as `proficient` with `marked_at = now`.
/// - [`SkillManualStatus::Auto`]: clears manual overrides for all nodes in `domain_id`.
/// - [`SkillManualStatus::Learning`]: marks all nodes in `domain_id` as `learning` with
///   `marked_at = now`.
///
/// Returns `(updated_states, affected_node_ids)`.
pub fn set_domain_skill_status(
    workspace: &Workspace,
    tree: &SkillTreeDef,
    current_nodes: Option<&[SkillNodeState]>,
    domain_id: &str,
    status: SkillManualStatus,
) -> Result<(SkillStatesFile, Vec<String>)> {
    let domain_id = domain_id.trim();
    if domain_id.is_empty() {
        return Err(SyncError::InvalidInput(
            "domain_id must not be empty".to_owned(),
        ));
    }
    if !tree.domains.iter().any(|d| d.id == domain_id) {
        return Err(SyncError::InvalidInput(format!(
            "unknown skill domain '{domain_id}' in active skill tree"
        )));
    }
    let mut states = read_skill_states(workspace)?;
    let now_rfc = crate::now_rfc3339_utc();
    let mut affected = Vec::new();

    let level_by_id: HashMap<&str, MasteryLevel> = current_nodes
        .map(|nodes| nodes.iter().map(|n| (n.id.as_str(), n.level)).collect())
        .unwrap_or_default();

    for node in tree.nodes.iter().filter(|n| n.domain == domain_id) {
        match status {
            SkillManualStatus::Proficient => {
                let already_proficient = level_by_id
                    .get(node.id.as_str())
                    .is_some_and(|&lvl| lvl == MasteryLevel::Proficient);
                if !already_proficient {
                    states.set_with_timestamp(
                        node.id.clone(),
                        SkillManualStatus::Proficient,
                        Some(now_rfc.clone()),
                    );
                    affected.push(node.id.clone());
                }
            }
            SkillManualStatus::Auto => {
                if states.get(&node.id) != SkillManualStatus::Auto {
                    states.set_with_timestamp(node.id.clone(), SkillManualStatus::Auto, None);
                    affected.push(node.id.clone());
                }
            }
            SkillManualStatus::Learning => {
                states.set_with_timestamp(
                    node.id.clone(),
                    SkillManualStatus::Learning,
                    Some(now_rfc.clone()),
                );
                affected.push(node.id.clone());
            }
        }
    }

    write_skill_states(workspace, &states)?;
    Ok((states, affected))
}

// ---- 3-Tier Merge & Preset Resolution (Spec §5.3) --------------------------------------

/// Resolves the active skill tree and achievement list using the 3-tier merge order:
/// 1. Base preset (`builtin:xcpc-default` or selected plugin preset, with safe fallback)
/// 2. Enabled plugin overlays & achievement packs (sorted deterministically by `plugin_id`)
/// 3. Workspace `training/progression.toml`
pub fn resolve_progression_definitions(
    requested_preset: Option<&str>,
    plugin_presets: &[PluginSkillTreePreset],
    plugin_overlays: &[PluginProgressionOverlay],
    workspace_config: &ProgressionConfig,
) -> Result<ResolvedProgressionDefs> {
    let builtin_tree = builtin_default_skill_tree();
    let mut available_presets = vec![ProgressionPresetOption {
        id: builtin_tree.id.clone(),
        name: builtin_tree.name.clone(),
    }];
    let mut sorted_presets: Vec<&PluginSkillTreePreset> = plugin_presets.iter().collect();
    sorted_presets.sort_by(|a, b| a.id.cmp(&b.id));
    for p in &sorted_presets {
        if p.id != BUILTIN_DEFAULT_PRESET_ID {
            available_presets.push(ProgressionPresetOption {
                id: p.id.clone(),
                name: p.name.clone(),
            });
        }
    }

    let wanted = requested_preset
        .or(workspace_config.preset.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(BUILTIN_DEFAULT_PRESET_ID);

    let (mut tree, active_preset_id, active_preset_name, fallback_notice) =
        if wanted == BUILTIN_DEFAULT_PRESET_ID {
            let name = builtin_tree.name.clone();
            (
                builtin_tree,
                BUILTIN_DEFAULT_PRESET_ID.to_owned(),
                name,
                None,
            )
        } else if let Some(found) = sorted_presets.iter().find(|p| p.id == wanted) {
            (
                found.tree.clone(),
                found.id.clone(),
                found.name.clone(),
                None,
            )
        } else {
            let name = builtin_tree.name.clone();
            (
                builtin_tree,
                BUILTIN_DEFAULT_PRESET_ID.to_owned(),
                name,
                Some(LocalizedText::bilingual(
                    "所选预设不可用，已回退至默认技能树",
                    "Selected preset is unavailable; fell back to the default skill tree",
                )),
            )
        };

    // Start with built-in 18 achievements.
    let mut achievements = builtin_default_achievements();

    // Apply plugin overlays in deterministic plugin_id order.
    let mut sorted_overlays: Vec<&PluginProgressionOverlay> = plugin_overlays.iter().collect();
    sorted_overlays.sort_by(|a, b| a.plugin_id.cmp(&b.plugin_id));
    for ov in sorted_overlays {
        if let Some(ref tree_ov) = ov.tree_overlay {
            merge_tree_overlay(&mut tree, tree_ov);
        }
        merge_achievements(&mut achievements, &ov.achievements);
    }

    // Apply workspace progression.toml overlay last (highest priority).
    let ws_tree_overlay = SkillTreeDef {
        id: String::new(),
        name: LocalizedText::default(),
        domains: workspace_config.domains.clone(),
        nodes: workspace_config.nodes.clone(),
        tag_aliases: workspace_config.tag_aliases.clone(),
    };
    merge_tree_overlay(&mut tree, &ws_tree_overlay);
    merge_achievements(&mut achievements, &workspace_config.achievements);

    // Final structural validation (cycle detection, limits, icon whitelist).
    validate_skill_tree(&tree)?;
    validate_achievements(&achievements)?;

    Ok(ResolvedProgressionDefs {
        active_preset_id,
        active_preset_name,
        available_presets,
        fallback_notice,
        tree,
        achievements,
    })
}

fn merge_tree_overlay(base: &mut SkillTreeDef, overlay: &SkillTreeDef) {
    // 1. Domains: upsert by id.
    for d in &overlay.domains {
        if let Some(existing) = base.domains.iter_mut().find(|x| x.id == d.id) {
            existing.name = d.name.clone();
            if d.order.is_some() {
                existing.order = d.order;
            }
        } else {
            base.domains.push(d.clone());
        }
    }

    // 2. Nodes: upsert by id (override name/domain/prereqs/thresholds; merge tags additively).
    for n in &overlay.nodes {
        if let Some(existing) = base.nodes.iter_mut().find(|x| x.id == n.id) {
            existing.domain = n.domain.clone();
            existing.name = n.name.clone();
            if !n.prereqs.is_empty() {
                existing.prereqs = n.prereqs.clone();
            }
            if n.thresholds.is_some() {
                existing.thresholds = n.thresholds.clone();
            }
            for sref in &n.sheet_sections {
                if !existing.sheet_sections.contains(sref) {
                    existing.sheet_sections.push(sref.clone());
                }
            }
            append_unique_tags(&mut existing.tags, &n.tags);
        } else {
            base.nodes.push(n.clone());
        }
    }

    // 3. Tag aliases: additive.
    for (node_id, aliases) in &overlay.tag_aliases {
        if let Some(existing) = base.nodes.iter_mut().find(|x| x.id == *node_id) {
            append_unique_tags(&mut existing.tags, aliases);
        }
        base.tag_aliases
            .entry(node_id.clone())
            .or_default()
            .extend(aliases.iter().cloned());
    }
}

fn append_unique_tags(target: &mut Vec<String>, extra: &[String]) {
    let mut seen: HashSet<String> = target
        .iter()
        .map(|t| normalize_progression_tag(t))
        .collect();
    for tag in extra {
        let norm = normalize_progression_tag(tag);
        if !norm.is_empty() && seen.insert(norm) {
            target.push(tag.clone());
        }
    }
}

fn merge_achievements(base: &mut Vec<AchievementDef>, extra: &[AchievementDef]) {
    for def in extra {
        if let Some(existing) = base.iter_mut().find(|x| x.id == def.id) {
            *existing = def.clone();
        } else {
            base.push(def.clone());
        }
    }
}

// ---- Core Progression Engine -----------------------------------------------------------

/// Computes the full-history training progression (skill tree + achievements + unread delta).
///
/// Always uses full-history data (ignoring any 30d/90d/year dashboard window).
pub fn compute_progression(
    db: &SyncDb,
    workspace: Option<&Workspace>,
    opts: &ProgressionOptions,
) -> Result<TrainingProgression> {
    let now_unix = opts.now_unix.unwrap_or_else(current_unix_secs);
    let tz_offset = i64::from(opts.tz_offset_secs.unwrap_or(0));

    // 1. Load workspace progression config, manual states, problems, editorials, logs, snippets.
    let ws_config = if let Some(ws) = workspace {
        read_progression_config(ws)?
    } else {
        ProgressionConfig::default()
    };
    // Manual overrides are optional: a broken file degrades to "all auto" plus a warning
    // instead of blocking the whole progression view.
    let mut warnings = Vec::new();
    let skill_states = match workspace.map(read_skill_states) {
        None => SkillStatesFile::default(),
        Some(Ok(states)) => states,
        Some(Err(SyncError::ConfigFile(issue))) => {
            warnings.push(issue);
            SkillStatesFile::default()
        }
        Some(Err(e)) => return Err(e),
    };

    let resolved = resolve_progression_definitions(
        opts.preset_override.as_deref(),
        &opts.plugin_presets,
        &opts.plugin_overlays,
        &ws_config,
    )?;

    let (problems_by_id, source_map, manual_logs, editorials, verified_snippets) =
        if let Some(ws) = workspace {
            let (p_map, s_map) = load_workspace_problem_maps(ws)?;
            let logs = ws.read_training_logs()?;
            let eds = ws.list_editorials()?;
            let snips = match &opts.verified_snippets_override {
                Some(override_snips) => override_snips.clone(),
                None => scan_verified_snippets(ws),
            };
            (p_map, s_map, logs, eds, snips)
        } else {
            let snips = opts.verified_snippets_override.clone().unwrap_or_default();
            (
                HashMap::new(),
                HashMap::new(),
                Vec::new(),
                Vec::new(),
                snips,
            )
        };

    let editorial_problem_ids: HashSet<String> =
        editorials.iter().map(|e| e.problem_id.clone()).collect();

    // 2. Load full-history OJ sync DB records.
    let mut submissions = db.list_submissions(None)?;
    let rating_history = db.list_rating_history(None)?;
    let contests = db.list_contests()?;

    // Sort submissions chronologically ascending for deterministic backtracking, placing
    // unknown-timestamp records (`submitted_at <= 0`, e.g. OJ solved-list backfill) last so
    // timed submissions always take precedence for first-AC timestamps and attempt history.
    submissions.sort_by(|a, b| {
        known_ts_sort_key(a.submitted_at)
            .cmp(&known_ts_sort_key(b.submitted_at))
            .then_with(|| a.platform.cmp(&b.platform))
            .then_with(|| a.submission_id.cmp(&b.submission_id))
    });

    // Build contest window lookup: (platform_lower, contest_id_lower) -> (start_time, end_time).
    let contest_windows = build_contest_window_map(&contests, &rating_history);

    // Initialize difficulty resolver early so history, problem sheets, skill tree, and achievements share it.
    let fallback_resolver = if opts.difficulty_resolver.is_none() {
        Some(DifficultyResolver::from_builtin_and_db(
            &SyncConfig::default(),
            db,
        )?)
    } else {
        None
    };
    let difficulty_resolver = opts
        .difficulty_resolver
        .as_ref()
        .or(fallback_resolver.as_ref())
        .expect("difficulty resolver initialized");

    // 3. Build unified deduplicated AC problems + submission event timelines.
    let history = build_full_history(
        &submissions,
        &manual_logs,
        &problems_by_id,
        &source_map,
        &editorial_problem_ids,
        &contest_windows,
        difficulty_resolver,
    );

    // 3b. Load 3-tier problem sheets and evaluate per-item AC status & bidirectional bindings.
    let loaded_sheets =
        load_active_problem_sheets(workspace, &opts.plugin_sheets, &ws_config.disabled_sheets)?;
    let sheets_eval = evaluate_problem_sheets(
        &loaded_sheets,
        &resolved.tree,
        &history.solved_problems,
        &problems_by_id,
        &source_map,
        &editorial_problem_ids,
        db,
        difficulty_resolver,
    );

    // Supplementary exercises share AC and library state with sheets while keeping
    // existing sheet-based mastery scores tied to their original requirements.
    let skill_practice = if resolved.active_preset_id == BUILTIN_DEFAULT_PRESET_ID {
        let practice = LoadedProblemSheet {
            source: SheetSourceKind::Builtin,
            plugin_id: None,
            def: builtin_skill_practice_sheet(),
        };
        evaluate_problem_sheets(
            std::slice::from_ref(&practice),
            &resolved.tree,
            &history.solved_problems,
            &problems_by_id,
            &source_map,
            &editorial_problem_ids,
            db,
            difficulty_resolver,
        )
        .sheets
        .into_iter()
        .next()
    } else {
        None
    };

    // 4. Skill tree attribution & unified 0–100 proficiency derivation.
    let tree_eval = evaluate_skill_tree(
        &resolved.tree,
        &skill_states,
        &history.solved_problems,
        &verified_snippets,
        &sheets_eval,
        difficulty_resolver,
        now_unix,
    );

    // 4b. Concrete problem-level next-step recommendations (Phase 8C §5.1).
    let recommended_problems = compute_recommended_problems(
        &tree_eval.nodes,
        &tree_eval.domains,
        &sheets_eval.sheets,
        None,
        None,
    );
    let skill_recommendations = ["luogu", "codeforces", "atcoder"]
        .into_iter()
        .map(|platform| {
            (
                platform.to_owned(),
                compute_recommended_problems(
                    &tree_eval.nodes,
                    &tree_eval.domains,
                    &sheets_eval.sheets,
                    Some(platform),
                    skill_practice.as_ref(),
                ),
            )
        })
        .collect();

    // 5. Declarative achievement evaluation with ascending-timestamp backtracking.
    let mut achievement_states = Vec::with_capacity(resolved.achievements.len());
    for def in &resolved.achievements {
        let st = evaluate_achievement(
            def,
            &history,
            &rating_history,
            &editorials,
            &verified_snippets,
            &tree_eval,
            &resolved.tree,
            &sheets_eval.sheets,
            tz_offset,
            now_unix,
        );
        achievement_states.push(st);
    }

    // 6. Sync against `training_achievement_seen` (first-init zero-bombardment + unread delta).
    let workspace_key = opts
        .workspace_key
        .clone()
        .or_else(|| workspace.map(|ws| ws.root().to_string_lossy().into_owned()))
        .unwrap_or_else(|| "default".to_owned());

    let current_tiers: Vec<(String, u8)> = achievement_states
        .iter()
        .map(|a| (a.id.clone(), a.current_tier))
        .collect();
    let unread_pairs =
        db.check_or_seed_achievement_seen(&workspace_key, &current_tiers, now_unix)?;
    let unread_set: HashSet<&str> = unread_pairs.iter().map(|(id, _)| id.as_str()).collect();

    let mut newly_unlocked = Vec::new();
    let mut unlocked_count = 0usize;
    let mut earned_tiers = 0usize;
    let mut total_tiers = 0usize;
    let mut latest_unlocked: Option<(i64, String)> = None;

    for st in &mut achievement_states {
        total_tiers += usize::from(st.max_tier);
        earned_tiers += usize::from(st.current_tier);
        if st.unlocked {
            unlocked_count += 1;
            if let Some(ts) = st.unlocked_at {
                match &latest_unlocked {
                    Some((best_ts, _)) if ts < *best_ts => {}
                    _ => latest_unlocked = Some((ts, st.id.clone())),
                }
            }
        }
        if unread_set.contains(st.id.as_str()) {
            st.is_new = true;
            newly_unlocked.push(NewlyUnlockedAchievement {
                id: st.id.clone(),
                title: st.title.clone(),
                tier: st.current_tier,
                display_tier: st.display_tier,
                kind: st.kind,
                trigger_label: st.trigger_label.clone(),
            });
        }
    }

    let achievement_summary = AchievementSummary {
        total_count: achievement_states.len(),
        unlocked_count,
        earned_tiers,
        total_tiers,
        unread_count: newly_unlocked.len(),
        latest_unlocked_id: latest_unlocked.map(|(_, id)| id),
    };

    Ok(TrainingProgression {
        active_preset_id: resolved.active_preset_id,
        active_preset_name: resolved.active_preset_name,
        available_presets: resolved.available_presets,
        fallback_notice: resolved.fallback_notice,
        tree_summary: tree_eval.summary,
        domains: tree_eval.domains,
        nodes: tree_eval.nodes,
        recommended_next_ids: tree_eval.recommended_next_ids,
        recommended_problems,
        skill_practice,
        skill_recommendations,
        sheets: sheets_eval.sheets,
        achievement_summary,
        achievements: achievement_states,
        newly_unlocked,
        warnings,
    })
}

// ---- Internal History Representation ---------------------------------------------------

struct SolvedProblem {
    canonical_key: (String, String),
    platform: String,
    problem_key: String,
    title: Option<String>,
    url: Option<String>,
    rating: Option<i64>,
    effective_priority: Option<i64>,
    norm_tags: Vec<String>,
    first_ac_at: i64,
    is_upsolved: bool,
    in_contest_ac: bool,
    has_oj_submissions: bool,
    clean_first_ac: bool,
    library_problem_id: Option<String>,
    has_editorial: bool,
    trigger_label: String,
}

struct AcSubmissionEvent {
    submitted_at: i64,
    rating: Option<i64>,
    effective_priority: Option<i64>,
    language: Option<String>,
    trigger_label: String,
}

struct OneShotEvent {
    submitted_at: i64,
    rating: Option<i64>,
    effective_priority: Option<i64>,
    trigger_label: String,
}

struct ComebackEvent {
    submitted_at: i64,
    failed_attempts: u64,
    rating: Option<i64>,
    effective_priority: Option<i64>,
    trigger_label: String,
}

struct PostContestUpsolveEvent {
    submitted_at: i64,
    delay_secs: i64,
    trigger_label: String,
}

struct FullHistory {
    /// Deduplicated solved problems sorted ascending by `first_ac_at`.
    solved_problems: Vec<SolvedProblem>,
    /// All AC submission events (for `distinct_languages` and `local_hour_ac`), sorted ascending.
    ac_events: Vec<AcSubmissionEvent>,
    /// First-try AC events sorted ascending by `submitted_at`.
    one_shot_events: Vec<OneShotEvent>,
    /// Comeback AC events (first AC after >=1 failed attempt) sorted ascending by `submitted_at`.
    comeback_events: Vec<ComebackEvent>,
    /// Post-contest upsolve events (failed in-contest, AC after contest end) sorted ascending.
    post_contest_upsolves: Vec<PostContestUpsolveEvent>,
}

fn build_contest_window_map(
    contests: &[CachedContest],
    rating_history: &[CachedRatingChange],
) -> HashMap<(String, String), (i64, i64)> {
    let mut map = HashMap::new();
    for c in contests {
        let key = (
            c.platform.trim().to_ascii_lowercase(),
            c.contest_id.trim().to_ascii_lowercase(),
        );
        let end = c.start_time.saturating_add(c.duration_sec.max(0));
        map.insert(key, (c.start_time, end));
    }
    // Fallback for historical contests present in rating_history but not in oj_contests.
    for r in rating_history {
        let key = (
            r.platform.trim().to_ascii_lowercase(),
            r.contest_id.trim().to_ascii_lowercase(),
        );
        map.entry(key).or_insert((r.at.saturating_sub(7_200), r.at));
    }
    map
}

#[allow(clippy::too_many_arguments)]
fn build_full_history(
    submissions: &[CachedSubmission],
    manual_logs: &[TrainingLogEntry],
    problems_by_id: &HashMap<String, ProblemMeta>,
    source_map: &HashMap<(String, String), String>,
    editorial_problem_ids: &HashSet<String>,
    contest_windows: &HashMap<(String, String), (i64, i64)>,
    resolver: &DifficultyResolver,
) -> FullHistory {
    // Per-problem state while scanning chronological OJ submissions.
    struct ProbScan {
        failed_before_ac: u64,
        first_ac_at: Option<i64>,
        has_timed_ac: bool,
        in_contest_failed: bool,
        in_contest_ac: bool,
        contest_end: Option<i64>,
        post_contest_recorded: bool,
        platform: String,
        problem_key: String,
        title: Option<String>,
        url: Option<String>,
        rating: Option<i64>,
        tags: HashSet<String>,
        is_upsolved: bool,
    }

    let mut scans: HashMap<(String, String), ProbScan> = HashMap::new();
    let mut ac_events = Vec::new();
    let mut one_shot_events = Vec::new();
    let mut comeback_events = Vec::new();
    let mut post_contest_upsolves = Vec::new();

    let mut oj_known_keys: HashSet<(String, String)> = HashSet::new();
    let mut oj_url_to_key: HashMap<String, (String, String)> = HashMap::new();

    for sub in submissions {
        let p_lower = sub.platform.trim().to_ascii_lowercase();
        let k_lower = sub.problem_key.trim().to_ascii_lowercase();
        let canonical = (p_lower.clone(), k_lower.clone());
        oj_known_keys.insert(canonical.clone());
        if let Some(ref u) = sub.problem_url {
            let norm_u = u.trim().trim_end_matches('/').to_ascii_lowercase();
            if !norm_u.is_empty() {
                oj_url_to_key
                    .entry(norm_u)
                    .or_insert_with(|| canonical.clone());
            }
        }

        let rating = sub.raw_rating;
        let is_ac = is_ac_verdict(&sub.verdict);

        let entry = scans.entry(canonical.clone()).or_insert_with(|| ProbScan {
            failed_before_ac: 0,
            first_ac_at: None,
            has_timed_ac: false,
            in_contest_failed: false,
            in_contest_ac: false,
            contest_end: None,
            post_contest_recorded: false,
            platform: p_lower.clone(),
            problem_key: sub.problem_key.clone(),
            title: sub.problem_title.clone(),
            url: sub.problem_url.clone(),
            rating,
            tags: HashSet::new(),
            is_upsolved: false,
        });

        if entry.title.is_none() && sub.problem_title.is_some() {
            entry.title = sub.problem_title.clone();
        }
        if entry.url.is_none() && sub.problem_url.is_some() {
            entry.url = sub.problem_url.clone();
        }
        if entry.rating.is_none() && rating.is_some() {
            entry.rating = rating;
        }
        for t in &sub.tags {
            let norm = normalize_progression_tag(t);
            if !norm.is_empty() {
                entry.tags.insert(norm);
            }
        }

        let has_known_time = sub.submitted_at > 0;

        // Check contest window membership if contest_id is known.
        let in_contest_window = sub.contest_id.as_deref().and_then(|cid| {
            contest_windows.get(&(p_lower.clone(), cid.trim().to_ascii_lowercase()))
        });
        if has_known_time && let Some(&(start, end)) = in_contest_window {
            entry.contest_end = Some(end);
            if sub.submitted_at >= start && sub.submitted_at <= end {
                if is_ac {
                    entry.in_contest_ac = true;
                } else {
                    entry.in_contest_failed = true;
                }
            }
        }

        let label = format_trigger_label(
            &p_lower,
            &sub.problem_key,
            entry.title.as_deref(),
            entry.rating,
        );
        let eff_prio = resolver.resolve_priority(&p_lower, &sub.problem_key, entry.rating);

        if is_ac {
            ac_events.push(AcSubmissionEvent {
                submitted_at: sub.submitted_at,
                rating: entry.rating,
                effective_priority: eff_prio,
                language: sub.language.clone(),
                trigger_label: label.clone(),
            });

            if entry.first_ac_at.is_none() || (entry.first_ac_at == Some(0) && has_known_time) {
                entry.first_ac_at = Some(sub.submitted_at.max(0));
                if has_known_time {
                    entry.has_timed_ac = true;
                    if entry.failed_before_ac == 0 {
                        one_shot_events.push(OneShotEvent {
                            submitted_at: sub.submitted_at,
                            rating: entry.rating,
                            effective_priority: eff_prio,
                            trigger_label: label.clone(),
                        });
                    } else {
                        comeback_events.push(ComebackEvent {
                            submitted_at: sub.submitted_at,
                            failed_attempts: entry.failed_before_ac,
                            rating: entry.rating,
                            effective_priority: eff_prio,
                            trigger_label: label.clone(),
                        });
                    }
                }
            }

            if has_known_time
                && !entry.post_contest_recorded
                && entry.in_contest_failed
                && !entry.in_contest_ac
                && let Some(end) = entry.contest_end
                && sub.submitted_at > end
            {
                entry.post_contest_recorded = true;
                entry.is_upsolved = true;
                post_contest_upsolves.push(PostContestUpsolveEvent {
                    submitted_at: sub.submitted_at,
                    delay_secs: sub.submitted_at - end,
                    trigger_label: label,
                });
            }
        } else if entry.first_ac_at.is_none() {
            entry.failed_before_ac += 1;
        }
    }

    // Build solved map from OJ scans.
    let mut solved_map: HashMap<(String, String), SolvedProblem> = HashMap::new();
    for (canonical, mut scan) in scans {
        let Some(first_ac_at) = scan.first_ac_at else {
            continue;
        };
        let lib_pid = source_map.get(&canonical).cloned();
        if let Some(ref pid) = lib_pid
            && let Some(meta) = problems_by_id.get(pid)
        {
            for t in &meta.tags {
                let norm = normalize_progression_tag(t);
                if !norm.is_empty() {
                    scan.tags.insert(norm);
                }
            }
            if scan.rating.is_none() {
                scan.rating = meta.rating.map(i64::from);
            }
            if scan.title.is_none() && !meta.title.is_empty() {
                scan.title = Some(meta.title.clone());
            }
        }
        let has_editorial = lib_pid
            .as_deref()
            .is_some_and(|pid| editorial_problem_ids.contains(pid));
        let trigger_label = format_trigger_label(
            &scan.platform,
            &scan.problem_key,
            scan.title.as_deref(),
            scan.rating,
        );
        let eff_prio = resolver.resolve_priority(&scan.platform, &scan.problem_key, scan.rating);
        let mut norm_tags: Vec<String> = scan.tags.into_iter().collect();
        norm_tags.sort();
        solved_map.insert(
            canonical.clone(),
            SolvedProblem {
                canonical_key: canonical,
                platform: scan.platform,
                problem_key: scan.problem_key,
                title: scan.title,
                url: scan.url,
                rating: scan.rating,
                effective_priority: eff_prio,
                norm_tags,
                first_ac_at,
                is_upsolved: scan.is_upsolved,
                in_contest_ac: scan.in_contest_ac,
                has_oj_submissions: true,
                clean_first_ac: scan.has_timed_ac && scan.failed_before_ac == 0,
                library_problem_id: lib_pid,
                has_editorial,
                trigger_label,
            },
        );
    }

    // Merge workspace manual training logs (`training/logs.jsonl`).
    merge_manual_logs_into_history(
        manual_logs,
        problems_by_id,
        source_map,
        &oj_known_keys,
        &oj_url_to_key,
        editorial_problem_ids,
        resolver,
        &mut solved_map,
        &mut ac_events,
    );

    let mut solved_problems: Vec<SolvedProblem> = solved_map.into_values().collect();
    solved_problems.sort_by(|a, b| {
        known_ts_sort_key(a.first_ac_at)
            .cmp(&known_ts_sort_key(b.first_ac_at))
            .then_with(|| a.canonical_key.cmp(&b.canonical_key))
    });
    ac_events.sort_by_key(|a| known_ts_sort_key(a.submitted_at));

    FullHistory {
        solved_problems,
        ac_events,
        one_shot_events,
        comeback_events,
        post_contest_upsolves,
    }
}

#[allow(clippy::too_many_arguments)]
fn merge_manual_logs_into_history(
    logs: &[TrainingLogEntry],
    problems_by_id: &HashMap<String, ProblemMeta>,
    source_map: &HashMap<(String, String), String>,
    oj_known_keys: &HashSet<(String, String)>,
    oj_url_to_key: &HashMap<String, (String, String)>,
    editorial_problem_ids: &HashSet<String>,
    resolver: &DifficultyResolver,
    solved_map: &mut HashMap<(String, String), SolvedProblem>,
    ac_events: &mut Vec<AcSubmissionEvent>,
) {
    struct ManualState {
        canonical: (String, String),
        platform: String,
        problem_key: String,
        title: Option<String>,
        url: Option<String>,
        rating: Option<i64>,
        tags: Vec<String>,
        problem_id: Option<String>,
        latest_status: TrainingLogStatus,
        effective_ac_at: Option<i64>,
        ever_upsolved: bool,
    }

    let mut resolved: HashMap<(String, String), ManualState> = HashMap::new();

    for entry in logs {
        let entry_pid = entry
            .problem_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let entry_src = entry
            .source
            .as_ref()
            .filter(|s| !s.platform.trim().is_empty() && !s.id.trim().is_empty());

        let ws_prob: Option<(&String, &ProblemMeta)> = entry_pid
            .and_then(|pid| problems_by_id.get_key_value(pid))
            .or_else(|| {
                entry_src.and_then(|src| {
                    let key = (
                        src.platform.trim().to_ascii_lowercase(),
                        src.id.trim().to_ascii_lowercase(),
                    );
                    source_map
                        .get(&key)
                        .and_then(|pid| problems_by_id.get_key_value(pid))
                })
            });

        let linked_pid = ws_prob
            .map(|(id, _)| id.clone())
            .or_else(|| entry_pid.map(str::to_owned));

        let external_pair: Option<(String, String, Option<String>)> = if let Some(src) = entry_src {
            Some((
                src.platform.trim().to_ascii_lowercase(),
                src.id.trim().to_owned(),
                src.url.clone(),
            ))
        } else if let Some((_, meta)) = ws_prob {
            meta.sources
                .iter()
                .find(|s| {
                    !s.platform.trim().is_empty()
                        && !s.id.trim().is_empty()
                        && oj_known_keys.contains(&(
                            s.platform.trim().to_ascii_lowercase(),
                            s.id.trim().to_ascii_lowercase(),
                        ))
                })
                .or_else(|| {
                    meta.sources
                        .iter()
                        .find(|s| !s.platform.trim().is_empty() && !s.id.trim().is_empty())
                })
                .map(|s| {
                    (
                        s.platform.trim().to_ascii_lowercase(),
                        s.id.trim().to_owned(),
                        s.url.clone(),
                    )
                })
        } else if let Some(url) = entry.url.as_deref() {
            let norm = url.trim().trim_end_matches('/').to_ascii_lowercase();
            oj_url_to_key
                .get(&norm)
                .map(|(p, k)| (p.clone(), k.clone(), Some(url.trim().to_owned())))
        } else {
            None
        };

        let title = entry
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| ws_prob.map(|(_, m)| m.title.clone()));
        let url = entry
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| external_pair.as_ref().and_then(|(_, _, u)| u.clone()));
        let rating = entry
            .rating
            .map(i64::from)
            .or_else(|| ws_prob.and_then(|(_, m)| m.rating).map(i64::from));

        let mut tags = Vec::new();
        if let Some((_, meta)) = ws_prob {
            tags.extend(meta.tags.iter().cloned());
        }
        tags.extend(entry.tags.iter().cloned());

        let canonical = if let Some((ref p, ref k, _)) = external_pair {
            (p.clone(), k.to_ascii_lowercase())
        } else if let Some(ref pid) = linked_pid {
            (
                "local".to_owned(),
                format!("id:{}", pid.to_ascii_lowercase()),
            )
        } else if let Some(ref u) = url {
            (
                "local".to_owned(),
                format!(
                    "url:{}",
                    u.trim().trim_end_matches('/').to_ascii_lowercase()
                ),
            )
        } else if let Some(ref t) = title {
            (
                "local".to_owned(),
                format!("title:{}", t.trim().to_ascii_lowercase()),
            )
        } else {
            continue;
        };

        let display_platform = entry
            .platform
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase)
            .or_else(|| external_pair.as_ref().map(|(p, _, _)| p.clone()))
            .unwrap_or_else(|| "local".to_owned());
        let display_key = external_pair
            .as_ref()
            .map(|(_, k, _)| k.clone())
            .or_else(|| linked_pid.clone())
            .or_else(|| title.clone())
            .or_else(|| url.clone())
            .unwrap_or_else(|| canonical.1.clone());

        let ts = parse_rfc3339_to_unix_secs(&entry.at).unwrap_or(0);
        let st = resolved
            .entry(canonical.clone())
            .or_insert_with(|| ManualState {
                canonical,
                platform: display_platform.clone(),
                problem_key: display_key.clone(),
                title: title.clone(),
                url: url.clone(),
                rating,
                tags: Vec::new(),
                problem_id: linked_pid.clone(),
                latest_status: entry.status,
                effective_ac_at: None,
                ever_upsolved: false,
            });

        if title.is_some() {
            st.title = title;
        }
        if url.is_some() {
            st.url = url;
        }
        if rating.is_some() {
            st.rating = rating;
        }
        if st.problem_id.is_none() && linked_pid.is_some() {
            st.problem_id = linked_pid;
        }
        st.tags.extend(tags);
        st.latest_status = entry.status;
        match entry.status {
            TrainingLogStatus::Ac => {
                if st.effective_ac_at.is_none() {
                    st.effective_ac_at = Some(ts);
                }
            }
            TrainingLogStatus::Upsolved => {
                st.ever_upsolved = true;
                if st.effective_ac_at.is_none() {
                    st.effective_ac_at = Some(ts);
                }
            }
            TrainingLogStatus::Clear | TrainingLogStatus::Attempted | TrainingLogStatus::Todo => {
                st.effective_ac_at = None;
                st.ever_upsolved = false;
            }
        }
    }

    for ms in resolved.into_values() {
        let is_ac = matches!(
            ms.latest_status,
            TrainingLogStatus::Ac | TrainingLogStatus::Upsolved
        );
        if !is_ac {
            continue;
        }
        let ac_at = ms.effective_ac_at.unwrap_or(0);
        let mut norm_tags: Vec<String> = ms
            .tags
            .iter()
            .map(|t| normalize_progression_tag(t))
            .filter(|t| !t.is_empty())
            .collect();
        norm_tags.sort();
        norm_tags.dedup();

        if let Some(existing) = solved_map.get_mut(&ms.canonical) {
            if ms.ever_upsolved {
                existing.is_upsolved = true;
            }
            let mut merged: HashSet<String> = existing.norm_tags.iter().cloned().collect();
            for t in norm_tags {
                merged.insert(t);
            }
            let mut merged_vec: Vec<String> = merged.into_iter().collect();
            merged_vec.sort();
            existing.norm_tags = merged_vec;
            if existing.rating.is_none() && ms.rating.is_some() {
                existing.rating = ms.rating;
                existing.effective_priority = resolver.resolve_priority(
                    &existing.platform,
                    &existing.problem_key,
                    existing.rating,
                );
            }
            if existing.library_problem_id.is_none() && ms.problem_id.is_some() {
                existing.library_problem_id = ms.problem_id;
            }
        } else {
            let has_editorial = ms
                .problem_id
                .as_deref()
                .is_some_and(|pid| editorial_problem_ids.contains(pid));
            let label = format_trigger_label(
                &ms.platform,
                &ms.problem_key,
                ms.title.as_deref(),
                ms.rating,
            );
            let eff_prio = resolver.resolve_priority(&ms.platform, &ms.problem_key, ms.rating);
            ac_events.push(AcSubmissionEvent {
                submitted_at: ac_at,
                rating: ms.rating,
                effective_priority: eff_prio,
                language: None,
                trigger_label: label.clone(),
            });
            solved_map.insert(
                ms.canonical.clone(),
                SolvedProblem {
                    canonical_key: ms.canonical,
                    platform: ms.platform,
                    problem_key: ms.problem_key,
                    title: ms.title,
                    url: ms.url,
                    rating: ms.rating,
                    effective_priority: eff_prio,
                    norm_tags,
                    first_ac_at: ac_at,
                    is_upsolved: ms.ever_upsolved,
                    in_contest_ac: false,
                    has_oj_submissions: false,
                    clean_first_ac: false,
                    library_problem_id: ms.problem_id,
                    has_editorial,
                    trigger_label: label,
                },
            );
        }
    }
}

// ---- Problem Sheet Evaluation & Bidirectional Binding (Phase 8C §2.4, §3.2) ------------

struct SheetsEval {
    sheets: Vec<ProblemSheetState>,
    /// Map from `node_id` -> `(sheet_idx, section_idx)` pairs merged from both
    /// `section.skill_nodes` and `node.sheet_sections`.
    node_bound_sections: HashMap<String, Vec<(usize, usize)>>,
}

fn sheet_item_canonical_key(item: &ProblemSheetItemState) -> String {
    if let (Some(p), Some(k)) = (&item.platform, &item.problem_key) {
        format!(
            "ext:{}:{}",
            p.trim().to_ascii_lowercase(),
            k.trim().to_ascii_lowercase()
        )
    } else if let Some(pid) = &item.problem_id {
        format!("local:{}", pid.trim().to_ascii_lowercase())
    } else {
        format!("title:{}", item.title.trim().to_ascii_lowercase())
    }
}

fn compute_sheet_section_proficiency(r_ac: usize, r_tot: usize, o_ac: usize, o_tot: usize) -> u8 {
    let raw = if r_tot > 0 && o_tot > 0 {
        75.0 * (r_ac as f64 / r_tot as f64) + 25.0 * (o_ac as f64 / o_tot as f64)
    } else if r_tot > 0 {
        100.0 * (r_ac as f64 / r_tot as f64)
    } else if o_tot > 0 {
        100.0 * (o_ac as f64 / o_tot as f64)
    } else {
        0.0
    };
    (raw.round() as u8).min(100)
}

fn section_is_completed(sec: &ProblemSheetSectionState, include_optional: bool) -> bool {
    if sec.total_items == 0 {
        return false;
    }
    if include_optional {
        sec.solved_items == sec.total_items
    } else if sec.required_items > 0 {
        sec.solved_required_items == sec.required_items
    } else {
        sec.solved_optional_items >= 1
    }
}

fn section_completed_at(sec: &ProblemSheetSectionState, include_optional: bool) -> Option<i64> {
    if !section_is_completed(sec, include_optional) {
        return None;
    }
    if include_optional {
        sec.items.iter().filter_map(|i| i.solved_at).max()
    } else if sec.required_items > 0 {
        sec.items
            .iter()
            .filter(|i| i.required)
            .filter_map(|i| i.solved_at)
            .max()
    } else {
        sec.items
            .iter()
            .filter(|i| !i.required)
            .filter_map(|i| i.solved_at)
            .min_by_key(|&ts| known_ts_sort_key(ts))
    }
}

fn sheet_problem_url(platform: &str, key: &str) -> Option<String> {
    match platform {
        "luogu"
            if !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') =>
        {
            Some(format!("https://www.luogu.com.cn/problem/{key}"))
        }
        "codeforces" => {
            let (contest, index) = key.split_at(key.bytes().take_while(u8::is_ascii_digit).count());
            let contest_id: u32 = contest.parse().ok()?;
            if !index
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
                || !index.bytes().all(|b| b.is_ascii_alphanumeric())
            {
                return None;
            }
            let index = index.to_ascii_uppercase();
            let path = if contest_id >= 100_000 {
                format!("gym/{contest_id}/problem/{index}")
            } else {
                format!("problemset/problem/{contest_id}/{index}")
            };
            Some(format!("https://codeforces.com/{path}"))
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_problem_sheets(
    loaded: &[LoadedProblemSheet],
    tree: &SkillTreeDef,
    solved_problems: &[SolvedProblem],
    problems_by_id: &HashMap<String, ProblemMeta>,
    source_map: &HashMap<(String, String), String>,
    editorial_problem_ids: &HashSet<String>,
    db: &SyncDb,
    resolver: &DifficultyResolver,
) -> SheetsEval {
    // Fast AC lookup tables from full-history solved problems.
    let mut solved_by_ext: HashMap<(String, String), &SolvedProblem> =
        HashMap::with_capacity(solved_problems.len());
    let mut solved_by_pid: HashMap<String, &SolvedProblem> = HashMap::new();
    for sp in solved_problems {
        solved_by_ext.insert(sp.canonical_key.clone(), sp);
        if let Some(ref pid) = sp.library_problem_id {
            solved_by_pid
                .entry(pid.trim().to_ascii_lowercase())
                .or_insert(sp);
        }
    }

    // Reverse lookup from `"<sheet_id>/<section_id>"` -> extra node IDs declared on `node.sheet_sections`.
    let valid_node_ids: HashSet<&str> = tree.nodes.iter().map(|n| n.id.as_str()).collect();
    let mut extra_section_nodes: HashMap<(String, String), Vec<String>> = HashMap::new();
    for n in &tree.nodes {
        for sref in &n.sheet_sections {
            if let Some((sid, sec_id)) = sref.split_once('/') {
                extra_section_nodes
                    .entry((sid.trim().to_owned(), sec_id.trim().to_owned()))
                    .or_default()
                    .push(n.id.clone());
            }
        }
    }

    let mut sheets = Vec::with_capacity(loaded.len());
    let mut node_bound_sections: HashMap<String, Vec<(usize, usize)>> = HashMap::new();

    for (sheet_idx, entry) in loaded.iter().enumerate() {
        let def = &entry.def;
        let mut sections = Vec::with_capacity(def.sections.len());
        let mut total_items_sheet = 0usize;
        let mut solved_items_sheet = 0usize;
        let mut required_items_sheet = 0usize;
        let mut solved_required_sheet = 0usize;
        let mut completed_sections = 0usize;

        for (sec_idx, sec_def) in def.sections.iter().enumerate() {
            // Merge bidirectional skill node bindings (deduped, ignoring unknown node IDs).
            let mut merged_nodes: Vec<String> = Vec::new();
            let mut seen_nodes: HashSet<String> = HashSet::new();
            for nid in &sec_def.skill_nodes {
                if valid_node_ids.contains(nid.as_str()) && seen_nodes.insert(nid.clone()) {
                    merged_nodes.push(nid.clone());
                }
            }
            if let Some(extras) = extra_section_nodes.get(&(def.id.clone(), sec_def.id.clone())) {
                for nid in extras {
                    if seen_nodes.insert(nid.clone()) {
                        merged_nodes.push(nid.clone());
                    }
                }
            }
            for nid in &merged_nodes {
                node_bound_sections
                    .entry(nid.clone())
                    .or_default()
                    .push((sheet_idx, sec_idx));
            }

            let mut items = Vec::with_capacity(sec_def.items.len());
            let mut solved_items = 0usize;
            let mut required_items = 0usize;
            let mut solved_required_items = 0usize;
            let mut optional_items = 0usize;
            let mut solved_optional_items = 0usize;

            for item_def in &sec_def.items {
                let norm_platform = item_def
                    .platform
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_ascii_lowercase);
                let clean_key = item_def
                    .problem_key
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                let clean_pid = item_def
                    .problem_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);

                // Match AC via external (platform, problem_key), or via local problem_id (and its [[source]]).
                let matched_ext = match (&norm_platform, &clean_key) {
                    (Some(p), Some(k)) => solved_by_ext
                        .get(&(p.clone(), k.to_ascii_lowercase()))
                        .copied(),
                    _ => None,
                };
                let matched_local = clean_pid.as_deref().and_then(|pid| {
                    let pid_lower = pid.to_ascii_lowercase();
                    solved_by_pid.get(&pid_lower).copied().or_else(|| {
                        problems_by_id.get(pid).and_then(|meta| {
                            meta.sources.iter().find_map(|src| {
                                let key = (
                                    src.platform.trim().to_ascii_lowercase(),
                                    src.id.trim().to_ascii_lowercase(),
                                );
                                solved_by_ext.get(&key).copied()
                            })
                        })
                    })
                });

                let matched = match (matched_ext, matched_local) {
                    (Some(a), Some(b)) => {
                        if known_ts_sort_key(a.first_ac_at) <= known_ts_sort_key(b.first_ac_at) {
                            Some(a)
                        } else {
                            Some(b)
                        }
                    }
                    (Some(a), None) => Some(a),
                    (None, Some(b)) => Some(b),
                    (None, None) => None,
                };

                let library_problem_id = clean_pid
                    .as_ref()
                    .filter(|pid| problems_by_id.contains_key(pid.as_str()))
                    .cloned()
                    .or_else(|| match (&norm_platform, &clean_key) {
                        (Some(p), Some(k)) => source_map
                            .get(&(p.clone(), k.to_ascii_lowercase()))
                            .cloned(),
                        _ => None,
                    })
                    .or_else(|| matched.and_then(|m| m.library_problem_id.clone()));

                let has_editorial = library_problem_id
                    .as_deref()
                    .is_some_and(|pid| editorial_problem_ids.contains(pid));

                let title = item_def
                    .title
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .or_else(|| {
                        library_problem_id
                            .as_deref()
                            .and_then(|pid| problems_by_id.get(pid))
                            .map(|m| m.title.clone())
                            .filter(|t| !t.is_empty())
                    })
                    .or_else(|| matched.and_then(|m| m.title.clone()))
                    .or_else(|| clean_key.clone())
                    .or_else(|| clean_pid.clone())
                    .unwrap_or_default();

                let solved = matched.is_some();
                let solved_by_oj = matched.is_some_and(|m| m.has_oj_submissions);
                let solved_at = matched.map(|m| m.first_ac_at);
                let solved_date = solved_at.and_then(unix_secs_to_ymd_opt);

                if item_def.required {
                    required_items += 1;
                    if solved {
                        solved_required_items += 1;
                    }
                } else {
                    optional_items += 1;
                    if solved {
                        solved_optional_items += 1;
                    }
                }
                if solved {
                    solved_items += 1;
                }

                let cached = norm_platform.as_deref().zip(clean_key.as_deref()).and_then(
                    |(platform, key)| db.lookup_problem_meta(platform, key).ok().flatten(),
                );
                let url = item_def
                    .url
                    .clone()
                    .or_else(|| matched.and_then(|m| m.url.clone()))
                    .or_else(|| cached.as_ref().and_then(|m| m.url.clone()))
                    .or_else(|| {
                        norm_platform
                            .as_deref()
                            .zip(clean_key.as_deref())
                            .and_then(|(platform, key)| sheet_problem_url(platform, key))
                    });
                let item_rating = matched
                    .and_then(|m| m.rating)
                    .or_else(|| cached.as_ref().and_then(|m| m.raw_rating))
                    .or(item_def.rating);
                let display = norm_platform
                    .as_deref()
                    .and_then(|p| resolver.resolve_display(p, item_rating));

                items.push(ProblemSheetItemState {
                    platform: norm_platform,
                    problem_key: clean_key,
                    problem_id: clean_pid,
                    title,
                    url,
                    rating: item_rating,
                    difficulty_label: display.as_ref().map(|d| d.label.clone()),
                    difficulty_label_en: display.as_ref().and_then(|d| d.label_en.clone()),
                    difficulty_color: display.as_ref().map(|d| d.color.clone()),
                    required: item_def.required,
                    note: item_def.note.clone(),
                    solved,
                    solved_by_oj,
                    solved_at,
                    solved_date,
                    library_problem_id,
                    has_editorial,
                });
            }

            let total_items = items.len();
            let proficiency = compute_sheet_section_proficiency(
                solved_required_items,
                required_items,
                solved_optional_items,
                optional_items,
            );
            let mut sec_state = ProblemSheetSectionState {
                id: sec_def.id.clone(),
                name: sec_def.name.clone(),
                description: sec_def.description.clone(),
                skill_nodes: merged_nodes,
                items,
                total_items,
                solved_items,
                required_items,
                solved_required_items,
                optional_items,
                solved_optional_items,
                completed: false,
                proficiency,
            };
            sec_state.completed = section_is_completed(&sec_state, false);
            if sec_state.completed {
                completed_sections += 1;
            }
            total_items_sheet += total_items;
            solved_items_sheet += solved_items;
            required_items_sheet += required_items;
            solved_required_sheet += solved_required_items;
            sections.push(sec_state);
        }

        let total_sections = sections.len();
        let completed = total_sections > 0 && completed_sections == total_sections;
        sheets.push(ProblemSheetState {
            id: def.id.clone(),
            name: def.name.clone(),
            description: def.description.clone(),
            source: entry.source,
            plugin_id: entry.plugin_id.clone(),
            editable: entry.source == SheetSourceKind::Workspace,
            attribution: def.attribution.clone(),
            sections,
            total_sections,
            completed_sections,
            total_items: total_items_sheet,
            solved_items: solved_items_sheet,
            required_items: required_items_sheet,
            solved_required_items: solved_required_sheet,
            completed,
        });
    }

    SheetsEval {
        sheets,
        node_bound_sections,
    }
}

// ---- Skill Tree Evaluation & Unified 0–100 Proficiency Model (Phase 8C §3.3) -----------

struct SkillTreeEval {
    summary: SkillTreeSummary,
    domains: Vec<SkillDomainState>,
    nodes: Vec<SkillNodeState>,
    recommended_next_ids: Vec<String>,
    /// Earliest timestamp when each lit node became lit (earliest of proven, inferred, or manual `marked_at`).
    node_lit_at: HashMap<String, i64>,
    /// Earliest timestamp when each proficient node became proficient (earliest of proven, inferred, or manual `marked_at`).
    node_proficient_at: HashMap<String, i64>,
    /// Map from canonical problem key -> set of domain IDs matched by that problem.
    problem_domains: HashMap<(String, String), HashSet<String>>,
}

/// Tag-path per-problem proficiency weight (Phase 8C §3.3, zero Rating dependency).
fn tag_problem_weight(rating: Option<i64>) -> u64 {
    match rating {
        None => 15,
        Some(r) if r < 1200 => 10,
        Some(r) if r < 1600 => 15,
        Some(r) if r < 2000 => 20,
        Some(_) => 28,
    }
}

fn node_thresholds(thresholds: Option<&NodeMasteryThresholds>) -> (u8, u8) {
    let familiar = thresholds
        .and_then(|t| t.familiar_proficiency)
        .unwrap_or(DEFAULT_FAMILIAR_PROFICIENCY)
        .clamp(1, 100);
    let proficient = thresholds
        .and_then(|t| t.proficient_proficiency)
        .unwrap_or(DEFAULT_PROFICIENT_PROFICIENCY)
        .clamp(familiar, 100);
    (familiar, proficient)
}

#[allow(clippy::too_many_arguments)]
fn evaluate_skill_tree(
    tree: &SkillTreeDef,
    manual_states: &SkillStatesFile,
    solved_problems: &[SolvedProblem],
    verified_snippets: &[VerifiedSnippetRecord],
    sheets_eval: &SheetsEval,
    resolver: &DifficultyResolver,
    now_unix: i64,
) -> SkillTreeEval {
    // 1. Build tag -> node indices lookup.
    let mut tag_to_nodes: HashMap<String, Vec<usize>> = HashMap::new();
    for (idx, n) in tree.nodes.iter().enumerate() {
        let mut node_tags = HashSet::new();
        let norm_id = normalize_progression_tag(&n.id);
        if !norm_id.is_empty() {
            node_tags.insert(norm_id);
        }
        for t in &n.tags {
            let norm = normalize_progression_tag(t);
            if !norm.is_empty() {
                node_tags.insert(norm);
            }
        }
        for norm in node_tags {
            tag_to_nodes.entry(norm).or_default().push(idx);
        }
    }

    // 2. Match verified snippets to nodes.
    let mut node_snippets: Vec<Vec<MatchedSnippetRef>> = vec![Vec::new(); tree.nodes.len()];
    let mut node_snippet_slugs: Vec<HashSet<String>> = vec![HashSet::new(); tree.nodes.len()];
    let mut node_earliest_snippet_at: Vec<Option<i64>> = vec![None; tree.nodes.len()];

    for snip in verified_snippets {
        let mut matched_indices = HashSet::new();
        let norm_slug = normalize_progression_tag(&snip.slug);
        if let Some(indices) = tag_to_nodes.get(&norm_slug) {
            matched_indices.extend(indices.iter().copied());
        }
        for tag in &snip.tags {
            let norm = normalize_progression_tag(tag);
            if let Some(indices) = tag_to_nodes.get(&norm) {
                matched_indices.extend(indices.iter().copied());
            }
        }
        for idx in matched_indices {
            if node_snippet_slugs[idx].insert(snip.slug.clone()) {
                node_snippets[idx].push(MatchedSnippetRef {
                    slug: snip.slug.clone(),
                    title: snip.title.clone(),
                    verified_at: snip.verified_at,
                });
                let slot = &mut node_earliest_snippet_at[idx];
                *slot = Some(slot.map_or(snip.verified_at, |cur| cur.min(snip.verified_at)));
            }
        }
    }
    for list in &mut node_snippets {
        list.sort_by(|a, b| a.slug.cmp(&b.slug));
    }

    // 3. Attribute deduplicated AC problems via tags (Path B, sorted ascending by first_ac_at).
    let mut node_tag_solves: Vec<u64> = vec![0; tree.nodes.len()];
    let mut node_tag_weight_sum: Vec<u64> = vec![0; tree.nodes.len()];
    let mut node_max_rating: Vec<Option<i64>> = vec![None; tree.nodes.len()];
    let mut node_problems: Vec<Vec<MatchedProblemRef>> = vec![Vec::new(); tree.nodes.len()];
    let mut node_proven_lit_at: Vec<Option<i64>> = node_earliest_snippet_at.clone();
    let mut node_proven_familiar_at: Vec<Option<i64>> = vec![None; tree.nodes.len()];
    let mut node_proven_proficient_at: Vec<Option<i64>> = vec![None; tree.nodes.len()];

    // Unidirectional domain summary: unique solved problems per domain.
    let mut domain_unique_solves: HashMap<&str, HashSet<(String, String)>> = HashMap::new();
    let mut problem_domains: HashMap<(String, String), HashSet<String>> = HashMap::new();

    for prob in solved_problems {
        let mut matched_indices = HashSet::new();
        for norm_tag in &prob.norm_tags {
            if let Some(indices) = tag_to_nodes.get(norm_tag) {
                matched_indices.extend(indices.iter().copied());
            }
        }
        for idx in matched_indices {
            let def = &tree.nodes[idx];
            let (familiar_min, proficient_min) = node_thresholds(def.thresholds.as_ref());
            let eff_prio =
                resolver.resolve_priority(&prob.platform, &prob.problem_key, prob.rating);
            let display = resolver.resolve_display(&prob.platform, prob.rating);
            node_tag_solves[idx] += 1;
            node_tag_weight_sum[idx] = node_tag_weight_sum[idx]
                .saturating_add(tag_problem_weight(eff_prio.or(prob.rating)));
            if let Some(r) = eff_prio.or(prob.rating) {
                node_max_rating[idx] = Some(node_max_rating[idx].map_or(r, |cur| cur.max(r)));
            }
            let snippet_bonus_active = node_earliest_snippet_at[idx]
                .is_some_and(|st| prob.first_ac_at > 0 && st <= prob.first_ac_at);
            let tag_prof_at_t = (node_tag_weight_sum[idx].saturating_add(if snippet_bonus_active {
                u64::from(VERIFIED_SNIPPET_BONUS)
            } else {
                0
            }))
            .min(100) as u8;

            let lit_slot = &mut node_proven_lit_at[idx];
            *lit_slot =
                Some(lit_slot.map_or(prob.first_ac_at, |cur| min_known_ts(cur, prob.first_ac_at)));

            if node_proven_familiar_at[idx].is_none() && tag_prof_at_t >= familiar_min {
                node_proven_familiar_at[idx] = Some(prob.first_ac_at);
            }
            if node_proven_proficient_at[idx].is_none() && tag_prof_at_t >= proficient_min {
                node_proven_proficient_at[idx] = Some(prob.first_ac_at);
            }

            node_problems[idx].push(MatchedProblemRef {
                platform: prob.platform.clone(),
                problem_key: prob.problem_key.clone(),
                title: prob.title.clone(),
                url: prob
                    .url
                    .clone()
                    .or_else(|| sheet_problem_url(&prob.platform, &prob.problem_key)),
                rating: prob.rating,
                effective_priority: eff_prio,
                difficulty_label: display.as_ref().map(|d| d.label.clone()),
                difficulty_label_en: display.as_ref().and_then(|d| d.label_en.clone()),
                difficulty_color: display.as_ref().map(|d| d.color.clone()),
                solved_at: prob.first_ac_at,
                solved_date: unix_secs_to_ymd_str(prob.first_ac_at),
                library_problem_id: prob.library_problem_id.clone(),
                has_editorial: prob.has_editorial,
            });

            domain_unique_solves
                .entry(def.domain.as_str())
                .or_default()
                .insert(prob.canonical_key.clone());
            problem_domains
                .entry(prob.canonical_key.clone())
                .or_default()
                .insert(def.domain.clone());
        }
    }

    // Check if a verified snippet arriving AFTER tag solves pushed Path B over familiar_min / proficient_min.
    for (idx, def) in tree.nodes.iter().enumerate() {
        let (familiar_min, proficient_min) = node_thresholds(def.thresholds.as_ref());
        let has_snip = !node_snippets[idx].is_empty();
        let tag_prof = (node_tag_weight_sum[idx].saturating_add(if has_snip {
            u64::from(VERIFIED_SNIPPET_BONUS)
        } else {
            0
        }))
        .min(100) as u8;
        if node_proven_familiar_at[idx].is_none() && tag_prof >= familiar_min {
            node_proven_familiar_at[idx] = node_earliest_snippet_at[idx];
        }
        if node_proven_proficient_at[idx].is_none() && tag_prof >= proficient_min {
            node_proven_proficient_at[idx] = node_earliest_snippet_at[idx];
        }
    }

    // 4. Combine Path A (bound sheet sections) + Path B (tags) + verified snippet (+15) -> 0–100 proficiency.
    let mut preliminary_nodes: Vec<SkillNodeState> = Vec::with_capacity(tree.nodes.len());
    let mut proven_lit_map = HashMap::new();
    let mut proven_familiar_map = HashMap::new();
    let mut proven_proficient_map = HashMap::new();

    for (idx, def) in tree.nodes.iter().enumerate() {
        let (familiar_min, proficient_min) = node_thresholds(def.thresholds.as_ref());
        let has_snippet = !node_snippets[idx].is_empty();
        let snippet_bonus = if has_snippet {
            VERIFIED_SNIPPET_BONUS
        } else {
            0
        };
        let snippet_ts = node_earliest_snippet_at[idx];

        // Path B (tags)
        let tag_solves = node_tag_solves[idx];
        let tag_raw_score = node_tag_weight_sum[idx].min(100) as u8;
        let tag_proficiency = tag_raw_score.saturating_add(snippet_bonus).min(100);
        let tag_level = if tag_proficiency >= proficient_min {
            MasteryLevel::Proficient
        } else if tag_proficiency >= familiar_min {
            MasteryLevel::Familiar
        } else if tag_solves >= 1 || has_snippet {
            MasteryLevel::Novice
        } else {
            MasteryLevel::Untouched
        };

        // Path A (bound sheet sections)
        let mut bound_sections = Vec::new();
        // Deduplicated items across all bound sections: key -> (required, solved_at)
        let mut dedup_sheet_items: HashMap<String, (bool, Option<i64>)> = HashMap::new();
        if let Some(pairs) = sheets_eval.node_bound_sections.get(&def.id) {
            for &(s_idx, sec_idx) in pairs {
                let sheet = &sheets_eval.sheets[s_idx];
                let sec = &sheet.sections[sec_idx];
                bound_sections.push(BoundSheetSectionRef {
                    sheet_id: sheet.id.clone(),
                    sheet_name: sheet.name.clone(),
                    section_id: sec.id.clone(),
                    section_name: sec.name.clone(),
                    total_items: sec.total_items,
                    solved_items: sec.solved_items,
                    required_items: sec.required_items,
                    solved_required_items: sec.solved_required_items,
                });
                for item in &sec.items {
                    let key = sheet_item_canonical_key(item);
                    let entry = dedup_sheet_items
                        .entry(key)
                        .or_insert((item.required, item.solved_at));
                    entry.0 |= item.required;
                    if let Some(ts) = item.solved_at {
                        entry.1 = Some(entry.1.map_or(ts, |cur| min_known_ts(cur, ts)));
                    }
                    // Also count solved sheet items into domain_unique_solves so domain rollup reflects sheet work!
                    if item.solved
                        && let (Some(p), Some(k)) = (&item.platform, &item.problem_key)
                    {
                        let ck = (p.clone(), k.to_ascii_lowercase());
                        domain_unique_solves
                            .entry(def.domain.as_str())
                            .or_default()
                            .insert(ck.clone());
                        problem_domains
                            .entry(ck)
                            .or_default()
                            .insert(def.domain.clone());
                    }
                }
            }
        }

        let has_sheet_items = !dedup_sheet_items.is_empty();
        let mut r_tot = 0usize;
        let mut r_ac = 0usize;
        let mut o_tot = 0usize;
        let mut o_ac = 0usize;
        let mut sheet_solved_events: Vec<(i64, bool)> = Vec::new();
        for &(req, solved_at) in dedup_sheet_items.values() {
            if req {
                r_tot += 1;
                if let Some(ts) = solved_at {
                    r_ac += 1;
                    sheet_solved_events.push((ts, true));
                }
            } else {
                o_tot += 1;
                if let Some(ts) = solved_at {
                    o_ac += 1;
                    sheet_solved_events.push((ts, false));
                }
            }
        }
        sheet_solved_events.sort_by_key(|&(ts, _)| known_ts_sort_key(ts));

        let p_sheet = compute_sheet_section_proficiency(r_ac, r_tot, o_ac, o_tot);
        let sheet_proficiency = if has_sheet_items {
            p_sheet.saturating_add(snippet_bonus).min(100)
        } else {
            0
        };
        let sheet_required_gate_ok = r_tot == 0 || o_tot == 0 || r_ac == r_tot;
        let sheet_level = if !has_sheet_items {
            MasteryLevel::Untouched
        } else if sheet_proficiency >= proficient_min && sheet_required_gate_ok {
            MasteryLevel::Proficient
        } else if sheet_proficiency >= familiar_min {
            MasteryLevel::Familiar
        } else if r_ac + o_ac >= 1 || has_snippet {
            MasteryLevel::Novice
        } else {
            MasteryLevel::Untouched
        };

        // Replay Path A chronologically for exact earliest lit_at, familiar_at & proficient_at.
        if has_sheet_items {
            if let Some(&(first_ts, _)) = sheet_solved_events.first() {
                let slot = &mut node_proven_lit_at[idx];
                *slot = Some(slot.map_or(first_ts, |cur| min_known_ts(cur, first_ts)));
            }
            if sheet_level >= MasteryLevel::Familiar {
                let mut cur_r = 0usize;
                let mut cur_o = 0usize;
                let mut path_a_fam_ts: Option<i64> = None;
                let mut path_a_prof_ts: Option<i64> = None;
                for &(ts, is_req) in &sheet_solved_events {
                    if is_req {
                        cur_r += 1;
                    } else {
                        cur_o += 1;
                    }
                    let snip_active = snippet_ts.is_some_and(|st| ts > 0 && st <= ts);
                    let ps = compute_sheet_section_proficiency(cur_r, r_tot, cur_o, o_tot);
                    let prof_t = ps
                        .saturating_add(if snip_active {
                            VERIFIED_SNIPPET_BONUS
                        } else {
                            0
                        })
                        .min(100);
                    if path_a_fam_ts.is_none() && prof_t >= familiar_min {
                        path_a_fam_ts = Some(ts);
                    }
                    let req_ok = r_tot == 0 || o_tot == 0 || cur_r == r_tot;
                    if path_a_prof_ts.is_none()
                        && sheet_level == MasteryLevel::Proficient
                        && prof_t >= proficient_min
                        && req_ok
                    {
                        path_a_prof_ts = Some(ts);
                    }
                    if path_a_fam_ts.is_some()
                        && (sheet_level != MasteryLevel::Proficient || path_a_prof_ts.is_some())
                    {
                        break;
                    }
                }
                if path_a_fam_ts.is_none() {
                    path_a_fam_ts = snippet_ts;
                }
                if let Some(ts) = path_a_fam_ts {
                    let slot = &mut node_proven_familiar_at[idx];
                    *slot = Some(slot.map_or(ts, |cur| min_known_ts(cur, ts)));
                }
                if sheet_level == MasteryLevel::Proficient {
                    if path_a_prof_ts.is_none() {
                        path_a_prof_ts = snippet_ts;
                    }
                    if let Some(ts) = path_a_prof_ts {
                        let slot = &mut node_proven_proficient_at[idx];
                        *slot = Some(slot.map_or(ts, |cur| min_known_ts(cur, ts)));
                    }
                }
            }
        }

        // Unified proficiency = max(sheet_proficiency, tag_proficiency).
        let proficiency = sheet_proficiency.max(tag_proficiency);
        let proven_level = sheet_level.max(tag_level);
        let proficiency_source = if proficiency == 0 && !has_snippet {
            ProficiencySource::None
        } else if p_sheet == 0 && tag_raw_score == 0 && has_snippet {
            ProficiencySource::Snippet
        } else if has_sheet_items && sheet_proficiency >= tag_proficiency && p_sheet > 0 {
            ProficiencySource::Sheet
        } else if tag_raw_score > 0 {
            ProficiencySource::Tags
        } else {
            ProficiencySource::Snippet
        };

        let manual_status = manual_states.get(&def.id);
        let (level, self_assessed) = match manual_status {
            SkillManualStatus::Auto => (proven_level, false),
            SkillManualStatus::Learning => (MasteryLevel::Learning, false),
            SkillManualStatus::Proficient => {
                if proven_level == MasteryLevel::Proficient {
                    (MasteryLevel::Proficient, false)
                } else {
                    (MasteryLevel::Proficient, true)
                }
            }
        };

        if let Some(ts) = node_proven_lit_at[idx] {
            proven_lit_map.insert(def.id.clone(), ts);
        }
        if let Some(ts) = node_proven_familiar_at[idx] {
            proven_familiar_map.insert(def.id.clone(), ts);
        }
        if let Some(ts) = node_proven_proficient_at[idx] {
            proven_proficient_map.insert(def.id.clone(), ts);
        }

        let mut recent = std::mem::take(&mut node_problems[idx]);
        recent.sort_by(|a, b| {
            b.solved_at
                .cmp(&a.solved_at)
                .then_with(|| a.platform.cmp(&b.platform))
                .then_with(|| a.problem_key.cmp(&b.problem_key))
        });
        recent.truncate(MAX_RECENT_PROBLEMS_PER_NODE);

        let required_remaining = if has_sheet_items && r_tot > 0 && o_tot > 0 {
            r_tot.saturating_sub(r_ac)
        } else {
            0
        };
        let next_level_gap = compute_next_level_gap(
            proven_level,
            proficiency,
            familiar_min,
            proficient_min,
            required_remaining,
        );

        let total_solves = tag_solves.max((r_ac + o_ac) as u64);

        preliminary_nodes.push(SkillNodeState {
            id: def.id.clone(),
            domain: def.domain.clone(),
            name: def.name.clone(),
            layer: 0,
            prereqs: def.prereqs.clone(),
            tags: def.tags.clone(),
            level,
            proven_level,
            manual_status,
            self_assessed,
            inferred: false,
            recommended_next: false,
            proficiency,
            proficiency_source,
            solves: total_solves,
            max_rating: node_max_rating[idx],
            bound_sections,
            verified_snippets: std::mem::take(&mut node_snippets[idx]),
            recent_problems: recent,
            next_level_gap,
        });
    }

    // 5. Canvas layers (longest in-domain prerequisite chain) — also the in-domain order used
    //    by recommendations, replacing hand-written columns.
    let layers = compute_domain_layers(&tree.nodes);
    for node in &mut preliminary_nodes {
        node.layer = layers.get(node.id.as_str()).copied().unwrap_or(0);
    }

    // 5b. Inferred proficiency (Phase 8E-UI A-1 / A-3): an untouched (auto) node whose
    //     transitive successor has `proven_level >= Familiar` is globally elevated to
    //     `MasteryLevel::Proficient` (`inferred = true`) and counts toward all lit/proficient
    //     rollups and achievements, using the earliest downstream familiar timestamp.
    let inferred_timestamps =
        compute_inferred_timestamps(&preliminary_nodes, &proven_familiar_map, &proven_lit_map);
    for node in &mut preliminary_nodes {
        if node.level == MasteryLevel::Untouched
            && node.manual_status == SkillManualStatus::Auto
            && inferred_timestamps.contains_key(&node.id)
        {
            node.inferred = true;
            node.level = MasteryLevel::Proficient;
        }
    }
    let known: HashSet<String> = preliminary_nodes
        .iter()
        .filter(|n| n.level.is_lit())
        .map(|n| n.id.clone())
        .collect();

    // 5c. `recommended_next`: at most one per domain — the lowest-layer untouched node whose
    //     prerequisites are all known (declaration order breaks ties).
    let mut recommended_next_ids = Vec::new();
    let mut domains_with_next: HashSet<String> = HashSet::new();
    let mut ready: Vec<usize> = preliminary_nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            n.level == MasteryLevel::Untouched
                && !n.inferred
                && n.prereqs.iter().all(|pre| known.contains(pre))
        })
        .map(|(i, _)| i)
        .collect();
    let domain_rank: HashMap<&str, (u32, usize)> = tree
        .domains
        .iter()
        .enumerate()
        .map(|(i, d)| (d.id.as_str(), (d.order.unwrap_or(i as u32), i)))
        .collect();
    ready.sort_by_key(|&i| {
        let n = &preliminary_nodes[i];
        (domain_rank.get(n.domain.as_str()).copied(), n.layer, i)
    });
    for i in ready {
        let node = &mut preliminary_nodes[i];
        if domains_with_next.insert(node.domain.clone()) {
            node.recommended_next = true;
            recommended_next_ids.push(node.id.clone());
        }
    }

    // 5d. Unified `node_lit_at` and `node_proficient_at` across all three sources
    //     (proven / inferred / self-assessed `marked_at`, taking earliest available timestamp).
    let mut node_lit_at = HashMap::new();
    let mut node_proficient_at = HashMap::new();
    for node in &preliminary_nodes {
        let marked_ts = (node.manual_status == SkillManualStatus::Proficient)
            .then(|| {
                manual_states
                    .marked_at(&node.id)
                    .and_then(parse_rfc3339_to_unix_secs)
            })
            .flatten();
        let inferred_ts = node
            .inferred
            .then(|| inferred_timestamps.get(&node.id).copied())
            .flatten();

        if node.level.is_lit() {
            let ts = [
                proven_lit_map.get(&node.id).copied(),
                inferred_ts,
                marked_ts,
            ]
            .into_iter()
            .flatten()
            .min_by_key(|&t| known_ts_sort_key(t))
            .unwrap_or(now_unix);
            node_lit_at.insert(node.id.clone(), ts);
        }
        if node.level == MasteryLevel::Proficient {
            let ts = [
                proven_proficient_map.get(&node.id).copied(),
                inferred_ts,
                marked_ts,
            ]
            .into_iter()
            .flatten()
            .min_by_key(|&t| known_ts_sort_key(t))
            .unwrap_or(now_unix);
            node_proficient_at.insert(node.id.clone(), ts);
        }
    }

    // 6. Compute summary & per-domain rollups (single unified definition of lit & proficient).
    let mut summary = SkillTreeSummary {
        total_nodes: preliminary_nodes.len(),
        verified_snippets_total: verified_snippets.len(),
        ..SkillTreeSummary::default()
    };
    for node in &preliminary_nodes {
        if node.level.is_lit() {
            summary.lit_nodes += 1;
        }
        if node.inferred {
            summary.inferred_nodes += 1;
        }
        match node.level {
            MasteryLevel::Proficient => summary.proficient_nodes += 1,
            MasteryLevel::Familiar => summary.familiar_nodes += 1,
            MasteryLevel::Novice => summary.novice_nodes += 1,
            MasteryLevel::Learning => summary.learning_nodes += 1,
            MasteryLevel::Untouched => summary.untouched_nodes += 1,
        }
    }

    let mut domains_sorted: Vec<(usize, &SkillDomainDef)> =
        tree.domains.iter().enumerate().collect();
    domains_sorted.sort_by_key(|(idx, d)| (d.order.unwrap_or(*idx as u32), *idx));

    let mut domain_states = Vec::with_capacity(domains_sorted.len());
    for (idx, d) in domains_sorted {
        let mut total_nodes = 0usize;
        let mut lit_nodes = 0usize;
        let mut proficient_nodes = 0usize;
        let mut has_recommended_next = false;
        let mut domain_snippet_slugs: HashSet<&str> = HashSet::new();

        for node in preliminary_nodes.iter().filter(|n| n.domain == d.id) {
            total_nodes += 1;
            if node.level.is_lit() {
                lit_nodes += 1;
            }
            if node.level == MasteryLevel::Proficient {
                proficient_nodes += 1;
            }
            if node.recommended_next {
                has_recommended_next = true;
            }
            for s in &node.verified_snippets {
                domain_snippet_slugs.insert(s.slug.as_str());
            }
        }

        let unique_solves = domain_unique_solves
            .get(d.id.as_str())
            .map_or(0, |s| s.len() as u64);

        domain_states.push(SkillDomainState {
            id: d.id.clone(),
            name: d.name.clone(),
            order: d.order.unwrap_or(idx as u32),
            total_nodes,
            lit_nodes,
            proficient_nodes,
            verified_snippets: domain_snippet_slugs.len(),
            has_recommended_next,
            unique_solves,
        });
    }

    SkillTreeEval {
        summary,
        domains: domain_states,
        nodes: preliminary_nodes,
        recommended_next_ids,
        node_lit_at,
        node_proficient_at,
        problem_domains,
    }
}

/// Longest in-domain prerequisite chain per node (cross-domain prerequisites are ignored so
/// each domain canvas starts at layer 0). The tree is validated acyclic beforehand; a
/// defensive visiting set still prevents runaway recursion on malformed input.
fn compute_domain_layers(nodes: &[SkillNodeDef]) -> HashMap<&str, u32> {
    let by_id: HashMap<&str, &SkillNodeDef> = nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut memo: HashMap<&str, u32> = HashMap::with_capacity(nodes.len());

    fn visit<'a>(
        id: &'a str,
        by_id: &HashMap<&'a str, &'a SkillNodeDef>,
        memo: &mut HashMap<&'a str, u32>,
        visiting: &mut HashSet<&'a str>,
    ) -> u32 {
        if let Some(&l) = memo.get(id) {
            return l;
        }
        let Some(node) = by_id.get(id) else {
            return 0;
        };
        if !visiting.insert(id) {
            return 0;
        }
        let mut layer = 0;
        for pre in &node.prereqs {
            if let Some(p) = by_id.get(pre.as_str())
                && p.domain == node.domain
            {
                layer = layer.max(visit(p.id.as_str(), by_id, memo, visiting) + 1);
            }
        }
        visiting.remove(id);
        memo.insert(id, layer);
        layer
    }

    let mut visiting = HashSet::new();
    for n in nodes {
        visit(n.id.as_str(), &by_id, &mut memo, &mut visiting);
    }
    memo
}

/// For each node that has at least one transitive successor (any domain) whose proven level is
/// `Familiar` or above, returns the earliest Unix timestamp when any such successor reached
/// proven `Familiar`+ (falling back to that successor's `proven_lit_at` if needed).
fn compute_inferred_timestamps(
    nodes: &[SkillNodeState],
    proven_familiar_map: &HashMap<String, i64>,
    proven_lit_map: &HashMap<String, i64>,
) -> HashMap<String, i64> {
    let mut successors: HashMap<&str, Vec<&SkillNodeState>> = HashMap::new();
    for n in nodes {
        for pre in &n.prereqs {
            successors.entry(pre.as_str()).or_default().push(n);
        }
    }
    let mut memo: HashMap<&str, Option<i64>> = HashMap::with_capacity(nodes.len());

    fn visit<'a>(
        id: &'a str,
        successors: &HashMap<&'a str, Vec<&'a SkillNodeState>>,
        proven_familiar_map: &HashMap<String, i64>,
        proven_lit_map: &HashMap<String, i64>,
        memo: &mut HashMap<&'a str, Option<i64>>,
        visiting: &mut HashSet<&'a str>,
    ) -> Option<i64> {
        if let Some(&v) = memo.get(id) {
            return v;
        }
        if !visiting.insert(id) {
            return None;
        }
        let mut earliest: Option<i64> = None;
        for s in successors.get(id).map(Vec::as_slice).unwrap_or_default() {
            if s.proven_level >= MasteryLevel::Familiar
                && let Some(ts) = proven_familiar_map
                    .get(&s.id)
                    .or_else(|| proven_lit_map.get(&s.id))
                    .copied()
            {
                earliest = Some(earliest.map_or(ts, |cur| min_known_ts(cur, ts)));
            }
            if let Some(child_ts) = visit(
                s.id.as_str(),
                successors,
                proven_familiar_map,
                proven_lit_map,
                memo,
                visiting,
            ) {
                earliest = Some(earliest.map_or(child_ts, |cur| min_known_ts(cur, child_ts)));
            }
        }
        visiting.remove(id);
        memo.insert(id, earliest);
        earliest
    }

    let mut visiting = HashSet::new();
    let mut out = HashMap::new();
    for n in nodes {
        if let Some(ts) = visit(
            n.id.as_str(),
            &successors,
            proven_familiar_map,
            proven_lit_map,
            &mut memo,
            &mut visiting,
        ) {
            out.insert(n.id.clone(), ts);
        }
    }
    out
}

fn compute_next_level_gap(
    proven_level: MasteryLevel,
    proficiency: u8,
    familiar_min: u8,
    proficient_min: u8,
    required_items_remaining: usize,
) -> Option<NextLevelGap> {
    match proven_level {
        MasteryLevel::Proficient => None,
        MasteryLevel::Untouched | MasteryLevel::Learning => Some(NextLevelGap {
            target_level: MasteryLevel::Novice,
            proficiency_needed: 1,
            required_items_remaining: 0,
        }),
        MasteryLevel::Novice => Some(NextLevelGap {
            target_level: MasteryLevel::Familiar,
            proficiency_needed: familiar_min.saturating_sub(proficiency),
            required_items_remaining: 0,
        }),
        MasteryLevel::Familiar => Some(NextLevelGap {
            target_level: MasteryLevel::Proficient,
            proficiency_needed: proficient_min.saturating_sub(proficiency),
            required_items_remaining,
        }),
    }
}

/// Concrete problem-level recommender (Phase 8C §5.1, revised by 8D §2).
///
/// Output is in global priority order (the first item is the overall "next problem") and holds
/// at most [`MAX_RECOMMENDED_PER_DOMAIN`] items per domain and [`MAX_RECOMMENDED_PER_NODE`] per
/// node. Inferred nodes are never candidates.
fn compute_recommended_problems(
    nodes: &[SkillNodeState],
    domains: &[SkillDomainState],
    sheets: &[ProblemSheetState],
    platform: Option<&str>,
    practice: Option<&ProblemSheetState>,
) -> Vec<RecommendedProblem> {
    let domain_order: HashMap<&str, u32> =
        domains.iter().map(|d| (d.id.as_str(), d.order)).collect();
    let in_domain_order = |a: &SkillNodeState, b: &SkillNodeState| {
        domain_order
            .get(a.domain.as_str())
            .cmp(&domain_order.get(b.domain.as_str()))
            .then_with(|| a.layer.cmp(&b.layer))
            .then_with(|| a.id.cmp(&b.id))
    };

    // Build lookup (sheet_id, section_id) -> (&ProblemSheetState, &ProblemSheetSectionState).
    let mut section_lookup: HashMap<(&str, &str), (&ProblemSheetState, &ProblemSheetSectionState)> =
        HashMap::new();
    for sheet in sheets {
        for sec in &sheet.sections {
            section_lookup.insert((sheet.id.as_str(), sec.id.as_str()), (sheet, sec));
        }
    }

    // Priority 1: in-progress nodes (Learning | Novice | Familiar), sorted by proficiency DESC.
    let mut in_progress: Vec<&SkillNodeState> = nodes
        .iter()
        .filter(|n| {
            matches!(
                n.level,
                MasteryLevel::Learning | MasteryLevel::Novice | MasteryLevel::Familiar
            )
        })
        .collect();
    in_progress.sort_by(|a, b| {
        b.proficiency
            .cmp(&a.proficiency)
            .then_with(|| in_domain_order(a, b))
    });

    // Priority 2: the per-domain next-step node (untouched, prerequisites known).
    let mut next_nodes: Vec<&SkillNodeState> =
        nodes.iter().filter(|n| n.recommended_next).collect();
    next_nodes.sort_by(|a, b| in_domain_order(a, b));

    let mut out = Vec::new();
    let mut seen_items: HashSet<String> = HashSet::new();
    let mut per_domain: HashMap<String, usize> = HashMap::new();

    let mut push_from_node = |node: &SkillNodeState, reason: RecommendationReason| {
        let domain_count = per_domain.entry(node.domain.clone()).or_insert(0);
        if *domain_count >= MAX_RECOMMENDED_PER_DOMAIN {
            return;
        }

        // Collect unsolved items across bound sections: required first, preserving original order.
        let mut candidates: Vec<(
            &ProblemSheetState,
            &ProblemSheetSectionState,
            &ProblemSheetItemState,
        )> = Vec::new();
        let matches_platform = |item: &ProblemSheetItemState| {
            platform.is_none_or(|p| item.platform.as_deref() == Some(p))
        };
        let mut has_practice = false;
        if let Some(sheet) = practice
            && let Some(sec) = sheet.sections.iter().find(|sec| sec.id == node.id)
        {
            for item in sec.items.iter().filter(|item| matches_platform(item)) {
                has_practice = true;
                if !item.solved {
                    candidates.push((sheet, sec, item));
                }
            }
        }
        for bref in &node.bound_sections {
            if let Some(&(sheet, sec)) =
                section_lookup.get(&(bref.sheet_id.as_str(), bref.section_id.as_str()))
            {
                if has_practice
                    && sheet.id == BUILTIN_SFOI_SHEET_ID
                    && sheet.source == SheetSourceKind::Builtin
                {
                    continue;
                }
                for item in sec
                    .items
                    .iter()
                    .filter(|item| matches_platform(item) && !item.solved)
                {
                    candidates.push((sheet, sec, item));
                }
            }
        }
        // Stable partition: required items before optional items.
        candidates.sort_by_key(|(_, _, item)| !item.required);

        let mut taken_for_node = 0usize;
        for (sheet, sec, item) in candidates {
            if *domain_count >= MAX_RECOMMENDED_PER_DOMAIN
                || taken_for_node >= MAX_RECOMMENDED_PER_NODE
            {
                break;
            }
            let key = sheet_item_canonical_key(item);
            if !seen_items.insert(key) {
                continue;
            }
            out.push(RecommendedProblem {
                domain_id: node.domain.clone(),
                sheet_id: sheet.id.clone(),
                sheet_name: sheet.name.clone(),
                section_id: sec.id.clone(),
                section_name: sec.name.clone(),
                node_id: node.id.clone(),
                node_name: node.name.clone(),
                platform: item.platform.clone(),
                problem_key: item.problem_key.clone(),
                problem_id: item.problem_id.clone(),
                title: item.title.clone(),
                url: item.url.clone(),
                required: item.required,
                note: item.note.clone(),
                reason,
                proficiency: node.proficiency,
            });
            taken_for_node += 1;
            *domain_count += 1;
        }
    };

    for node in in_progress {
        push_from_node(node, RecommendationReason::InProgress);
    }
    for node in next_nodes {
        push_from_node(node, RecommendationReason::Ready);
    }

    out
}

// ---- Declarative Achievement Evaluator (All 16 Metrics + Date Backtracking) ------------

#[allow(clippy::too_many_arguments)]
fn evaluate_achievement(
    def: &AchievementDef,
    history: &FullHistory,
    rating_history: &[CachedRatingChange],
    editorials: &[xcpc_domain::EditorialSummary],
    verified_snippets: &[VerifiedSnippetRecord],
    tree_eval: &SkillTreeEval,
    tree_def: &SkillTreeDef,
    sheets: &[ProblemSheetState],
    tz_offset: i64,
    now_unix: i64,
) -> AchievementState {
    let thresholds: Vec<u64> = if def.tiers.is_empty() {
        vec![1]
    } else {
        def.tiers.clone()
    };
    let max_tier = thresholds.len() as u8;

    let (current_value, tier_unlocks) = evaluate_metric(
        &def.rule,
        &thresholds,
        history,
        rating_history,
        editorials,
        verified_snippets,
        tree_eval,
        tree_def,
        sheets,
        tz_offset,
        now_unix,
    );

    let current_tier = tier_unlocks.len().min(thresholds.len()) as u8;
    let unlocked = current_tier > 0;
    let display_tier = match def.kind {
        AchievementKind::Tiered => current_tier,
        AchievementKind::Highlight | AchievementKind::Hidden => {
            if unlocked {
                def.display_tier.unwrap_or(current_tier)
            } else {
                0
            }
        }
    };
    let next_threshold = thresholds.get(usize::from(current_tier)).copied();
    let latest_unlock = tier_unlocks.last();
    let unlocked_at = latest_unlock.map(|u| u.unlocked_at).filter(|&ts| ts > 0);
    let unlocked_date = latest_unlock
        .map(|u| u.unlocked_date.clone())
        .filter(|d| !d.is_empty());
    let trigger_label = latest_unlock.and_then(|u| u.trigger_label.clone());

    AchievementState {
        id: def.id.clone(),
        title: def.title.clone(),
        description: fill_target(
            &def.description,
            next_threshold.or_else(|| thresholds.last().copied()),
        ),
        icon: def.icon.clone(),
        kind: def.kind,
        hidden_hint: def.hidden_hint.clone(),
        unit: def.unit.clone(),
        tiers: thresholds,
        display_tier,
        current_tier,
        max_tier,
        unlocked,
        is_new: false,
        current_value,
        next_threshold,
        unlocked_at,
        unlocked_date,
        trigger_label,
        tier_unlocks,
    }
}

/// Helper to record all newly crossed tier thresholds at `(ts, label)`.
/// Fills `{n}` in an achievement description with the tier target the user is working toward
/// (the top tier once maxed), so the card reads "Solve 500 problems" rather than a metric name.
fn fill_target(text: &LocalizedText, target: Option<u64>) -> LocalizedText {
    let Some(n) = target else {
        return text.clone();
    };
    let fill = |s: &str| s.replace("{n}", &n.to_string());
    match text {
        LocalizedText::Plain(s) => LocalizedText::Plain(fill(s)),
        LocalizedText::Map(map) => {
            LocalizedText::Map(map.iter().map(|(k, v)| (k.clone(), fill(v))).collect())
        }
    }
}

fn record_crossed_tiers(
    value: u64,
    thresholds: &[u64],
    ts: i64,
    trigger_label: Option<String>,
    unlocks: &mut Vec<AchievementTierUnlock>,
) {
    while unlocks.len() < thresholds.len() && value >= thresholds[unlocks.len()] {
        let tier = (unlocks.len() + 1) as u8;
        let threshold = thresholds[unlocks.len()];
        unlocks.push(AchievementTierUnlock {
            tier,
            threshold,
            unlocked_at: ts.max(0),
            unlocked_date: unix_secs_to_ymd_str(ts),
            trigger_label: trigger_label.clone(),
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_metric(
    rule: &AchievementRule,
    thresholds: &[u64],
    history: &FullHistory,
    rating_history: &[CachedRatingChange],
    editorials: &[xcpc_domain::EditorialSummary],
    verified_snippets: &[VerifiedSnippetRecord],
    tree_eval: &SkillTreeEval,
    tree_def: &SkillTreeDef,
    sheets: &[ProblemSheetState],
    tz_offset: i64,
    now_unix: i64,
) -> (u64, Vec<AchievementTierUnlock>) {
    let mut unlocks = Vec::new();
    let rule_tags: HashSet<String> = rule
        .tags
        .iter()
        .map(|t| normalize_progression_tag(t))
        .filter(|t| !t.is_empty())
        .collect();
    let rule_platform = rule
        .platform
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    match rule.metric {
        // 1. ac_count
        AchievementMetric::AcCount => {
            let mut count = 0u64;
            for p in &history.solved_problems {
                if rule.upsolved_only && !p.is_upsolved {
                    continue;
                }
                if let Some(min_r) = rule.min_rating
                    && p.effective_priority.or(p.rating).is_none_or(|r| r < min_r)
                {
                    continue;
                }
                if let Some(ref pf) = rule_platform
                    && p.platform != *pf
                {
                    continue;
                }
                if !rule_tags.is_empty() && !p.norm_tags.iter().any(|t| rule_tags.contains(t)) {
                    continue;
                }
                if let Some(ref dom) = rule.domain_id
                    && !tree_eval
                        .problem_domains
                        .get(&p.canonical_key)
                        .is_some_and(|ds| ds.contains(dom))
                {
                    continue;
                }
                count += 1;
                record_crossed_tiers(
                    count,
                    thresholds,
                    p.first_ac_at,
                    Some(p.trigger_label.clone()),
                    &mut unlocks,
                );
            }
            (count, unlocks)
        }

        // 2. max_solved_rating (evaluated via effective_priority with raw_rating fallback)
        AchievementMetric::MaxSolvedRating => {
            let mut best = 0u64;
            for p in &history.solved_problems {
                let Some(r) = p.effective_priority.or(p.rating) else {
                    continue;
                };
                if r <= 0 {
                    continue;
                }
                if let Some(ref pf) = rule_platform
                    && p.platform != *pf
                {
                    continue;
                }
                if !rule_tags.is_empty() && !p.norm_tags.iter().any(|t| rule_tags.contains(t)) {
                    continue;
                }
                let r_u64 = r as u64;
                if r_u64 > best {
                    best = r_u64;
                    record_crossed_tiers(
                        best,
                        thresholds,
                        p.first_ac_at,
                        Some(p.trigger_label.clone()),
                        &mut unlocks,
                    );
                }
            }
            (best, unlocks)
        }

        // 3. longest_streak_days
        AchievementMetric::LongestStreakDays => {
            let mut day_ts: BTreeMap<i64, i64> = BTreeMap::new();
            for p in &history.solved_problems {
                if p.first_ac_at <= 0 {
                    continue;
                }
                let day = (p.first_ac_at + tz_offset).div_euclid(SECS_PER_DAY);
                day_ts
                    .entry(day)
                    .and_modify(|ts| *ts = (*ts).min(p.first_ac_at))
                    .or_insert(p.first_ac_at);
            }
            let mut prev_day: Option<i64> = None;
            let mut cur = 0u64;
            let mut best = 0u64;
            for (day, ts) in day_ts {
                if prev_day == Some(day - 1) {
                    cur += 1;
                } else {
                    cur = 1;
                }
                prev_day = Some(day);
                if cur > best {
                    best = cur;
                    record_crossed_tiers(best, thresholds, ts, None, &mut unlocks);
                }
            }
            (best, unlocks)
        }

        // 4. contest_count
        AchievementMetric::ContestCount => {
            let mut count = 0u64;
            for rc in rating_history {
                if let Some(ref pf) = rule_platform
                    && !rc.platform.eq_ignore_ascii_case(pf)
                {
                    continue;
                }
                count += 1;
                record_crossed_tiers(
                    count,
                    thresholds,
                    rc.at,
                    Some(rc.contest_name.clone()),
                    &mut unlocks,
                );
            }
            (count, unlocks)
        }

        // 5. editorial_count
        AchievementMetric::EditorialCount => {
            let mut items: Vec<(i64, String)> = editorials
                .iter()
                .map(|e| {
                    let ts = parse_rfc3339_to_unix_secs(&e.updated_at).unwrap_or(now_unix);
                    (ts, e.title.clone())
                })
                .collect();
            items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let mut count = 0u64;
            for (ts, title) in items {
                count += 1;
                record_crossed_tiers(count, thresholds, ts, Some(title), &mut unlocks);
            }
            (count, unlocks)
        }

        // 6. verified_snippet_count
        AchievementMetric::VerifiedSnippetCount => {
            let mut items: Vec<(i64, String)> = verified_snippets
                .iter()
                .map(|s| (s.verified_at, s.title.clone()))
                .collect();
            items.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let mut count = 0u64;
            for (ts, title) in items {
                count += 1;
                record_crossed_tiers(count, thresholds, ts, Some(title), &mut unlocks);
            }
            (count, unlocks)
        }

        // 7. skill_lit_count (unified: proven + inferred + self-assessed)
        AchievementMetric::SkillLitCount => {
            let mut events: Vec<(i64, String)> = Vec::new();
            for node in &tree_eval.nodes {
                if let Some(ref dom) = rule.domain_id
                    && node.domain != *dom
                {
                    continue;
                }
                if node.level.is_lit() {
                    let ts = tree_eval
                        .node_lit_at
                        .get(&node.id)
                        .copied()
                        .unwrap_or(now_unix);
                    events.push((ts, node.id.clone()));
                }
            }
            events.sort_by(|a, b| {
                known_ts_sort_key(a.0)
                    .cmp(&known_ts_sort_key(b.0))
                    .then_with(|| a.1.cmp(&b.1))
            });
            let mut count = 0u64;
            for (ts, node_id) in events {
                count += 1;
                record_crossed_tiers(count, thresholds, ts, Some(node_id), &mut unlocks);
            }
            (count, unlocks)
        }

        // 8. skill_proficient_count (unified: proven + inferred + self-assessed)
        AchievementMetric::SkillProficientCount => {
            let mut events: Vec<(i64, String)> = Vec::new();
            for node in &tree_eval.nodes {
                if node.level == MasteryLevel::Proficient {
                    let ts = tree_eval
                        .node_proficient_at
                        .get(&node.id)
                        .copied()
                        .unwrap_or(now_unix);
                    events.push((ts, node.id.clone()));
                }
            }
            events.sort_by(|a, b| {
                known_ts_sort_key(a.0)
                    .cmp(&known_ts_sort_key(b.0))
                    .then_with(|| a.1.cmp(&b.1))
            });
            let mut count = 0u64;
            for (ts, node_id) in events {
                count += 1;
                record_crossed_tiers(count, thresholds, ts, Some(node_id), &mut unlocks);
            }
            (count, unlocks)
        }

        // 9. distinct_languages
        AchievementMetric::DistinctLanguages => {
            let mut langs: HashSet<String> = HashSet::new();
            for ev in &history.ac_events {
                let Some(ref raw_lang) = ev.language else {
                    continue;
                };
                let norm = normalize_programming_language(raw_lang);
                if norm.is_empty() {
                    continue;
                }
                if langs.insert(norm) {
                    record_crossed_tiers(
                        langs.len() as u64,
                        thresholds,
                        ev.submitted_at,
                        Some(ev.trigger_label.clone()),
                        &mut unlocks,
                    );
                }
            }
            (langs.len() as u64, unlocks)
        }

        // 10. distinct_platforms
        AchievementMetric::DistinctPlatforms => {
            let min_per_platform = rule.min_ac_per_platform.unwrap_or(1);
            let mut per_platform: HashMap<&str, u64> = HashMap::new();
            let mut qualified = 0u64;
            for p in &history.solved_problems {
                if p.platform == "local" || p.platform.is_empty() {
                    continue;
                }
                let cnt = per_platform.entry(p.platform.as_str()).or_insert(0);
                *cnt += 1;
                if *cnt == min_per_platform {
                    qualified += 1;
                    record_crossed_tiers(
                        qualified,
                        thresholds,
                        p.first_ac_at,
                        Some(p.trigger_label.clone()),
                        &mut unlocks,
                    );
                }
            }
            (qualified, unlocks)
        }

        // 11. max_daily_ac
        AchievementMetric::MaxDailyAc => {
            let mut per_day: HashMap<i64, u64> = HashMap::new();
            let mut best = 0u64;
            for p in &history.solved_problems {
                if p.first_ac_at <= 0 {
                    continue;
                }
                let day = (p.first_ac_at + tz_offset).div_euclid(SECS_PER_DAY);
                let cnt = per_day.entry(day).or_insert(0);
                *cnt += 1;
                if *cnt > best {
                    best = *cnt;
                    record_crossed_tiers(
                        best,
                        thresholds,
                        p.first_ac_at,
                        Some(p.trigger_label.clone()),
                        &mut unlocks,
                    );
                }
            }
            (best, unlocks)
        }

        // 12. one_shot_ac
        AchievementMetric::OneShotAc => {
            let min_r = rule.min_rating.unwrap_or(i64::MIN);
            let mut count = 0u64;
            for ev in &history.one_shot_events {
                if rule.min_rating.is_some()
                    && ev
                        .effective_priority
                        .or(ev.rating)
                        .is_none_or(|r| r < min_r)
                {
                    continue;
                }
                count += 1;
                record_crossed_tiers(
                    count,
                    thresholds,
                    ev.submitted_at,
                    Some(ev.trigger_label.clone()),
                    &mut unlocks,
                );
            }
            (count, unlocks)
        }

        // 13. comeback_ac
        AchievementMetric::ComebackAc => {
            let min_failed = rule.min_failed_attempts.unwrap_or(1);
            let min_r = rule.min_rating.unwrap_or(i64::MIN);
            let mut count = 0u64;
            for ev in &history.comeback_events {
                if ev.failed_attempts < min_failed {
                    continue;
                }
                if rule.min_rating.is_some()
                    && ev
                        .effective_priority
                        .or(ev.rating)
                        .is_none_or(|r| r < min_r)
                {
                    continue;
                }
                count += 1;
                record_crossed_tiers(
                    count,
                    thresholds,
                    ev.submitted_at,
                    Some(ev.trigger_label.clone()),
                    &mut unlocks,
                );
            }
            (count, unlocks)
        }

        // 14. post_contest_upsolve
        AchievementMetric::PostContestUpsolve => {
            let max_delay_secs = rule
                .within_days
                .map(|d| (d as i64).saturating_mul(SECS_PER_DAY))
                .unwrap_or(i64::MAX);
            let mut count = 0u64;
            for ev in &history.post_contest_upsolves {
                if ev.delay_secs <= max_delay_secs {
                    count += 1;
                    record_crossed_tiers(
                        count,
                        thresholds,
                        ev.submitted_at,
                        Some(ev.trigger_label.clone()),
                        &mut unlocks,
                    );
                }
            }
            (count, unlocks)
        }

        // 15. local_hour_ac
        AchievementMetric::LocalHourAc => {
            let start = rule.hour_start.unwrap_or(0);
            let end = rule.hour_end.unwrap_or(24);
            let min_r = rule.min_rating.unwrap_or(i64::MIN);
            let mut count = 0u64;
            for ev in &history.ac_events {
                if ev.submitted_at <= 0 {
                    continue;
                }
                if rule.min_rating.is_some()
                    && ev
                        .effective_priority
                        .or(ev.rating)
                        .is_none_or(|r| r < min_r)
                {
                    continue;
                }
                let local_secs = (ev.submitted_at + tz_offset).rem_euclid(SECS_PER_DAY);
                let hour = (local_secs / 3_600) as u8;
                let in_window = if start < end {
                    hour >= start && hour < end
                } else {
                    hour >= start || hour < end
                };
                if in_window {
                    count += 1;
                    record_crossed_tiers(
                        count,
                        thresholds,
                        ev.submitted_at,
                        Some(ev.trigger_label.clone()),
                        &mut unlocks,
                    );
                }
            }
            (count, unlocks)
        }

        // 16. domain_fully_lit (unified lit: proven + inferred + self-assessed)
        AchievementMetric::DomainFullyLit => {
            let mut completed: Vec<(i64, String)> = Vec::new();
            for d in &tree_def.domains {
                if let Some(ref target) = rule.domain_id
                    && d.id != *target
                {
                    continue;
                }
                let domain_nodes: Vec<&SkillNodeDef> =
                    tree_def.nodes.iter().filter(|n| n.domain == d.id).collect();
                if domain_nodes.is_empty() {
                    continue;
                }
                let mut max_ts = i64::MIN;
                let mut all_lit = true;
                for n in domain_nodes {
                    if let Some(&ts) = tree_eval.node_lit_at.get(&n.id) {
                        max_ts = max_ts.max(ts);
                    } else {
                        all_lit = false;
                        break;
                    }
                }
                if all_lit && max_ts != i64::MIN {
                    completed.push((max_ts, d.id.clone()));
                }
            }
            completed.sort_by(|a, b| {
                known_ts_sort_key(a.0)
                    .cmp(&known_ts_sort_key(b.0))
                    .then_with(|| a.1.cmp(&b.1))
            });
            let mut count = 0u64;
            for (ts, dom_id) in completed {
                count += 1;
                record_crossed_tiers(count, thresholds, ts, Some(dom_id), &mut unlocks);
            }
            (count, unlocks)
        }

        // 17. max_contest_rating
        AchievementMetric::MaxContestRating => {
            let mut best = 0u64;
            for rc in rating_history {
                if let Some(ref pf) = rule_platform
                    && !rc.platform.eq_ignore_ascii_case(pf)
                {
                    continue;
                }
                if rc.rating_after <= 0 {
                    continue;
                }
                let r_u64 = rc.rating_after as u64;
                if r_u64 > best {
                    best = r_u64;
                    let label = format!("{}  {}", rc.contest_name, rc.rating_after);
                    record_crossed_tiers(best, thresholds, rc.at, Some(label), &mut unlocks);
                }
            }
            (best, unlocks)
        }

        // 18. max_rating_gain
        AchievementMetric::MaxRatingGain => {
            let mut best = 0u64;
            for rc in rating_history {
                if let Some(ref pf) = rule_platform
                    && !rc.platform.eq_ignore_ascii_case(pf)
                {
                    continue;
                }
                let Some(before) = rc.rating_before else {
                    continue;
                };
                let delta = rc.rating_after - before;
                if delta > 0 && (delta as u64) > best {
                    best = delta as u64;
                    let label = format!("{}  +{delta}", rc.contest_name);
                    record_crossed_tiers(best, thresholds, rc.at, Some(label), &mut unlocks);
                }
            }
            (best, unlocks)
        }

        // 19. longest_rating_gain_streak (per-platform consecutive positive rating delta)
        AchievementMetric::LongestRatingGainStreak => {
            let mut cur_by_platform: HashMap<String, u64> = HashMap::new();
            let mut best = 0u64;
            for rc in rating_history {
                if let Some(ref pf) = rule_platform
                    && !rc.platform.eq_ignore_ascii_case(pf)
                {
                    continue;
                }
                let p_key = rc.platform.trim().to_ascii_lowercase();
                let streak = cur_by_platform.entry(p_key).or_insert(0);
                if rc.rating_before.is_some_and(|b| rc.rating_after > b) {
                    *streak += 1;
                    if *streak > best {
                        best = *streak;
                        record_crossed_tiers(
                            best,
                            thresholds,
                            rc.at,
                            Some(rc.contest_name.clone()),
                            &mut unlocks,
                        );
                    }
                } else {
                    *streak = 0;
                }
            }
            (best, unlocks)
        }

        // 20. in_contest_ac
        AchievementMetric::InContestAc => {
            let min_r = rule.min_rating.unwrap_or(i64::MIN);
            let mut count = 0u64;
            for p in &history.solved_problems {
                if !p.in_contest_ac {
                    continue;
                }
                if rule.min_rating.is_some()
                    && p.effective_priority.or(p.rating).is_none_or(|r| r < min_r)
                {
                    continue;
                }
                if let Some(ref pf) = rule_platform
                    && p.platform != *pf
                {
                    continue;
                }
                count += 1;
                record_crossed_tiers(
                    count,
                    thresholds,
                    p.first_ac_at,
                    Some(p.trigger_label.clone()),
                    &mut unlocks,
                );
            }
            (count, unlocks)
        }

        // 21. all_domains_lit (minimum unified lit node count across all domains)
        AchievementMetric::AllDomainsLit => {
            if tree_def.domains.is_empty() {
                return (0, unlocks);
            }
            let mut per_domain: HashMap<&str, u64> = tree_def
                .domains
                .iter()
                .map(|d| (d.id.as_str(), 0u64))
                .collect();
            let mut events: Vec<(i64, &str)> = Vec::new();
            for n in &tree_def.nodes {
                if let Some(&ts) = tree_eval.node_lit_at.get(&n.id)
                    && per_domain.contains_key(n.domain.as_str())
                {
                    events.push((ts, n.domain.as_str()));
                }
            }
            events.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));

            let mut best = 0u64;
            for (ts, dom) in events {
                if let Some(cnt) = per_domain.get_mut(dom) {
                    *cnt += 1;
                }
                let min_lit = per_domain.values().copied().min().unwrap_or(0);
                if min_lit > best {
                    best = min_lit;
                    record_crossed_tiers(best, thresholds, ts, None, &mut unlocks);
                }
            }
            (best, unlocks)
        }

        // 22. domain_fully_proficient (unified proficiency on every node in a non-empty domain)
        AchievementMetric::DomainFullyProficient => {
            let mut completed: Vec<(i64, String)> = Vec::new();
            for d in &tree_def.domains {
                if let Some(ref target) = rule.domain_id
                    && d.id != *target
                {
                    continue;
                }
                let domain_nodes: Vec<&SkillNodeDef> =
                    tree_def.nodes.iter().filter(|n| n.domain == d.id).collect();
                if domain_nodes.is_empty() {
                    continue;
                }
                let mut max_ts = i64::MIN;
                let mut all_proficient = true;
                for n in domain_nodes {
                    if let Some(&ts) = tree_eval.node_proficient_at.get(&n.id) {
                        max_ts = max_ts.max(ts);
                    } else {
                        all_proficient = false;
                        break;
                    }
                }
                if all_proficient && max_ts != i64::MIN {
                    completed.push((max_ts, d.id.clone()));
                }
            }
            completed.sort_by(|a, b| {
                known_ts_sort_key(a.0)
                    .cmp(&known_ts_sort_key(b.0))
                    .then_with(|| a.1.cmp(&b.1))
            });
            let mut count = 0u64;
            for (ts, dom_id) in completed {
                count += 1;
                record_crossed_tiers(count, thresholds, ts, Some(dom_id), &mut unlocks);
            }
            (count, unlocks)
        }

        // 23. longest_clean_ac_streak (consecutive OJ problems with 0 non-AC attempts before first AC)
        AchievementMetric::LongestCleanAcStreak => {
            let mut cur = 0u64;
            let mut best = 0u64;
            for p in &history.solved_problems {
                if !p.has_oj_submissions || p.first_ac_at <= 0 {
                    continue;
                }
                if p.clean_first_ac {
                    cur += 1;
                    if cur > best {
                        best = cur;
                        record_crossed_tiers(
                            best,
                            thresholds,
                            p.first_ac_at,
                            Some(p.trigger_label.clone()),
                            &mut unlocks,
                        );
                    }
                } else {
                    cur = 0;
                }
            }
            (best, unlocks)
        }

        // 24. max_monthly_active_days (max distinct local YYYY-MM-DD AC dates within a single YYYY-MM)
        AchievementMetric::MaxMonthlyActiveDays => {
            let mut month_days: HashMap<String, HashSet<String>> = HashMap::new();
            let mut best = 0u64;
            for p in &history.solved_problems {
                if p.first_ac_at <= 0 {
                    continue;
                }
                let ymd = unix_secs_to_ymd_str(p.first_ac_at + tz_offset);
                let ym = ymd.get(..7).unwrap_or("1970-01").to_owned();
                let set = month_days.entry(ym.clone()).or_default();
                if set.insert(ymd) {
                    let cnt = set.len() as u64;
                    if cnt > best {
                        best = cnt;
                        record_crossed_tiers(
                            best,
                            thresholds,
                            p.first_ac_at,
                            Some(ym),
                            &mut unlocks,
                        );
                    }
                }
            }
            (best, unlocks)
        }

        // 25. sheet_items_solved (deduplicated AC items across active problem sheets)
        AchievementMetric::SheetItemsSolved => {
            let mut dedup: HashMap<String, (i64, String)> = HashMap::new();
            for sheet in sheets {
                if let Some(ref sid) = rule.sheet_id
                    && sheet.id != *sid
                {
                    continue;
                }
                for sec in &sheet.sections {
                    for item in &sec.items {
                        if let Some(ts) = item.solved_at {
                            let key = sheet_item_canonical_key(item);
                            let label = if !item.title.trim().is_empty() {
                                item.title.clone()
                            } else {
                                item.problem_key
                                    .clone()
                                    .or_else(|| item.problem_id.clone())
                                    .unwrap_or_else(|| key.clone())
                            };
                            dedup
                                .entry(key)
                                .and_modify(|(cur_ts, cur_label)| {
                                    if known_ts_sort_key(ts) < known_ts_sort_key(*cur_ts) {
                                        *cur_ts = ts;
                                        *cur_label = label.clone();
                                    }
                                })
                                .or_insert((ts, label));
                        }
                    }
                }
            }
            let mut events: Vec<(i64, String)> = dedup.into_values().collect();
            events.sort_by(|a, b| {
                known_ts_sort_key(a.0)
                    .cmp(&known_ts_sort_key(b.0))
                    .then_with(|| a.1.cmp(&b.1))
            });
            let mut count = 0u64;
            for (ts, label) in events {
                count += 1;
                record_crossed_tiers(count, thresholds, ts, Some(label), &mut unlocks);
            }
            (count, unlocks)
        }

        // 26. sheet_sections_completed
        AchievementMetric::SheetSectionsCompleted => {
            let mut events: Vec<(i64, String)> = Vec::new();
            for sheet in sheets {
                if let Some(ref sid) = rule.sheet_id
                    && sheet.id != *sid
                {
                    continue;
                }
                for sec in &sheet.sections {
                    if let Some(ts) = section_completed_at(sec, rule.include_optional) {
                        let label = {
                            let zh = sec.name.resolve("zh");
                            if zh.is_empty() {
                                sec.id.clone()
                            } else {
                                zh.to_owned()
                            }
                        };
                        events.push((ts, label));
                    }
                }
            }
            events.sort_by(|a, b| {
                known_ts_sort_key(a.0)
                    .cmp(&known_ts_sort_key(b.0))
                    .then_with(|| a.1.cmp(&b.1))
            });
            let mut count = 0u64;
            for (ts, label) in events {
                count += 1;
                record_crossed_tiers(count, thresholds, ts, Some(label), &mut unlocks);
            }
            (count, unlocks)
        }

        // 27. sheets_completed
        AchievementMetric::SheetsCompleted => {
            let mut events: Vec<(i64, String)> = Vec::new();
            for sheet in sheets {
                if let Some(ref sid) = rule.sheet_id
                    && sheet.id != *sid
                {
                    continue;
                }
                if sheet.sections.is_empty() {
                    continue;
                }
                let mut max_ts = i64::MIN;
                let mut all_done = true;
                for sec in &sheet.sections {
                    if let Some(ts) = section_completed_at(sec, rule.include_optional) {
                        max_ts = max_ts.max(ts);
                    } else {
                        all_done = false;
                        break;
                    }
                }
                if all_done && max_ts != i64::MIN {
                    let label = {
                        let zh = sheet.name.resolve("zh");
                        if zh.is_empty() {
                            sheet.id.clone()
                        } else {
                            zh.to_owned()
                        }
                    };
                    events.push((max_ts, label));
                }
            }
            events.sort_by(|a, b| {
                known_ts_sort_key(a.0)
                    .cmp(&known_ts_sort_key(b.0))
                    .then_with(|| a.1.cmp(&b.1))
            });
            let mut count = 0u64;
            for (ts, label) in events {
                count += 1;
                record_crossed_tiers(count, thresholds, ts, Some(label), &mut unlocks);
            }
            (count, unlocks)
        }
    }
}

// ---- Utility Helpers -------------------------------------------------------------------

/// Normalizes OJ compiler/runtime names into canonical language families (for `distinct_languages`).
pub fn normalize_programming_language(raw: &str) -> String {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return String::new();
    }
    if lower.contains("c++") || lower.contains("g++") || lower.contains("clang++") || lower == "cpp"
    {
        "c++".to_owned()
    } else if lower.contains("python") || lower.contains("pypy") {
        "python".to_owned()
    } else if lower.contains("rust") {
        "rust".to_owned()
    } else if lower.contains("kotlin") {
        "kotlin".to_owned()
    } else if lower.contains("javascript") || lower.contains("node") {
        "javascript".to_owned()
    } else if lower.contains("typescript") {
        "typescript".to_owned()
    } else if lower.contains("java") {
        "java".to_owned()
    } else if lower.contains("c#") || lower.contains("csharp") || lower.contains("mono") {
        "csharp".to_owned()
    } else if lower.starts_with("go") || lower.contains("golang") {
        "go".to_owned()
    } else if lower.contains("pascal") || lower.contains("delphi") || lower.contains("fpc") {
        "pascal".to_owned()
    } else if lower.contains("haskell") || lower.contains("ghc") {
        "haskell".to_owned()
    } else if lower.contains("ocaml") {
        "ocaml".to_owned()
    } else if lower.contains("ruby") {
        "ruby".to_owned()
    } else if lower.contains("gnu c") || lower.contains("gcc") || lower == "c" {
        "c".to_owned()
    } else {
        lower
    }
}

fn format_trigger_label(
    platform: &str,
    problem_key: &str,
    title: Option<&str>,
    rating: Option<i64>,
) -> String {
    let base = if platform == "local" || platform.is_empty() {
        let human = title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                problem_key
                    .strip_prefix("id:")
                    .or_else(|| problem_key.strip_prefix("title:"))
                    .or_else(|| problem_key.strip_prefix("url:"))
                    .unwrap_or(problem_key)
                    .trim()
            });
        human.to_owned()
    } else {
        crate::analytics::platform_problem_key(platform, problem_key)
    };
    match rating {
        Some(r) => format!("{base}  {r}"),
        None => base,
    }
}

fn is_ac_verdict(verdict: &str) -> bool {
    matches!(
        verdict.trim().to_ascii_uppercase().as_str(),
        "AC" | "OK" | "ACCEPTED"
    )
}

type WorkspaceProblemMaps = (
    HashMap<String, ProblemMeta>,
    HashMap<(String, String), String>,
);

fn load_workspace_problem_maps(workspace: &Workspace) -> Result<WorkspaceProblemMaps> {
    let ids = workspace.list_problems()?;
    let mut problems_by_id = HashMap::with_capacity(ids.len());
    let mut source_map = HashMap::new();
    for id in ids {
        let Ok(meta) = workspace.load_problem_meta(&id) else {
            continue;
        };
        for src in &meta.sources {
            let p = src.platform.trim().to_ascii_lowercase();
            let k = src.id.trim().to_ascii_lowercase();
            if !p.is_empty() && !k.is_empty() {
                source_map.entry((p, k)).or_insert_with(|| id.clone());
            }
        }
        problems_by_id.insert(id, meta);
    }
    Ok((problems_by_id, source_map))
}

fn scan_verified_snippets(workspace: &Workspace) -> Vec<VerifiedSnippetRecord> {
    let Ok(summaries) = workspace.list_snippet_summaries() else {
        return Vec::new();
    };
    let verify_dir = workspace.root().join(".xcpc").join("snippet-verify");
    let mut out = Vec::new();
    for s in summaries {
        let report_path = verify_dir.join(format!("{}.json", s.slug));
        let Ok(bytes) = fs::read(report_path) else {
            continue;
        };
        let Ok(report) = serde_json::from_slice::<SnippetVerifyReport>(&bytes) else {
            continue;
        };
        if report.status == SnippetVerifyStatus::Passed {
            out.push(VerifiedSnippetRecord {
                slug: s.slug,
                title: s.title,
                tags: s.tags,
                verified_at: report.verified_at_epoch_secs as i64,
            });
        }
    }
    out
}

fn current_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Sort key that orders known timestamps (`> 0`) chronologically first, and places unknown
/// timestamps (`<= 0`, e.g. OJ solved-list backfill without submission time) last.
fn known_ts_sort_key(ts: i64) -> (u8, i64) {
    if ts > 0 { (0, ts) } else { (1, 0) }
}

/// Returns the earlier of two timestamps, preferring a known timestamp (`> 0`) over unknown (`<= 0`).
fn min_known_ts(a: i64, b: i64) -> i64 {
    match (a > 0, b > 0) {
        (true, true) => a.min(b),
        (true, false) => a,
        (false, true) => b,
        (false, false) => 0,
    }
}

fn unix_secs_to_ymd_opt(secs: i64) -> Option<String> {
    if secs <= 0 {
        return None;
    }
    let rfc = crate::unix_secs_to_rfc3339_utc(secs);
    rfc.get(..10).map(str::to_owned)
}

fn unix_secs_to_ymd_str(secs: i64) -> String {
    unix_secs_to_ymd_opt(secs).unwrap_or_default()
}

fn parse_rfc3339_to_unix_secs(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() < 10 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let year: i32 = s.get(0..4)?.parse().ok()?;
    let month: u32 = s.get(5..7)?.parse().ok()?;
    let day: u32 = s.get(8..10)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let (hour, min, sec) = if s.len() >= 19 && (bytes[10] == b'T' || bytes[10] == b' ') {
        let h: i64 = s.get(11..13)?.parse().ok()?;
        let m: i64 = s.get(14..16)?.parse().ok()?;
        let sc: i64 = s.get(17..19)?.parse().ok()?;
        (h, m, sc)
    } else {
        (0, 0, 0)
    };
    let days = ymd_to_days(year, month, day);
    Some(days * SECS_PER_DAY + hour * 3_600 + min * 60 + sec)
}

fn ymd_to_days(year: i32, month: u32, day: u32) -> i64 {
    let y = i64::from(year) - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = u64::from(month);
    let d = u64::from(day);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

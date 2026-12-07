//! Workspace-owned practice queue, enriched from local training and OJ data.

use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use xcpc_domain::{ProblemSource, TrainingStatus, derive_training_status, is_valid_http_url};
use xcpc_plugin::PluginManager;
use xcpc_storage::{Error as StorageError, Workspace};

use crate::scheduler::resolve_problem_url_offline;
use crate::{
    ConfigFileIssue, DifficultyResolver, Result, SyncConfig, SyncDb, SyncError, now_rfc3339_utc,
};

const TODO_PATH: &str = "training/todo.toml";
static TODO_WRITE: Mutex<()> = Mutex::new(());

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum TodoChange {
    Add {
        problem_id: Option<String>,
        title: Option<String>,
        url: Option<String>,
    },
    Remove {
        id: String,
    },
}

#[derive(Default, Deserialize, Serialize)]
struct TodoFile {
    #[serde(default)]
    problems: Vec<TodoEntry>,
}

#[derive(Deserialize, Serialize)]
struct TodoEntry {
    id: String,
    added_at: String,
    problem_id: Option<String>,
    source: Option<ProblemSource>,
    title: Option<String>,
    url: Option<String>,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum TodoStatus {
    Ac,
    Failed,
    Attempted,
    Pending,
}

#[derive(Serialize)]
pub struct TodoItem {
    id: String,
    title: String,
    added_at: String,
    library_problem_id: Option<String>,
    platform: Option<String>,
    problem_key: Option<String>,
    url: Option<String>,
    rating: Option<i64>,
    difficulty_label: Option<String>,
    difficulty_label_en: Option<String>,
    difficulty_color: Option<String>,
    tags: Vec<String>,
    status: TodoStatus,
}

fn read_todo(ws: &Workspace) -> Result<(TodoFile, String)> {
    match ws.read_text_with_hash(TODO_PATH) {
        Ok((raw, hash)) => {
            let file = toml::from_str(&raw).map_err(|err| {
                SyncError::ConfigFile(ConfigFileIssue::from_toml(TODO_PATH, &raw, &err))
            })?;
            Ok((file, hash))
        }
        Err(StorageError::NotFound(_)) => Ok((TodoFile::default(), String::new())),
        Err(err) => Err(err.into()),
    }
}

fn clean(value: Option<String>) -> Option<String> {
    value.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

fn url_identity(url: &str) -> &str {
    url.split('#').next().unwrap_or(url)
}

fn source_from_url(url: &str, dir: &Path) -> Option<ProblemSource> {
    // Keep the built-in OJ identities available even when their plugins are disabled.
    if let Some((platform, id)) = standard_oj_identity(url) {
        return Some(ProblemSource {
            platform: platform.into(),
            id,
            url: Some(url.to_owned()),
            difficulty: None,
        });
    }
    resolve_problem_url_offline(&PluginManager::new(dir), dir, url)
        .ok()
        .flatten()
        .map(|result| ProblemSource {
            platform: result.platform,
            id: result.problem_key,
            url: Some(result.url),
            difficulty: None,
        })
}

fn standard_oj_identity(url: &str) -> Option<(&'static str, String)> {
    let (_, location) = url.split_once("://")?;
    let (host, path) = location.split(['?', '#']).next()?.split_once('/')?;
    let host = host.to_ascii_lowercase();
    let segments = path.trim_end_matches('/').split('/').collect::<Vec<_>>();
    let is_key =
        |key: &str| !key.is_empty() && key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');

    match (host.as_str(), segments.as_slice()) {
        ("luogu.com.cn" | "www.luogu.com.cn", ["problem", key]) if is_key(key) => {
            Some(("luogu", (*key).to_owned()))
        }
        ("atcoder.jp", ["contests", _, "tasks", key]) if is_key(key) => {
            Some(("atcoder", (*key).to_owned()))
        }
        (
            "codeforces.com" | "www.codeforces.com" | "m.codeforces.com",
            ["problemset", "problem", contest, index]
            | ["contest" | "gym", contest, "problem", index],
        ) if !contest.is_empty()
            && contest.bytes().all(|c| c.is_ascii_digit())
            && index
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_alphabetic)
            && index.bytes().all(|c| c.is_ascii_alphanumeric()) =>
        {
            Some((
                "codeforces",
                format!("{contest}{}", index.to_ascii_uppercase()),
            ))
        }
        _ => None,
    }
}

fn same_target(a: &TodoEntry, b: &TodoEntry) -> bool {
    a.id == b.id
        || a.problem_id
            .as_ref()
            .is_some_and(|id| b.problem_id.as_ref() == Some(id))
        || a.source
            .as_ref()
            .zip(b.source.as_ref())
            .is_some_and(|(left, right)| left.matches(&right.platform, &right.id))
        || a.url
            .as_deref()
            .zip(b.url.as_deref())
            .is_some_and(|(left, right)| url_identity(left) == url_identity(right))
}

/// Adds or removes a queue entry and leaves the library and training history alone.
pub fn update_todo(ws: &Workspace, dir: &Path, change: TodoChange) -> Result<()> {
    ws.check_writable(TODO_PATH)?;
    let _guard = TODO_WRITE.lock().expect("practice queue lock");
    let (mut file, hash) = read_todo(ws)?;
    match change {
        TodoChange::Add {
            problem_id,
            title,
            url,
        } => {
            let mut problem_id = clean(problem_id);
            let title = clean(title);
            let url = clean(url);
            let source = if let Some(url) = url.as_deref() {
                if !is_valid_http_url(url)
                    || url
                        .split_once("://")
                        .is_none_or(|(_, value)| value.is_empty())
                    || url.chars().any(char::is_whitespace)
                {
                    return Err(SyncError::InvalidInput(
                        "expected an HTTP(S) problem URL".into(),
                    ));
                }
                source_from_url(url, dir)
            } else {
                None
            };

            let local = match problem_id.as_deref() {
                Some(id) => Some(ws.load_problem_meta(id)?),
                None => {
                    if let Some(source) = &source {
                        problem_id = ws.find_problem_by_source(&source.platform, &source.id)?;
                    }
                    problem_id
                        .as_deref()
                        .map(|id| ws.load_problem_meta(id))
                        .transpose()?
                }
            };
            let source = source.or_else(|| {
                local
                    .as_ref()
                    .and_then(|meta| meta.sources.first().cloned())
            });
            let id = if let Some(source) = &source {
                format!(
                    "oj:{}:{}",
                    source.platform.to_ascii_lowercase(),
                    source.id.to_ascii_lowercase()
                )
            } else if let Some(id) = &problem_id {
                format!("local:{id}")
            } else if let Some(url) = &url {
                format!("url:{}", url_identity(url))
            } else if let Some(title) = &title {
                format!("title:{}", title.to_lowercase())
            } else {
                return Err(SyncError::InvalidInput(
                    "expected a problem title, URL, or library problem".into(),
                ));
            };
            let entry = TodoEntry {
                id,
                added_at: now_rfc3339_utc(),
                problem_id,
                source,
                title,
                url,
            };
            if file.problems.iter().any(|item| same_target(item, &entry)) {
                return Ok(());
            }
            file.problems.insert(0, entry);
        }
        TodoChange::Remove { id } => {
            let before = file.problems.len();
            file.problems.retain(|item| item.id != id);
            if file.problems.len() == before {
                return Ok(());
            }
        }
    }
    let raw =
        toml::to_string_pretty(&file).map_err(|err| SyncError::InvalidInput(err.to_string()))?;
    ws.write_checked(TODO_PATH, raw.as_bytes(), Some(&hash))?;
    Ok(())
}

/// Returns the queue with live status from cached submissions and workspace training logs.
pub fn list_todo(ws: &Workspace, dir: &Path) -> Result<Vec<TodoItem>> {
    let (file, _) = read_todo(ws)?;
    if file.problems.is_empty() {
        return Ok(Vec::new());
    }

    let db = SyncDb::open(dir)?;
    let config = SyncConfig::load(dir).unwrap_or_default();
    let resolver = DifficultyResolver::from_data_dir(dir, &config, &db).ok();
    let logs = ws.read_training_logs()?;
    let problems: Vec<_> = file
        .problems
        .into_iter()
        .map(|entry| {
            let local = entry
                .problem_id
                .as_ref()
                .and_then(|id| ws.load_problem_meta(id).ok().map(|meta| (id.clone(), meta)));
            let mut sources = local
                .as_ref()
                .map_or_else(Vec::new, |(_, meta)| meta.sources.clone());
            if let Some(source) = &entry.source
                && !sources
                    .iter()
                    .any(|existing| existing.matches(&source.platform, &source.id))
            {
                sources.insert(0, source.clone());
            }
            (entry, local, sources)
        })
        .collect();
    let sync = db.get_problems_sync_statuses(
        &problems
            .iter()
            .map(|(entry, _, sources)| (entry.id.as_str(), sources.as_slice()))
            .collect::<Vec<_>>(),
    )?;

    problems
        .into_iter()
        .map(|(entry, local, sources)| {
            let source = entry.source.as_ref().or_else(|| sources.first());
            let cached = source
                .map(|src| db.lookup_problem_meta(&src.platform, &src.id))
                .transpose()?
                .flatten();
            let synced = sync.get(&entry.id).copied().unwrap_or_default();
            let local_id = entry.problem_id.as_deref().unwrap_or("");
            let url = entry
                .url
                .clone()
                .or_else(|| source.and_then(|src| src.url.clone()))
                .or_else(|| cached.as_ref().and_then(|meta| meta.url.clone()));
            let manual = logs
                .iter()
                .rev()
                .find(|log| {
                    if log.matches_problem(local_id, &sources) {
                        return true;
                    }
                    if let Some(url) = url.as_deref() {
                        let log_url = log
                            .url
                            .as_deref()
                            .or_else(|| log.source.as_ref().and_then(|src| src.url.as_deref()));
                        return log_url
                            .is_some_and(|other| url_identity(other) == url_identity(url));
                    }
                    local_id.is_empty()
                        && sources.is_empty()
                        && log.problem_id.is_none()
                        && log.source.is_none()
                        && log.url.is_none()
                        && entry
                            .title
                            .as_deref()
                            .zip(log.title.as_deref())
                            .is_some_and(|(title, other)| {
                                title.to_lowercase() == other.trim().to_lowercase()
                            })
                })
                .and_then(|log| log.status.to_training_status());
            let status = match derive_training_status(synced, manual) {
                TrainingStatus::Ac | TrainingStatus::Upsolved => TodoStatus::Ac,
                TrainingStatus::Attempted
                    if synced.attempted && db.has_failed_submission(&sources)? =>
                {
                    TodoStatus::Failed
                }
                TrainingStatus::Attempted => TodoStatus::Attempted,
                _ => TodoStatus::Pending,
            };

            let meta = local.as_ref().map(|(_, meta)| meta);
            let platform = source.map(|src| src.platform.clone());
            let problem_key = source.map(|src| src.id.clone());
            let rating = cached
                .as_ref()
                .and_then(|meta| meta.raw_rating)
                .or_else(|| source.and_then(|src| src.difficulty.as_ref()?.parse().ok()))
                .or_else(|| meta.and_then(|meta| meta.rating.map(i64::from)));
            let difficulty = resolver
                .as_ref()
                .zip(platform.as_deref())
                .and_then(|(resolver, platform)| resolver.resolve_display(platform, rating));
            let title = entry
                .title
                .or_else(|| meta.map(|meta| meta.title.clone()))
                .or_else(|| cached.as_ref().and_then(|meta| meta.title.clone()))
                .or_else(|| problem_key.clone())
                .or_else(|| url.clone())
                .unwrap_or_else(|| local_id.to_owned());
            let tags = meta
                .filter(|meta| !meta.tags.is_empty())
                .map(|meta| meta.tags.clone())
                .or_else(|| cached.map(|meta| meta.tags))
                .unwrap_or_default();

            Ok(TodoItem {
                id: entry.id,
                title,
                added_at: entry.added_at,
                library_problem_id: local.map(|(id, _)| id),
                platform,
                problem_key,
                url,
                rating,
                difficulty_label: difficulty.as_ref().map(|display| display.label.clone()),
                difficulty_label_en: difficulty
                    .as_ref()
                    .and_then(|display| display.label_en.clone()),
                difficulty_color: difficulty.map(|display| display.color),
                tags,
                status,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use xcpc_domain::{TrainingLogEntry, TrainingLogStatus};
    use xcpc_plugin::OjSubmission;
    use xcpc_storage::{Workspace, init_workspace};

    fn row(status: &str, id: &str) -> OjSubmission {
        OjSubmission {
            submission_id: id.into(),
            handle: "test".into(),
            contest_id: None,
            problem_index: None,
            problem_key: "1999A".into(),
            problem_title: "Example".into(),
            problem_url: Some("https://codeforces.com/contest/1999/problem/A".into()),
            raw_rating: Some(1200.0),
            normalized_rating: None,
            tags: vec![],
            verdict: status.into(),
            language: None,
            submitted_at: 1,
        }
    }

    #[test]
    fn queue_derives_status_and_removal_preserves_history() {
        let tmp = TempDir::new().unwrap();
        let workspace_dir = tmp.path().join("workspace");
        std::fs::create_dir(&workspace_dir).unwrap();
        init_workspace(&workspace_dir).unwrap();
        let ws = Workspace::open(&workspace_dir, false).unwrap();
        let data = tmp.path().join("data");
        let mut db = SyncDb::open(&data).unwrap();
        let url = "https://codeforces.com/problemset/problem/1999/A";

        for url in [url, "https://codeforces.com/contest/1999/problem/A"] {
            update_todo(
                &ws,
                &data,
                TodoChange::Add {
                    problem_id: None,
                    title: None,
                    url: Some(url.into()),
                },
            )
            .unwrap();
        }
        let list = list_todo(&ws, &data).unwrap();
        assert_eq!(list.len(), 1);
        assert!(matches!(list[0].status, TodoStatus::Pending));

        let source = ProblemSource {
            platform: "codeforces".into(),
            id: "1999A".into(),
            url: Some(url.into()),
            difficulty: None,
        };
        ws.append_training_log(&TrainingLogEntry::for_problem(
            "2026-01-01T00:00:00Z",
            None,
            Some(source),
            TrainingLogStatus::Attempted,
        ))
        .unwrap();
        assert!(matches!(
            list_todo(&ws, &data).unwrap()[0].status,
            TodoStatus::Attempted
        ));

        db.upsert_submissions("codeforces", &[row("WA", "1")], "2026-01-01T00:00:00Z")
            .unwrap();
        assert!(matches!(
            list_todo(&ws, &data).unwrap()[0].status,
            TodoStatus::Failed
        ));
        db.upsert_submissions("codeforces", &[row("AC", "2")], "2026-01-01T00:00:00Z")
            .unwrap();
        let list = list_todo(&ws, &data).unwrap();
        assert!(matches!(list[0].status, TodoStatus::Ac));
        update_todo(
            &ws,
            &data,
            TodoChange::Remove {
                id: list[0].id.clone(),
            },
        )
        .unwrap();
        assert!(list_todo(&ws, &data).unwrap().is_empty());
        assert_eq!(ws.read_training_logs().unwrap().len(), 1);
        assert_eq!(db.list_submissions(None).unwrap().len(), 2);
    }

    #[test]
    fn queue_is_workspace_scoped_and_read_only() {
        let tmp = TempDir::new().unwrap();
        init_workspace(tmp.path()).unwrap();
        let ws = Workspace::open(tmp.path(), false).unwrap();
        let data = TempDir::new().unwrap();
        update_todo(
            &ws,
            data.path(),
            TodoChange::Add {
                problem_id: None,
                title: Some("Practice".into()),
                url: None,
            },
        )
        .unwrap();
        let readonly = Workspace::open(tmp.path(), true).unwrap();
        assert_eq!(list_todo(&readonly, data.path()).unwrap().len(), 1);
        assert!(
            update_todo(
                &readonly,
                data.path(),
                TodoChange::Remove {
                    id: "title:practice".into(),
                }
            )
            .is_err()
        );
    }
}

//! Active Claude Code agents: counts sessions that are working or waiting.
//!
//! Claude Code keeps one `~/.claude/sessions/<pid>.json` per live session with
//! `pid`, `sessionId`, `cwd`, `startedAt` (ms), `pidDomain` and `status`
//! (`busy` | `idle` | `waiting`). A session counts as "running" when
//! `status == "busy"` AND its process is still alive; as "waiting" when
//! `status == "waiting"` AND its process is still alive (counted apart, never
//! added to running). Subagents are not counted.
//!
//! Privacy: only `*.json` files directly in the directory are read (never
//! `.key` files, never recursive), only the fields in [`RawSession`] are
//! deserialized (no `name`, no `messagingSocketPath`), and `cwd` values are
//! never logged or sent to the frontend — only derived project names.
//! No network, no SQLite: this module has its own local poll.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};

use crate::ingest::{self, WorktreeIndex};

/// Poll interval for the local session scan.
pub const AGENTS_POLL_SECS: u64 = 10;
/// Event emitted (only on change) with the new [`AgentsSnapshot`].
pub const AGENTS_UPDATED_EVENT: &str = "agents-updated";
/// Project-name cache lifetime.
const NAME_CACHE_TTL: Duration = Duration::from_secs(60);

/// Subset of `~/.claude/sessions/<pid>.json` that we deserialize.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawSession {
    pub pid: i32,
    #[serde(default)]
    pub cwd: Option<String>,
    pub started_at: i64,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub pid_domain: Option<String>,
}

/// Live session state we care about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentStatus {
    Running,
    Waiting,
}

impl AgentStatus {
    /// `busy` -> Running, `waiting` -> Waiting, anything else -> `None`.
    pub fn parse(s: Option<&str>) -> Option<AgentStatus> {
        match s {
            Some("busy") => Some(AgentStatus::Running),
            Some("waiting") => Some(AgentStatus::Waiting),
            _ => None,
        }
    }
}

/// A live session that is running or waiting. Never serialized: `cwd` must not
/// cross the IPC.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveSession {
    pub cwd: Option<String>,
    pub status: AgentStatus,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectAgents {
    pub project: String,
    pub running: u32,
    pub waiting: u32,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AgentsSnapshot {
    /// False when the sessions directory does not exist.
    pub available: bool,
    pub running: u32,
    pub waiting: u32,
    pub projects: Vec<ProjectAgents>,
}

/// cwd -> project name cache, rebuilt only for unseen cwds or after 60 s.
#[derive(Default)]
pub struct NameCache {
    names: HashMap<String, String>,
    loaded_at: Option<Instant>,
}

impl NameCache {
    /// Resolve project names for `cwds` (aligned by index). `load_index` is
    /// only called when the cache must be (re)built.
    fn resolve(
        &mut self,
        cwds: &[Option<String>],
        now: Instant,
        load_index: impl FnOnce() -> WorktreeIndex,
    ) -> Vec<String> {
        let expired = self
            .loaded_at
            .map(|t| now.saturating_duration_since(t) >= NAME_CACHE_TTL)
            .unwrap_or(true);
        let unseen = cwds
            .iter()
            .flatten()
            .any(|c| !c.is_empty() && !self.names.contains_key(c));
        if expired {
            self.names.clear();
        }
        if expired || unseen {
            let idx = load_index();
            for cwd in cwds.iter().flatten() {
                if !cwd.is_empty() && !self.names.contains_key(cwd) {
                    let name = ingest::derive_project_name(Some(cwd), &idx);
                    self.names.insert(cwd.clone(), name);
                }
            }
            if expired {
                self.loaded_at = Some(now);
            }
        }
        cwds.iter()
            .map(|c| match c {
                Some(c) if !c.is_empty() => self
                    .names
                    .get(c)
                    .cloned()
                    .unwrap_or_else(|| "unknown".to_owned()),
                _ => "unknown".to_owned(),
            })
            .collect()
    }
}

/// Managed state for the agents feature.
#[derive(Default)]
pub struct AgentsState {
    pub last: Mutex<Option<AgentsSnapshot>>,
    pub names: Mutex<NameCache>,
}

/// `~/.claude/sessions`.
pub fn sessions_dir() -> Option<PathBuf> {
    ingest::home_dir().map(|h| h.join(".claude").join("sessions"))
}

/// Scan `dir` and return every live `busy` or `waiting` session (one entry per
/// session; `cwd` is `None` when the file has no cwd). Returns `None` if the
/// directory does not exist or cannot be listed.
pub fn read_active_sessions(
    dir: &Path,
    is_alive: &dyn Fn(i32, i64) -> bool,
) -> Option<Vec<ActiveSession>> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(std::ffi::OsStr::to_str) != Some("json") {
            continue;
        }
        if !path.is_file() {
            continue;
        }
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                tracing::debug!(error = %e, "cannot read agent session file");
                continue;
            }
        };
        let session: RawSession = match serde_json::from_slice(&bytes) {
            Ok(s) => s,
            Err(_) => {
                tracing::debug!("skipping malformed agent session file");
                continue;
            }
        };
        if matches!(session.pid_domain.as_deref(), Some(d) if d != "darwin") {
            continue;
        }
        let Some(status) = AgentStatus::parse(session.status.as_deref()) else {
            continue;
        };
        if !is_alive(session.pid, session.started_at) {
            continue;
        }
        out.push(ActiveSession {
            cwd: session.cwd,
            status,
        });
    }
    Some(out)
}

/// Whether `pid` is a live process that started around `started_at_ms`
/// (guards against PID reuse). macOS: `proc_pidinfo(PROC_PIDTBSDINFO)`.
#[cfg(target_os = "macos")]
pub fn is_alive(pid: i32, started_at_ms: i64) -> bool {
    if pid <= 0 {
        return false;
    }
    // SAFETY: `info` is a zeroed plain-old-data struct of the exact size we
    // pass; proc_pidinfo only writes into it.
    let (ret, start_sec) = unsafe {
        let mut info: libc::proc_bsdinfo = std::mem::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
        let ret = libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            &mut info as *mut _ as *mut libc::c_void,
            size,
        );
        (ret, info.pbi_start_tvsec)
    };
    if ret <= 0 {
        return false;
    }
    let started_sec = started_at_ms / 1000;
    start_sec as i64 <= started_sec + 2
}

#[cfg(not(target_os = "macos"))]
pub fn is_alive(pid: i32, _started_at_ms: i64) -> bool {
    pid > 0 && Path::new("/proc").join(pid.to_string()).exists()
}

/// Group sessions by project name; sorted by running desc, then waiting desc,
/// then name.
fn aggregate(sessions: &[ActiveSession], names: &[String]) -> Vec<ProjectAgents> {
    let mut counts: HashMap<&str, (u32, u32)> = HashMap::new();
    for (session, name) in sessions.iter().zip(names) {
        let entry = counts.entry(name.as_str()).or_insert((0, 0));
        match session.status {
            AgentStatus::Running => entry.0 += 1,
            AgentStatus::Waiting => entry.1 += 1,
        }
    }
    let mut projects: Vec<ProjectAgents> = counts
        .into_iter()
        .map(|(project, (running, waiting))| ProjectAgents {
            project: project.to_owned(),
            running,
            waiting,
        })
        .collect();
    projects.sort_by(|a, b| {
        b.running
            .cmp(&a.running)
            .then_with(|| b.waiting.cmp(&a.waiting))
            .then_with(|| a.project.cmp(&b.project))
    });
    projects
}

/// Build a snapshot from the scan result and a name resolver.
fn build_snapshot(
    scan: Option<Vec<ActiveSession>>,
    resolve_names: impl FnOnce(&[Option<String>]) -> Vec<String>,
) -> AgentsSnapshot {
    let Some(sessions) = scan else {
        return AgentsSnapshot::default();
    };
    let cwds: Vec<Option<String>> = sessions.iter().map(|s| s.cwd.clone()).collect();
    let names = resolve_names(&cwds);
    let projects = aggregate(&sessions, &names);
    AgentsSnapshot {
        available: true,
        running: projects.iter().map(|p| p.running).sum(),
        waiting: projects.iter().map(|p| p.waiting).sum(),
        projects,
    }
}

fn scan_snapshot(app: &AppHandle) -> AgentsSnapshot {
    let scan = sessions_dir().and_then(|d| read_active_sessions(&d, &is_alive));
    let state = app.state::<AgentsState>();
    build_snapshot(scan, |cwds| match state.names.lock() {
        Ok(mut cache) => cache.resolve(cwds, Instant::now(), WorktreeIndex::load_default),
        Err(_) => vec!["unknown".to_owned(); cwds.len()],
    })
}

/// Store `snapshot` if it differs from the last one; returns whether it changed.
fn store_if_changed(last: &mut Option<AgentsSnapshot>, snapshot: &AgentsSnapshot) -> bool {
    if last.as_ref() == Some(snapshot) {
        return false;
    }
    *last = Some(snapshot.clone());
    true
}

/// Scan, store, and — only if the snapshot changed — emit the event and
/// redraw the tray badge. All locks are released before emitting.
pub fn refresh(app: &AppHandle) -> AgentsSnapshot {
    let snapshot = scan_snapshot(app);
    let changed = {
        let state = app.state::<AgentsState>();
        let result = match state.last.lock() {
            Ok(mut last) => store_if_changed(&mut last, &snapshot),
            Err(_) => false,
        };
        result
    };
    if changed {
        if let Err(e) = app.emit(AGENTS_UPDATED_EVENT, &snapshot) {
            tracing::warn!("failed to emit {AGENTS_UPDATED_EVENT}: {e}");
        }
        crate::menubar::apply_badge(app);
    }
    snapshot
}

/// `(running, waiting)` of the last snapshot, `(0, 0)` when unknown.
pub fn last_counts(app: &AppHandle) -> (u32, u32) {
    let state = app.state::<AgentsState>();
    let counts = state
        .last
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| (s.running, s.waiting)));
    counts.unwrap_or((0, 0))
}

/// Fresh scan on demand (popover open / dashboard mount).
#[tauri::command]
pub async fn query_running_agents(app: AppHandle) -> Result<AgentsSnapshot, String> {
    tauri::async_runtime::spawn_blocking(move || refresh(&app))
        .await
        .map_err(|e| e.to_string())
}

/// Poll the sessions directory every [`AGENTS_POLL_SECS`] seconds.
pub fn spawn_agents_polling_task(app_handle: AppHandle) {
    tauri::async_runtime::spawn(async move {
        run_refresh(&app_handle).await;

        let mut interval = tokio::time::interval(Duration::from_secs(AGENTS_POLL_SECS));
        interval.tick().await; // consume the first immediate tick
        loop {
            interval.tick().await;
            run_refresh(&app_handle).await;
        }
    });
}

async fn run_refresh(app_handle: &AppHandle) {
    let app = app_handle.clone();
    if let Err(e) = tauri::async_runtime::spawn_blocking(move || {
        refresh(&app);
    })
    .await
    {
        tracing::warn!("agents refresh task failed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingest::{ConductorIndex, PaseoIndex};

    fn write(dir: &Path, name: &str, body: &str) {
        std::fs::write(dir.join(name), body).unwrap();
    }

    fn session(pid: i32, cwd: &str, status: &str) -> String {
        format!(
            r#"{{"pid":{pid},"sessionId":"s-{pid}","cwd":"{cwd}","startedAt":1700000000000,"pidDomain":"darwin","status":"{status}","name":"secret","messagingSocketPath":"/tmp/x.sock"}}"#
        )
    }

    fn all_alive(_: i32, _: i64) -> bool {
        true
    }

    fn running(cwd: &str) -> ActiveSession {
        ActiveSession {
            cwd: Some(cwd.to_owned()),
            status: AgentStatus::Running,
        }
    }

    fn waiting(cwd: &str) -> ActiveSession {
        ActiveSession {
            cwd: Some(cwd.to_owned()),
            status: AgentStatus::Waiting,
        }
    }

    fn sorted(mut v: Vec<ActiveSession>) -> Vec<ActiveSession> {
        v.sort_by(|a, b| a.cwd.cmp(&b.cwd));
        v
    }

    #[test]
    fn classifies_busy_and_waiting_only() {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), "1.json", &session(1, "/w/a", "busy"));
        write(d.path(), "2.json", &session(2, "/w/b", "idle"));
        write(
            d.path(),
            "3.json",
            r#"{"pid":3,"cwd":"/w/c","startedAt":1}"#, // missing status
        );
        write(d.path(), "4.json", &session(4, "/w/d", "weird"));
        write(d.path(), "5.json", &session(5, "/w/e", "waiting"));
        let got = sorted(read_active_sessions(d.path(), &all_alive).unwrap());
        assert_eq!(got, vec![running("/w/a"), waiting("/w/e")]);
    }

    #[test]
    fn ignores_dead_pids() {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), "1.json", &session(1, "/w/a", "busy"));
        write(d.path(), "2.json", &session(2, "/w/b", "busy"));
        write(d.path(), "3.json", &session(3, "/w/c", "waiting"));
        let got = read_active_sessions(d.path(), &|pid, _| pid == 2).unwrap();
        assert_eq!(got, vec![running("/w/b")]);
    }

    #[test]
    fn skips_malformed_key_and_foreign_domain() {
        let d = tempfile::tempdir().unwrap();
        write(d.path(), "1.json", "{not json");
        write(d.path(), "2.json", r#"{"pid":"x"}"#);
        write(d.path(), "9.abc.key", &session(9, "/w/k", "busy"));
        write(
            d.path(),
            "5.json",
            r#"{"pid":5,"cwd":"/w/f","startedAt":1,"pidDomain":"linux","status":"busy"}"#,
        );
        write(d.path(), "6.json", &session(6, "/w/ok", "busy"));
        std::fs::create_dir(d.path().join("sub.json")).unwrap();
        let got = read_active_sessions(d.path(), &all_alive).unwrap();
        assert_eq!(got, vec![running("/w/ok")]);
    }

    #[test]
    fn missing_dir_is_unavailable_and_empty_is_zero() {
        let d = tempfile::tempdir().unwrap();
        let missing = d.path().join("nope");
        assert!(read_active_sessions(&missing, &all_alive).is_none());
        let snap = build_snapshot(None, |_| vec![]);
        assert!(!snap.available);
        assert_eq!(snap.running, 0);
        assert_eq!(snap.waiting, 0);

        let scan = read_active_sessions(d.path(), &all_alive);
        let snap = build_snapshot(scan, |c| vec!["x".to_owned(); c.len()]);
        assert!(snap.available);
        assert_eq!(snap.running, 0);
        assert_eq!(snap.waiting, 0);
        assert!(snap.projects.is_empty());
    }

    #[test]
    fn worktrees_of_one_repo_merge() {
        let json = r#"[
          {"worktreeRoot":"/Users/x/.paseo/worktrees/aaa/one","cwd":"/Users/x/.paseo/worktrees/aaa/one","mainRepoRoot":"/Users/x/dev/acme/app"},
          {"worktreeRoot":"/Users/x/.paseo/worktrees/bbb/two","cwd":"/Users/x/.paseo/worktrees/bbb/two","mainRepoRoot":"/Users/x/dev/acme/app"}
        ]"#;
        let cwds = vec![
            running("/Users/x/.paseo/worktrees/aaa/one"),
            running("/Users/x/.paseo/worktrees/bbb/two"),
        ];
        let mut cache = NameCache::default();
        let snap = build_snapshot(Some(cwds), |c| {
            cache.resolve(c, Instant::now(), || {
                WorktreeIndex::new(PaseoIndex::from_json_str(json), ConductorIndex::empty())
            })
        });
        assert_eq!(snap.running, 2);
        assert_eq!(
            snap.projects,
            vec![ProjectAgents {
                project: "acme/app".to_owned(),
                running: 2,
                waiting: 0
            }]
        );
    }

    #[test]
    fn waiting_is_counted_apart_per_project() {
        let sessions = vec![running("/a"), running("/a"), waiting("/a"), waiting("/b")];
        let snap = build_snapshot(Some(sessions), |c| {
            c.iter()
                .map(|c| {
                    if c.as_deref() == Some("/a") {
                        "a".to_owned()
                    } else {
                        "b".to_owned()
                    }
                })
                .collect()
        });
        assert_eq!(snap.running, 2);
        assert_eq!(snap.waiting, 2);
        let got: Vec<(String, u32, u32)> = snap
            .projects
            .into_iter()
            .map(|p| (p.project, p.running, p.waiting))
            .collect();
        assert_eq!(got, vec![("a".into(), 2, 1), ("b".into(), 0, 1)]);
    }

    fn snap(running: u32, waiting: u32) -> AgentsSnapshot {
        AgentsSnapshot {
            available: true,
            running,
            waiting,
            projects: vec![],
        }
    }

    #[test]
    fn store_if_changed_detects_waiting_only_changes() {
        let mut last = None;
        let s = snap(1, 0);
        assert!(store_if_changed(&mut last, &s));
        assert_eq!(last, Some(s.clone()));
        assert!(!store_if_changed(&mut last, &s));
        let s2 = snap(1, 1);
        assert!(store_if_changed(&mut last, &s2));
        assert_eq!(last, Some(s2));
        // running -> waiting with the same total
        let s3 = snap(0, 2);
        assert!(store_if_changed(&mut last, &s3));
        assert_eq!(last, Some(s3));
    }

    #[test]
    fn name_cache_only_reloads_for_unseen_or_expired() {
        let mut cache = NameCache::default();
        let now = Instant::now();
        let cwds = vec![Some("/Users/x/dev/acme/app".to_owned())];
        let mut loads = 0;
        cache.resolve(&cwds, now, || {
            loads += 1;
            WorktreeIndex::empty()
        });
        cache.resolve(&cwds, now + Duration::from_secs(5), || {
            loads += 1;
            WorktreeIndex::empty()
        });
        assert_eq!(loads, 1);
        cache.resolve(&cwds, now + Duration::from_secs(61), || {
            loads += 1;
            WorktreeIndex::empty()
        });
        assert_eq!(loads, 2);
        let other = vec![Some("/Users/x/dev/acme/other".to_owned())];
        cache.resolve(&other, now + Duration::from_secs(62), || {
            loads += 1;
            WorktreeIndex::empty()
        });
        assert_eq!(loads, 3);
    }

    #[test]
    fn sorted_by_count_desc_then_name() {
        let sessions: Vec<ActiveSession> = vec![
            running("/"),
            running("/"),
            running("/"),
            running("/"),
            running("/"),
            running("/"),
        ];
        let names: Vec<String> = ["b", "a", "c", "c", "c", "b"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let got: Vec<(String, u32)> = aggregate(&sessions, &names)
            .into_iter()
            .map(|p| (p.project, p.running))
            .collect();
        assert_eq!(got, vec![("c".into(), 3), ("b".into(), 2), ("a".into(), 1)]);

        // Tied running: waiting desc decides; fully tied: name decides.
        let sessions = vec![
            running("/"),
            running("/"),
            running("/"),
            waiting("/"),
            waiting("/"),
            waiting("/"),
        ];
        let names: Vec<String> = ["z", "y", "x", "z", "z", "y"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        let got: Vec<(String, u32, u32)> = aggregate(&sessions, &names)
            .into_iter()
            .map(|p| (p.project, p.running, p.waiting))
            .collect();
        assert_eq!(
            got,
            vec![("z".into(), 1, 2), ("y".into(), 1, 1), ("x".into(), 1, 0)]
        );
        let sessions = vec![running("/"), running("/")];
        let names: Vec<String> = vec!["b".into(), "a".into()];
        let got: Vec<String> = aggregate(&sessions, &names)
            .into_iter()
            .map(|p| p.project)
            .collect();
        assert_eq!(got, vec!["a".to_owned(), "b".to_owned()]);
    }

    #[test]
    fn missing_cwd_is_unknown() {
        let mut cache = NameCache::default();
        let names = cache.resolve(&[None], Instant::now(), WorktreeIndex::empty);
        assert_eq!(names, vec!["unknown".to_owned()]);
    }

    #[test]
    fn serializes_camel_case_without_cwd() {
        let snap = AgentsSnapshot {
            available: true,
            running: 2,
            waiting: 1,
            projects: vec![ProjectAgents {
                project: "acme/app".to_owned(),
                running: 2,
                waiting: 1,
            }],
        };
        let v = serde_json::to_value(&snap).unwrap();
        assert_eq!(
            v,
            serde_json::json!({
                "available": true,
                "running": 2,
                "waiting": 1,
                "projects": [{"project": "acme/app", "running": 2, "waiting": 1}]
            })
        );
        assert!(!v.to_string().contains("cwd"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn is_alive_macos_current_process() {
        let pid = std::process::id() as i32;
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        assert!(is_alive(pid, now_ms));
        // Same pid but "started" long before this process existed: reused pid.
        assert!(!is_alive(pid, 1_000_000_000));
        assert!(!is_alive(0, now_ms));
        assert!(!is_alive(i32::MAX, now_ms));
    }
}

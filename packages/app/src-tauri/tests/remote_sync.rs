//! End-to-end tests for `scripts/remote-sync` (export.sh + sync.sh) and the
//! ingestion of the synced files. SSH is replaced by a fake that runs the
//! command locally with `HOME` pointing at a fake host directory.
//! All data is invented and lives in temp directories.
#![cfg(unix)]

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use tempfile::TempDir;
use tokenwatch_lib::{
    db,
    ingest::{ingest_all, WorktreeIndex},
};

const FAKE_SSH: &str = r#"#!/bin/sh
while [ $# -gt 0 ]; do
  case "$1" in
    -o) shift 2 ;;
    -T) shift ;;
    --) shift; break ;;
    *) break ;;
  esac
done
alias_name="$1"
cmd="$2"
[ -d "$FAKE_HOSTS/$alias_name" ] || exit 255
HOME="$FAKE_HOSTS/$alias_name" exec bash -c "$cmd"
"#;

struct Env {
    _tmp: TempDir,
    bin: PathBuf,
    hosts: PathBuf,
    data: PathBuf,
}

impl Env {
    fn new() -> Self {
        let jq_ok = Command::new("jq")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        assert!(jq_ok, "jq es requerido para estos tests y no está en PATH");

        let tmp = TempDir::new().unwrap();
        let bin = tmp.path().join("bin");
        let hosts = tmp.path().join("hosts");
        let data = tmp.path().join("data");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&hosts).unwrap();
        fs::create_dir_all(&data).unwrap();
        let ssh = bin.join("ssh");
        fs::write(&ssh, FAKE_SSH).unwrap();
        fs::set_permissions(&ssh, fs::Permissions::from_mode(0o755)).unwrap();
        Env {
            _tmp: tmp,
            bin,
            hosts,
            data,
        }
    }

    fn add_host(&self, alias: &str) -> PathBuf {
        let dir = self.hosts.join(alias).join(".claude/projects/-demo");
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_conf(&self, content: &str) {
        fs::write(self.data.join("hosts.conf"), content).unwrap();
    }

    fn sync(&self) -> Output {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/remote-sync/sync.sh");
        let path = format!(
            "{}:{}",
            self.bin.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        Command::new("bash")
            .arg(script)
            .env("PATH", path)
            .env("FAKE_HOSTS", &self.hosts)
            .env("TOKENWATCH_DATA_DIR", &self.data)
            .output()
            .unwrap()
    }

    fn ingest(&self, conn: &rusqlite::Connection) {
        ingest_all(
            conn,
            None,
            Some(&self.data.join("sources")),
            &WorktreeIndex::empty(),
        )
        .unwrap();
    }
}

fn line(msg: &str, input: u64) -> String {
    format!(
        r#"{{"type":"assistant","requestId":"req_{msg}","sessionId":"s1","cwd":"/home/dev/demo","timestamp":"2026-07-01T10:00:00.000Z","message":{{"id":"{msg}","model":"claude-sonnet-4-6","content":"SECRET_CONTENT","usage":{{"input_tokens":{input},"output_tokens":1,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}}}}"#
    ) + "\n"
}

fn totals(conn: &rusqlite::Connection) -> Vec<(String, i64, i64)> {
    conn.prepare(
        "SELECT source, COUNT(*), SUM(input_tokens) FROM usage_events GROUP BY source ORDER BY source",
    )
    .unwrap()
    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
    .unwrap()
    .collect::<Result<Vec<_>, _>>()
    .unwrap()
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push(p);
            }
        }
    }
}

#[test]
fn sync_two_hosts_and_ingest_without_duplicates() {
    let env = Env::new();
    let a = env.add_host("remote-a");
    let b = env.add_host("remote-b");
    fs::write(a.join("s1.jsonl"), line("m1", 100) + &line("m2", 200)).unwrap();
    fs::write(b.join("s1.jsonl"), line("m3", 400)).unwrap();
    env.write_conf("# demo\nremote-host-1 remote-a\nremote-host-2 remote-b\n");

    let conn = db::open_at(":memory:").unwrap();
    let out = env.sync();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    env.ingest(&conn);
    assert_eq!(
        totals(&conn),
        vec![
            ("remote-host-1".to_owned(), 2, 300),
            ("remote-host-2".to_owned(), 1, 400)
        ]
    );

    // Repeat: same rows.
    assert!(env.sync().status.success());
    env.ingest(&conn);
    assert_eq!(totals(&conn).iter().map(|t| t.1).sum::<i64>(), 3);

    // New event on one host: exactly one more row.
    let mut content = fs::read_to_string(a.join("s1.jsonl")).unwrap();
    content.push_str(&line("m4", 50));
    fs::write(a.join("s1.jsonl"), content).unwrap();
    assert!(env.sync().status.success());
    env.ingest(&conn);
    assert_eq!(
        totals(&conn),
        vec![
            ("remote-host-1".to_owned(), 3, 350),
            ("remote-host-2".to_owned(), 1, 400)
        ]
    );
    let name: String = conn
        .query_row(
            "SELECT DISTINCT project_name FROM usage_events WHERE source = 'remote-host-1'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(name, "dev/demo \u{00b7} remote-host-1");
}

#[test]
fn sync_never_copies_message_content() {
    let env = Env::new();
    let a = env.add_host("remote-a");
    let user = r#"{"type":"user","message":{"content":"SECRET_CONTENT"}}"#;
    let extra = r#"{"type":"assistant","requestId":"r9","unknownField":"SECRET_CONTENT","message":{"id":"m9","model":"claude-sonnet-4-6","content":[{"text":"SECRET_CONTENT"}],"usage":{"input_tokens":1,"output_tokens":1}}}"#;
    fs::write(
        a.join("s1.jsonl"),
        format!("{user}\n{}{extra}\n", line("m1", 10)),
    )
    .unwrap();
    env.write_conf("remote-host-1 remote-a\n");
    assert!(env.sync().status.success());

    let mut files = Vec::new();
    walk(&env.data.join("sources"), &mut files);
    let jsonl: Vec<_> = files
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    assert_eq!(jsonl.len(), 1);
    for f in files {
        let c = fs::read(&f).unwrap();
        assert!(
            !String::from_utf8_lossy(&c).contains("SECRET_CONTENT"),
            "marcador copiado a {}",
            f.display()
        );
    }
}

#[test]
fn sync_drops_partial_line_until_complete() {
    let env = Env::new();
    let a = env.add_host("remote-a");
    let full = line("m2", 20);
    let truncated = &full[..full.len() / 2];
    fs::write(a.join("s1.jsonl"), format!("{}{truncated}", line("m1", 10))).unwrap();
    env.write_conf("remote-host-1 remote-a\n");

    let conn = db::open_at(":memory:").unwrap();
    assert!(env.sync().status.success());
    env.ingest(&conn);
    assert_eq!(totals(&conn), vec![("remote-host-1".to_owned(), 1, 10)]);

    fs::write(a.join("s1.jsonl"), line("m1", 10) + &full).unwrap();
    assert!(env.sync().status.success());
    env.ingest(&conn);
    assert_eq!(totals(&conn), vec![("remote-host-1".to_owned(), 2, 30)]);
    assert!(env.sync().status.success());
    env.ingest(&conn);
    assert_eq!(totals(&conn), vec![("remote-host-1".to_owned(), 2, 30)]);
}

#[test]
fn sync_skips_unreachable_host() {
    let env = Env::new();
    let b = env.add_host("remote-b");
    fs::write(b.join("s1.jsonl"), line("m1", 10)).unwrap();
    env.write_conf("remote-host-1 missing-alias\nremote-host-2 remote-b\n");
    let out = env.sync();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
    assert!(env
        .data
        .join("sources/remote-host-2/claude/-demo/s1.jsonl")
        .is_file());
    assert!(!env.data.join("sources/remote-host-1").exists());
}

#[test]
fn sync_rejects_invalid_config_lines() {
    let env = Env::new();
    let a = env.add_host("remote-a");
    fs::write(a.join("s1.jsonl"), line("m1", 10)).unwrap();
    env.write_conf("local remote-a\nbad -oProxyCommand=x\nremote-host-1 remote-a\n");
    let out = env.sync();
    assert_eq!(out.status.code(), Some(1));
    assert!(!env.data.join("sources/local").exists());
    assert!(!env.data.join("sources/bad").exists());
    assert!(env
        .data
        .join("sources/remote-host-1/claude/-demo/s1.jsonl")
        .is_file());
}

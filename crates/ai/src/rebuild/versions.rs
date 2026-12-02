//! A rebuild's versions: after each round of checks the source in `app/` (not what builds made)
//! is kept in `versions/round-NNN/` with how that round's checks went, so a round that made
//! things worse can be undone. The newest [`KEEP`] are kept. Going back to one first keeps the
//! current source as a version of its own, so going back can be undone too.

use super::kinds::release::SKIP_DIRS;
use craft_anything_engine::workspace::{CheckResult, Workspace};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// The folder in a project that holds its versions.
pub const VERSIONS_DIR: &str = "versions";
/// How many versions are kept.
pub const KEEP: usize = 10;
const SUMMARY: &str = "VERSION.json";

fn skipped(name: &str) -> bool {
    SKIP_DIRS.contains(&name)
}

/// Copy `from` into `to`, leaving out build output.
fn copy_source(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let (src, dst) = (e.path(), to.join(&name));
        let kind = e.file_type()?;
        if kind.is_dir() {
            if !skipped(&name) {
                copy_source(&src, &dst)?;
            }
        } else if kind.is_file() {
            std::fs::copy(&src, &dst)?;
        }
    }
    Ok(())
}

fn versions_dir(ws: &Workspace) -> PathBuf {
    ws.root.join(VERSIONS_DIR)
}

/// The kept versions' folders, oldest first.
fn folders(ws: &Workspace) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> =
        std::fs::read_dir(versions_dir(ws)).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join(SUMMARY).is_file()).collect();
    v.sort_by_key(|p| {
        std::fs::read(p.join(SUMMARY)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).and_then(|v| v["at_ms"].as_u64()).unwrap_or(0)
    });
    v
}

/// Keep `app/` as it is now under `name`, with `summary`, and drop the oldest beyond [`KEEP`].
fn keep_as(ws: &Workspace, name: &str, mut summary: Value) -> std::io::Result<PathBuf> {
    let dir = versions_dir(ws).join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    copy_source(&ws.app_dir(), &dir.join("app"))?;
    summary["version"] = json!(name);
    summary["at_ms"] = json!(craft_anything_engine::inbox::now_ms());
    std::fs::write(dir.join(SUMMARY), serde_json::to_vec_pretty(&summary).unwrap_or_default())?;
    let all = folders(ws);
    for old in all.iter().take(all.len().saturating_sub(KEEP)) {
        let _ = std::fs::remove_dir_all(old);
    }
    Ok(dir)
}

/// After a round: keep the source with how its checks went.
pub fn keep_round(ws: &Workspace, round: u32, checks: &[CheckResult]) -> std::io::Result<PathBuf> {
    let claims: Vec<_> = checks.iter().flat_map(|c| c.claims.iter()).collect();
    let summary = json!({
        "round": round,
        "checks_passed": checks.iter().filter(|c| c.passed).count(),
        "checks": checks.len(),
        "claims_held": claims.iter().filter(|c| c.passed).count(),
        "claims": claims.len(),
        "failed": checks.iter().filter(|c| !c.passed).map(|c| c.check.clone()).collect::<Vec<_>>(),
    });
    keep_as(ws, &format!("round-{round:03}"), summary)
}

/// The kept versions, newest first, with how their checks went.
pub fn list(ws: &Workspace) -> Vec<Value> {
    let mut v: Vec<Value> = folders(ws).iter().filter_map(|p| std::fs::read(p.join(SUMMARY)).ok().and_then(|b| serde_json::from_slice(&b).ok())).collect();
    v.reverse();
    v
}

/// Put version `name` back in `app/`. The current source is kept first as a version of its own;
/// build output and the project's own `.git` stay. Returns that version's name.
pub fn restore(ws: &Workspace, name: &str) -> Result<String, String> {
    if name.contains(['/', '\\']) || name.starts_with('.') {
        return Err(format!("\"{name}\" isn't a version's name"));
    }
    let from = versions_dir(ws).join(name).join("app");
    if !from.is_dir() {
        let names: Vec<String> = list(ws).iter().filter_map(|v| v["version"].as_str().map(str::to_string)).collect();
        return Err(format!("there's no version \"{name}\" (kept: {})", if names.is_empty() { "none".into() } else { names.join(", ") }));
    }
    let saved = format!("before-restore-{}", craft_anything_engine::inbox::now_ms());
    keep_as(ws, &saved, json!({"restored_from": name})).map_err(|e| format!("the current source couldn't be kept first ({e}), so nothing changed"))?;
    let app = ws.app_dir();
    for e in std::fs::read_dir(&app).map_err(|e| e.to_string())?.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if skipped(&n) {
            continue;
        }
        let p = e.path();
        let gone = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
        gone.map_err(|e| format!("{} couldn't be replaced ({e}); the source before is in {VERSIONS_DIR}/{saved}", p.display()))?;
    }
    copy_source(&from, &app).map_err(|e| format!("copying it back failed ({e}); the source before is in {VERSIONS_DIR}/{saved}"))?;
    Ok(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_anything_engine::workspace::TargetRef;

    #[test]
    fn a_round_is_kept_without_build_output_and_going_back_can_be_undone() {
        let d = tempfile::tempdir().unwrap();
        let ws = Workspace::create(d.path(), "App", "Recreate it", TargetRef::None).unwrap();
        let app = ws.app_dir();
        std::fs::create_dir_all(app.join("Sources")).unwrap();
        std::fs::create_dir_all(app.join("build/Debug")).unwrap();
        std::fs::write(app.join("Sources/Main.swift"), "good").unwrap();
        std::fs::write(app.join("build/Debug/App.bin"), "binary").unwrap();
        let pass = CheckResult::new("build", 1, true, "ok");
        keep_round(&ws, 1, std::slice::from_ref(&pass)).unwrap();
        assert!(!versions_dir(&ws).join("round-001/app/build").exists(), "build output isn't kept");

        std::fs::write(app.join("Sources/Main.swift"), "worse").unwrap();
        std::fs::write(app.join("Sources/Extra.swift"), "new").unwrap();
        keep_round(&ws, 2, &[CheckResult::new("build", 2, false, "broke")]).unwrap();
        let listed = list(&ws);
        assert_eq!(listed[0]["version"], "round-002", "newest first");
        assert!(listed[0]["checks_passed"].as_u64() < listed[1]["checks_passed"].as_u64());

        let saved = restore(&ws, "round-001").unwrap();
        assert_eq!(std::fs::read_to_string(app.join("Sources/Main.swift")).unwrap(), "good");
        assert!(!app.join("Sources/Extra.swift").exists(), "files the version didn't have are gone");
        assert!(app.join("build/Debug/App.bin").is_file(), "build output stays");
        restore(&ws, &saved).unwrap();
        assert_eq!(std::fs::read_to_string(app.join("Sources/Main.swift")).unwrap(), "worse", "going back is undone");
        assert!(restore(&ws, "../etc").is_err() && restore(&ws, "round-999").is_err());
    }

    #[test]
    fn only_the_newest_versions_are_kept() {
        let d = tempfile::tempdir().unwrap();
        let ws = Workspace::create(d.path(), "App", "Recreate it", TargetRef::None).unwrap();
        std::fs::create_dir_all(ws.app_dir()).unwrap();
        for round in 1..=(KEEP as u32 + 3) {
            std::fs::write(ws.app_dir().join("a.txt"), round.to_string()).unwrap();
            keep_round(&ws, round, &[]).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let names: Vec<String> = list(&ws).iter().map(|v| v["version"].as_str().unwrap().to_string()).collect();
        assert_eq!(names.len(), KEEP);
        assert!(!names.contains(&"round-001".to_string()) && names.contains(&format!("round-{:03}", KEEP + 3)));
    }
}

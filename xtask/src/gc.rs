//! `cargo xtask gc`: prune stale workspace build and incremental units across worktrees.

use std::collections::HashSet;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, SystemTime};

// Four agents rebuild every few minutes; 90 min let the disk fill up (2026-12-03), 30 min keeps the live units.
const MAX_AGE: Duration = Duration::from_mins(30);

pub fn run() -> ExitCode {
    let root = workspace_root();
    match run_in(&root) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// Prunes stale workspace units across all git worktrees, printing freed bytes per worktree.
///
/// # Errors
/// Returns an error if `git worktree list`, `cargo metadata`, or filesystem removal fails.
pub fn run_in(root: &Path) -> Result<(), String> {
    let worktrees = git_worktrees(root)?;
    let members = workspace_members(root)?;
    let now = SystemTime::now();
    let mut total = 0_u64;

    for worktree in &worktrees {
        let freed = gc_target(&worktree.join("target"), &members, now, MAX_AGE)?;
        total = total.saturating_add(freed);
        println!("{}: {}", worktree.display(), format_freed(freed));
    }
    println!("total: {}", format_freed(total));
    Ok(())
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in the workspace root")
        .to_path_buf()
}

fn git_worktrees(root: &Path) -> Result<Vec<PathBuf>, String> {
    let output = Command::new("git")
        .args(["worktree", "list", "--porcelain"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("git worktree list: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "git worktree list failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(parse_worktree_list(&String::from_utf8_lossy(
        &output.stdout,
    )))
}

fn parse_worktree_list(porcelain: &str) -> Vec<PathBuf> {
    porcelain
        .lines()
        .filter_map(|line| line.strip_prefix("worktree "))
        .map(PathBuf::from)
        .collect()
}

fn workspace_members(root: &Path) -> Result<Vec<String>, String> {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(root)
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    parse_workspace_members(&String::from_utf8_lossy(&output.stdout))
}

fn parse_workspace_members(json: &str) -> Result<Vec<String>, String> {
    let root: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("cargo metadata: {e}"))?;
    let member_ids: HashSet<&str> = root["workspace_members"]
        .as_array()
        .ok_or("cargo metadata: missing workspace_members")?
        .iter()
        .filter_map(serde_json::Value::as_str)
        .collect();
    let packages = root["packages"]
        .as_array()
        .ok_or("cargo metadata: missing packages")?;
    let mut names = Vec::new();
    for pkg in packages {
        if let (Some(id), Some(name)) = (pkg["id"].as_str(), pkg["name"].as_str())
            && member_ids.contains(id)
        {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}

/// Deletes stale workspace `build/<member>/<unit>` and `incremental/<member>-*` entries under
/// every profile directory of `target_dir`. Returns total freed bytes.
fn gc_target(
    target_dir: &Path,
    members: &[String],
    now: SystemTime,
    max_age: Duration,
) -> Result<u64, String> {
    let Ok(profiles) = fs::read_dir(target_dir) else {
        return Ok(0);
    };
    let mut freed = 0_u64;
    for entry in profiles.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if !kind.is_dir() {
            continue;
        }
        let profile_dir = entry.path();
        freed = freed.saturating_add(gc_build_dir(
            &profile_dir.join("build"),
            members,
            now,
            max_age,
        )?);
        freed = freed.saturating_add(gc_incremental_dir(
            &profile_dir.join("incremental"),
            members,
            now,
            max_age,
        )?);
    }
    Ok(freed)
}

fn gc_build_dir(
    build_dir: &Path,
    members: &[String],
    now: SystemTime,
    max_age: Duration,
) -> Result<u64, String> {
    if !build_dir.is_dir() {
        return Ok(0);
    }
    let mut freed = 0_u64;
    for member in members {
        let member_dir = build_dir.join(member);
        let Ok(units) = fs::read_dir(&member_dir) else {
            continue;
        };
        for unit in units.flatten() {
            freed = freed.saturating_add(remove_if_old(&unit.path(), now, max_age)?);
        }
    }
    Ok(freed)
}

fn gc_incremental_dir(
    incremental_dir: &Path,
    members: &[String],
    now: SystemTime,
    max_age: Duration,
) -> Result<u64, String> {
    let Ok(entries) = fs::read_dir(incremental_dir) else {
        return Ok(0);
    };
    let mut freed = 0_u64;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if is_member_incremental(name, members) {
            freed = freed.saturating_add(remove_if_old(&entry.path(), now, max_age)?);
        }
    }
    Ok(freed)
}

fn is_member_incremental(name: &str, members: &[String]) -> bool {
    members.iter().any(|member| {
        name.strip_prefix(member.as_str())
            .is_some_and(|rest| rest.starts_with('-'))
    })
}

fn remove_if_old(path: &Path, now: SystemTime, max_age: Duration) -> Result<u64, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let mtime = meta
        .modified()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let Ok(age) = now.duration_since(mtime) else {
        return Ok(0);
    };
    if age <= max_age {
        return Ok(0);
    }
    if meta.file_type().is_dir() {
        let size = dir_size(path);
        match fs::remove_dir_all(path) {
            Ok(()) => Ok(size),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(0),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    } else {
        let size = meta.len();
        match fs::remove_file(path) {
            Ok(()) => Ok(size),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(0),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }
}

fn dir_size(root: &Path) -> u64 {
    let mut total = 0_u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            if meta.file_type().is_dir() {
                stack.push(entry.path());
            } else {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

fn format_freed(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * KIB;
    const GIB: u64 = 1024 * MIB;
    if bytes >= GIB {
        let tenths = u128::from(bytes) * 100 / u128::from(GIB);
        format!(
            "{bytes} bytes ({}.{:02} GiB) freed",
            tenths / 100,
            tenths % 100
        )
    } else if bytes >= MIB {
        let tenths = u128::from(bytes) * 10 / u128::from(MIB);
        format!("{bytes} bytes ({}.{} MiB) freed", tenths / 10, tenths % 10)
    } else if bytes >= KIB {
        let tenths = u128::from(bytes) * 10 / u128::from(KIB);
        format!("{bytes} bytes ({}.{} KiB) freed", tenths / 10, tenths % 10)
    } else {
        format!("{bytes} bytes freed")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            static COUNTER: AtomicUsize = AtomicUsize::new(0);
            let n = COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("oxyaml-xtask-gc-test-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn set_dir_mtime(path: &Path, mtime: SystemTime) {
        #[cfg(unix)]
        {
            fs::File::open(path).unwrap().set_modified(mtime).unwrap();
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
            fs::OpenOptions::new()
                .write(true)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(path)
                .unwrap()
                .set_modified(mtime)
                .unwrap();
        }
    }

    fn create_unit(dir: &Path, payload: &[u8], mtime: SystemTime) {
        fs::create_dir_all(dir).unwrap();
        fs::write(dir.join("artifact.bin"), payload).unwrap();
        set_dir_mtime(dir, mtime);
    }

    #[test]
    fn parses_worktree_list_and_workspace_members() {
        let porcelain =
            "worktree /repo\nHEAD abc\nbranch refs/heads/main\n\nworktree /repo-w1\nHEAD def\n";
        assert_eq!(
            parse_worktree_list(porcelain),
            vec![PathBuf::from("/repo"), PathBuf::from("/repo-w1")]
        );

        let metadata = r#"{
            "packages": [
                {"id": "p1", "name": "oxyaml"},
                {"id": "p2", "name": "oxyaml_ide"},
                {"id": "ext", "name": "serde"}
            ],
            "workspace_members": ["p1", "p2"]
        }"#;
        assert_eq!(
            parse_workspace_members(metadata).unwrap(),
            vec!["oxyaml".to_owned(), "oxyaml_ide".to_owned()]
        );
    }

    #[test]
    fn prunes_only_old_workspace_units_and_keeps_new_and_third_party() {
        let tmp = TempDir::new();
        let target = tmp.path.join("target");
        let now = SystemTime::now();
        let old = now - Duration::from_mins(91);
        let fresh = now - Duration::from_mins(10);
        let members = vec!["oxyaml".to_owned(), "oxyaml_ide".to_owned()];

        let old_build = target.join("debug/build/oxyaml/unit_old");
        let new_build = target.join("debug/build/oxyaml/unit_new");
        let rel_old_build = target.join("release/build/oxyaml_ide/unit_old");
        let third_party_build = target.join("debug/build/serde/unit_old");

        let old_inc = target.join("debug/incremental/oxyaml-abc123");
        let new_inc = target.join("debug/incremental/oxyaml-def456");
        let similar_third_party_inc = target.join("debug/incremental/oxyaml_other-abc123");
        let third_party_inc = target.join("debug/incremental/serde-abc123");

        create_unit(&old_build, b"12345", old);
        create_unit(&new_build, b"123456", fresh);
        create_unit(&rel_old_build, b"1234567", old);
        create_unit(&third_party_build, b"12345678", old);

        create_unit(&old_inc, b"123456789", old);
        create_unit(&new_inc, b"12", fresh);
        create_unit(&similar_third_party_inc, b"123", old);
        create_unit(&third_party_inc, b"1234", old);

        let freed = gc_target(&target, &members, now, MAX_AGE).unwrap();
        assert_eq!(freed, 5 + 7 + 9);

        assert!(!old_build.exists());
        assert!(new_build.exists());
        assert!(!rel_old_build.exists());
        assert!(third_party_build.exists());

        assert!(!old_inc.exists());
        assert!(new_inc.exists());
        assert!(similar_third_party_inc.exists());
        assert!(third_party_inc.exists());
    }

    #[test]
    fn ignores_missing_target_and_profile_subdirs() {
        let tmp = TempDir::new();
        let members = vec!["oxyaml".to_owned()];
        let now = SystemTime::now();

        // Missing target/ entirely.
        assert_eq!(
            gc_target(&tmp.path.join("missing"), &members, now, MAX_AGE).unwrap(),
            0
        );

        // Profile dir with neither build/ nor incremental/, plus a regular file in target/.
        let target = tmp.path.join("target");
        fs::create_dir_all(target.join("debug")).unwrap();
        fs::write(target.join("CACHEDIR.TAG"), b"tag").unwrap();
        assert_eq!(gc_target(&target, &members, now, MAX_AGE).unwrap(), 0);
    }
}

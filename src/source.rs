use crate::manifest::ComponentManifest;
use crate::process::Runner;
use anyhow::{bail, Context, Result};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub fn resolve_commit(repository: &str, git_ref: &str) -> Result<String> {
    validate_repository(repository)?;
    validate_branch_name(git_ref)?;

    let expected_ref = format!("refs/heads/{git_ref}");
    let output = Command::new("git")
        .args([
            "ls-remote",
            "--exit-code",
            "--heads",
            repository,
            &expected_ref,
        ])
        .output()
        .with_context(|| format!("starting git ls-remote for {repository}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let details = stderr.trim();
        if details.is_empty() {
            bail!("remote branch '{git_ref}' was not found in {repository}");
        }
        bail!("could not resolve '{git_ref}' in {repository}: {details}");
    }

    let stdout =
        String::from_utf8(output.stdout).context("git ls-remote returned non-UTF-8 output")?;
    parse_ls_remote(&stdout, &expected_ref)
}

fn validate_repository(repository: &str) -> Result<()> {
    let rest = repository
        .strip_prefix("https://")
        .context("component repository must use an https:// URL")?;
    let (host, path) = rest
        .split_once('/')
        .with_context(|| format!("invalid repository URL: {repository}"))?;
    if !matches!(host, "github.com" | "gitlab.freedesktop.org") {
        bail!("unsupported component repository host: {host}");
    }
    let path = path.strip_suffix(".git").unwrap_or(path);
    let valid_segment = |value: &str| {
        !value.is_empty()
            && value.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'/')
            })
            && !value.split('/').any(|part| part == "." || part == "..")
    };
    if path.split('/').count() != 2 || !valid_segment(path) {
        bail!("invalid repository URL: {repository}");
    }
    Ok(())
}

fn validate_branch_name(git_ref: &str) -> Result<()> {
    if git_ref.is_empty()
        || git_ref.starts_with('/')
        || git_ref.ends_with('/')
        || git_ref.contains("//")
        || git_ref.contains("..")
        || git_ref.contains("@{")
        || git_ref.ends_with('.')
        || git_ref.bytes().any(|byte| {
            !(byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'/'))
        })
    {
        bail!("invalid branch name: {git_ref}");
    }
    Ok(())
}

fn parse_ls_remote(output: &str, expected_ref: &str) -> Result<String> {
    let mut resolved = None;
    for line in output.lines().filter(|line| !line.is_empty()) {
        let (commit, reference) = line
            .split_once('\t')
            .with_context(|| format!("malformed git ls-remote line: {line}"))?;
        if reference != expected_ref {
            continue;
        }
        if resolved.is_some() {
            bail!("git ls-remote returned more than one result for {expected_ref}");
        }
        if commit.len() != 40 || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            bail!("git ls-remote returned an invalid commit SHA for {expected_ref}");
        }
        resolved = Some(commit.to_ascii_lowercase());
    }

    resolved.with_context(|| format!("git ls-remote returned no result for {expected_ref}"))
}

pub fn acquire_component(
    component: &ComponentManifest,
    commit: &str,
    runner: &dyn Runner,
) -> Result<PathBuf> {
    validate_repository(&component.repo)?;
    fetch_snapshot(
        runner,
        &component.repo,
        &component.id,
        commit,
        component.allow_submodules,
        &cache_root()?,
    )
}

pub fn cache_root() -> Result<PathBuf> {
    Ok(crate::xdg::cache_home()?.join("noctalia-setup"))
}

fn parse_df_available(output: &str, description: &str) -> Result<u64> {
    output
        .lines()
        .last()
        .and_then(|line| line.split_whitespace().nth(3))
        .and_then(|value| value.parse::<u64>().ok())
        .with_context(|| format!("could not parse {description} from df output"))
}

fn parse_df_available_inodes(output: &str) -> Result<Option<u64>> {
    let value = output
        .lines()
        .last()
        .and_then(|line| line.split_whitespace().nth(3))
        .context("could not parse free inode count from df output")?;
    if value == "-" {
        return Ok(None);
    }
    value
        .parse::<u64>()
        .map(Some)
        .context("could not parse free inode count from df output")
}

fn preflight_source_cache_storage(
    runner: &dyn Runner,
    cache_root: &Path,
    component_dir: &Path,
) -> Result<()> {
    const MINIMUM_KIB: u64 = 2 * 1024 * 1024;
    const MINIMUM_INODES: u64 = 10_000;
    for path in [cache_root, component_dir] {
        let path_text = path
            .to_str()
            .context("source cache path is not valid UTF-8")?;
        let disk = runner.run("df", &["-Pk", path_text])?;
        if !disk.success {
            bail!(
                "could not inspect source cache disk capacity at {}: {}",
                path.display(),
                disk.stderr.trim()
            );
        }
        let available_kib = parse_df_available(&disk.stdout, "available source cache disk space")?;
        if available_kib < MINIMUM_KIB {
            bail!(
                "source checkout requires at least 2 GiB free; found {} MiB on {}",
                available_kib / 1024,
                path.display()
            );
        }
        let inodes = runner.run("df", &["-Pi", path_text])?;
        if !inodes.success {
            bail!(
                "could not inspect source cache inode capacity at {}: {}",
                path.display(),
                inodes.stderr.trim()
            );
        }
        if let Some(available) = parse_df_available_inodes(&inodes.stdout)? {
            if available < MINIMUM_INODES {
                bail!(
                    "source checkout requires at least 10000 free inodes; found {} on {}",
                    available,
                    path.display()
                );
            }
        }
    }
    Ok(())
}

fn fetch_snapshot(
    runner: &dyn Runner,
    repository: &str,
    component_id: &str,
    commit: &str,
    allow_submodules: bool,
    cache_root: &Path,
) -> Result<PathBuf> {
    validate_cache_segment(component_id)?;
    validate_commit(commit)?;

    let component_dir = cache_root.join("sources").join(component_id);
    let destination = component_dir.join(commit);
    if destination.exists() {
        verify_checkout(runner, &destination, commit).with_context(|| {
            format!(
                "cached source at {} cannot be reused; remove it manually",
                destination.display()
            )
        })?;
        return Ok(destination);
    }

    fs::create_dir_all(&component_dir)
        .with_context(|| format!("creating source cache {}", component_dir.display()))?;
    preflight_source_cache_storage(runner, cache_root, &component_dir)?;
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temporary =
        component_dir.join(format!(".{commit}.{}.{}.tmp", std::process::id(), sequence));
    if temporary.exists() {
        fs::remove_dir_all(&temporary)
            .with_context(|| format!("removing stale {}", temporary.display()))?;
    }

    if let Err(error) = clone_commit(runner, repository, commit, allow_submodules, &temporary) {
        return match fs::remove_dir_all(&temporary) {
            Ok(()) => Err(error).context("partial source checkout was removed"),
            Err(cleanup_error) if cleanup_error.kind() == std::io::ErrorKind::NotFound => {
                Err(error)
            },
            Err(cleanup_error) => Err(error).context(format!(
                "partial source checkout could not be removed: {cleanup_error}"
            )),
        };
    }

    if destination.exists() {
        let _ = fs::remove_dir_all(&temporary);
        verify_checkout(runner, &destination, commit)?;
        return Ok(destination);
    }

    if let Err(error) = fs::rename(&temporary, &destination) {
        let cleanup = fs::remove_dir_all(&temporary);
        return match cleanup {
            Ok(()) => Err(error).with_context(|| {
                format!(
                    "moving source cache {} to {} failed; partial checkout was removed",
                    temporary.display(),
                    destination.display()
                )
            }),
            Err(cleanup_error) if cleanup_error.kind() == std::io::ErrorKind::NotFound => {
                Err(error).with_context(|| {
                    format!(
                        "moving source cache {} to {} failed",
                        temporary.display(),
                        destination.display()
                    )
                })
            }
            Err(cleanup_error) => Err(error).context(format!(
                "moving source cache failed and partial checkout cleanup failed: {cleanup_error}"
            )),
        };
    }
    if let Err(error) = verify_checkout(runner, &destination, commit) {
        let cleanup = fs::remove_dir_all(&destination);
        return match cleanup {
            Ok(()) => Err(error).context("new source checkout failed verification and was removed"),
            Err(cleanup_error) => Err(error).context(format!(
                "new source checkout failed verification and could not be removed: {cleanup_error}"
            )),
        };
    }
    Ok(destination)
}

fn clone_commit(
    runner: &dyn Runner,
    repository: &str,
    commit: &str,
    allow_submodules: bool,
    destination: &Path,
) -> Result<()> {
    fs::create_dir_all(destination)
        .with_context(|| format!("creating {}", destination.display()))?;
    let path = destination
        .to_str()
        .context("source cache path is not valid UTF-8")?;

    run_git(
        runner,
        &["init", "--quiet", path],
        Duration::from_secs(60),
        "git init",
    )?;
    run_git(
        runner,
        &["-C", path, "remote", "add", "origin", repository],
        Duration::from_secs(30),
        "git remote add",
    )?;
    run_git(
        runner,
        &[
            "-C", path, "fetch", "--quiet", "--depth", "1", "origin", commit,
        ],
        Duration::from_secs(120),
        "git fetch",
    )?;
    run_git(
        runner,
        &["-C", path, "checkout", "--quiet", "--detach", commit],
        Duration::from_secs(60),
        "git checkout",
    )?;
    verify_checkout(runner, destination, commit)?;

    if destination.join(".gitmodules").exists() {
        if !allow_submodules {
            bail!("component source declares submodules; submodules are not allowed by policy");
        }
        run_git(
            runner,
            &[
                "-C",
                path,
                "submodule",
                "update",
                "--init",
                "--recursive",
                "--depth",
                "1",
            ],
            Duration::from_secs(600),
            "git submodule update",
        )?;
    }
    if let Ok(attributes) = fs::read_to_string(destination.join(".gitattributes")) {
        if attributes.lines().any(|line| line.contains("filter=lfs")) {
            bail!("component source uses git-lfs; git-lfs is not allowed by policy");
        }
    }
    Ok(())
}

fn run_git(runner: &dyn Runner, args: &[&str], timeout: Duration, action: &str) -> Result<()> {
    let output = runner.run_with_timeout("git", args, timeout)?;
    if !output.success {
        let details = output.stderr.trim();
        if details.is_empty() {
            bail!("{action} failed");
        }
        bail!("{action} failed: {details}");
    }
    Ok(())
}

fn verify_checkout(runner: &dyn Runner, path: &Path, commit: &str) -> Result<()> {
    let path = path
        .to_str()
        .context("source cache path is not valid UTF-8")?;
    let head = runner.run_with_timeout(
        "git",
        &["-C", path, "rev-parse", "HEAD"],
        Duration::from_secs(30),
    )?;
    if !head.success {
        bail!("could not read HEAD for {path}: {}", head.stderr.trim());
    }
    if !head.stdout.trim().eq_ignore_ascii_case(commit) {
        bail!(
            "source cache HEAD {} does not match locked commit {commit}",
            head.stdout.trim()
        );
    }

    let status = runner.run_with_timeout(
        "git",
        &["-C", path, "status", "--porcelain", "--untracked-files=no"],
        Duration::from_secs(30),
    )?;
    if !status.success {
        bail!(
            "could not inspect source cache {path}: {}",
            status.stderr.trim()
        );
    }
    let ignored_generated = |entry: &str| {
        let path = entry
            .get(3..)
            .unwrap_or_default()
            .trim()
            .trim_end_matches('/');
        path.ends_with("/__pycache__")
            || path == "__pycache__"
            || path.ends_with("/.pytest_cache")
            || path == ".pytest_cache"
    };
    let dirty: Vec<&str> = status
        .stdout
        .lines()
        .filter(|line| !line.is_empty() && !ignored_generated(line))
        .collect();
    if !dirty.is_empty() {
        bail!(
            "source cache {path} has local changes: {}",
            dirty.join(", ")
        );
    }
    Ok(())
}

fn validate_commit(commit: &str) -> Result<()> {
    if commit.len() != 40 || !commit.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        bail!("invalid commit SHA '{commit}'");
    }
    Ok(())
}

fn validate_cache_segment(component_id: &str) -> Result<()> {
    if component_id.is_empty()
        || !component_id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        bail!("invalid component id '{component_id}' for source cache");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_only_the_requested_remote_branch() {
        let output = concat!(
            "a909081a934a80bb7685080884ffaaa30c857e4c\trefs/heads/main\n",
            "2dfc0b5b6343165dc77dcd378717b4d372f791a5\trefs/heads/develop\n",
        );
        assert_eq!(
            parse_ls_remote(output, "refs/heads/main").unwrap(),
            "a909081a934a80bb7685080884ffaaa30c857e4c"
        );
    }

    #[test]
    fn rejects_missing_or_malformed_remote_results() {
        assert!(parse_ls_remote("", "refs/heads/main").is_err());
        assert!(parse_ls_remote("not-a-sha\trefs/heads/main\n", "refs/heads/main").is_err());
    }

    #[test]
    fn only_accepts_public_github_repository_urls() {
        assert!(validate_repository("https://github.com/noctalia-dev/umbriel").is_ok());
        assert!(validate_repository("https://github.com/noctalia-dev/umbriel.git").is_ok());
        assert!(validate_repository("file:///tmp/umbriel").is_err());
        assert!(validate_repository("https://example.com/noctalia-dev/umbriel").is_err());
        assert!(validate_repository("https://github.com/noctalia-dev/umbriel/extra").is_err());
    }

    #[test]
    fn rejects_unsafe_branch_names() {
        assert!(validate_branch_name("main").is_ok());
        assert!(validate_branch_name("release/1.x").is_ok());
        assert!(validate_branch_name("../main").is_err());
        assert!(validate_branch_name("-upload-pack=evil").is_err());
        assert!(validate_branch_name("main with spaces").is_err());
    }

    struct CapacityProbeRunner {
        available_kib: u64,
        available_inodes: u64,
        calls: std::cell::RefCell<Vec<String>>,
    }

    impl Runner for CapacityProbeRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<crate::process::CommandOutput> {
            self.calls.borrow_mut().push(program.to_string());
            let stdout = if program == "df" && args.first() == Some(&"-Pk") {
                format!(
                    "Filesystem 1024-blocks Used Available Capacity Mounted on\\n/dev/test 10000000 1 {} 1% /home\\n",
                    self.available_kib
                )
            } else if program == "df" && args.first() == Some(&"-Pi") {
                format!(
                    "Filesystem Inodes IUsed IFree IUse% Mounted on\\n/dev/test 1000000 1 {} 1% /home\\n",
                    self.available_inodes
                )
            } else {
                String::new()
            };
            Ok(crate::process::CommandOutput {
                success: true,
                code: Some(0),
                stdout,
                stderr: String::new(),
            })
        }

        fn run_with_stdin(
            &self,
            program: &str,
            args: &[&str],
            _input: &str,
        ) -> Result<crate::process::CommandOutput> {
            self.run(program, args)
        }
    }

    #[test]
    fn source_checkout_preflights_space_and_inodes_before_git_download() {
        let directory = tempfile::tempdir().unwrap();
        let cache = directory.path().join("cache");
        let low_space = CapacityProbeRunner {
            available_kib: 1024 * 1024,
            available_inodes: 100_000,
            calls: std::cell::RefCell::new(Vec::new()),
        };
        let error = fetch_snapshot(
            &low_space,
            "https://github.com/example/source.git",
            "source",
            &"a".repeat(40),
            false,
            &cache,
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("at least 2 GiB free"));
        assert!(
            !low_space
                .calls
                .borrow()
                .iter()
                .any(|program| program == "git")
        );

        let low_inodes = CapacityProbeRunner {
            available_kib: 8 * 1024 * 1024,
            available_inodes: 5_000,
            calls: std::cell::RefCell::new(Vec::new()),
        };
        let error = fetch_snapshot(
            &low_inodes,
            "https://github.com/example/source.git",
            "source-inodes",
            &"b".repeat(40),
            false,
            &cache,
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("at least 10000 free inodes"));
        assert!(
            !low_inodes
                .calls
                .borrow()
                .iter()
                .any(|program| program == "git")
        );
    }

    use crate::process::SystemRunner;

    fn git(directory: &Path, args: &[&str]) {
        let output = Command::new("git")
            .current_dir(directory)
            .args(args)
            .output()
            .expect("starting git");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn git_stdout(directory: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(directory)
            .args(args)
            .output()
            .expect("starting git");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap()
    }

    fn fixture(submodules: bool) -> (tempfile::TempDir, PathBuf, String) {
        let directory = tempfile::tempdir().unwrap();
        let remote = directory.path().join("remote.git");
        let work = directory.path().join("work");
        fs::create_dir_all(&work).unwrap();

        let output = Command::new("git")
            .args(["init", "--bare"])
            .arg(&remote)
            .output()
            .expect("starting git init --bare");
        assert!(output.status.success());
        git(
            &remote,
            &["config", "uploadpack.allowAnySHA1InWant", "true"],
        );
        git(&work, &["init"]);
        fs::write(work.join("file.txt"), "one").unwrap();
        if submodules {
            fs::write(
                work.join(".gitmodules"),
                "[submodule \"x\"]\n\tpath = x\n\turl = https://example.com/x\n",
            )
            .unwrap();
        }
        git(&work, &["add", "."]);
        git(
            &work,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-m",
                "initial",
            ],
        );
        let commit = git_stdout(&work, &["rev-parse", "HEAD"]).trim().to_string();
        git(
            &work,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        git(&work, &["push", "origin", "HEAD:refs/heads/main"]);
        (directory, remote, commit)
    }

    #[test]
    fn fetches_exact_commit_and_reuses_cache() {
        let (directory, remote, commit) = fixture(false);
        let cache = directory.path().join("cache");
        let runner = SystemRunner;

        let checkout = fetch_snapshot(
            &runner,
            remote.to_str().unwrap(),
            "umbriel",
            &commit,
            false,
            &cache,
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(checkout.join("file.txt")).unwrap(),
            "one"
        );
        assert_eq!(git_stdout(&checkout, &["rev-parse", "HEAD"]).trim(), commit);

        let reused = fetch_snapshot(
            &runner,
            remote.to_str().unwrap(),
            "umbriel",
            &commit,
            false,
            &cache,
        )
        .unwrap();
        assert_eq!(checkout, reused);
    }

    #[test]
    fn rejects_dirty_cached_checkout() {
        let (directory, remote, commit) = fixture(false);
        let cache = directory.path().join("cache");
        let runner = SystemRunner;
        let checkout = fetch_snapshot(
            &runner,
            remote.to_str().unwrap(),
            "umbriel",
            &commit,
            false,
            &cache,
        )
        .unwrap();

        fs::write(checkout.join("file.txt"), "changed").unwrap();
        assert!(fetch_snapshot(
            &runner,
            remote.to_str().unwrap(),
            "umbriel",
            &commit,
            false,
            &cache,
        )
        .is_err());
    }

    #[test]
    fn upstream_branch_move_does_not_change_cached_source() {
        let (directory, remote, commit) = fixture(false);
        let cache = directory.path().join("cache");
        let runner = SystemRunner;
        let checkout = fetch_snapshot(
            &runner,
            remote.to_str().unwrap(),
            "umbriel",
            &commit,
            false,
            &cache,
        )
        .unwrap();

        let work = directory.path().join("work");
        fs::write(work.join("second.txt"), "two").unwrap();
        git(&work, &["add", "."]);
        git(
            &work,
            &[
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "-m",
                "second",
            ],
        );
        git(&work, &["push", "origin", "HEAD:refs/heads/main"]);

        let reused = fetch_snapshot(
            &runner,
            remote.to_str().unwrap(),
            "umbriel",
            &commit,
            false,
            &cache,
        )
        .unwrap();
        assert_eq!(checkout, reused);
        assert_eq!(fs::read_to_string(reused.join("file.txt")).unwrap(), "one");
        assert!(!reused.join("second.txt").exists());
    }

    #[test]
    fn missing_commit_leaves_no_destination_or_temp() {
        let (directory, remote, _) = fixture(false);
        let cache = directory.path().join("cache");
        let runner = SystemRunner;
        let missing = "0".repeat(40);

        assert!(fetch_snapshot(
            &runner,
            remote.to_str().unwrap(),
            "umbriel",
            &missing,
            false,
            &cache,
        )
        .is_err());
        let component = cache.join("sources/umbriel");
        assert!(!component.join(&missing).exists());
        if component.exists() {
            assert_eq!(fs::read_dir(component).unwrap().count(), 0);
        }
    }

    #[test]
    fn rejects_repository_with_submodules() {
        let (directory, remote, commit) = fixture(true);
        let cache = directory.path().join("cache");
        let runner = SystemRunner;

        let error = fetch_snapshot(
            &runner,
            remote.to_str().unwrap(),
            "umbriel",
            &commit,
            false,
            &cache,
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("submodules"));
        assert!(!cache.join("sources/umbriel").join(&commit).exists());
    }
}

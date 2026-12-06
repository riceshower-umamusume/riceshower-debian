#[cfg(test)]
use crate::atomic_file;
use crate::build::{StagedKind, StagingInventory};
use crate::manifest::DistroManifest;
use crate::process::Runner;
use crate::state::{self, InstalledComponent};
use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub trait DeployWriter {
    fn create_dir(&self, path: &Path, mode: u32) -> Result<()>;
    fn install_file(&self, source: &Path, target: &Path, mode: u32) -> Result<()>;
    fn symlink(&self, target: &Path, link: &Path) -> Result<()>;
    fn copy(&self, source: &Path, target: &Path) -> Result<()>;
    fn remove_file(&self, path: &Path) -> Result<()>;
    fn remove_dir(&self, path: &Path) -> Result<()>;
    fn write_file(&self, path: &Path, content: &[u8], mode: u32) -> Result<()>;
}

#[cfg(test)]
pub struct DirectWriter;

#[cfg(test)]
impl DeployWriter for DirectWriter {
    fn create_dir(&self, path: &Path, mode: u32) -> Result<()> {
        fs::create_dir_all(path).with_context(|| format!("creating {}", path.display()))?;
        set_mode(path, mode)
    }

    fn install_file(&self, source: &Path, target: &Path, mode: u32) -> Result<()> {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        fs::copy(source, target)
            .with_context(|| format!("copying {} to {}", source.display(), target.display()))?;
        set_mode(target, mode)
    }

    fn symlink(&self, target: &Path, link: &Path) -> Result<()> {
        if let Some(parent) = link.parent() {
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        let _ = fs::remove_file(link);
        std::os::unix::fs::symlink(target, link)
            .with_context(|| format!("linking {}", link.display()))
    }

    fn copy(&self, source: &Path, target: &Path) -> Result<()> {
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
        }
        fs::copy(source, target)
            .with_context(|| format!("copying {} to {}", source.display(), target.display()))?;
        Ok(())
    }

    fn remove_file(&self, path: &Path) -> Result<()> {
        if fs::symlink_metadata(path).is_ok() {
            fs::remove_file(path).with_context(|| format!("removing {}", path.display()))?;
        }
        Ok(())
    }

    fn remove_dir(&self, path: &Path) -> Result<()> {
        if path.is_dir() {
            fs::remove_dir(path)
                .with_context(|| format!("removing directory {}", path.display()))?;
        }
        Ok(())
    }

    fn write_file(&self, path: &Path, content: &[u8], mode: u32) -> Result<()> {
        atomic_file::write(path, content).with_context(|| format!("writing {}", path.display()))?;
        set_mode(path, mode)
    }
}

pub struct SudoWriter<'a> {
    pub runner: &'a dyn Runner,
}

impl SudoWriter<'_> {
    fn checked_stdin(&self, program: &str, args: &[&str], input: &str) -> Result<()> {
        let output = self.runner.run_with_stdin(program, args, input)?;
        if !output.success {
            let details = if output.stderr.trim().is_empty() {
                output.stdout.trim()
            } else {
                output.stderr.trim()
            };
            bail!("{program} failed: {details}");
        }
        Ok(())
    }

    fn checked(&self, program: &str, args: &[&str]) -> Result<()> {
        let output = self.runner.run(program, args)?;
        if !output.success {
            let details = if output.stderr.trim().is_empty() {
                output.stdout.trim()
            } else {
                output.stderr.trim()
            };
            bail!("{program} failed: {details}");
        }
        Ok(())
    }
}

impl DeployWriter for SudoWriter<'_> {
    fn create_dir(&self, path: &Path, mode: u32) -> Result<()> {
        let path = path.to_str().context("non-UTF-8 deploy path")?;
        let mode = format!("-m{mode:o}");
        self.checked("install", &["-d", &mode, "--", path])
    }

    fn install_file(&self, source: &Path, target: &Path, mode: u32) -> Result<()> {
        let source = source.to_str().context("non-UTF-8 staging path")?;
        let target = target.to_str().context("non-UTF-8 deploy path")?;
        let mode = format!("-m{mode:o}");
        self.checked("install", &["-D", &mode, "--", source, target])
    }

    fn symlink(&self, target: &Path, link: &Path) -> Result<()> {
        let target = target.to_str().context("non-UTF-8 symlink target")?;
        let link = link.to_str().context("non-UTF-8 deploy path")?;
        self.checked("ln", &["-sfn", "--", target, link])
    }

    fn copy(&self, source: &Path, target: &Path) -> Result<()> {
        let source = source.to_str().context("non-UTF-8 source path")?;
        let target = target.to_str().context("non-UTF-8 target path")?;
        self.checked("cp", &["-a", "--", source, target])
    }

    fn remove_file(&self, path: &Path) -> Result<()> {
        let path = path.to_str().context("non-UTF-8 deploy path")?;
        self.checked("rm", &["-f", "--", path])
    }

    fn remove_dir(&self, path: &Path) -> Result<()> {
        let path = path.to_str().context("non-UTF-8 deploy directory path")?;
        self.checked("rmdir", &["--", path])
    }

    fn write_file(&self, path: &Path, content: &[u8], mode: u32) -> Result<()> {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        self.create_dir(parent, 0o755)?;

        let destination = path.to_str().context("non-UTF-8 deploy path")?;
        let parent = parent.to_str().context("non-UTF-8 deploy parent")?;
        let content = std::str::from_utf8(content).context("non-UTF-8 state content")?;
        let output = self
            .runner
            .run("mktemp", &["-p", parent, ".noctalia-state.XXXXXX"])?;
        if !output.success {
            let details = if output.stderr.trim().is_empty() {
                output.stdout.trim()
            } else {
                output.stderr.trim()
            };
            bail!("mktemp failed while staging installer state: {details}");
        }
        let temporary = output.stdout.trim();
        let temporary_path = Path::new(temporary);
        if temporary.is_empty()
            || temporary_path.parent() != Some(Path::new(parent))
            || !temporary_path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(".noctalia-state."))
        {
            bail!("mktemp returned an unsafe installer state path: {temporary}");
        }

        let result = (|| -> Result<()> {
            self.checked_stdin("tee", &["--", temporary], content)?;
            let mode = format!("{mode:o}");
            self.checked("chmod", &[&mode, "--", temporary])?;
            self.checked("mv", &["-fT", "--", temporary, destination])?;
            Ok(())
        })();

        if let Err(error) = result {
            return match self.checked("rm", &["-f", "--", temporary]) {
                Ok(()) => Err(error),
                Err(cleanup) => Err(error.context(format!(
                    "also failed to remove staged installer state {temporary}: {cleanup:#}"
                ))),
            };
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct DeployComponent {
    pub id: String,
    pub commit: String,
    pub staging_dir: PathBuf,
    pub inventory: StagingInventory,
}

struct Applied {
    target: PathBuf,
    backup: Option<PathBuf>,
    existed: bool,
    directory: bool,
}

pub fn save_install_profiles(
    state_path: &Path,
    profiles: &[String],
    writer: &dyn DeployWriter,
) -> Result<()> {
    let mut state = state::load(state_path)?.unwrap_or_default();
    state.profiles.extend(profiles.iter().cloned());
    state.profiles.sort();
    state.profiles.dedup();
    let content = toml::to_string_pretty(&state).context("serializing install selection state")?;
    writer
        .write_file(state_path, content.as_bytes(), 0o644)
        .with_context(|| format!("saving selected profiles to {}", state_path.display()))
}

pub fn deploy_components(
    root: &Path,
    components: &[DeployComponent],
    packages: &[String],
    distro: &str,
    state_path: &Path,
    writer: &dyn DeployWriter,
    dry_run: bool,
) -> Result<()> {
    deploy_components_with_metadata(
        root,
        components,
        Some(packages),
        Some(distro),
        state_path,
        writer,
        dry_run,
    )
}

pub fn deploy_components_preserving_host_state(
    root: &Path,
    components: &[DeployComponent],
    state_path: &Path,
    writer: &dyn DeployWriter,
    dry_run: bool,
) -> Result<()> {
    deploy_components_with_metadata(root, components, None, None, state_path, writer, dry_run)
}

fn deploy_components_with_metadata(
    root: &Path,
    components: &[DeployComponent],
    packages: Option<&[String]>,
    distro: Option<&str>,
    state_path: &Path,
    writer: &dyn DeployWriter,
    dry_run: bool,
) -> Result<()> {
    let mut state = state::load(state_path)?.unwrap_or_default();
    if let Some(distro) = distro {
        state.distro = distro.to_string();
    }
    if let Some(packages) = packages {
        state.packages = packages.to_vec();
    }
    let timestamp = timestamp()?;
    let backup_root = state_path
        .parent()
        .context("state path has no parent")?
        .join("backups")
        .join(&timestamp);
    let mut applied: Vec<Applied> = Vec::new();
    let mut tracked_directories = HashSet::new();

    let result = (|| -> Result<()> {
        for component in components {
            for file in &component.inventory.files {
                let relative = Path::new(&file.path);
                if relative.is_absolute()
                    || relative
                        .components()
                        .any(|part| !matches!(part, std::path::Component::Normal(_)))
                {
                    bail!("unsafe staged path '{}'", file.path);
                }
                let target = root.join(relative);
                if !target.starts_with(root) {
                    bail!("staged path escapes root: {}", target.display());
                }
                match file.kind {
                    StagedKind::Directory => {
                        if dry_run {
                            println!("  dir  {}", target.display());
                        } else {
                            track_missing_directories(
                                &target,
                                &mut applied,
                                &mut tracked_directories,
                            );
                            writer.create_dir(&target, file.mode)?;
                        }
                    }
                    StagedKind::File | StagedKind::Symlink => {
                        let existed = target.symlink_metadata().is_ok();
                        if existed && matches_staged_file(&target, file)? {
                            println!("  unchanged {}", target.display());
                            continue;
                        }
                        let backup = if existed {
                            let path = backup_root.join(&component.id).join(relative);
                            if !dry_run {
                                if let Some(parent) = path.parent() {
                                    writer.create_dir(parent, 0o755)?;
                                }
                                writer.copy(&target, &path)?;
                            }
                            Some(path)
                        } else {
                            None
                        };
                        if dry_run {
                            println!(
                                "  {}  {}",
                                if file.kind == StagedKind::File {
                                    "file"
                                } else {
                                    "link"
                                },
                                target.display()
                            );
                        } else {
                            if let Some(parent) = target.parent() {
                                track_missing_directories(
                                    parent,
                                    &mut applied,
                                    &mut tracked_directories,
                                );
                                writer.create_dir(parent, 0o755)?;
                            }
                            applied.push(Applied {
                                target: target.clone(),
                                backup: backup.clone(),
                                existed,
                                directory: false,
                            });
                            match file.kind {
                                StagedKind::File => writer.install_file(
                                    &component.staging_dir.join(relative),
                                    &target,
                                    file.mode,
                                )?,
                                StagedKind::Symlink => {
                                    let link =
                                        file.target.as_deref().context("symlink has no target")?;
                                    writer.symlink(Path::new(link), &target)?;
                                }
                                StagedKind::Directory => unreachable!(),
                            }
                        }
                    }
                }
            }
            state.components.insert(
                component.id.clone(),
                InstalledComponent {
                    commit: component.commit.clone(),
                    method: "source".to_string(),
                    files: component
                        .inventory
                        .files
                        .iter()
                        .map(|file| root.join(&file.path).display().to_string())
                        .collect(),
                    file_hashes: component
                        .inventory
                        .files
                        .iter()
                        .filter(|file| file.kind != StagedKind::Directory)
                        .map(|file| {
                            (
                                root.join(&file.path).display().to_string(),
                                file.sha256.clone(),
                            )
                        })
                        .collect(),
                },
            );
        }
        if !dry_run {
            let content = toml::to_string_pretty(&state).context("serializing installer state")?;
            let state_existed = state_path.symlink_metadata().is_ok();
            let state_backup = if state_existed {
                let backup = backup_root.join("installer-state.toml");
                if let Some(parent) = backup.parent() {
                    writer.create_dir(parent, 0o755)?;
                }
                writer.copy(state_path, &backup)?;
                Some(backup)
            } else {
                None
            };
            if let Some(parent) = state_path.parent() {
                track_missing_directories(parent, &mut applied, &mut tracked_directories);
            }
            applied.push(Applied {
                target: state_path.to_path_buf(),
                backup: state_backup,
                existed: state_existed,
                directory: false,
            });
            writer.write_file(state_path, content.as_bytes(), 0o644)?;
        }
        Ok(())
    })();

    match result {
        Ok(()) => Ok(()),
        Err(original) => {
            let mut rollback_errors = Vec::new();
            for item in applied.iter().rev() {
                let rollback = if item.directory {
                    writer.remove_dir(&item.target)
                } else if let Some(backup) = &item.backup {
                    writer
                        .remove_file(&item.target)
                        .and_then(|()| writer.copy(backup, &item.target))
                } else if !item.existed {
                    writer.remove_file(&item.target)
                } else {
                    Ok(())
                };
                if let Err(error) = rollback {
                    rollback_errors.push(format!("{}: {error:#}", item.target.display()));
                }
            }
            if rollback_errors.is_empty() {
                Err(original)
            } else {
                Err(original.context(format!(
                    "rollback was incomplete; manual recovery may be required: {}",
                    rollback_errors.join("; ")
                )))
            }
        }
    }
}

fn track_missing_directories(
    path: &Path,
    applied: &mut Vec<Applied>,
    tracked: &mut HashSet<PathBuf>,
) {
    let mut missing = path
        .ancestors()
        .filter(|ancestor| !ancestor.exists() && !tracked.contains(*ancestor))
        .map(Path::to_path_buf)
        .collect::<Vec<_>>();
    missing.reverse();
    for directory in missing {
        tracked.insert(directory.clone());
        applied.push(Applied {
            target: directory,
            backup: None,
            existed: false,
            directory: true,
        });
    }
}

fn matches_staged_file(path: &Path, staged: &crate::build::StagedFile) -> Result<bool> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => {
            return Err(error).with_context(|| format!("reading metadata for {}", path.display()))
        }
    };
    let digest = if metadata.file_type().is_symlink() {
        let target =
            fs::read_link(path).with_context(|| format!("reading symlink {}", path.display()))?;
        format!("{:x}", Sha256::digest(target.to_string_lossy().as_bytes()))
    } else if metadata.is_file() {
        let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        format!("{:x}", Sha256::digest(&bytes))
    } else {
        return Ok(false);
    };
    Ok(digest == staged.sha256)
}

pub fn record_new_packages(
    state_path: &Path,
    packages: &[String],
    distro: &str,
    writer: &dyn DeployWriter,
) -> Result<()> {
    if packages.is_empty() {
        return Ok(());
    }
    let existing = state::load(state_path)?;
    let created_for_package_managers = existing.is_none();
    let mut saved = existing.unwrap_or_default();
    if saved.schema == 0 {
        saved.schema = 1;
    }
    if saved.distro.is_empty() {
        saved.distro = distro.to_string();
    }
    if created_for_package_managers {
        saved.package_ownership_tracked = true;
    }
    let previous_len = saved.packages.len();
    saved.packages.extend(packages.iter().cloned());
    saved.packages.sort();
    saved.packages.dedup();
    if saved.packages.len() == previous_len {
        return Ok(());
    }
    let content = toml::to_string_pretty(&saved).context("serializing package ownership state")?;
    writer
        .write_file(state_path, content.as_bytes(), 0o644)
        .with_context(|| {
            format!(
                "recording new package ownership in {}",
                state_path.display()
            )
        })
}

pub fn mark_package_ownership_tracked(state_path: &Path, runner: &dyn Runner) -> Result<()> {
    let mut saved = state::load(state_path)?.unwrap_or_default();
    saved.package_ownership_tracked = true;
    let content = toml::to_string_pretty(&saved).context("serializing package ownership state")?;
    SudoWriter { runner }.write_file(state_path, content.as_bytes(), 0o644)
}

pub fn install_packages(
    distro: &DistroManifest,
    packages: &[String],
    runner: &dyn Runner,
) -> Result<Vec<String>> {
    if packages.is_empty() {
        return Ok(Vec::new());
    }
    if distro.package_manager != "apt" {
        bail!("unsupported package manager '{}'", distro.package_manager);
    }

    let mut newly_installed = Vec::new();
    for package in packages {
        let status = runner.run("dpkg-query", &["-W", "-f=${db:Status-Status}", package])?;
        if !status.success || status.stdout.trim() != "installed" {
            newly_installed.push(package.clone());
        }
    }

    let mut args: Vec<&str> = vec![
        "DEBIAN_FRONTEND=noninteractive",
        "apt-get",
        "install",
        "-y",
        "--no-install-recommends",
    ];
    args.extend(packages.iter().map(String::as_str));
    let install_result = runner.run("env", &args);
    let install_error = match install_result {
        Ok(output) if output.success => return Ok(newly_installed),
        Ok(output) => {
            let details = if output.stderr.trim().is_empty() {
                output.stdout.trim()
            } else {
                output.stderr.trim()
            };
            format!("package installation failed: {details}")
        }
        Err(error) => format!("package installation command could not run: {error:#}"),
    };

    if newly_installed.is_empty() {
        bail!(
            "{install_error}; no newly installed requested packages were identified for rollback"
        );
    }

    let mut rollback_args = vec!["purge", "-y", "--"];
    rollback_args.extend(newly_installed.iter().map(String::as_str));
    match runner.run("apt-get", &rollback_args) {
        Ok(output) if output.success => {
            bail!(
                "{install_error}; rolled back newly installed requested packages: {}",
                newly_installed.join(", ")
            );
        }
        Ok(output) => {
            let details = if output.stderr.trim().is_empty() {
                output.stdout.trim()
            } else {
                output.stderr.trim()
            };
            bail!("{install_error}; package rollback also failed: {details}. Manually inspect dpkg/apt state and packages: {}", newly_installed.join(", "));
        }
        Err(error) => {
            bail!("{install_error}; package rollback command could not run: {error:#}. Manually inspect dpkg/apt state and packages: {}", newly_installed.join(", "));
        }
    }
}

#[cfg(test)]
fn set_mode(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = fs::metadata(path)
        .with_context(|| format!("reading metadata for {}", path.display()))?
        .permissions();
    permissions.set_mode(mode);
    fs::set_permissions(path, permissions)
        .with_context(|| format!("setting mode on {}", path.display()))
}

fn timestamp() -> Result<String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("system clock is before Unix epoch")?
        .as_nanos();
    Ok(format!("{}-{nanos}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::StagedFile;
    use crate::process::CommandOutput;

    fn file(path: &str) -> StagedFile {
        StagedFile {
            path: path.to_string(),
            kind: StagedKind::File,
            mode: 0o644,
            size: 2,
            sha256: String::new(),
            target: None,
        }
    }

    fn component(staging: &Path) -> DeployComponent {
        DeployComponent {
            id: "umbriel".to_string(),
            commit: "a".repeat(40),
            staging_dir: staging.to_path_buf(),
            inventory: StagingInventory {
                component: "umbriel".to_string(),
                commit: "a".repeat(40),
                prefix: "/usr/local".to_string(),
                build_fingerprint: String::new(),
                files: vec![file("usr/local/bin/tool")],
            },
        }
    }

    #[test]
    fn record_new_packages_merges_without_changing_existing_ownership_metadata() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("state.toml");
        let mut original = state::State {
            schema: 1,
            distro: "debian-sid".into(),
            packages: vec!["curl".into()],
            profiles: vec!["terminal".into()],
            package_ownership_tracked: true,
            ..state::State::default()
        };
        original.components.insert(
            "umbriel".into(),
            InstalledComponent {
                commit: "a".repeat(40),
                method: "source".into(),
                files: vec!["/usr/local/bin/umbriel".into()],
                file_hashes: Default::default(),
            },
        );
        state::save(&path, &original).unwrap();

        record_new_packages(
            &path,
            &["nodejs".into(), "npm".into(), "nodejs".into()],
            "debian-sid",
            &DirectWriter,
        )
        .unwrap();

        let saved = state::load(&path).unwrap().unwrap();
        assert_eq!(saved.packages, vec!["curl", "nodejs", "npm"]);
        assert_eq!(saved.profiles, vec!["terminal"]);
        assert!(saved.package_ownership_tracked);
        assert!(saved.components.contains_key("umbriel"));
    }

    #[test]
    fn record_new_packages_creates_a_purge_safe_standalone_state() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("state.toml");

        record_new_packages(
            &path,
            &["flatpak".into(), "fuse3".into()],
            "debian-sid",
            &DirectWriter,
        )
        .unwrap();

        let saved = state::load(&path).unwrap().unwrap();
        assert_eq!(saved.schema, 1);
        assert_eq!(saved.distro, "debian-sid");
        assert_eq!(saved.packages, vec!["flatpak", "fuse3"]);
        assert!(saved.package_ownership_tracked);
    }

    #[test]
    fn private_component_deploy_preserves_host_distro_and_package_ownership() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("root");
        let staging = directory.path().join("staging");
        let state_path = directory.path().join("state/state.toml");
        fs::create_dir_all(staging.join("usr/local/bin")).unwrap();
        fs::write(staging.join("usr/local/bin/tool"), "private dependency").unwrap();

        let original = state::State {
            schema: 1,
            distro: "debian-sid".to_string(),
            packages: vec!["curl".to_string(), "nodejs".to_string()],
            package_ownership_tracked: true,
            ..state::State::default()
        };
        state::save(&state_path, &original).unwrap();

        deploy_components_preserving_host_state(
            &root,
            &[component(&staging)],
            &state_path,
            &DirectWriter,
            false,
        )
        .unwrap();

        let saved = state::load(&state_path).unwrap().unwrap();
        assert_eq!(saved.distro, "debian-sid");
        assert_eq!(saved.packages, vec!["curl", "nodejs"]);
        assert!(saved.package_ownership_tracked);
        assert!(saved.components.contains_key("umbriel"));
    }

    #[test]
    fn deploy_writes_files_and_state_with_direct_writer() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("root");
        let staging = directory.path().join("staging");
        let state = directory.path().join("state/state.toml");
        fs::create_dir_all(staging.join("usr/local/bin")).unwrap();
        fs::write(staging.join("usr/local/bin/tool"), "ok").unwrap();

        deploy_components(
            &root,
            &[component(&staging)],
            &["pkg".to_string()],
            "debian-sid",
            &state,
            &DirectWriter,
            false,
        )
        .unwrap();

        assert_eq!(
            fs::read_to_string(root.join("usr/local/bin/tool")).unwrap(),
            "ok"
        );
        let saved = state::load(&state).unwrap().unwrap();
        assert_eq!(saved.distro, "debian-sid");
        assert_eq!(saved.packages, vec!["pkg".to_string()]);
        assert_eq!(saved.components["umbriel"].commit, "a".repeat(40));
    }

    #[test]
    fn deploy_dry_run_does_not_touch_root() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("root");
        let staging = directory.path().join("staging");
        let state = directory.path().join("state/state.toml");
        fs::create_dir_all(staging.join("usr/local/bin")).unwrap();
        fs::write(staging.join("usr/local/bin/tool"), "ok").unwrap();

        deploy_components(
            &root,
            &[component(&staging)],
            &[],
            "debian-sid",
            &state,
            &DirectWriter,
            true,
        )
        .unwrap();
        assert!(!root.exists());
        assert!(!state.exists());
    }

    #[test]
    fn rollback_removes_directories_created_by_a_failed_deploy() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("root");
        let staging = directory.path().join("staging");
        fs::create_dir_all(staging.join("usr/local/bin")).unwrap();
        fs::write(staging.join("usr/local/bin/tool"), "ok").unwrap();

        let mut item = file("usr/local/bin");
        item.kind = StagedKind::Directory;
        item.mode = 0o755;
        item.size = 0;
        item.sha256.clear();
        let mut component = component(&staging);
        component.inventory.files.insert(0, item);

        let blocker = directory.path().join("state-parent");
        fs::write(&blocker, "not a directory").unwrap();
        let state = blocker.join("state.toml");

        let result = deploy_components(
            &root,
            &[component],
            &[],
            "debian-sid",
            &state,
            &DirectWriter,
            false,
        );

        assert!(result.is_err());
        assert!(!root.join("usr/local/bin").exists());
    }

    #[test]
    fn rollback_removes_implicit_parent_directories_created_for_files() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("root");
        let staging = directory.path().join("staging");
        fs::create_dir_all(staging.join("usr/local/bin")).unwrap();
        fs::write(staging.join("usr/local/bin/tool"), "ok").unwrap();

        let blocker = directory.path().join("state-parent");
        fs::write(&blocker, "not a directory").unwrap();
        let state = blocker.join("state.toml");

        let result = deploy_components(
            &root,
            &[component(&staging)],
            &[],
            "debian-sid",
            &state,
            &DirectWriter,
            false,
        );

        assert!(result.is_err());
        assert!(
            !root.exists(),
            "implicit parent directories must be rolled back"
        );
    }

    struct PartialInstallWriter;

    impl DeployWriter for PartialInstallWriter {
        fn create_dir(&self, path: &Path, mode: u32) -> Result<()> {
            DirectWriter.create_dir(path, mode)
        }

        fn install_file(&self, _: &Path, target: &Path, _: u32) -> Result<()> {
            fs::write(target, "partial write")?;
            bail!("injected partial file installation failure")
        }

        fn symlink(&self, target: &Path, link: &Path) -> Result<()> {
            DirectWriter.symlink(target, link)
        }

        fn copy(&self, source: &Path, target: &Path) -> Result<()> {
            DirectWriter.copy(source, target)
        }

        fn remove_file(&self, path: &Path) -> Result<()> {
            DirectWriter.remove_file(path)
        }

        fn remove_dir(&self, path: &Path) -> Result<()> {
            DirectWriter.remove_dir(path)
        }

        fn write_file(&self, path: &Path, content: &[u8], mode: u32) -> Result<()> {
            DirectWriter.write_file(path, content, mode)
        }
    }

    #[test]
    fn rollback_restores_existing_file_after_partial_install_failure() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("root");
        let target = root.join("usr/local/bin/tool");
        let staging = directory.path().join("staging");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::create_dir_all(staging.join("usr/local/bin")).unwrap();
        fs::write(&target, "original").unwrap();
        fs::write(staging.join("usr/local/bin/tool"), "new").unwrap();

        let result = deploy_components(
            &root,
            &[component(&staging)],
            &[],
            "debian-sid",
            &directory.path().join("state/state.toml"),
            &PartialInstallWriter,
            false,
        );

        assert!(result.is_err());
        assert_eq!(
            fs::read_to_string(&target).unwrap(),
            "original",
            "a partially written target must be restored from its pre-deploy backup"
        );
    }

    struct FailingStateWriter;

    impl DeployWriter for FailingStateWriter {
        fn create_dir(&self, path: &Path, mode: u32) -> Result<()> {
            DirectWriter.create_dir(path, mode)
        }

        fn install_file(&self, source: &Path, target: &Path, mode: u32) -> Result<()> {
            DirectWriter.install_file(source, target, mode)
        }

        fn symlink(&self, target: &Path, link: &Path) -> Result<()> {
            DirectWriter.symlink(target, link)
        }

        fn copy(&self, source: &Path, target: &Path) -> Result<()> {
            DirectWriter.copy(source, target)
        }

        fn remove_file(&self, path: &Path) -> Result<()> {
            DirectWriter.remove_file(path)
        }

        fn remove_dir(&self, path: &Path) -> Result<()> {
            DirectWriter.remove_dir(path)
        }

        fn write_file(&self, path: &Path, _: &[u8], _: u32) -> Result<()> {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, "partial")?;
            bail!("injected state write failure")
        }
    }

    #[test]
    fn rollback_removes_state_directories_created_before_a_failed_state_write() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("root");
        let staging = directory.path().join("staging");
        let state_parent = directory.path().join("state");
        let state = state_parent.join("state.toml");
        fs::create_dir_all(staging.join("usr/local/bin")).unwrap();
        fs::write(staging.join("usr/local/bin/tool"), "ok").unwrap();

        let result = deploy_components(
            &root,
            &[component(&staging)],
            &[],
            "debian-sid",
            &state,
            &FailingStateWriter,
            false,
        );

        assert!(result.is_err());
        assert!(!root.exists());
        assert!(!state.exists());
        assert!(!state_parent.exists());
    }

    #[test]
    fn rollback_restores_existing_state_after_a_partial_state_write() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("root");
        let staging = directory.path().join("staging");
        let state_parent = directory.path().join("state");
        let state_path = state_parent.join("state.toml");
        fs::create_dir_all(staging.join("usr/local/bin")).unwrap();
        fs::write(staging.join("usr/local/bin/tool"), "ok").unwrap();

        let original_state = state::State {
            schema: 1,
            distro: "previous-distro".to_string(),
            packages: vec!["keep-me".to_string()],
            ..state::State::default()
        };
        state::save(&state_path, &original_state).unwrap();
        let original_content = fs::read_to_string(&state_path).unwrap();

        let result = deploy_components(
            &root,
            &[component(&staging)],
            &[],
            "debian-sid",
            &state_path,
            &FailingStateWriter,
            false,
        );

        assert!(result.is_err());
        assert!(!root.exists());
        assert_eq!(fs::read_to_string(&state_path).unwrap(), original_content);
    }

    struct FakePackages;

    impl Runner for FakePackages {
        fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput> {
            if program == "dpkg-query" {
                return Ok(CommandOutput {
                    success: false,
                    code: Some(1),
                    stdout: String::new(),
                    stderr: "package is not installed".to_string(),
                });
            }
            assert_eq!(program, "env");
            assert_eq!(args[0], "DEBIAN_FRONTEND=noninteractive");
            assert_eq!(args[1], "apt-get");
            assert_eq!(args[2], "install");
            assert!(args.contains(&"pkg"));
            Ok(CommandOutput {
                success: true,
                code: Some(0),
                stdout: String::new(),
                stderr: String::new(),
            })
        }

        fn run_with_stdin(
            &self,
            _program: &str,
            _args: &[&str],
            _input: &str,
        ) -> Result<CommandOutput> {
            bail!("stdin is not used")
        }
    }

    struct FakePreinstalledPackages;

    impl Runner for FakePreinstalledPackages {
        fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput> {
            if program == "dpkg-query" {
                return Ok(CommandOutput {
                    success: true,
                    code: Some(0),
                    stdout: "installed\n".to_string(),
                    stderr: String::new(),
                });
            }
            assert_eq!(program, "env");
            assert!(args.contains(&"pkg"));
            Ok(CommandOutput {
                success: true,
                code: Some(0),
                stdout: String::new(),
                stderr: String::new(),
            })
        }

        fn run_with_stdin(
            &self,
            _program: &str,
            _args: &[&str],
            _input: &str,
        ) -> Result<CommandOutput> {
            bail!("stdin is not used")
        }
    }

    #[test]
    fn install_packages_does_not_track_preinstalled_packages() {
        let distro = DistroManifest {
            id: "debian-sid".to_string(),
            name: "Debian sid".to_string(),
            package_manager: "apt".to_string(),
            versions: Vec::new(),
            package_map: Default::default(),
            private_dependencies: Vec::new(),
            private_build_packages: Vec::new(),
        };
        let newly_installed =
            install_packages(&distro, &["pkg".to_string()], &FakePreinstalledPackages).unwrap();
        assert!(newly_installed.is_empty());
    }

    struct FakeFailedInstall {
        calls: std::sync::Mutex<Vec<Vec<String>>>,
    }

    impl Runner for FakeFailedInstall {
        fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput> {
            self.calls.lock().unwrap().push(
                std::iter::once(program.to_string())
                    .chain(args.iter().map(|arg| (*arg).to_string()))
                    .collect(),
            );
            let success = program == "apt-get" && args.first() == Some(&"purge");
            Ok(CommandOutput {
                success,
                code: Some(if success { 0 } else { 100 }),
                stdout: String::new(),
                stderr: if success {
                    String::new()
                } else {
                    "simulated apt failure".to_string()
                },
            })
        }

        fn run_with_stdin(
            &self,
            _program: &str,
            _args: &[&str],
            _input: &str,
        ) -> Result<CommandOutput> {
            bail!("stdin is not used")
        }
    }

    #[test]
    fn failed_apt_install_rolls_back_only_packages_that_were_not_preinstalled() {
        let distro = DistroManifest {
            id: "debian-sid".to_string(),
            name: "Debian sid".to_string(),
            package_manager: "apt".to_string(),
            versions: Vec::new(),
            package_map: Default::default(),
            private_dependencies: Vec::new(),
            private_build_packages: Vec::new(),
        };
        let runner = FakeFailedInstall {
            calls: std::sync::Mutex::new(Vec::new()),
        };

        assert!(install_packages(&distro, &["pkg".to_string()], &runner).is_err());
        let calls = runner.calls.lock().unwrap();
        assert!(calls
            .iter()
            .any(|call| call.first().map(String::as_str) == Some("apt-get")
                && call.get(1).map(String::as_str) == Some("purge")
                && call.iter().any(|arg| arg == "pkg")));
    }

    #[test]
    fn install_packages_uses_apt() {
        let distro = DistroManifest {
            id: "debian-sid".to_string(),
            name: "Debian sid".to_string(),
            package_manager: "apt".to_string(),
            versions: Vec::new(),
            package_map: Default::default(),
            private_dependencies: Vec::new(),
            private_build_packages: Vec::new(),
        };
        let newly_installed =
            install_packages(&distro, &["pkg".to_string()], &FakePackages).unwrap();
        assert_eq!(newly_installed, vec!["pkg".to_string()]);
    }
}

#[cfg(test)]
mod install_profile_state_tests {
    use super::{save_install_profiles, DirectWriter};
    use crate::state::{self, State};
    use std::fs;

    #[test]
    fn merges_newly_selected_profiles_without_losing_previous_selection() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("state.toml");
        let state = State {
            profiles: vec!["base".to_string()],
            ..State::default()
        };
        fs::write(&path, toml::to_string_pretty(&state).unwrap()).unwrap();

        save_install_profiles(&path, &["gaming".to_string()], &DirectWriter).unwrap();

        let saved = state::load(&path).unwrap().unwrap();
        assert_eq!(saved.profiles, vec!["base", "gaming"]);
    }
}

#[cfg(test)]
mod sudo_writer_tests {
    use super::{DeployWriter, SudoWriter};
    use crate::process::{CommandOutput, Runner};
    use anyhow::Result;
    use std::cell::RefCell;

    struct RecordingRunner {
        calls: RefCell<Vec<String>>,
        stdin: RefCell<Vec<(String, String)>>,
        fail_program: Option<&'static str>,
    }

    impl Runner for RecordingRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput> {
            self.calls.borrow_mut().push(
                std::iter::once(program)
                    .chain(args.iter().copied())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            let success = self.fail_program != Some(program);
            Ok(CommandOutput {
                success,
                code: Some(if success { 0 } else { 1 }),
                stdout: if program == "mktemp" {
                    "/var/lib/noctalia-setup/.noctalia-state.test\n".into()
                } else {
                    String::new()
                },
                stderr: if success {
                    String::new()
                } else {
                    format!("simulated {program} failure")
                },
            })
        }

        fn run_with_stdin(
            &self,
            program: &str,
            args: &[&str],
            input: &str,
        ) -> Result<CommandOutput> {
            self.stdin.borrow_mut().push((
                std::iter::once(program)
                    .chain(args.iter().copied())
                    .collect::<Vec<_>>()
                    .join(" "),
                input.to_string(),
            ));
            let success = self.fail_program != Some(program);
            Ok(CommandOutput {
                success,
                code: Some(if success { 0 } else { 1 }),
                stdout: String::new(),
                stderr: if success {
                    String::new()
                } else {
                    format!("simulated {program} failure")
                },
            })
        }
    }

    #[test]
    fn sudo_writer_stages_and_atomically_replaces_state_file() {
        let runner = RecordingRunner {
            calls: RefCell::new(Vec::new()),
            stdin: RefCell::new(Vec::new()),
            fail_program: None,
        };
        let writer = SudoWriter { runner: &runner };

        writer
            .write_file(
                std::path::Path::new("/var/lib/noctalia-setup/state.toml"),
                b"schema = 1\n",
                0o640,
            )
            .unwrap();

        let calls = runner.calls.borrow();
        assert!(calls
            .iter()
            .any(|call| { call == "mktemp -p /var/lib/noctalia-setup .noctalia-state.XXXXXX" }));
        assert!(calls
            .iter()
            .any(|call| { call == "chmod 640 -- /var/lib/noctalia-setup/.noctalia-state.test" }));
        assert!(calls.iter().any(|call| {
            call == "mv -fT -- /var/lib/noctalia-setup/.noctalia-state.test /var/lib/noctalia-setup/state.toml"
        }));
        assert_eq!(
            runner.stdin.borrow().as_slice(),
            &[(
                "tee -- /var/lib/noctalia-setup/.noctalia-state.test".into(),
                "schema = 1\n".into()
            )]
        );
    }

    #[test]
    fn sudo_writer_cleans_staged_file_when_atomic_replace_fails() {
        let runner = RecordingRunner {
            calls: RefCell::new(Vec::new()),
            stdin: RefCell::new(Vec::new()),
            fail_program: Some("chmod"),
        };
        let writer = SudoWriter { runner: &runner };

        let error = writer
            .write_file(
                std::path::Path::new("/var/lib/noctalia-setup/state.toml"),
                b"schema = 1\n",
                0o640,
            )
            .unwrap_err();

        assert!(format!("{error:#}").contains("simulated chmod failure"));
        let calls = runner.calls.borrow();
        assert!(calls
            .iter()
            .any(|call| { call == "rm -f -- /var/lib/noctalia-setup/.noctalia-state.test" }));
        assert!(!calls.iter().any(|call| call.starts_with("mv ")));
    }
}

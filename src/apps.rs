use crate::build::BUILD_JOBS;
use crate::process::Runner;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Deserialize)]
pub struct AppManifest {
    pub id: String,
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub packages: Vec<String>,
    #[serde(default)]
    pub packages_by_arch: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub apt_source: Option<String>,
    #[serde(default)]
    pub apt_key_file: Option<String>,
    #[serde(default)]
    pub apt_key_url: Option<String>,
    #[serde(default)]
    pub apt_key_fingerprint: Option<String>,
    #[serde(default)]
    pub source_url: Option<String>,
    #[serde(default)]
    pub git_ref: Option<String>,
    #[serde(default)]
    pub git_commit: Option<String>,
    #[serde(default)]
    pub prepare_command: Vec<String>,
    #[serde(default)]
    pub build_command: Vec<String>,
    #[serde(default)]
    pub cleanup_command: Vec<String>,
    #[serde(default)]
    pub install_requires_build: bool,
    #[serde(default)]
    pub min_build_space_gib: Option<u32>,
    #[serde(default)]
    pub min_build_inodes: Option<u64>,
    #[serde(default)]
    pub install_command: Vec<String>,
    #[serde(default)]
    pub post_install_command: Vec<String>,
    #[serde(default)]
    pub cargo_package: Option<String>,
    #[serde(default)]
    pub cargo_bin: Option<String>,
    #[serde(default)]
    pub flatpak_ref: Option<String>,
    #[serde(default)]
    pub flatpak_remote: Option<String>,
    #[serde(default)]
    pub appimage_url: Option<String>,
    #[serde(default)]
    pub appimage_sha256: Option<String>,
    #[serde(default)]
    pub appimage_url_by_arch: BTreeMap<String, String>,
    #[serde(default)]
    pub installer_url: Option<String>,
    #[serde(default)]
    pub installer_args: Vec<String>,
    #[serde(default)]
    pub deb_url_by_arch: BTreeMap<String, String>,
    #[serde(default)]
    pub npm_package: Option<String>,
    #[serde(default)]
    pub min_node_major: Option<u32>,
    #[serde(default)]
    pub verify_command: Vec<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct AppState {
    schema: u32,
    #[serde(default)]
    architecture: String,
    #[serde(default)]
    apps: BTreeMap<String, InstalledApp>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
struct InstalledApp {
    kind: String,
    version: String,
    reference: String,
    architecture: String,
    installed_at: String,
}

fn validate_id(id: &str) -> Result<()> {
    if id.is_empty()
        || id
            .bytes()
            .any(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')))
        || id == "."
        || id == ".."
    {
        bail!("invalid app id '{id}'");
    }
    Ok(())
}
fn output_ok(out: crate::process::CommandOutput, context: &str) -> Result<String> {
    if !out.success {
        let detail = if out.stderr.trim().is_empty() {
            out.stdout.trim()
        } else {
            out.stderr.trim()
        };
        bail!("{context}: {detail}");
    }
    Ok(out.stdout)
}
fn gui_polkit_enabled() -> bool {
    std::env::var_os("RICESHOWER_GUI_POLKIT").is_some()
}

fn run(runner: &dyn Runner, program: &str, args: &[&str], context: &str) -> Result<String> {
    if gui_polkit_enabled() {
        if program == "sudo" {
            let args = args.strip_prefix(&["-A"]).unwrap_or(args);
            let args = args.strip_prefix(&["--"]).unwrap_or(args);
            let mut polkit_args = vec!["--disable-internal-agent"];
            polkit_args.extend_from_slice(args);
            return output_ok(runner.run("pkexec", &polkit_args)?, context);
        }
        let shell_offset = if matches!(program, "sh" | "bash") {
            Some(0)
        } else if program == "env" {
            args.iter().position(|arg| matches!(*arg, "sh" | "bash"))
        } else {
            None
        };
        if let Some(shell_offset) = shell_offset {
            if let Some(index) = args[shell_offset..].iter().position(|arg| *arg == "-c") {
                let script_index = shell_offset + index + 1;
                if let Some(script) = args.get(script_index) {
                    let wrapped = format!(
                        "sudo() {{ if [ \"$1\" = \"--\" ]; then shift; fi; command pkexec --disable-internal-agent \"$@\"; }}\n{script}"
                    );
                    let mut wrapped_args = args.to_vec();
                    wrapped_args[script_index] = &wrapped;
                    return output_ok(runner.run(program, &wrapped_args)?, context);
                }
            }
        }
    }
    output_ok(runner.run(program, args)?, context)
}
fn architecture(runner: &dyn Runner) -> Result<String> {
    let arch = run(
        runner,
        "dpkg",
        &["--print-architecture"],
        "detecting Debian architecture",
    )?;
    let arch = arch.trim();
    if arch.is_empty() || !arch.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        bail!("dpkg returned invalid architecture '{arch}'");
    }
    Ok(arch.to_string())
}
fn home_state_path() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    Ok(PathBuf::from(home).join(".local/state/noctalia-setup/apps.toml"))
}
fn save_state(path: &Path, state: &AppState) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let content = toml::to_string_pretty(state).context("serializing app state")?;
    crate::atomic_file::write(path, content.as_bytes())
}
fn load_state(path: &Path) -> Result<AppState> {
    if !path.exists() {
        return Ok(AppState {
            schema: 1,
            ..AppState::default()
        });
    }
    let content =
        fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    toml::from_str(&content).with_context(|| format!("parsing {}", path.display()))
}
pub fn load(directory: &Path) -> Result<Vec<AppManifest>> {
    let mut apps = Vec::new();
    let mut seen = BTreeSet::new();
    for entry in fs::read_dir(directory)
        .with_context(|| format!("reading app catalog {}", directory.display()))?
    {
        let path = entry?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let text =
            fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        let app: AppManifest =
            toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        validate_id(&app.id)?;
        if !seen.insert(app.id.clone()) {
            bail!("duplicate app id '{}'", app.id);
        }
        if app.verify_command.iter().any(|part| part.trim().is_empty()) {
            bail!(
                "app '{}' has an empty verification command argument",
                app.id
            );
        }
        if app
            .prepare_command
            .iter()
            .any(|part| part.trim().is_empty())
        {
            bail!("app '{}' has an empty preparation command", app.id);
        }
        if app
            .post_install_command
            .iter()
            .any(|part| part.trim().is_empty())
        {
            bail!("app '{}' has an empty post-install command", app.id);
        }
        if let Some(key) = &app.apt_key_file {
            let key = Path::new(key);
            if key.is_absolute()
                || key
                    .components()
                    .any(|p| !matches!(p, std::path::Component::Normal(_)))
            {
                bail!("app '{}' has an unsafe key path", app.id);
            }
        }
        if app.kind == "appimage"
            && app
                .appimage_sha256
                .as_deref()
                .is_none_or(|s| s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            bail!(
                "app '{}' requires a valid 64-character appimage_sha256",
                app.id
            );
        }
        if app.kind == "desktop_deb"
            && !["amd64", "arm64"].iter().all(|arch| {
                app.deb_url_by_arch.get(*arch).is_some_and(|url| {
                    url == &format!(
                        "https://opencode.ai/update/api/latest/desktop/opencode/opencode-desktop-linux-{arch}.deb"
                    )
                })
            })
        {
            bail!(
                "desktop app '{}' requires official OpenCode .deb URLs for amd64 and arm64",
                app.id
            );
        }
        if app.kind == "npm_global"
            && (app.npm_package.as_deref() != Some("cf") || app.min_node_major != Some(22))
        {
            bail!(
                "npm app '{}' requires the official cf package and Node.js 22 minimum",
                app.id
            );
        }
        if app.kind == "upstream_installer" {
            let approved = match app.id.as_str() {
                "oh-my-pi" => {
                    app.installer_url.as_deref()
                        == Some("https://raw.githubusercontent.com/can1357/oh-my-pi/main/scripts/install.sh")
                        && app.installer_args == ["--source", "--ref", "main"]
                }
                "hermes-agent" => {
                    app.installer_url.as_deref()
                        == Some("https://hermes-agent.nousresearch.com/install.sh")
                        && app.installer_args == ["--channel", "main", "--non-interactive"]
                }
                "hermes-desktop" => {
                    app.installer_url.as_deref()
                        == Some("https://hermes-agent.nousresearch.com/install.sh")
                        && app.installer_args == ["--channel", "main", "--non-interactive", "--include-desktop"]
                }
                _ => false,
            };
            if !approved {
                bail!(
                    "upstream installer '{}' does not match a reviewed official installer contract",
                    app.id
                );
            }
        }
        if app.kind == "appimage_latest"
            && !["amd64", "arm64"].iter().all(|arch| {
                app.appimage_url_by_arch.get(*arch).is_some_and(|url| {
                    url == &format!(
                        "https://github.com/stablyai/orca/releases/latest/download/orca-linux{}.AppImage",
                        if *arch == "amd64" { "" } else { "-arm64" }
                    )
                })
            })
        {
            bail!("latest AppImage '{}' requires official Orca x64 and arm64 release URLs", app.id);
        }
        if app.kind == "source"
            && (app.source_url.is_none()
                || app
                    .git_commit
                    .as_deref()
                    .is_none_or(|s| s.len() != 40 || !s.bytes().all(|b| b.is_ascii_hexdigit()))
                || (app.prepare_command.is_empty() && app.build_command.is_empty())
                || app.install_command.is_empty())
        {
            bail!(
                "source app '{}' requires source_url, a full 40-character git_commit pin, preparation or build commands, and install commands",
                app.id
            );
        }
        apps.push(app);
    }
    apps.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(apps)
}
#[derive(Debug)]
struct AptSourceBackup {
    directory: String,
    list_path: String,
    list_existed: bool,
    key_path: Option<String>,
    key_existed: bool,
}

fn run_sudo(runner: &dyn Runner, args: &[&str], context: &str) -> Result<String> {
    let mut sudo_args = Vec::with_capacity(args.len() + 1);
    sudo_args.push("--");
    sudo_args.extend_from_slice(args);
    run(runner, "sudo", &sudo_args, context)
}

fn apt_path_exists(runner: &dyn Runner, path: &str) -> Result<bool> {
    let output = run(
        runner,
        "sudo",
        &[
            "--",
            "sh",
            "-c",
            "if [ -e \"$1\" ] || [ -L \"$1\" ]; then printf yes; fi",
            "sh",
            path,
        ],
        "checking existing APT configuration",
    )?;
    Ok(output.trim() == "yes")
}

fn remove_apt_backup(runner: &dyn Runner, backup: &AptSourceBackup) -> Result<()> {
    run_sudo(
        runner,
        &["rm", "-rf", "--", &backup.directory],
        "removing temporary APT configuration backup",
    )?;
    Ok(())
}

fn backup_apt_sources(
    runner: &dyn Runner,
    app_id: &str,
    list_path: &str,
    key_path: Option<&str>,
) -> Result<AptSourceBackup> {
    let list_existed = apt_path_exists(runner, list_path)?;
    let key_existed = match key_path {
        Some(path) => apt_path_exists(runner, path)?,
        None => false,
    };
    let template = format!("/var/tmp/noctalia-app-{app_id}-XXXXXX");
    let directory = run_sudo(
        runner,
        &["mktemp", "-d", &template],
        "creating temporary APT configuration backup",
    )?
    .trim()
    .to_string();
    let prefix = format!("/var/tmp/noctalia-app-{app_id}-");
    let suffix = directory.strip_prefix(&prefix).unwrap_or_default();
    if suffix.is_empty() || suffix.contains('/') {
        bail!("mktemp returned an unsafe APT backup path: {directory}");
    }

    let backup = AptSourceBackup {
        directory,
        list_path: list_path.to_string(),
        list_existed,
        key_path: key_path.map(str::to_string),
        key_existed,
    };
    let copy_result = (|| -> Result<()> {
        if backup.list_existed {
            let destination = format!("{}/source.list", backup.directory);
            run_sudo(
                runner,
                &["cp", "-a", "--", &backup.list_path, &destination],
                "backing up existing APT source list",
            )?;
        }
        if backup.key_existed {
            let source = backup
                .key_path
                .as_deref()
                .context("APT key backup path disappeared")?;
            let destination = format!("{}/key.gpg", backup.directory);
            run_sudo(
                runner,
                &["cp", "-a", "--", source, &destination],
                "backing up existing APT signing key",
            )?;
        }
        Ok(())
    })();
    if let Err(error) = copy_result {
        return match remove_apt_backup(runner, &backup) {
            Ok(()) => Err(error),
            Err(cleanup) => {
                bail!("{error:#}; also failed to remove incomplete APT backup: {cleanup:#}")
            }
        };
    }
    Ok(backup)
}

fn restore_apt_file(
    runner: &dyn Runner,
    path: &str,
    existed: bool,
    backup_file: &str,
    context: &str,
) -> Result<()> {
    run_sudo(
        runner,
        &["rm", "-f", "--", path],
        "removing installer-written APT configuration",
    )?;
    if existed {
        run_sudo(runner, &["cp", "-a", "--", backup_file, path], context)?;
    }
    Ok(())
}

fn restore_apt_sources(runner: &dyn Runner, backup: &AptSourceBackup) -> Result<()> {
    let mut failures = Vec::new();
    let source_backup = format!("{}/source.list", backup.directory);
    if let Err(error) = restore_apt_file(
        runner,
        &backup.list_path,
        backup.list_existed,
        &source_backup,
        "restoring previous APT source list",
    ) {
        failures.push(format!("{}: {error:#}", backup.list_path));
    }

    if let Some(key_path) = &backup.key_path {
        let key_backup = format!("{}/key.gpg", backup.directory);
        if let Err(error) = restore_apt_file(
            runner,
            key_path,
            backup.key_existed,
            &key_backup,
            "restoring previous APT signing key",
        ) {
            failures.push(format!("{key_path}: {error:#}"));
        }
    }

    if !failures.is_empty() {
        bail!(
            "APT configuration rollback failed; backup retained at {}: {}",
            backup.directory,
            failures.join("; ")
        );
    }
    remove_apt_backup(runner, backup)
}

fn apt_package_installed(runner: &dyn Runner, package: &str) -> Result<bool> {
    let output = runner.run("dpkg-query", &["-W", "-f=${db:Status-Abbrev}", package])?;
    Ok(output.success && output.stdout.trim_start().starts_with("ii"))
}

fn install_apt(
    directory: &Path,
    app: &AppManifest,
    arch: &str,
    dry_run: bool,
    runner: &dyn Runner,
) -> Result<String> {
    let packages = app.packages_by_arch.get(arch).unwrap_or(&app.packages);
    if packages.is_empty() {
        bail!("app '{}' has no package for architecture {arch}", app.id);
    }
    if dry_run {
        println!(
            "dry-run: apt install {}; architecture={arch}",
            packages.join(" ")
        );
        if app.apt_source.is_some() {
            println!("dry-run: configure APT source and key for {}", app.id);
        }
        return Ok("apt-managed".into());
    }

    if app.apt_key_file.is_some() && app.apt_key_url.is_some() {
        bail!(
            "app '{}' cannot set both apt_key_file and apt_key_url",
            app.id
        );
    }
    if app.apt_key_url.is_some() && app.apt_key_fingerprint.is_none() {
        bail!(
            "app '{}' requires apt_key_fingerprint with apt_key_url",
            app.id
        );
    }
    let key_source = if app.apt_source.is_some() {
        app.apt_key_file
            .as_ref()
            .map(|key_file| {
                let source = directory.join(key_file);
                if !source.is_file() {
                    bail!("APT key file does not exist: {}", source.display());
                }
                Ok(source)
            })
            .transpose()?
    } else {
        None
    };
    let mut previously_absent = Vec::new();
    for package in packages {
        if !apt_package_installed(runner, package)? {
            previously_absent.push(package.as_str());
        }
    }

    let mut source_backup = None;
    let mut package_install_attempted = false;
    let result = (|| -> Result<String> {
        if let Some(source) = &app.apt_source {
            run_sudo(
                runner,
                &["apt-get", "install", "-y", "gpg", "ca-certificates", "curl"],
                "installing APT prerequisites",
            )?;

            let list_path = format!("/etc/apt/sources.list.d/noctalia-{}.list", app.id);
            let key_path = (key_source.is_some() || app.apt_key_url.is_some()).then(|| {
                let extension = if app.apt_key_url.is_some() {
                    "asc"
                } else {
                    "gpg"
                };
                format!("/etc/apt/keyrings/{}.{}", app.id, extension)
            });
            source_backup = Some(backup_apt_sources(
                runner,
                &app.id,
                &list_path,
                key_path.as_deref(),
            )?);

            if key_source.is_some() || app.apt_key_url.is_some() {
                run_sudo(
                    runner,
                    &["install", "-d", "-m", "0755", "/etc/apt/keyrings"],
                    "creating APT keyring directory",
                )?;
                let destination = key_path
                    .as_deref()
                    .context("APT key destination is missing")?;
                if let Some(key_file) = &key_source {
                    let source_path = key_file.to_str().context("non-UTF8 APT key path")?;
                    run_sudo(
                        runner,
                        &["install", "-m", "0644", source_path, destination],
                        "installing APT signing key",
                    )?;
                } else if let Some(url) = &app.apt_key_url {
                    if !url.starts_with("https://") {
                        bail!("APT signing key URL must use HTTPS");
                    }
                    let temp_path = run(
                        runner,
                        "mktemp",
                        &["/tmp/noctalia-apt-key.XXXXXX"],
                        "creating temporary APT signing key file",
                    )?
                    .trim()
                    .to_string();
                    let download = run(
                        runner,
                        "curl",
                        &[
                            "--fail",
                            "--silent",
                            "--show-error",
                            "--location",
                            "--proto",
                            "=https",
                            "--tlsv1.2",
                            "--output",
                            &temp_path,
                            url,
                        ],
                        "downloading APT signing key",
                    );
                    if let Err(error) = download {
                        let _ = runner.run("rm", &["-f", "--", &temp_path]);
                        return Err(error);
                    }
                    let key_info = match run(
                        runner,
                        "gpg",
                        &["--batch", "--show-keys", "--with-colons", &temp_path],
                        "inspecting APT signing key",
                    ) {
                        Ok(info) => info,
                        Err(error) => {
                            let _ = runner.run("rm", &["-f", "--", &temp_path]);
                            return Err(error);
                        }
                    };
                    let expected = app
                        .apt_key_fingerprint
                        .as_deref()
                        .unwrap_or_default()
                        .replace(' ', "")
                        .to_ascii_uppercase();
                    let actual = key_info
                        .lines()
                        .filter(|line| line.starts_with("fpr:"))
                        .filter_map(|line| line.split(':').nth(9))
                        .map(|fingerprint| fingerprint.to_ascii_uppercase())
                        .find(|fingerprint| fingerprint == &expected);
                    if expected.is_empty() || actual.is_none() {
                        let _ = runner.run("rm", &["-f", "--", &temp_path]);
                        bail!(
                            "APT signing key fingerprint mismatch for '{}'; expected {}",
                            app.id,
                            expected
                        );
                    }
                    let install_result = run_sudo(
                        runner,
                        &["install", "-m", "0644", &temp_path, destination],
                        "installing verified APT signing key",
                    );
                    let _ = runner.run("rm", &["-f", "--", &temp_path]);
                    install_result?;
                }
            }

            let source = source.replace("arch=amd64", &format!("arch={arch}"));
            let mut tee_args = vec!["--", "tee", list_path.as_str()];
            let (tee_program, tee_args) = if gui_polkit_enabled() {
                tee_args.remove(0);
                let mut args = vec!["--disable-internal-agent"];
                args.extend(tee_args);
                ("pkexec", args)
            } else {
                ("sudo", tee_args)
            };
            let output = runner.run_with_stdin(tee_program, &tee_args, &format!("{source}\n"))?;
            output_ok(output, "writing APT source")?;
            run_sudo(runner, &["apt-get", "update"], "refreshing APT indexes")?;
        }

        let mut args = vec!["apt-get", "install", "-y", "--no-install-recommends"];
        args.extend(packages.iter().map(String::as_str));
        package_install_attempted = true;
        run_sudo(runner, &args, "installing APT application")?;

        let mut query = vec!["-W", "-f=${binary:Package}=${Version}"];
        query.extend(packages.iter().map(String::as_str));
        let versions = run(
            runner,
            "dpkg-query",
            &query,
            "recording installed APT package versions",
        )?;
        Ok(versions.trim().replace('\n', ", "))
    })();

    match result {
        Ok(version) => {
            if let Some(backup) = source_backup.take() {
                if let Err(error) = remove_apt_backup(runner, &backup) {
                    eprintln!(
                        "warning: application installed, but temporary APT backup {} could not be removed: {error:#}",
                        backup.directory
                    );
                }
            }
            Ok(version)
        }
        Err(error) => {
            let mut rollback_failures = Vec::new();
            if package_install_attempted && !previously_absent.is_empty() {
                let mut args = vec!["apt-get", "purge", "-y", "--"];
                args.extend(previously_absent.iter().copied());
                if let Err(rollback) = run_sudo(
                    runner,
                    &args,
                    "rolling back newly installed APT application packages",
                ) {
                    rollback_failures.push(format!("package rollback: {rollback:#}"));
                }
            }
            if let Some(backup) = source_backup.take() {
                if let Err(rollback) = restore_apt_sources(runner, &backup) {
                    rollback_failures.push(format!("APT source rollback: {rollback:#}"));
                }
            }
            if rollback_failures.is_empty() {
                Err(error)
            } else {
                bail!(
                    "{error:#}; additional rollback failures: {}",
                    rollback_failures.join("; ")
                );
            }
        }
    }
}
fn install_cargo(app: &AppManifest, dry_run: bool, runner: &dyn Runner) -> Result<String> {
    let url = app
        .source_url
        .as_deref()
        .context("cargo app requires source_url")?;
    let rev = app
        .git_commit
        .as_deref()
        .or(app.git_ref.as_deref())
        .context("cargo app requires pinned git_commit or git_ref")?;
    if dry_run {
        println!("dry-run: cargo install --git {url} --rev {rev}");
        return Ok(rev.into());
    }
    let mut args = vec!["install", "--git", url, "--rev", rev, "--locked", "--root"];
    let root = format!(
        "{}/.local/opt/noctalia-apps/{}",
        std::env::var("HOME")?,
        app.id
    );
    args.push(&root);
    if let Some(package) = &app.cargo_package {
        args.extend(["--package", package]);
    }
    if let Some(bin) = &app.cargo_bin {
        args.extend(["--bin", bin]);
    }
    run(runner, "cargo", &args, "installing Cargo application")?;
    Ok(rev.into())
}
fn install_flatpak(app: &AppManifest, dry_run: bool, runner: &dyn Runner) -> Result<String> {
    let reference = app
        .flatpak_ref
        .as_deref()
        .context("flatpak app requires flatpak_ref")?;
    let remote = app.flatpak_remote.as_deref().unwrap_or("flathub");
    if dry_run {
        println!("dry-run: flatpak install --user {remote} {reference}");
        return Ok(reference.into());
    }
    run(
        runner,
        "flatpak",
        &[
            "remote-add",
            "--user",
            "--if-not-exists",
            remote,
            "https://dl.flathub.org/repo/flathub.flatpakrepo",
        ],
        "configuring Flatpak remote",
    )?;
    run(
        runner,
        "flatpak",
        &["install", "--user", "-y", remote, reference],
        "installing Flatpak application",
    )?;
    Ok(reference.into())
}
fn install_appimage(
    app: &AppManifest,
    arch: &str,
    dry_run: bool,
    runner: &dyn Runner,
) -> Result<String> {
    let url = app
        .appimage_url
        .as_deref()
        .context("appimage app requires appimage_url")?;
    let sha = app
        .appimage_sha256
        .as_deref()
        .context("appimage app requires appimage_sha256")?;
    if dry_run {
        println!("dry-run: download {url}; verify SHA256 {sha}; atomically install to ~/.local/opt/noctalia-apps/{}.AppImage",app.id);
        return Ok(sha.into());
    }
    let root = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?)
        .join(".local/opt/noctalia-apps");
    fs::create_dir_all(&root)?;
    let dest = root.join(format!("{}.AppImage", app.id));
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let temporary = root.join(format!(
        ".{}.AppImage.{}-{nonce}.download",
        app.id,
        std::process::id()
    ));
    let temporary_path = temporary
        .to_str()
        .context("invalid temporary AppImage path")?;
    let result = (|| -> Result<()> {
        run(
            runner,
            "curl",
            &["-fL", "--retry", "3", url, "-o", temporary_path],
            "downloading AppImage",
        )?;
        let digest = run(
            runner,
            "sha256sum",
            &[temporary_path],
            "calculating AppImage SHA256",
        )?;
        let actual = digest
            .split_whitespace()
            .next()
            .context("sha256sum returned no digest")?;
        if !actual.eq_ignore_ascii_case(sha) {
            bail!("AppImage SHA256 mismatch: expected {sha}, got {actual}");
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temporary, fs::Permissions::from_mode(0o755))?;
        }
        fs::rename(&temporary, &dest)
            .with_context(|| format!("atomically replacing {}", dest.display()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result?;
    let _ = arch;
    Ok(sha.into())
}
fn upstream_installer_shell(app: &AppManifest) -> &'static str {
    if app.id.starts_with("hermes-") {
        "bash"
    } else {
        "sh"
    }
}

fn install_upstream_installer(
    app: &AppManifest,
    dry_run: bool,
    runner: &dyn Runner,
) -> Result<String> {
    let url = app
        .installer_url
        .as_deref()
        .context("upstream installer requires installer_url")?;
    let arguments = app.installer_args.join(" ");
    if dry_run {
        println!(
            "dry-run: download reviewed upstream installer for {} from {url} over HTTPS",
            app.id
        );
        println!(
            "dry-run: {} <downloaded-installer> {arguments}",
            upstream_installer_shell(app)
        );
        return Ok("upstream-main-source".into());
    }

    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    let build_tmp = preflight_source_build_storage(
        &home,
        &app.id,
        None,
        app.min_build_space_gib.unwrap_or(2).max(2),
        app.min_build_inodes.unwrap_or(10_000).max(10_000),
        false,
        runner,
    )?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let temp_dir = PathBuf::from(&build_tmp)
        .join(format!("upstream-installer-{}-{nonce}", std::process::id()));
    fs::create_dir(&temp_dir)?;
    let result = (|| -> Result<String> {
        let script = temp_dir.join("install.sh");
        let script_path = script.to_str().context("invalid upstream installer path")?;
        run(
            runner,
            "curl",
            &[
                "-fL",
                "--retry",
                "3",
                "--proto",
                "=https",
                "--tlsv1.2",
                url,
                "-o",
                script_path,
            ],
            "downloading reviewed upstream installer",
        )?;
        let mut args = vec![script_path];
        args.extend(app.installer_args.iter().map(String::as_str));
        let shell = upstream_installer_shell(app);
        let mut command = vec![
            format!("TMPDIR={build_tmp}"),
            format!("TMP={build_tmp}"),
            format!("TEMP={build_tmp}"),
            shell.to_string(),
        ];
        command.extend(args.into_iter().map(str::to_string));
        let command_args = command.iter().map(String::as_str).collect::<Vec<_>>();
        run(
            runner,
            "env",
            &command_args,
            "running reviewed upstream installer",
        )?;
        if app.id == "oh-my-pi" {
            let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
            let bun_root = std::env::var_os("BUN_INSTALL")
                .map(PathBuf::from)
                .unwrap_or_else(|| home.join(".bun"));
            let bun_omp = bun_root.join("bin/omp");
            let local_bin = home.join(".local/bin");
            let local_omp = local_bin.join("omp");
            if bun_omp.is_file() && !local_omp.exists() {
                fs::create_dir_all(&local_bin)?;
                #[cfg(unix)]
                std::os::unix::fs::symlink(&bun_omp, &local_omp)
                    .context("exposing omp on the standard user-local PATH for Orca")?;
            }
        }
        Ok("upstream-main-source".into())
    })();
    let cleanup = fs::remove_dir_all(&temp_dir);
    match (result, cleanup) {
        (Ok(version), Ok(())) => Ok(version),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error.into()),
    }
}

fn desktop_exec_path(path: &Path) -> Result<String> {
    let value = path.to_str().context("non-UTF8 Orca AppImage path")?;
    Ok(value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn verification_program(
    app: &AppManifest,
    home: &Path,
    bun_install: Option<&std::ffi::OsStr>,
) -> Result<String> {
    let mut program = app
        .verify_command
        .first()
        .context("application has no verification command")?
        .clone();
    if app.id == "oh-my-pi" {
        let bun_root = bun_install
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".bun"));
        let candidates = [home.join(".local/bin/omp"), bun_root.join("bin/omp")];
        if let Some(path) = candidates.iter().find(|path| path.is_file()) {
            program = path
                .to_str()
                .context("non-UTF8 omp executable path")?
                .to_string();
        }
    } else if app.id.starts_with("hermes-") && program == "hermes" {
        let candidate = home.join(".local/bin/hermes");
        if candidate.is_file() {
            program = candidate
                .to_str()
                .context("non-UTF8 Hermes executable path")?
                .to_string();
        }
    } else if app.kind == "source" && !program.contains('/') {
        let candidate = home.join(".local/bin").join(&program);
        if candidate.is_file() {
            program = candidate
                .to_str()
                .context("non-UTF8 app executable path")?
                .to_string();
        }
    }
    Ok(program)
}

fn verify_app_command(app: &AppManifest, runner: &dyn Runner) -> Result<()> {
    if app.verify_command.is_empty() {
        return Ok(());
    }
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    let bun_install = std::env::var_os("BUN_INSTALL");
    let program = verification_program(app, &home, bun_install.as_deref())?;
    let args = app.verify_command[1..]
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>();
    run(runner, &program, &args, "verifying installed application")?;
    Ok(())
}

fn validate_elf_appimage(path: &Path, arch: &str) -> Result<()> {
    let mut file = fs::File::open(path)?;
    let mut header = [0_u8; 20];
    use std::io::Read;
    file.read_exact(&mut header)
        .context("downloaded Orca file is empty or truncated")?;
    if &header[..4] != b"\x7fELF" || header[4] != 2 || header[5] != 1 {
        bail!("downloaded Orca AppImage is not a 64-bit little-endian ELF executable");
    }
    let machine = u16::from_le_bytes([header[18], header[19]]);
    let expected_machine = match arch {
        "amd64" => 62,
        "arm64" => 183,
        other => bail!("unsupported Orca AppImage architecture {other}"),
    };
    if machine != expected_machine {
        bail!("Orca AppImage architecture mismatch: expected {arch}, ELF machine is {machine}");
    }
    if fs::metadata(path)?.len() < 100 * 1024 * 1024 {
        bail!("downloaded Orca AppImage is unexpectedly small; refusing to replace an existing install");
    }
    Ok(())
}

fn install_latest_appimage(
    app: &AppManifest,
    arch: &str,
    dry_run: bool,
    runner: &dyn Runner,
) -> Result<String> {
    let url = app
        .appimage_url_by_arch
        .get(arch)
        .with_context(|| format!("{} has no official AppImage for {arch}", app.id))?;
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    let root = home.join(".local/opt/noctalia-apps");
    let destination = root.join("orca.AppImage");
    let desktop_dir = home.join(".local/share/applications");
    let desktop_file = desktop_dir.join("orca.desktop");
    if dry_run {
        println!("dry-run: install libfuse2t64 for the Orca AppImage runtime");
        println!("dry-run: download latest official Orca AppImage for {arch} from {url}");
        println!(
            "dry-run: validate ELF/AppImage payload, chmod 0755 and atomically install to {}",
            destination.display()
        );
        println!(
            "dry-run: create user desktop entry at {}",
            desktop_file.display()
        );
        println!("dry-run: Orca AppImage self-updates; oh-my-pi is a supported built-in agent");
        return Ok("latest-official-appimage".into());
    }

    run(
        runner,
        "sudo",
        &[
            "--",
            "apt-get",
            "install",
            "-y",
            "--no-install-recommends",
            "libfuse2t64",
        ],
        "installing the AppImage FUSE runtime",
    )?;
    fs::create_dir_all(&root)?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let temporary = root.join(format!(
        "orca.AppImage.download.{}-{nonce}",
        std::process::id()
    ));
    let temporary_path = temporary
        .to_str()
        .context("invalid temporary Orca AppImage path")?;
    let result = (|| -> Result<String> {
        run(
            runner,
            "curl",
            &[
                "-fL",
                "--retry",
                "3",
                "--proto",
                "=https",
                "--tlsv1.2",
                url,
                "-o",
                temporary_path,
            ],
            "downloading official Orca AppImage",
        )?;
        validate_elf_appimage(&temporary, arch)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&temporary, fs::Permissions::from_mode(0o755))?;
        }
        fs::create_dir_all(&desktop_dir)?;
        let temporary_desktop = desktop_dir.join(format!(
            ".orca.desktop.download.{}-{nonce}",
            std::process::id()
        ));
        let executable = desktop_exec_path(&destination)?;
        let entry = format!(
            "[Desktop Entry]\nType=Application\nName=Orca\nComment=AI coding agent workspace\nExec=\"{executable}\" %U\nTryExec=\"{executable}\"\nIcon=applications-development\nTerminal=false\nCategories=Development;IDE;Utility;\nStartupWMClass=Orca\n"
        );
        crate::atomic_file::write(&temporary_desktop, entry.as_bytes())?;
        replace_staged_files_transactionally(&[
            (temporary.as_path(), destination.as_path()),
            (temporary_desktop.as_path(), desktop_file.as_path()),
        ])?;
        Ok("latest-official-appimage".into())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn install_desktop_deb(
    app: &AppManifest,
    arch: &str,
    dry_run: bool,
    runner: &dyn Runner,
) -> Result<String> {
    let url = app
        .deb_url_by_arch
        .get(arch)
        .with_context(|| format!("{} has no official desktop package for {arch}", app.id))?;
    if dry_run {
        println!("dry-run: download official OpenCode Desktop .deb for {arch} from {url}");
        println!("dry-run: validate Debian package name, version and architecture");
        println!("dry-run: sudo apt-get install -y --no-install-recommends <downloaded .deb>");
        return Ok("latest-official-desktop".into());
    }

    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    let temporary_root = home.join(".cache/noctalia-setup/tmp/opencode-desktop");
    fs::create_dir_all(&temporary_root)?;
    check_source_storage_path(&temporary_root, &app.id, 512 * 1024, 5_000, runner)?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let temp_dir = temporary_root.join(format!("package-{}-{nonce}", std::process::id()));
    fs::create_dir(&temp_dir)?;
    let result = (|| -> Result<String> {
        let package = temp_dir.join(format!("opencode-desktop-{arch}.deb"));
        let package_path = package
            .to_str()
            .context("invalid temporary Debian package path")?;
        run(
            runner,
            "curl",
            &[
                "-fL",
                "--retry",
                "3",
                "--proto",
                "=https",
                "--tlsv1.2",
                url,
                "-o",
                package_path,
            ],
            "downloading official OpenCode Desktop package",
        )?;
        let package_name = run(
            runner,
            "dpkg-deb",
            &["--field", package_path, "Package"],
            "checking OpenCode Desktop package name",
        )?;
        let package_arch = run(
            runner,
            "dpkg-deb",
            &["--field", package_path, "Architecture"],
            "checking OpenCode Desktop package architecture",
        )?;
        let package_version = run(
            runner,
            "dpkg-deb",
            &["--field", package_path, "Version"],
            "checking OpenCode Desktop package version",
        )?;
        if package_name.trim() != "opencode" || package_arch.trim() != arch {
            bail!(
                "downloaded package identity mismatch: expected opencode/{arch}, got {}/{}",
                package_name.trim(),
                package_arch.trim()
            );
        }
        let package_version = package_version.trim();
        if package_version.is_empty() {
            bail!("OpenCode Desktop package has no version");
        }
        run(
            runner,
            "sudo",
            &[
                "--",
                "apt-get",
                "install",
                "-y",
                "--no-install-recommends",
                package_path,
            ],
            "installing OpenCode Desktop and Debian dependencies",
        )?;
        Ok(package_version.to_string())
    })();
    let cleanup = fs::remove_dir_all(&temp_dir);
    match (result, cleanup) {
        (Ok(version), Ok(())) => Ok(version),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error).context("removing temporary OpenCode Desktop package"),
    }
}
fn install_npm_global(
    app: &AppManifest,
    dry_run: bool,
    home: &Path,
    runner: &dyn Runner,
) -> Result<String> {
    let package = app
        .npm_package
        .as_deref()
        .context("npm app requires npm_package")?;
    let min_node_major = app
        .min_node_major
        .context("npm app requires min_node_major")?;
    let prefix = home.join(".local");
    let prefix_text = prefix.to_str().context("invalid local npm prefix")?;
    if dry_run {
        println!("dry-run: require Node.js >= {min_node_major} and npm");
        println!(
            "dry-run: npm install --global --prefix {prefix_text} --no-audit --no-fund {package}"
        );
        println!("dry-run: verify {}/bin/{package} --version", prefix_text);
        return Ok("latest-official-npm-package".into());
    }

    let node_version = run(runner, "node", &["--version"], "checking Node.js version")?;
    let normalized = node_version
        .trim()
        .strip_prefix('v')
        .unwrap_or(node_version.trim());
    let major = normalized
        .split('.')
        .next()
        .and_then(|value| value.parse::<u32>().ok())
        .context("could not parse the installed Node.js version")?;
    if major < min_node_major {
        bail!(
            "{} requires Node.js >= {}; detected {}. Upgrade Node.js from a Debian suite that provides a supported release before installing this app",
            app.name,
            min_node_major,
            node_version.trim()
        );
    }
    run(runner, "npm", &["--version"], "checking npm version")?;
    run(
        runner,
        "npm",
        &[
            "install",
            "--global",
            "--prefix",
            prefix_text,
            "--no-audit",
            "--no-fund",
            package,
        ],
        "installing the official npm package",
    )?;
    let executable = prefix.join("bin").join(package);
    let executable = executable.to_str().context("invalid npm executable path")?;
    let version = run(
        runner,
        executable,
        &["--version"],
        "verifying the installed Cloudflare cf CLI",
    )?;
    if version.trim().is_empty() {
        bail!("Cloudflare cf CLI returned an empty version string");
    }
    Ok(version.trim().to_string())
}

fn source_build_fingerprint(app: &AppManifest, url: &str, commit: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(app.id.as_bytes());
    digest.update([0]);
    digest.update(url.as_bytes());
    digest.update([0]);
    digest.update(commit.as_bytes());
    for recipe in &app.prepare_command {
        digest.update([0]);
        digest.update(b"prepare");
        digest.update([0]);
        digest.update(recipe.as_bytes());
    }
    for recipe in &app.build_command {
        digest.update([0]);
        digest.update(recipe.as_bytes());
    }
    for recipe in &app.cleanup_command {
        digest.update([0]);
        digest.update(b"cleanup");
        digest.update([0]);
        digest.update(recipe.as_bytes());
    }
    digest.update([u8::from(app.install_requires_build)]);
    format!("{:x}", digest.finalize())
}

fn lock_source_cache(home: &Path, app_id: &str) -> Result<fs::File> {
    validate_id(app_id)?;
    let lock_directory = home.join(".cache/noctalia-setup/locks");
    fs::create_dir_all(&lock_directory)?;
    let lock_path = lock_directory.join(format!("{app_id}.lock"));
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .with_context(|| format!("opening source cache lock {}", lock_path.display()))?;
    use std::os::fd::AsRawFd;
    let result = unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if result != 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::WouldBlock {
            bail!(
                "another RiceShower process is already installing or updating app '{app_id}'; retry after it finishes"
            );
        }
        return Err(error).with_context(|| format!("locking source cache for app '{app_id}'"));
    }
    Ok(lock)
}

fn install_source(
    app: &AppManifest,
    catalog_directory: &Path,
    dry_run: bool,
    runner: &dyn Runner,
) -> Result<String> {
    let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
    install_source_at(app, dry_run, runner, &home, catalog_directory)
}

fn parse_source_available_inodes(output: &str) -> Result<Option<u64>> {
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

fn check_source_storage_path(
    path: &Path,
    app_id: &str,
    minimum_kib: u64,
    minimum_inodes: u64,
    runner: &dyn Runner,
) -> Result<()> {
    let path_text = path.to_str().context("invalid source build storage path")?;
    let disk = run(
        runner,
        "df",
        &["-Pk", path_text],
        "checking source build disk capacity",
    )?;
    let available_kib = disk
        .lines()
        .last()
        .and_then(|line| line.split_whitespace().nth(3))
        .and_then(|value| value.parse::<u64>().ok())
        .context("could not parse available source build disk space")?;
    if available_kib < minimum_kib {
        bail!(
            "source build '{}' requires at least {} MiB free; found {} MiB on {}",
            app_id,
            minimum_kib / 1024,
            available_kib / 1024,
            path.display()
        );
    }
    let inodes = run(
        runner,
        "df",
        &["-Pi", path_text],
        "checking source build inode capacity",
    )?;
    if let Some(available) = parse_source_available_inodes(&inodes)? {
        if available < minimum_inodes {
            bail!(
                "source build '{}' requires at least {} free inodes; found {} on {}",
                app_id,
                minimum_inodes,
                available,
                path.display()
            );
        }
    }
    Ok(())
}

fn preflight_source_build_storage(
    home: &Path,
    app_id: &str,
    source_dir: Option<&Path>,
    minimum_gib: u32,
    minimum_inodes: u64,
    check_external_storage: bool,
    runner: &dyn Runner,
) -> Result<String> {
    validate_id(app_id)?;
    let cache_root = home.join(".cache/noctalia-setup");
    let directory = cache_root.join("tmp").join(app_id);
    fs::create_dir_all(&directory)?;
    let minimum_kib = u64::from(minimum_gib.max(2)) * 1024 * 1024;
    let mut paths = vec![cache_root, directory.clone()];
    if let Some(source_dir) = source_dir {
        paths.push(source_dir.to_path_buf());
    }
    for key in [
        "CARGO_HOME",
        "BUN_INSTALL",
        "GOCACHE",
        "GOMODCACHE",
        "UV_CACHE_DIR",
    ] {
        if let Some(value) = std::env::var_os(key) {
            let path = PathBuf::from(value);
            if !path.exists() {
                fs::create_dir_all(&path)?;
            }
            paths.push(path);
        }
    }
    for path in [
        home.join(".cargo"),
        home.join(".bun"),
        home.join(".npm"),
        home.join(".cache/uv"),
        home.join(".local/share/uv"),
        home.join(".cache/ccache"),
        home.join(".cache/pnpm"),
        home.join(".cache/yarn"),
        home.join(".cache/go-build"),
        home.join(".local/share/pnpm/store"),
        home.join(".hermes"),
    ] {
        if path.exists() {
            paths.push(path);
        }
    }
    if check_external_storage && app_id == "luna-translator" {
        let docker_root = run_sudo(
            runner,
            &["docker", "info", "--format", "{{.DockerRootDir}}"],
            "checking Docker image build storage",
        )?;
        let docker_root = docker_root.trim();
        let docker_path = Path::new(docker_root);
        if docker_root.is_empty() || !docker_path.is_absolute() || !docker_path.is_dir() {
            bail!("Docker returned an invalid DockerRootDir while checking Luna Translator build storage");
        }
        paths.push(docker_path.to_path_buf());
    }
    let mut seen = BTreeSet::new();
    for path in paths {
        if path.exists() && seen.insert(path.clone()) {
            check_source_storage_path(
                &path,
                app_id,
                minimum_kib,
                minimum_inodes.max(10_000),
                runner,
            )?;
        }
    }
    directory
        .to_str()
        .map(str::to_string)
        .context("invalid source build temporary path")
}

fn run_source_recipe(
    runner: &dyn Runner,
    temporary_directory: &str,
    recipe: &str,
    context: &str,
) -> Result<()> {
    let args = vec![
        format!("TMPDIR={temporary_directory}"),
        format!("TMP={temporary_directory}"),
        format!("TEMP={temporary_directory}"),
        format!("CARGO_BUILD_JOBS={BUILD_JOBS}"),
        format!("CMAKE_BUILD_PARALLEL_LEVEL={BUILD_JOBS}"),
        format!("MAKEFLAGS=-j{BUILD_JOBS}"),
        "sh".to_string(),
        "-eu".to_string(),
        "-c".to_string(),
        recipe.to_string(),
    ];
    let arguments = args.iter().map(String::as_str).collect::<Vec<_>>();
    run(runner, "env", &arguments, context)?;
    Ok(())
}

fn expand_source_recipe(recipe: &str, source: &str, catalog_directory: &Path) -> Result<String> {
    Ok(recipe.replace("{source}", source).replace(
        "{catalog}",
        catalog_directory
            .to_str()
            .context("invalid app catalog path")?,
    ))
}

fn run_source_cleanup(
    app: &AppManifest,
    source: &str,
    catalog_directory: &Path,
    temporary_directory: &str,
    runner: &dyn Runner,
) -> Result<()> {
    for recipe in &app.cleanup_command {
        let script = expand_source_recipe(recipe, source, catalog_directory)?;
        run_source_recipe(
            runner,
            temporary_directory,
            &script,
            "cleaning RiceShower-managed source build artifacts",
        )?;
    }
    Ok(())
}

fn install_source_at(
    app: &AppManifest,
    dry_run: bool,
    runner: &dyn Runner,
    home: &Path,
    catalog_directory: &Path,
) -> Result<String> {
    let url = app
        .source_url
        .as_deref()
        .context("source app requires source_url")?;
    let commit = app
        .git_commit
        .as_deref()
        .context("source app requires git_commit pin")?;
    let root = home.join(".cache/noctalia-setup/apps").join(&app.id);
    let root_text = root
        .to_str()
        .context("invalid source cache path (non-UTF-8)")?;
    if dry_run {
        println!(
            "dry-run: git clone --filter=blob:none --depth=1 {url}; checkout {commit}; execute preparation recipes; preflight and bound build storage; clean only declared generated outputs when rebuilding; reuse build cache when commit and recipe fingerprint match; execute install recipes"
        );
        return Ok(commit.into());
    }
    let _source_lock = lock_source_cache(home, &app.id)?;
    let minimum_gib = app.min_build_space_gib.unwrap_or(2).max(2);
    let minimum_inodes = app.min_build_inodes.unwrap_or(10_000).max(10_000);
    if !root.exists() {
        preflight_source_build_storage(
            home,
            &app.id,
            None,
            minimum_gib,
            minimum_inodes,
            false,
            runner,
        )?;
    }
    if let Some(parent) = root.parent() {
        fs::create_dir_all(parent)?;
    }
    if root.exists() {
        if !root.join(".git").is_dir() {
            bail!(
                "source cache path exists but is not a Git checkout: {}",
                root.display()
            );
        }
        let remote = run(
            runner,
            "git",
            &["-C", root_text, "remote", "get-url", "origin"],
            "checking cached source origin",
        )?;
        if remote.trim() != url {
            bail!(
                "cached source origin mismatch for '{}': expected {url}, got {}",
                app.id,
                remote.trim()
            );
        }
        let tracked_changes = runner.run("git", &["-C", root_text, "diff", "--quiet"])?;
        if !tracked_changes.success {
            bail!(
                "cached source '{}' has tracked local changes; refusing to overwrite them",
                app.id
            );
        }
        let staged_changes =
            runner.run("git", &["-C", root_text, "diff", "--cached", "--quiet"])?;
        if !staged_changes.success {
            bail!(
                "cached source '{}' has staged local changes; refusing to overwrite them",
                app.id
            );
        }
        run(
            runner,
            "git",
            &[
                "-C",
                root_text,
                "fetch",
                "--filter=blob:none",
                "--depth",
                "1",
                "origin",
                commit,
            ],
            "refreshing cached source commit",
        )?;
        run(
            runner,
            "git",
            &["-C", root_text, "checkout", "--detach", commit],
            "checking out pinned source commit",
        )?;
        run(
            runner,
            "git",
            &["-C", root_text, "reset", "--hard", commit],
            "resetting cached source to pinned commit",
        )?;
    } else {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let staged_root =
            root.with_file_name(format!(".{}-clone-{}-{nonce}", app.id, std::process::id()));
        let staged_text = staged_root
            .to_str()
            .context("invalid staged source clone path")?;
        if staged_root.exists() {
            bail!(
                "staged source clone path already exists; preserving it: {}",
                staged_root.display()
            );
        }
        let clone_result = (|| -> Result<()> {
            run(
                runner,
                "git",
                &[
                    "clone",
                    "--filter=blob:none",
                    "--depth",
                    "1",
                    "--no-checkout",
                    url,
                    staged_text,
                ],
                "cloning source app into an isolated staging directory",
            )?;
            run(
                runner,
                "git",
                &["-C", staged_text, "checkout", "--detach", commit],
                "checking out pinned source commit",
            )?;
            let staged_commit = run(
                runner,
                "git",
                &["-C", staged_text, "rev-parse", "HEAD"],
                "verifying staged source commit",
            )?;
            if staged_commit.trim() != commit {
                bail!(
                    "staged source checkout mismatch: expected {commit}, got {}",
                    staged_commit.trim()
                );
            }
            fs::rename(&staged_root, &root).with_context(|| {
                format!(
                    "activating staged source clone {} as {}",
                    staged_root.display(),
                    root.display()
                )
            })?;
            Ok(())
        })();
        if let Err(error) = clone_result {
            let cleanup = match fs::symlink_metadata(&staged_root) {
                Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
                    fs::remove_dir_all(&staged_root).map_err(anyhow::Error::from)
                }
                Ok(_) => fs::remove_file(&staged_root).map_err(anyhow::Error::from),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(error) => Err(anyhow::Error::from(error)),
            };
            return match cleanup {
                Ok(()) => Err(error).context(
                    "source clone failed; only the isolated partial clone was removed",
                ),
                Err(cleanup_error) => Err(error).context(format!(
                    "source clone failed and its staging directory could not be removed: {cleanup_error:#}"
                )),
            };
        }
    }
    let actual = run(
        runner,
        "git",
        &["-C", root_text, "rev-parse", "HEAD"],
        "verifying source commit",
    )?;
    if actual.trim() != commit {
        bail!(
            "source checkout mismatch: expected {commit}, got {}",
            actual.trim()
        );
    }

    let build_tmp_path = home.join(".cache/noctalia-setup/tmp").join(&app.id);
    fs::create_dir_all(&build_tmp_path)?;
    let build_tmp = build_tmp_path
        .to_str()
        .context("invalid source build temporary path")?
        .to_string();
    let fingerprint = source_build_fingerprint(app, url, commit);
    let marker = root.with_file_name(format!("{}.build-fingerprint", app.id));
    let cached = fs::read_to_string(&marker)
        .map(|value| value.trim() == fingerprint)
        .unwrap_or(false);

    if !cached {
        run_source_cleanup(app, root_text, catalog_directory, &build_tmp, runner)?;
        preflight_source_build_storage(
            home,
            &app.id,
            Some(&root),
            minimum_gib,
            minimum_inodes,
            false,
            runner,
        )?;
    } else {
        println!("reusing source build cache for {} at {}", app.id, commit);
    }

    for recipe in &app.prepare_command {
        let script = expand_source_recipe(recipe, root_text, catalog_directory)?;
        run_source_recipe(
            runner,
            &build_tmp,
            &script,
            "running source preparation recipe",
        )?;
    }

    if !cached {
        preflight_source_build_storage(
            home,
            &app.id,
            Some(&root),
            minimum_gib,
            minimum_inodes,
            true,
            runner,
        )?;
        for recipe in &app.build_command {
            let script = expand_source_recipe(recipe, root_text, catalog_directory)?;
            if let Err(error) =
                run_source_recipe(runner, &build_tmp, &script, "running source build recipe")
            {
                let cleanup =
                    run_source_cleanup(app, root_text, catalog_directory, &build_tmp, runner);
                return match cleanup {
                    Ok(()) => Err(error).context(
                        "source build failed; declared partial build artifacts were cleaned",
                    ),
                    Err(cleanup_error) => Err(error).context(format!(
                        "source build failed and cleanup was incomplete: {cleanup_error:#}"
                    )),
                };
            }
        }
        let temporary = marker.with_file_name(format!(
            "{}.build-fingerprint.{}.tmp",
            app.id,
            std::process::id()
        ));
        fs::write(&temporary, format!("{fingerprint}\n"))?;
        fs::rename(temporary, marker)?;
    }

    if app.install_requires_build {
        preflight_source_build_storage(
            home,
            &app.id,
            Some(&root),
            minimum_gib,
            minimum_inodes,
            true,
            runner,
        )?;
    }
    for recipe in &app.install_command {
        let script = expand_source_recipe(recipe, root_text, catalog_directory)?;
        run_source_recipe(runner, &build_tmp, &script, "running source install recipe")?;
    }
    Ok(commit.into())
}
fn run_post_install_commands(
    app: &AppManifest,
    catalog_directory: &Path,
    dry_run: bool,
    runner: &dyn Runner,
) -> Result<()> {
    for recipe in &app.post_install_command {
        let catalog = catalog_directory
            .to_str()
            .context("invalid app catalog path")?;
        let script = recipe.replace("{catalog}", catalog);
        if dry_run {
            println!("dry-run: post-install recipe for {}: {script}", app.id);
            continue;
        }
        run(
            runner,
            "sh",
            &["-eu", "-c", &script],
            "running application post-install recipe",
        )?;
    }
    Ok(())
}

pub fn install(directory: &Path, id: &str, dry_run: bool, runner: &dyn Runner) -> Result<()> {
    let app = load(directory)?
        .into_iter()
        .find(|a| a.id == id)
        .with_context(|| format!("unknown app '{id}'"))?;
    let arch = architecture(runner)?;
    println!("app: {} ({})", app.id, app.name);
    println!("  backend: {}; architecture: {}", app.kind, arch);
    let version = match app.kind.as_str() {
        "apt" => install_apt(directory, &app, &arch, dry_run, runner)?,
        "cargo" => install_cargo(&app, dry_run, runner)?,
        "flatpak" => install_flatpak(&app, dry_run, runner)?,
        "appimage" => install_appimage(&app, &arch, dry_run, runner)?,
        "appimage_latest" => install_latest_appimage(&app, &arch, dry_run, runner)?,
        "source" => install_source(&app, directory, dry_run, runner)?,
        "upstream_installer" => install_upstream_installer(&app, dry_run, runner)?,
        "desktop_deb" => install_desktop_deb(&app, &arch, dry_run, runner)?,
        "npm_global" => install_npm_global(
            &app,
            dry_run,
            Path::new(&std::env::var("HOME").context("HOME is not set")?),
            runner,
        )?,
        other => bail!("app '{}' uses unsupported kind '{other}'", app.id),
    };
    run_post_install_commands(&app, directory, dry_run, runner)?;
    if !dry_run && app.kind != "npm_global" {
        verify_app_command(&app, runner)?;
    }
    if !dry_run {
        let path = home_state_path()?;
        let mut state = load_state(&path)?;
        state.schema = 1;
        state.architecture = arch.clone();
        state.apps.insert(
            app.id.clone(),
            InstalledApp {
                kind: app.kind,
                version: version.clone(),
                reference: app
                    .git_commit
                    .or(app.git_ref)
                    .unwrap_or_else(|| version.clone()),
                architecture: arch,
                installed_at: format!("{:?}", std::time::SystemTime::now()),
            },
        );
        save_state(&path, &state)?;
        println!("installed: {}; version/reference: {}", app.id, version);
        println!("state: {}", path.display());
    }
    Ok(())
}
pub fn print(directory: &Path) -> Result<()> {
    for app in load(directory)? {
        println!("{:<28} {:<10} {}", app.id, app.kind, app.name);
        if !app.repo.is_empty() {
            println!("  repository: {}", app.repo);
        }
        if !app.packages.is_empty() {
            println!("  packages: {}", app.packages.join(", "));
        }
        if let Some(notes) = &app.notes {
            println!("  notes: {notes}");
        }
    }
    Ok(())
}
fn replace_staged_files_transactionally(files: &[(&Path, &Path)]) -> Result<()> {
    use std::collections::BTreeSet;
    use std::time::{SystemTime, UNIX_EPOCH};

    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let mut destinations = BTreeSet::new();
    let mut prepared: Vec<(PathBuf, PathBuf, PathBuf, PathBuf, bool, bool)> = Vec::new();

    let validation = (|| -> Result<()> {
        for (index, (staged, destination)) in files.iter().enumerate() {
            let metadata = fs::symlink_metadata(staged)
                .with_context(|| format!("checking staged file {}", staged.display()))?;
            if !metadata.file_type().is_file() {
                bail!("staged path is not a regular file: {}", staged.display());
            }
            if !destinations.insert(destination.to_path_buf()) {
                bail!(
                    "duplicate transactional destination: {}",
                    destination.display()
                );
            }
            if staged == destination {
                bail!(
                    "staged and destination paths must differ: {}",
                    staged.display()
                );
            }
            let parent = destination
                .parent()
                .filter(|path| !path.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            if !parent.is_dir() {
                bail!("destination directory does not exist: {}", parent.display());
            }
            let name = destination
                .file_name()
                .context("transaction destination has no file name")?
                .to_string_lossy();
            let suffix = format!("{}-{nonce}-{index}", std::process::id());
            let temporary = parent.join(format!(".{name}.riceshower-staged-{suffix}"));
            let backup = parent.join(format!(".{name}.riceshower-backup-{suffix}"));
            if temporary.exists() || backup.exists() {
                bail!(
                    "transaction temporary path already exists for {}",
                    destination.display()
                );
            }
            prepared.push((
                staged.to_path_buf(),
                destination.to_path_buf(),
                temporary,
                backup,
                false,
                false,
            ));
        }
        Ok(())
    })();

    if let Err(error) = validation {
        for (staged, _) in files {
            let _ = fs::remove_file(staged);
        }
        return Err(error);
    }

    for index in 0..prepared.len() {
        let (staged, _, temporary, _, _, _) = &prepared[index];
        if let Err(error) = fs::rename(staged, temporary) {
            if error.raw_os_error() == Some(libc::EXDEV) {
                if let Err(copy_error) = fs::copy(staged, temporary) {
                    for (source, _, path, _, _, _) in &prepared {
                        let _ = fs::remove_file(path);
                        let _ = fs::remove_file(source);
                    }
                    return Err(copy_error)
                        .with_context(|| format!("staging replacement for {}", staged.display()));
                }
                if let Err(permission_error) =
                    fs::set_permissions(temporary, fs::metadata(staged)?.permissions())
                {
                    for (source, _, path, _, _, _) in &prepared {
                        let _ = fs::remove_file(path);
                        let _ = fs::remove_file(source);
                    }
                    return Err(permission_error.into());
                }
                let _ = fs::remove_file(staged);
            } else {
                for (source, _, path, _, _, _) in &prepared {
                    let _ = fs::remove_file(path);
                    let _ = fs::remove_file(source);
                }
                return Err(error)
                    .with_context(|| format!("staging replacement for {}", staged.display()));
            }
        }
    }

    let mut failure = None;
    for (_, destination, temporary, backup, had_destination, installed) in &mut prepared {
        match fs::symlink_metadata(&*destination) {
            Ok(_) => {
                if let Err(error) = fs::rename(&*destination, &*backup) {
                    failure = Some(anyhow::Error::new(error).context(format!(
                        "backing up existing destination {}",
                        destination.display()
                    )));
                    break;
                }
                *had_destination = true;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                failure = Some(
                    anyhow::Error::new(error)
                        .context(format!("checking destination {}", destination.display())),
                );
                break;
            }
        }
        if let Err(error) = fs::rename(&*temporary, &*destination) {
            if *had_destination {
                let _ = fs::rename(&*backup, &*destination);
                *had_destination = false;
            }
            failure = Some(anyhow::Error::new(error).context(format!(
                "installing staged destination {}",
                destination.display()
            )));
            break;
        }
        *installed = true;
    }

    if let Some(error) = failure {
        let mut rollback_errors = Vec::new();
        for (_, destination, temporary, backup, had_destination, installed) in
            prepared.iter_mut().rev()
        {
            if *installed {
                if let Err(rollback) = fs::remove_file(&*destination) {
                    if rollback.kind() != std::io::ErrorKind::NotFound {
                        rollback_errors
                            .push(format!("removing {}: {rollback}", destination.display()));
                    }
                }
            }
            if *had_destination {
                if let Err(rollback) = fs::rename(&*backup, &*destination) {
                    rollback_errors.push(format!(
                        "restoring {} from {}: {rollback}",
                        destination.display(),
                        backup.display()
                    ));
                }
            }
            let _ = fs::remove_file(&*temporary);
        }
        if rollback_errors.is_empty() {
            return Err(error)
                .context("transactional file replacement failed; previous files restored");
        }
        bail!(
            "{error:#}; rollback was incomplete: {}",
            rollback_errors.join("; ")
        );
    }

    for (_, _, _, backup, had_destination, _) in &prepared {
        if *had_destination {
            let _ = fs::remove_file(backup);
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_cache_lock_rejects_parallel_installs_and_releases_after_drop() {
        let home = tempfile::tempdir().unwrap();
        let first = lock_source_cache(home.path(), "lock-test").unwrap();
        let second = lock_source_cache(home.path(), "lock-test");
        assert!(
            second.is_err(),
            "a second process must not mutate the same source checkout"
        );
        drop(first);
        assert!(lock_source_cache(home.path(), "lock-test").is_ok());
    }

    #[test]
    fn manifest_rejects_unpinned_source_and_unverified_appimage() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("bad.toml"),
            "id='bad'\nname='Bad'\nkind='source'\nsource_url='https://example.invalid/repo.git'\n",
        )
        .unwrap();
        assert!(load(dir.path()).is_err());
        fs::write(dir.path().join("bad.toml"),"id='bad'\nname='Bad'\nkind='appimage'\nappimage_url='https://example.invalid/app.AppImage'\n").unwrap();
        assert!(load(dir.path()).is_err());
    }
    struct DesktopDryRunRunner;

    impl Runner for DesktopDryRunRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<crate::process::CommandOutput> {
            if program == "dpkg" && args == ["--print-architecture"] {
                return Ok(crate::process::CommandOutput {
                    success: true,
                    code: Some(0),
                    stdout: "amd64\n".into(),
                    stderr: String::new(),
                });
            }
            anyhow::bail!("unexpected command: {program} {args:?}");
        }

        fn run_with_stdin(
            &self,
            program: &str,
            args: &[&str],
            _input: &str,
        ) -> Result<crate::process::CommandOutput> {
            anyhow::bail!("unexpected command: {program} {args:?}");
        }
    }

    #[test]
    fn opencode_desktop_dry_run_uses_the_pinned_source_build() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("apps");
        let app = load(&root)
            .unwrap()
            .into_iter()
            .find(|app| app.id == "opencode-desktop")
            .unwrap();
        assert_eq!(app.kind, "source");
        assert_eq!(
            app.git_commit.as_deref(),
            Some("6a441e6934d2f124e65394fa489f5650b2223859")
        );
        assert!(app
            .build_command
            .iter()
            .any(|command| command.contains("bun install --frozen-lockfile")));
        assert!(app
            .build_command
            .iter()
            .any(|command| command.contains("packages/cli build")));
        assert!(app
            .build_command
            .iter()
            .any(|command| command.contains("electron-builder --linux deb")));
        install(&root, "opencode-desktop", true, &DesktopDryRunRunner).unwrap();
    }

    #[test]
    fn oh_my_pi_dry_run_uses_the_official_source_installer() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("apps");
        install(&root, "oh-my-pi", true, &DesktopDryRunRunner).unwrap();
    }

    struct InstallerRecordingRunner {
        calls: std::cell::RefCell<Vec<(String, Vec<String>)>>,
    }

    impl Runner for InstallerRecordingRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<crate::process::CommandOutput> {
            self.calls.borrow_mut().push((
                program.to_string(),
                args.iter().map(|arg| arg.to_string()).collect(),
            ));
            let stdout = if program == "df" && args.first() == Some(&"-Pk") {
                "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/test 10000000 1 8388608 1% /home\n"
            } else if program == "df" && args.first() == Some(&"-Pi") {
                "Filesystem Inodes IUsed IFree IUse% Mounted on\n/dev/test 1000000 1 100000 1% /home\n"
            } else {
                ""
            };
            Ok(crate::process::CommandOutput {
                success: true,
                code: Some(0),
                stdout: stdout.to_string(),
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

    struct SourceCacheRunner {
        calls: std::cell::RefCell<Vec<(String, Vec<String>)>>,
        source_url: String,
        commit: String,
        available_kib: u64,
        available_inodes: u64,
    }

    impl Runner for SourceCacheRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<crate::process::CommandOutput> {
            self.calls.borrow_mut().push((
                program.to_string(),
                args.iter().map(|arg| arg.to_string()).collect(),
            ));
            if program == "git" && args.first() == Some(&"clone") {
                let clone_path = args.last().copied().context("clone path missing")?;
                let root = PathBuf::from(clone_path);
                fs::create_dir_all(root.join(".git"))?;
            }
            let stdout = if program == "git"
                && args
                    .windows(3)
                    .any(|window| window == ["remote", "get-url", "origin"])
            {
                self.source_url.clone()
            } else if program == "git" && args.contains(&"rev-parse") {
                self.commit.clone()
            } else if program == "df" && args.first() == Some(&"-Pk") {
                format!("Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/test 10000000 1 {} 1% /home\n", self.available_kib)
            } else if program == "df" && args.first() == Some(&"-Pi") {
                format!("Filesystem Inodes IUsed IFree IUse% Mounted on\n/dev/test 1000000 1 {} 1% /home\n", self.available_inodes)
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

    struct PartialCloneRunner {
        clone_path: std::cell::RefCell<Option<PathBuf>>,
    }

    impl Runner for PartialCloneRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<crate::process::CommandOutput> {
            if program == "df" && args.first() == Some(&"-Pk") {
                return Ok(crate::process::CommandOutput {
                    success: true,
                    code: Some(0),
                    stdout: "Filesystem 1024-blocks Used Available Capacity Mounted on\n/dev/test 10000000 1 8388608 1% /home\n".into(),
                    stderr: String::new(),
                });
            }
            if program == "df" && args.first() == Some(&"-Pi") {
                return Ok(crate::process::CommandOutput {
                    success: true,
                    code: Some(0),
                    stdout: "Filesystem Inodes IUsed IFree IUse% Mounted on\n/dev/test 1000000 1 100000 1% /home\n".into(),
                    stderr: String::new(),
                });
            }
            if program == "git" && args.first() == Some(&"clone") {
                let path = PathBuf::from(args.last().context("clone path missing")?);
                fs::create_dir_all(path.join(".git"))?;
                fs::write(path.join("partial-object"), b"interrupted clone")?;
                *self.clone_path.borrow_mut() = Some(path);
                return Ok(crate::process::CommandOutput {
                    success: false,
                    code: Some(128),
                    stdout: String::new(),
                    stderr: "simulated no space left on device".into(),
                });
            }
            Ok(crate::process::CommandOutput {
                success: true,
                code: Some(0),
                stdout: String::new(),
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

    fn saw_recipe(calls: &[(String, Vec<String>)], recipe: &str) -> bool {
        calls.iter().any(|(program, args)| {
            matches!(program.as_str(), "sh" | "env")
                && args.last().is_some_and(|value| value == recipe)
        })
    }

    #[test]
    fn source_app_build_cache_skips_unchanged_builds_but_repeats_install_recipes() {
        let source_url = "https://github.com/example/cache-test.git";
        let commit = "0123456789abcdef0123456789abcdef01234567";
        let app_text = format!(
            "id='cache-test'\nname='Cache test'\nkind='source'\nsource_url='{source_url}'\ngit_commit='{commit}'\nprepare_command=['prepare-step']\nbuild_command=['build-step']\ncleanup_command=['cleanup-step']\ninstall_command=['install-step']\n"
        );
        let mut app: AppManifest = toml::from_str(&app_text).unwrap();
        let home = std::env::temp_dir().join(format!(
            "riceshower-source-cache-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&home).unwrap();
        let runner = SourceCacheRunner {
            calls: std::cell::RefCell::new(Vec::new()),
            source_url: source_url.into(),
            commit: commit.into(),
            available_kib: 8 * 1024 * 1024,
            available_inodes: 100_000,
        };

        install_source_at(
            &app,
            false,
            &runner,
            &home,
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("apps"),
        )
        .unwrap();
        assert!(saw_recipe(&runner.calls.borrow(), "prepare-step"));
        assert!(saw_recipe(&runner.calls.borrow(), "cleanup-step"));
        assert!(saw_recipe(&runner.calls.borrow(), "build-step"));
        assert!(saw_recipe(&runner.calls.borrow(), "install-step"));
        {
            let calls = runner.calls.borrow();
            let cleanup_index = calls
                .iter()
                .position(|(program, args)| {
                    program == "env" && args.last().is_some_and(|value| value == "cleanup-step")
                })
                .unwrap();
            let preflight_index = calls
                .iter()
                .enumerate()
                .find(|(index, (program, _))| *index > cleanup_index && program == "df")
                .map(|(index, _)| index)
                .unwrap();
            let build_index = calls
                .iter()
                .position(|(program, args)| {
                    program == "env" && args.last().is_some_and(|value| value == "build-step")
                })
                .unwrap();
            assert!(cleanup_index < preflight_index);
            assert!(preflight_index < build_index);
        }

        runner.calls.borrow_mut().clear();
        install_source_at(
            &app,
            false,
            &runner,
            &home,
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("apps"),
        )
        .unwrap();
        assert!(saw_recipe(&runner.calls.borrow(), "prepare-step"));
        assert!(!saw_recipe(&runner.calls.borrow(), "cleanup-step"));
        assert!(!saw_recipe(&runner.calls.borrow(), "build-step"));
        assert!(saw_recipe(&runner.calls.borrow(), "install-step"));

        app.build_command = vec!["build-step-v2".into()];
        runner.calls.borrow_mut().clear();
        install_source_at(
            &app,
            false,
            &runner,
            &home,
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("apps"),
        )
        .unwrap();
        assert!(saw_recipe(&runner.calls.borrow(), "prepare-step"));
        assert!(saw_recipe(&runner.calls.borrow(), "build-step-v2"));
        assert!(saw_recipe(&runner.calls.borrow(), "install-step"));

        app.prepare_command = vec!["prepare-step-v2".into()];
        runner.calls.borrow_mut().clear();
        install_source_at(
            &app,
            false,
            &runner,
            &home,
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("apps"),
        )
        .unwrap();
        assert!(saw_recipe(&runner.calls.borrow(), "prepare-step-v2"));
        assert!(saw_recipe(&runner.calls.borrow(), "build-step-v2"));
        assert!(saw_recipe(&runner.calls.borrow(), "install-step"));
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn interrupted_source_clone_is_removed_without_poisoning_the_cache_path() {
        let source_url = "https://github.com/example/clone-recovery.git";
        let commit = "abcdef0123456789abcdef0123456789abcdef01";
        let app: AppManifest = toml::from_str(&format!(
            "id='clone-recovery'\nname='Clone recovery'\nkind='source'\nsource_url='{source_url}'\ngit_commit='{commit}'\nprepare_command=['prepare']\ninstall_command=['install']\n"
        ))
        .unwrap();
        let home = std::env::temp_dir().join(format!(
            "riceshower-source-clone-recovery-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&home).unwrap();
        let runner = PartialCloneRunner {
            clone_path: std::cell::RefCell::new(None),
        };
        let error = install_source_at(
            &app,
            false,
            &runner,
            &home,
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("apps"),
        )
        .unwrap_err();
        assert!(format!("{error:#}").contains("simulated no space left on device"));
        let source_root = home
            .join(".cache/noctalia-setup/apps")
            .join("clone-recovery");
        assert!(!source_root.exists());
        let staged = runner.clone_path.borrow().clone().unwrap();
        assert!(!staged.exists());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn source_build_preflight_rejects_low_disk_space_and_inode_capacity() {
        let home = std::env::temp_dir().join(format!(
            "riceshower-source-capacity-test-{}",
            std::process::id()
        ));
        fs::create_dir_all(&home).unwrap();
        let runner = SourceCacheRunner {
            calls: std::cell::RefCell::new(Vec::new()),
            source_url: String::new(),
            commit: String::new(),
            available_kib: 1024 * 1024,
            available_inodes: 100_000,
        };
        let error =
            preflight_source_build_storage(&home, "capacity-test", None, 2, 10_000, false, &runner)
                .unwrap_err()
                .to_string();
        assert!(error.contains("at least 2048 MiB free"));
        runner.calls.borrow_mut().clear();
        let runner = SourceCacheRunner {
            calls: std::cell::RefCell::new(Vec::new()),
            source_url: String::new(),
            commit: String::new(),
            available_kib: 8 * 1024 * 1024,
            available_inodes: 5_000,
        };
        let error =
            preflight_source_build_storage(&home, "capacity-test", None, 2, 10_000, false, &runner)
                .unwrap_err()
                .to_string();
        assert!(error.contains("at least 10000 free inodes"));
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn source_inode_parser_accepts_unsupported_marker_and_rejects_malformed_output() {
        assert_eq!(
            parse_source_available_inodes(
                "Filesystem Inodes IUsed IFree IUse% Mounted on\n/dev/test 1 1 - - /home\n"
            )
            .unwrap(),
            None
        );
        assert_eq!(
            parse_source_available_inodes(
                "Filesystem Inodes IUsed IFree IUse% Mounted on\n/dev/test 1 1 12000 1% /home\n"
            )
            .unwrap(),
            Some(12_000)
        );
        assert!(parse_source_available_inodes("Filesystem Inodes\n/dev/test invalid\n").is_err());
    }

    #[test]
    fn luna_source_preflight_skips_docker_before_prepare_phase() {
        let home = std::env::temp_dir().join(format!(
            "riceshower-luna-preflight-test-{}",
            std::process::id()
        ));
        fs::create_dir_all(&home).unwrap();
        let runner = SourceCacheRunner {
            calls: std::cell::RefCell::new(Vec::new()),
            source_url: String::new(),
            commit: String::new(),
            available_kib: 16 * 1024 * 1024,
            available_inodes: 100_000,
        };
        preflight_source_build_storage(&home, "luna-translator", None, 10, 10_000, false, &runner)
            .unwrap();
        assert!(
            !runner
                .calls
                .borrow()
                .iter()
                .any(|(program, _)| program == "sudo"),
            "Docker storage must be checked only after Docker is installed and prepared"
        );
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn cached_source_apps_reconcile_host_prerequisites_before_building() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("apps");
        let apps = load(&root).unwrap();
        for id in [
            "fcitx5-lotus",
            "gh-cli",
            "llama-cpp",
            "luna-translator",
            "neohtop",
            "opencode-desktop",
        ] {
            let app = apps.iter().find(|app| app.id == id).unwrap();
            assert!(
                app.prepare_command
                    .iter()
                    .any(|command| command.contains("apt-get install")),
                "source app '{id}' must reconcile host packages on every install"
            );
            assert!(
                !app.build_command
                    .iter()
                    .any(|command| command.contains("apt-get install")),
                "source app '{id}' must not hide host package setup inside the cached build"
            );
        }
        let luna = apps.iter().find(|app| app.id == "luna-translator").unwrap();
        assert!(
            luna.prepare_command
                .iter()
                .any(|command| command.contains("systemctl enable --now docker")),
            "Luna must ensure Docker is running even when its build is cached"
        );
        let harness = apps.iter().find(|app| app.id == "harness2").unwrap();
        assert!(
            harness
                .prepare_command
                .iter()
                .any(|command| command.contains("python install 3.12")),
            "Harness² must ensure its uv-managed Python exists before reinstalling the CLI"
        );
        let deepseek = apps
            .iter()
            .find(|app| app.id == "deepseek-harness-desktop")
            .unwrap();
        assert!(
            deepseek
                .prepare_command
                .iter()
                .any(|command| command.contains("Node.js ^24.22.3")),
            "DeepSeek Harness must check its Node runtime even on a cached source build"
        );
    }

    #[test]
    fn upstream_installer_shell_matches_the_script_contract() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("apps");
        let apps = load(&root).unwrap();
        for id in ["hermes-agent", "hermes-desktop"] {
            let app = apps.iter().find(|app| app.id == id).unwrap();
            assert_eq!(upstream_installer_shell(app), "bash");
        }
        let omp = apps.iter().find(|app| app.id == "oh-my-pi").unwrap();
        assert_eq!(upstream_installer_shell(omp), "sh");
    }

    #[test]
    fn hermes_official_installers_run_under_bash_with_main_channel_flags() {
        for id in ["hermes-agent", "hermes-desktop"] {
            let app = load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("apps"))
                .unwrap()
                .into_iter()
                .find(|app| app.id == id)
                .unwrap();
            let runner = InstallerRecordingRunner {
                calls: std::cell::RefCell::new(Vec::new()),
            };
            install_upstream_installer(&app, false, &runner).unwrap();
            let calls = runner.calls.borrow();
            let installer_args = calls
                .iter()
                .find(|(program, args)| {
                    program == "env"
                        && args.iter().any(|arg| arg == "bash")
                        && args.iter().any(|arg| arg.ends_with("/install.sh"))
                })
                .map(|(_, args)| args)
                .unwrap();
            assert!(installer_args.iter().any(|arg| arg.starts_with("TMPDIR=")));
            assert!(installer_args.iter().any(|arg| arg.starts_with("TMP=")));
            assert!(installer_args.iter().any(|arg| arg.starts_with("TEMP=")));
            assert!(installer_args.iter().any(|arg| arg == "--channel"));
            assert!(installer_args.iter().any(|arg| arg == "main"));
            assert!(installer_args.iter().any(|arg| arg == "--non-interactive"));
            assert_eq!(
                installer_args.iter().any(|arg| arg == "--include-desktop"),
                id == "hermes-desktop"
            );
            assert!(!calls.iter().any(|(program, _)| program == "sh"));
        }
    }

    #[test]
    fn agent_integrations_load_and_plan_from_the_app_catalog() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("apps");
        let manifests = load(&root).unwrap();
        for id in [
            "hermes-agent",
            "hermes-desktop",
            "harness2",
            "orca",
            "deepseek-harness-desktop",
        ] {
            assert!(
                manifests.iter().any(|app| app.id == id),
                "missing app manifest: {id}"
            );
            install(&root, id, true, &DesktopDryRunRunner).unwrap();
        }
        let deepseek = manifests
            .iter()
            .find(|app| app.id == "deepseek-harness-desktop")
            .unwrap();
        assert!(deepseek
            .notes
            .as_deref()
            .unwrap()
            .contains("no official Linux release package"));
        assert!(deepseek
            .prepare_command
            .iter()
            .any(|command| command.contains("24.22.3")));
    }

    #[test]
    fn orca_dry_run_selects_the_official_self_updating_appimage() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("apps");
        install(&root, "orca", true, &DesktopDryRunRunner).unwrap();
    }

    fn fake_elf_header(machine: u16) -> [u8; 20] {
        let mut header = [0_u8; 20];
        header[..4].copy_from_slice(b"\x7fELF");
        header[4] = 2;
        header[5] = 1;
        header[18..20].copy_from_slice(&machine.to_le_bytes());
        header
    }

    #[test]
    fn orca_appimage_rejects_non_elf_payloads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("orca.AppImage");
        fs::write(&path, b"HTML").unwrap();
        assert!(validate_elf_appimage(&path, "amd64").is_err());
    }

    #[test]
    fn orca_appimage_requires_a_realistic_payload_size() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("orca.AppImage");
        fs::write(&path, fake_elf_header(62)).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(100 * 1024 * 1024)
            .unwrap();
        assert!(validate_elf_appimage(&path, "amd64").is_ok());
    }

    #[test]
    fn orca_appimage_rejects_wrong_cpu_architecture() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("orca.AppImage");
        fs::write(&path, fake_elf_header(62)).unwrap();
        fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(100 * 1024 * 1024)
            .unwrap();
        assert!(validate_elf_appimage(&path, "arm64").is_err());
    }

    #[test]
    fn oh_my_pi_verification_finds_the_bun_global_executable() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("apps");
        let app = load(&root)
            .unwrap()
            .into_iter()
            .find(|app| app.id == "oh-my-pi")
            .unwrap();
        let home = tempfile::tempdir().unwrap();
        let bun_root = home.path().join(".bun");
        fs::create_dir_all(bun_root.join("bin")).unwrap();
        fs::write(bun_root.join("bin/omp"), b"test").unwrap();
        assert_eq!(
            verification_program(&app, home.path(), None).unwrap(),
            bun_root.join("bin/omp").to_str().unwrap()
        );
    }

    struct CloudflareRunner {
        node_version: &'static str,
        executable: String,
        commands: std::cell::RefCell<Vec<String>>,
    }

    impl Runner for CloudflareRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<crate::process::CommandOutput> {
            self.commands.borrow_mut().push(
                std::iter::once(program)
                    .chain(args.iter().copied())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            let stdout = if program == "node" && args == ["--version"] {
                self.node_version
            } else if program == "npm" && args == ["--version"] {
                "10.9.0"
            } else if program == "npm" && args.first() == Some(&"install") {
                ""
            } else if program == self.executable && args == ["--version"] {
                "cf 1.0.0"
            } else {
                anyhow::bail!("unexpected command: {program} {args:?}");
            };
            Ok(crate::process::CommandOutput {
                success: true,
                code: Some(0),
                stdout: format!("{stdout}\n"),
                stderr: String::new(),
            })
        }

        fn run_with_stdin(
            &self,
            program: &str,
            args: &[&str],
            _input: &str,
        ) -> Result<crate::process::CommandOutput> {
            anyhow::bail!("unexpected stdin command: {program} {args:?}");
        }
    }

    fn cloudflare_app() -> AppManifest {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("apps");
        load(&root)
            .unwrap()
            .into_iter()
            .find(|app| app.id == "cloudflare-cli")
            .unwrap()
    }

    #[test]
    fn cloudflare_cli_installs_in_user_prefix_and_verifies_the_binary() {
        let home = tempfile::tempdir().unwrap();
        let executable = home
            .path()
            .join(".local/bin/cf")
            .to_str()
            .unwrap()
            .to_string();
        let runner = CloudflareRunner {
            node_version: "v22.12.0",
            executable: executable.clone(),
            commands: std::cell::RefCell::new(Vec::new()),
        };
        let version = install_npm_global(&cloudflare_app(), false, home.path(), &runner).unwrap();
        assert_eq!(version, "cf 1.0.0");
        let commands = runner.commands.borrow();
        assert!(commands.iter().any(|command| {
            command
                == &format!(
                    "npm install --global --prefix {} --no-audit --no-fund cf",
                    home.path().join(".local").display()
                )
        }));
        assert!(commands
            .iter()
            .any(|command| command == &format!("{executable} --version")));
        assert!(!commands.iter().any(|command| command.starts_with("sudo ")));
    }

    #[test]
    fn cloudflare_cli_rejects_node_below_the_official_minimum_before_installing() {
        let home = tempfile::tempdir().unwrap();
        let executable = home
            .path()
            .join(".local/bin/cf")
            .to_str()
            .unwrap()
            .to_string();
        let runner = CloudflareRunner {
            node_version: "v20.19.0",
            executable,
            commands: std::cell::RefCell::new(Vec::new()),
        };
        let error = install_npm_global(&cloudflare_app(), false, home.path(), &runner).unwrap_err();
        assert!(error.to_string().contains("Node.js >= 22"));
        assert_eq!(
            runner.commands.borrow().as_slice(),
            &["node --version".to_string()]
        );
    }

    #[test]
    fn cloudflare_cli_dry_run_does_not_execute_external_commands() {
        let home = tempfile::tempdir().unwrap();
        let executable = home
            .path()
            .join(".local/bin/cf")
            .to_str()
            .unwrap()
            .to_string();
        let runner = CloudflareRunner {
            node_version: "v22.12.0",
            executable,
            commands: std::cell::RefCell::new(Vec::new()),
        };
        assert_eq!(
            install_npm_global(&cloudflare_app(), true, home.path(), &runner).unwrap(),
            "latest-official-npm-package"
        );
        assert!(runner.commands.borrow().is_empty());
    }

    #[test]
    fn app_manifest_loads_legacy_apt_entries() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("apt.toml"),"id='apt-app'\nname='APT app'\nkind='apt'\nrepo='https://example.invalid'\npackages=['pkg']\n").unwrap();
        assert_eq!(load(dir.path()).unwrap()[0].kind, "apt");
    }
    struct AptTransactionRunner {
        calls: std::cell::RefCell<Vec<String>>,
        fail_app_install: bool,
    }

    impl AptTransactionRunner {
        fn new(fail_app_install: bool) -> Self {
            Self {
                calls: std::cell::RefCell::new(Vec::new()),
                fail_app_install,
            }
        }
    }

    impl Runner for AptTransactionRunner {
        fn run(&self, program: &str, args: &[&str]) -> Result<crate::process::CommandOutput> {
            self.calls.borrow_mut().push(
                std::iter::once(program)
                    .chain(args.iter().copied())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            let is_app_install = program == "sudo" && args.contains(&"--no-install-recommends");
            let output = if program == "dpkg-query" {
                crate::process::CommandOutput {
                    success: false,
                    code: Some(1),
                    stdout: String::new(),
                    stderr: "package is not installed".into(),
                }
            } else if program == "sudo"
                && args.first() == Some(&"--")
                && args.get(1) == Some(&"mktemp")
            {
                crate::process::CommandOutput {
                    success: true,
                    code: Some(0),
                    stdout: "/var/tmp/noctalia-app-demo-test\n".into(),
                    stderr: String::new(),
                }
            } else if program == "sudo" && args.first() == Some(&"--") && args.get(1) == Some(&"sh")
            {
                crate::process::CommandOutput {
                    success: true,
                    code: Some(0),
                    stdout: String::new(),
                    stderr: String::new(),
                }
            } else if is_app_install && self.fail_app_install {
                crate::process::CommandOutput {
                    success: false,
                    code: Some(100),
                    stdout: String::new(),
                    stderr: "simulated apt package install failure".into(),
                }
            } else {
                crate::process::CommandOutput {
                    success: true,
                    code: Some(0),
                    stdout: String::new(),
                    stderr: String::new(),
                }
            };
            Ok(output)
        }

        fn run_with_stdin(
            &self,
            program: &str,
            args: &[&str],
            _input: &str,
        ) -> Result<crate::process::CommandOutput> {
            self.calls.borrow_mut().push(
                std::iter::once(program)
                    .chain(args.iter().copied())
                    .collect::<Vec<_>>()
                    .join(" "),
            );
            Ok(crate::process::CommandOutput {
                success: true,
                code: Some(0),
                stdout: String::new(),
                stderr: String::new(),
            })
        }
    }

    fn apt_transaction_app() -> AppManifest {
        AppManifest {
            id: "demo".into(),
            name: "Demo".into(),
            kind: "apt".into(),
            repo: String::new(),
            packages: vec!["example-cli".into()],
            packages_by_arch: BTreeMap::new(),
            apt_source: Some("deb [arch=amd64] https://example.invalid/debian stable main".into()),
            apt_key_file: Some("demo.gpg".into()),
            apt_key_url: None,
            apt_key_fingerprint: None,
            source_url: None,
            git_ref: None,
            git_commit: None,
            prepare_command: Vec::new(),
            build_command: Vec::new(),
            cleanup_command: Vec::new(),
            install_requires_build: false,
            min_build_space_gib: None,
            min_build_inodes: None,
            install_command: Vec::new(),
            post_install_command: Vec::new(),
            cargo_package: None,
            cargo_bin: None,
            flatpak_ref: None,
            flatpak_remote: None,
            appimage_url: None,
            appimage_sha256: None,
            appimage_url_by_arch: BTreeMap::new(),
            installer_url: None,
            installer_args: Vec::new(),
            deb_url_by_arch: BTreeMap::new(),
            npm_package: None,
            min_node_major: None,
            verify_command: Vec::new(),
            notes: None,
        }
    }

    #[test]
    fn apt_package_failure_restores_repository_files_and_purges_new_packages() {
        let directory = tempfile::tempdir().unwrap();
        fs::write(directory.path().join("demo.gpg"), b"test key").unwrap();
        let runner = AptTransactionRunner::new(true);

        let error = install_apt(
            directory.path(),
            &apt_transaction_app(),
            "amd64",
            false,
            &runner,
        )
        .unwrap_err();

        assert!(format!("{error:#}").contains("simulated apt package install failure"));
        let calls = runner.calls.borrow();
        assert!(calls
            .iter()
            .any(|call| { call == "sudo -- apt-get purge -y -- example-cli" }));
        assert!(calls
            .iter()
            .any(|call| { call == "sudo -- rm -f -- /etc/apt/sources.list.d/noctalia-demo.list" }));
        assert!(calls
            .iter()
            .any(|call| { call == "sudo -- rm -f -- /etc/apt/keyrings/demo.gpg" }));
        assert!(calls
            .iter()
            .any(|call| { call == "sudo -- rm -rf -- /var/tmp/noctalia-app-demo-test" }));
    }

    #[test]
    fn apt_key_is_validated_before_any_system_mutation() {
        let directory = tempfile::tempdir().unwrap();
        let runner = AptTransactionRunner::new(false);

        let error = install_apt(
            directory.path(),
            &apt_transaction_app(),
            "amd64",
            false,
            &runner,
        )
        .unwrap_err();

        assert!(error.to_string().contains("APT key file does not exist"));
        assert!(runner.calls.borrow().is_empty());
    }

    #[test]
    fn paired_appimage_install_restores_previous_files_when_desktop_commit_fails() {
        let directory = tempfile::tempdir().unwrap();
        let staged_image = directory.path().join("orca.new.AppImage");
        let missing_desktop = directory.path().join("orca.new.desktop");
        let installed_image = directory.path().join("orca.AppImage");
        let installed_desktop = directory.path().join("orca.desktop");

        fs::write(&staged_image, b"new image").unwrap();
        fs::write(&installed_image, b"old image").unwrap();
        fs::write(&installed_desktop, b"old desktop").unwrap();

        let error = replace_staged_files_transactionally(&[
            (staged_image.as_path(), installed_image.as_path()),
            (missing_desktop.as_path(), installed_desktop.as_path()),
        ])
        .unwrap_err();

        assert!(format!("{error:#}").contains("orca.new.desktop"));
        assert_eq!(fs::read(&installed_image).unwrap(), b"old image");
        assert_eq!(fs::read(&installed_desktop).unwrap(), b"old desktop");
        assert!(!staged_image.exists());
        assert!(!directory
            .path()
            .read_dir()
            .unwrap()
            .filter_map(|entry| entry.ok())
            .any(|entry| entry
                .file_name()
                .to_string_lossy()
                .contains("riceshower-backup")));
    }

    #[test]
    fn paired_appimage_install_replaces_both_files_and_removes_backups() {
        let directory = tempfile::tempdir().unwrap();
        let staged_image = directory.path().join("orca.new.AppImage");
        let staged_desktop = directory.path().join("orca.new.desktop");
        let installed_image = directory.path().join("orca.AppImage");
        let installed_desktop = directory.path().join("orca.desktop");

        fs::write(&staged_image, b"new image").unwrap();
        fs::write(&staged_desktop, b"new desktop").unwrap();
        fs::write(&installed_image, b"old image").unwrap();
        fs::write(&installed_desktop, b"old desktop").unwrap();

        replace_staged_files_transactionally(&[
            (staged_image.as_path(), installed_image.as_path()),
            (staged_desktop.as_path(), installed_desktop.as_path()),
        ])
        .unwrap();

        assert_eq!(fs::read(&installed_image).unwrap(), b"new image");
        assert_eq!(fs::read(&installed_desktop).unwrap(), b"new desktop");
        assert!(!staged_image.exists());
        assert!(!staged_desktop.exists());
        assert!(!directory
            .path()
            .read_dir()
            .unwrap()
            .filter_map(|entry| entry.ok())
            .any(|entry| entry
                .file_name()
                .to_string_lossy()
                .contains("riceshower-backup")));
    }
}

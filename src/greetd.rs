use crate::process::{Runner, SystemRunner};
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

const GREETD_CONFIG: &str = "/etc/greetd/config.toml";
const TMPFILES_CONFIG: &str = "/etc/tmpfiles.d/noctalia-greeter.conf";
const GREETER_STATE: &str = "/var/lib/noctalia-greeter";
const INSTALL_STATE: &str = "/var/lib/noctalia-setup/greeter.toml";
const BACKUP_DIR: &str = "/var/lib/noctalia-setup/greeter-backups";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct GreeterInstallState {
    schema: u32,
    config_backup: Option<String>,
    config_sha256: String,
    tmpfiles_backup: Option<String>,
    tmpfiles_sha256: String,
    previous_default_target: String,
    previous_display_manager: Option<String>,
}

fn content_hash(content: &[u8]) -> String {
    format!("{:x}", Sha256::digest(content))
}

fn path_hash(path: &str) -> Result<Option<String>> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if metadata.file_type().is_symlink() {
        let target = fs::read_link(path)?;
        return Ok(Some(content_hash(target.to_string_lossy().as_bytes())));
    }
    Ok(Some(content_hash(&fs::read(path)?)))
}

fn managed_hash_matches(actual: Option<&String>, expected: &str) -> bool {
    actual.is_some_and(|actual| actual == expected)
}

fn ensure_not_symlink(path: &str) -> Result<()> {
    if fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
        bail!("refusing to modify symlink at {path}");
    }
    Ok(())
}

fn load_install_state(runner: &dyn Runner) -> Result<Option<GreeterInstallState>> {
    let content = read_optional(runner, INSTALL_STATE)?;
    if content.trim().is_empty() {
        return Ok(None);
    }
    let state: GreeterInstallState = toml::from_str(&content)
        .with_context(|| format!("parsing Noctalia Greeter rollback state {INSTALL_STATE}"))?;
    if state.schema != 1 {
        bail!(
            "unsupported Noctalia Greeter rollback state schema {}",
            state.schema
        );
    }
    Ok(Some(state))
}

fn save_install_state(runner: &dyn Runner, state: &GreeterInstallState) -> Result<()> {
    checked(
        runner,
        "install",
        &["-d", "-m", "0755", "--", "/var/lib/noctalia-setup"],
    )?;
    let content =
        toml::to_string_pretty(state).context("serializing Noctalia Greeter rollback state")?;
    write_state_atomically(runner, INSTALL_STATE, &content)
}

fn write_state_atomically(runner: &dyn Runner, path: &str, content: &str) -> Result<()> {
    let destination = Path::new(path);
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("/"));
    let parent = parent
        .to_str()
        .context("non-UTF-8 Greeter state directory")?;
    let output = runner.run("mktemp", &["-p", parent, ".noctalia-greeter-state.XXXXXX"])?;
    if !output.success {
        bail!("staging {path} failed: {}", output.stderr.trim());
    }

    let temporary = output.stdout.trim();
    let temporary_path = Path::new(temporary);
    if temporary.is_empty()
        || temporary_path.parent() != Some(Path::new(parent))
        || !temporary_path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(".noctalia-greeter-state."))
    {
        bail!("mktemp returned an unsafe Greeter state path: {temporary}");
    }

    let result = (|| -> Result<()> {
        let output = runner.run_with_stdin("tee", &["--", temporary], content)?;
        if !output.success {
            bail!("writing staged {path} failed: {}", output.stderr.trim());
        }
        checked(runner, "chmod", &["0600", "--", temporary])?;
        checked(runner, "mv", &["-fT", "--", temporary, path])?;
        Ok(())
    })();

    if let Err(error) = result {
        return match checked(runner, "rm", &["-f", "--", temporary]) {
            Ok(()) => Err(error),
            Err(cleanup_error) => Err(error.context(format!(
                "also failed to remove staged Greeter state {temporary}: {cleanup_error:#}"
            ))),
        };
    }
    Ok(())
}

fn create_reconfiguration_backup_dir(runner: &dyn Runner) -> Result<String> {
    checked(runner, "install", &["-d", "-m", "0700", "--", BACKUP_DIR])?;
    let output = runner.run("mktemp", &["-d", "-p", BACKUP_DIR, "reconfigure.XXXXXXXX"])?;
    if !output.success {
        bail!(
            "creating Greeter reconfiguration snapshot failed: {}",
            output.stderr.trim()
        );
    }
    let directory = output.stdout.trim();
    let path = Path::new(directory);
    if directory.is_empty()
        || path.parent() != Some(Path::new(BACKUP_DIR))
        || !path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("reconfigure."))
    {
        bail!("mktemp returned an unsafe Greeter reconfiguration directory: {directory}");
    }
    Ok(directory.to_string())
}

fn backup_optional_file(
    runner: &dyn Runner,
    source: &str,
    destination: &str,
) -> Result<Option<String>> {
    if !Path::new(source).exists() {
        return Ok(None);
    }
    checked(runner, "cp", &["-a", "--", source, destination])?;
    Ok(Some(destination.to_string()))
}

fn save_reconfiguration_state(
    runner: &dyn Runner,
    directory: &str,
    state: &GreeterInstallState,
) -> Result<String> {
    let path = format!("{directory}/rollback.toml");
    let content = toml::to_string_pretty(state)
        .context("serializing Greeter reconfiguration rollback state")?;
    let output = runner.run_with_stdin("tee", &["--", &path], &content)?;
    if !output.success {
        bail!(
            "writing Greeter reconfiguration rollback state failed: {}",
            output.stderr.trim()
        );
    }
    checked(runner, "chmod", &["0600", "--", &path])?;
    Ok(path)
}

fn cleanup_reconfiguration_backup(
    runner: &dyn Runner,
    directory: &str,
    state_path: &str,
    state: &GreeterInstallState,
) -> Result<()> {
    let mut paths = vec![state_path.to_string()];
    if let Some(path) = &state.config_backup {
        paths.push(path.clone());
    }
    if let Some(path) = &state.tmpfiles_backup {
        paths.push(path.clone());
    }
    let mut args = vec!["-f", "--"];
    args.extend(paths.iter().map(String::as_str));
    checked(runner, "rm", &args)?;
    checked(runner, "rmdir", &["--", directory])
}

pub fn configure(runner: &dyn Runner, dry_run: bool) -> Result<()> {
    let session = find_program("noctalia-greeter-session")?
        .context("noctalia-greeter-session was not found after deploying Noctalia Greeter")?;
    ensure_not_symlink(GREETD_CONFIG)?;
    ensure_not_symlink(TMPFILES_CONFIG)?;
    let current = read_optional(runner, GREETD_CONFIG)?;
    let current_tmpfiles = read_optional(runner, TMPFILES_CONFIG)?;
    let greeter_user = configured_user(&current)?.unwrap_or(detect_greeter_user()?);
    let greeter_group = primary_group(&greeter_user)?;
    let updated = merge_default_session(&current, &session, &greeter_user)?;
    let tmpfiles = format!("d {GREETER_STATE} 0750 {greeter_user} {greeter_group} -\n");

    println!("greeter integration:");
    println!("  session: {session}");
    println!("  greetd user: {greeter_user}:{greeter_group}");
    println!("  config: {GREETD_CONFIG}");
    println!("  state: {GREETER_STATE}");
    println!("  service: greetd.service");
    println!("  boot target: graphical.target");

    if dry_run {
        println!("dry-run: would merge greetd config, prepare greeter state, switch display manager and enable greetd");
        return Ok(());
    }

    if !Path::new("/etc/pam.d/greetd").is_file() {
        bail!("greetd PAM configuration /etc/pam.d/greetd is missing; refusing to enable an incomplete login service");
    }

    let old_target = command_output(runner, "systemctl", &["get-default"])?;
    let current_dm = display_manager_unit(runner)?;
    let old_dm = current_dm.clone().filter(|unit| unit != "greetd.service");
    let previous_install_state = load_install_state(runner)?;
    let reconfiguring = previous_install_state.is_some();

    let mut install_state = if let Some(saved) = previous_install_state {
        saved
    } else {
        checked(runner, "install", &["-d", "-m", "0700", "--", BACKUP_DIR])?;
        let config_backup = backup_optional_file(
            runner,
            GREETD_CONFIG,
            &format!("{BACKUP_DIR}/greetd-config.original"),
        )?;
        let tmpfiles_backup = backup_optional_file(
            runner,
            TMPFILES_CONFIG,
            &format!("{BACKUP_DIR}/tmpfiles.original"),
        )?;
        GreeterInstallState {
            schema: 1,
            config_backup,
            config_sha256: String::new(),
            tmpfiles_backup,
            tmpfiles_sha256: String::new(),
            previous_default_target: old_target.clone(),
            previous_display_manager: old_dm.clone(),
        }
    };

    let mut reconfiguration_transaction: Option<(String, String, GreeterInstallState)> = None;
    if reconfiguring {
        let transaction_dir = create_reconfiguration_backup_dir(runner)?;
        let transaction_result = (|| -> Result<(String, GreeterInstallState)> {
            let config_backup = backup_optional_file(
                runner,
                GREETD_CONFIG,
                &format!("{transaction_dir}/greetd.current"),
            )?;
            let tmpfiles_backup = backup_optional_file(
                runner,
                TMPFILES_CONFIG,
                &format!("{transaction_dir}/tmpfiles.current"),
            )?;
            let transaction_state = reconfiguration_rollback_state(
                config_backup,
                tmpfiles_backup,
                &updated,
                &tmpfiles,
                &old_target,
                current_dm.clone(),
            );
            let transaction_state_path =
                save_reconfiguration_state(runner, &transaction_dir, &transaction_state)?;
            Ok((transaction_state_path, transaction_state))
        })();

        match transaction_result {
            Ok((transaction_state_path, transaction_state)) => {
                reconfiguration_transaction =
                    Some((transaction_dir, transaction_state_path, transaction_state));
            }
            Err(error) => {
                let cleanup = checked(runner, "rm", &["-rf", "--", &transaction_dir]);
                return match cleanup {
                    Ok(()) => Err(error).context(
                        "could not prepare a complete Greeter reconfiguration snapshot; no configuration was changed",
                    ),
                    Err(cleanup_error) => Err(error).context(format!(
                        "could not prepare a complete Greeter reconfiguration snapshot; cleanup of {transaction_dir} also failed: {cleanup_error:#}"
                    )),
                };
            }
        }
    } else {
        install_state.config_sha256 = content_hash(updated.as_bytes());
        install_state.tmpfiles_sha256 = content_hash(tmpfiles.as_bytes());
        save_install_state(runner, &install_state)?;
    }

    let configure_result = (|| -> Result<()> {
        if current != updated {
            if !Path::new(GREETD_CONFIG).exists() {
                checked(
                    runner,
                    "install",
                    &["-d", "-m", "0755", "--", "/etc/greetd"],
                )?;
            }
            write_file(runner, GREETD_CONFIG, &updated)?;
        }

        if current_tmpfiles != tmpfiles {
            checked(
                runner,
                "install",
                &["-d", "-m", "0755", "--", "/etc/tmpfiles.d"],
            )?;
            write_file(runner, TMPFILES_CONFIG, &tmpfiles)?;
        }

        checked(
            runner,
            "install",
            &[
                "-d",
                "-m",
                "0750",
                "-o",
                &greeter_user,
                "-g",
                &greeter_group,
                "--",
                GREETER_STATE,
            ],
        )?;
        checked(runner, "systemd-tmpfiles", &["--create", TMPFILES_CONFIG])?;

        if let Some(helper) = find_program("noctalia-greeter-apply-appearance")? {
            checked(
                runner,
                "env",
                &[
                    &format!("GREETER_USER={greeter_user}"),
                    &helper,
                    "--setup-system",
                ],
            )
            .context("initializing Noctalia Greeter system state")?;
        }

        if let Some(unit) = &old_dm {
            println!("  replacing display manager: {unit}");
            checked(runner, "systemctl", &["disable", unit])
                .with_context(|| format!("disabling previous display manager {unit}"))?;
        }

        if old_target != "graphical.target" {
            checked(runner, "systemctl", &["set-default", "graphical.target"])?;
        }
        checked(runner, "systemctl", &["enable", "greetd.service"])?;

        let selected_dm = display_manager_unit(runner).ok().flatten();
        if !is_greetd_display_manager(selected_dm.as_deref()) {
            bail!(
                "greetd was enabled but display-manager.service does not resolve to greetd.service (detected: {}). Check the installed Debian greetd package version and systemd unit aliases",
                selected_dm.as_deref().unwrap_or("not configured")
            );
        }

        install_state.config_sha256 = content_hash(updated.as_bytes());
        install_state.tmpfiles_sha256 = content_hash(tmpfiles.as_bytes());
        save_install_state(runner, &install_state)?;
        Ok(())
    })();

    if let Err(error) = configure_result {
        let rollback_result =
            if let Some((transaction_dir, transaction_state_path, transaction_state)) =
                reconfiguration_transaction.as_ref()
            {
                rollback_failed_configuration_with_paths(
                    runner,
                    transaction_state,
                    GREETD_CONFIG,
                    TMPFILES_CONFIG,
                    transaction_state_path,
                    transaction_dir,
                )
            } else {
                rollback_failed_configuration(runner, &install_state)
            };

        return match rollback_result {
            Ok(false) => Err(error).context(
                "Noctalia Greeter configuration failed; the previous working configuration and boot settings were restored",
            ),
            Ok(true) => Err(error).context(
                "Noctalia Greeter configuration failed; user-modified files were preserved and rollback metadata was retained",
            ),
            Err(rollback_error) => Err(error).context(format!(
                "Noctalia Greeter configuration failed and automatic rollback was incomplete: {rollback_error:#}; rollback metadata was retained"
            )),
        };
    }

    if let Some((transaction_dir, transaction_state_path, transaction_state)) =
        reconfiguration_transaction.as_ref()
    {
        if let Err(error) = cleanup_reconfiguration_backup(
            runner,
            transaction_dir,
            transaction_state_path,
            transaction_state,
        ) {
            eprintln!(
                "warning: Greeter reconfiguration succeeded, but temporary rollback snapshot cleanup failed at {transaction_dir}: {error:#}"
            );
        }
    }

    println!(
        "Noctalia Greeter configured; greetd is the selected display manager for the next boot."
    );
    Ok(())
}

pub fn has_install_state() -> bool {
    Path::new(INSTALL_STATE).is_file()
}

pub fn unconfigure(runner: &dyn Runner) -> Result<bool> {
    let Some(saved) = load_install_state(runner)? else {
        if is_greetd_display_manager(display_manager_unit(runner)?.as_deref()) {
            bail!("greetd is the selected display manager, but no Noctalia rollback record exists; refusing to remove its session files. Restore the previous display manager manually first");
        }
        return Ok(false);
    };

    let mut failures = Vec::new();
    let selected_greetd = is_greetd_display_manager(display_manager_unit(runner)?.as_deref());
    let greetd_enabled = runner
        .run("systemctl", &["is-enabled", "greetd.service"])
        .is_ok_and(|output| output.success && output.stdout.trim() == "enabled");
    if selected_greetd || greetd_enabled {
        if let Err(error) = checked(runner, "systemctl", &["disable", "greetd.service"]) {
            failures.push(format!("disabling greetd: {error:#}"));
        }
    }
    if selected_greetd {
        if let Some(unit) = &saved.previous_display_manager {
            if let Err(error) = checked(runner, "systemctl", &["enable", unit]) {
                failures.push(format!("restoring display manager {unit}: {error:#}"));
            }
        }
        let current_target =
            command_output(runner, "systemctl", &["get-default"]).unwrap_or_default();
        if current_target == "graphical.target"
            && !saved.previous_default_target.is_empty()
            && saved.previous_default_target != current_target
        {
            if let Err(error) = checked(
                runner,
                "systemctl",
                &["set-default", &saved.previous_default_target],
            ) {
                failures.push(format!("restoring default target: {error:#}"));
            }
        }
    }
    if let Err(error) = checked(runner, "systemctl", &["daemon-reload"]) {
        failures.push(format!("reloading systemd units: {error:#}"));
    }

    let preserved = match restore_unconfigure_files_with_paths(
        runner,
        &saved,
        GREETD_CONFIG,
        TMPFILES_CONFIG,
        INSTALL_STATE,
        BACKUP_DIR,
    ) {
        Ok(preserved) => preserved,
        Err(error) => {
            failures.push(format!("restoring Greeter configuration files: {error:#}"));
            false
        }
    };

    if !failures.is_empty() {
        bail!(
            "Noctalia Greeter rollback incomplete: {}",
            failures.join("; ")
        );
    }
    if preserved {
        println!("greeter rollback: user-modified configuration was preserved; rollback metadata retained");
        return Ok(true);
    }

    cleanup_unconfigure_state_with_paths(runner, &saved, INSTALL_STATE, BACKUP_DIR)?;
    println!("greeter rollback: restored previous display manager and configuration");
    Ok(false)
}

fn reconfiguration_rollback_state(
    config_backup: Option<String>,
    tmpfiles_backup: Option<String>,
    next_config: &str,
    next_tmpfiles: &str,
    previous_default_target: &str,
    previous_display_manager: Option<String>,
) -> GreeterInstallState {
    GreeterInstallState {
        schema: 1,
        config_backup,
        config_sha256: content_hash(next_config.as_bytes()),
        tmpfiles_backup,
        tmpfiles_sha256: content_hash(next_tmpfiles.as_bytes()),
        previous_default_target: previous_default_target.to_string(),
        previous_display_manager,
    }
}

fn rollback_failed_configuration(runner: &dyn Runner, state: &GreeterInstallState) -> Result<bool> {
    rollback_failed_configuration_with_paths(
        runner,
        state,
        GREETD_CONFIG,
        TMPFILES_CONFIG,
        INSTALL_STATE,
        BACKUP_DIR,
    )
}

fn rollback_failed_configuration_with_paths(
    runner: &dyn Runner,
    state: &GreeterInstallState,
    config_path: &str,
    tmpfiles_path: &str,
    state_path: &str,
    backup_dir: &str,
) -> Result<bool> {
    let mut failures = Vec::new();
    let selected_greetd = match display_manager_unit(runner) {
        Ok(unit) => is_greetd_display_manager(unit.as_deref()),
        Err(error) => {
            failures.push(format!("checking selected display manager: {error:#}"));
            false
        }
    };
    let greetd_enabled = match runner.run("systemctl", &["is-enabled", "greetd.service"]) {
        Ok(output) => output.success && output.stdout.trim() == "enabled",
        Err(error) => {
            failures.push(format!("checking greetd service state: {error:#}"));
            false
        }
    };

    if selected_greetd || greetd_enabled {
        if let Err(error) = checked(runner, "systemctl", &["disable", "greetd.service"]) {
            failures.push(format!("disabling greetd: {error:#}"));
        }
    }
    if let Some(unit) = &state.previous_display_manager {
        if let Err(error) = checked(runner, "systemctl", &["enable", unit]) {
            failures.push(format!("restoring display manager {unit}: {error:#}"));
        }
    }

    match command_output(runner, "systemctl", &["get-default"]) {
        Ok(current_target)
            if current_target == "graphical.target"
                && !state.previous_default_target.is_empty()
                && state.previous_default_target != current_target =>
        {
            if let Err(error) = checked(
                runner,
                "systemctl",
                &["set-default", &state.previous_default_target],
            ) {
                failures.push(format!("restoring default target: {error:#}"));
            }
        }
        Ok(_) => {}
        Err(error) => failures.push(format!("checking default target: {error:#}")),
    }

    let mut preserved = false;
    match restore_managed_file(
        runner,
        config_path,
        state.config_backup.as_deref(),
        &state.config_sha256,
    ) {
        Ok(user_modified) => preserved |= user_modified,
        Err(error) => failures.push(format!("restoring {config_path}: {error:#}")),
    }
    match restore_managed_file(
        runner,
        tmpfiles_path,
        state.tmpfiles_backup.as_deref(),
        &state.tmpfiles_sha256,
    ) {
        Ok(user_modified) => preserved |= user_modified,
        Err(error) => failures.push(format!("restoring {tmpfiles_path}: {error:#}")),
    }
    if let Err(error) = checked(runner, "systemctl", &["daemon-reload"]) {
        failures.push(format!("reloading systemd units: {error:#}"));
    }

    if !failures.is_empty() {
        bail!("Greeter rollback incomplete: {}", failures.join("; "));
    }
    if preserved {
        println!("greeter rollback: user-modified configuration was preserved; rollback metadata retained");
        return Ok(true);
    }

    checked(runner, "rm", &["-f", "--", state_path])?;
    let mut backup_paths = Vec::new();
    if let Some(path) = &state.config_backup {
        backup_paths.push(path.as_str());
    }
    if let Some(path) = &state.tmpfiles_backup {
        backup_paths.push(path.as_str());
    }
    if !backup_paths.is_empty() {
        let mut args = vec!["-f", "--"];
        args.extend(backup_paths);
        checked(runner, "rm", &args)?;
    }
    let _ = runner.run("rmdir", &["--", backup_dir]);
    Ok(false)
}

fn restore_managed_file(
    runner: &dyn Runner,
    path: &str,
    backup: Option<&str>,
    expected_hash: &str,
) -> Result<bool> {
    let actual_hash = path_hash(path)?;
    if let Some(actual_hash) = &actual_hash {
        if !managed_hash_matches(Some(actual_hash), expected_hash) {
            if let Some(backup) = backup {
                if path_hash(backup)?.as_deref() == Some(actual_hash.as_str()) {
                    // A prior unconfigure attempt already restored this file.
                    // Treat it as complete so a later retry can finish metadata cleanup.
                    return Ok(false);
                }
            }
            println!("greeter rollback: preserving user-modified {path}");
            return Ok(true);
        }
    } else if backup.is_none() {
        return Ok(false);
    }
    if let Some(backup) = backup {
        checked(runner, "cp", &["-a", "--", backup, path])?;
    } else {
        checked(runner, "rm", &["-f", "--", path])?;
    }
    Ok(false)
}

fn restore_unconfigure_files_with_paths(
    runner: &dyn Runner,
    saved: &GreeterInstallState,
    config_path: &str,
    tmpfiles_path: &str,
    _state_path: &str,
    _backup_dir: &str,
) -> Result<bool> {
    let mut failures = Vec::new();
    let mut preserved = false;

    for (path, backup, expected_hash) in [
        (
            config_path,
            saved.config_backup.as_deref(),
            saved.config_sha256.as_str(),
        ),
        (
            tmpfiles_path,
            saved.tmpfiles_backup.as_deref(),
            saved.tmpfiles_sha256.as_str(),
        ),
    ] {
        match restore_managed_file(runner, path, backup, expected_hash) {
            Ok(user_modified) => preserved |= user_modified,
            Err(error) => failures.push(format!("restoring {path}: {error:#}")),
        }
    }

    if !failures.is_empty() {
        bail!(
            "Greeter configuration restore incomplete: {}",
            failures.join("; ")
        );
    }
    Ok(preserved)
}

fn cleanup_unconfigure_state_with_paths(
    runner: &dyn Runner,
    saved: &GreeterInstallState,
    state_path: &str,
    backup_dir: &str,
) -> Result<()> {
    let mut backups = [
        saved.config_backup.as_deref(),
        saved.tmpfiles_backup.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::to_string)
    .collect::<Vec<_>>();
    backups.sort();
    backups.dedup();

    if !backups.is_empty() {
        let mut args = vec!["-f", "--"];
        args.extend(backups.iter().map(String::as_str));
        checked(runner, "rm", &args)
            .context("removing original Noctalia Greeter configuration backups")?;
    }

    checked(runner, "rm", &["-f", "--", state_path])
        .context("removing Noctalia Greeter rollback state")?;
    let _ = runner.run("rmdir", &["--", backup_dir]);
    Ok(())
}

pub fn doctor(runner: &dyn Runner) -> Result<()> {
    let config = match std::fs::read_to_string(GREETD_CONFIG) {
        Ok(config) => config,
        Err(error) => {
            println!("greeter config: WARNING (cannot read {GREETD_CONFIG}: {error})");
            String::new()
        }
    };
    let configured_command = toml::from_str::<toml::Value>(&config)
        .ok()
        .and_then(|value| {
            value
                .get("default_session")?
                .get("command")?
                .as_str()
                .map(str::to_string)
        });
    let expected = find_program("noctalia-greeter-session")?;
    match (configured_command, expected) {
        (Some(command), Some(path)) if command.contains(&path) => {
            println!("greeter config: OK ({path})");
        }
        (command, path) => {
            println!(
                "greeter config: WARNING (configured command: {}; detected session: {})",
                command.as_deref().unwrap_or("missing"),
                path.as_deref().unwrap_or("not installed")
            );
        }
    }
    print_unit_state(runner, "greetd.service", "greetd service");
    let target = command_output(runner, "systemctl", &["get-default"])
        .unwrap_or_else(|_| "unknown".to_string());
    println!("default target: {target}");
    Ok(())
}

fn print_unit_state(runner: &dyn Runner, unit: &str, label: &str) {
    let enabled = runner.run("systemctl", &["is-enabled", unit]);
    let active = runner.run("systemctl", &["is-active", unit]);
    println!(
        "{label}: enabled={}, active={}",
        enabled
            .ok()
            .filter(|output| output.success)
            .map(|output| output.stdout.trim().to_string())
            .unwrap_or_else(|| "no".to_string()),
        active
            .ok()
            .filter(|output| output.success)
            .map(|output| output.stdout.trim().to_string())
            .unwrap_or_else(|| "no".to_string())
    );
}

fn find_program(name: &str) -> Result<Option<String>> {
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        bail!("invalid executable name '{name}'");
    }

    let mut search_dirs = vec![std::path::PathBuf::from("/usr/local/bin")];
    if let Some(path) = std::env::var_os("PATH") {
        search_dirs.extend(std::env::split_paths(&path));
    }
    search_dirs.extend([
        std::path::PathBuf::from("/usr/bin"),
        std::path::PathBuf::from("/bin"),
    ]);
    find_program_in_paths(name, &search_dirs)
}

fn find_program_in_paths(name: &str, search_dirs: &[std::path::PathBuf]) -> Result<Option<String>> {
    for directory in search_dirs {
        let candidate = directory.join(name);
        let Ok(metadata) = std::fs::metadata(&candidate) else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                continue;
            }
        }

        let resolved = candidate.canonicalize().unwrap_or(candidate);
        return Ok(Some(resolved.to_string_lossy().into_owned()));
    }
    Ok(None)
}

fn read_optional(runner: &dyn Runner, path: &str) -> Result<String> {
    if !Path::new(path).exists() {
        return Ok(String::new());
    }
    let output = runner.run("cat", &[path])?;
    if !output.success {
        bail!("reading {path} failed: {}", output.stderr.trim());
    }
    Ok(output.stdout)
}

fn configured_user(config: &str) -> Result<Option<String>> {
    if config.trim().is_empty() {
        return Ok(None);
    }
    let parsed: toml::Value =
        toml::from_str(config).with_context(|| format!("parsing {GREETD_CONFIG}"))?;
    let Some(user) = parsed
        .get("default_session")
        .and_then(|section| section.get("user"))
    else {
        return Ok(None);
    };
    let user = user
        .as_str()
        .context("greetd default_session.user must be a string")?;
    if !account_exists(user)? {
        bail!("greetd is configured to use account '{user}', but that account does not exist");
    }
    Ok(Some(user.to_string()))
}

fn detect_greeter_user() -> Result<String> {
    for user in ["greeter", "_greetd"] {
        if account_exists(user)? {
            return Ok(user.to_string());
        }
    }
    bail!("neither 'greeter' nor '_greetd' exists; install the Debian greetd package before configuring Noctalia Greeter")
}

fn account_exists(user: &str) -> Result<bool> {
    let output = SystemRunner.run("getent", &["passwd", user])?;
    Ok(output.success && !output.stdout.trim().is_empty())
}

fn primary_group(user: &str) -> Result<String> {
    let output = SystemRunner.run("id", &["-gn", user])?;
    if !output.success {
        bail!("could not determine the primary group for greeter account '{user}'");
    }
    let group = output.stdout.trim();
    if group.is_empty() {
        bail!("primary group for greeter account '{user}' is empty");
    }
    Ok(group.to_string())
}

fn merge_default_session(config: &str, session: &str, user: &str) -> Result<String> {
    if !config.trim().is_empty() {
        let _: toml::Value =
            toml::from_str(config).with_context(|| format!("parsing {GREETD_CONFIG}"))?;
    }
    let command = format!("command = {}", toml::Value::String(session.to_string()));
    let user_line = format!("user = {}", toml::Value::String(user.to_string()));
    let mut lines: Vec<String> = config.lines().map(str::to_string).collect();
    let section = lines
        .iter()
        .position(|line| line.trim() == "[default_session]");

    if let Some(start) = section {
        let end = lines[start + 1..]
            .iter()
            .position(|line| {
                let trimmed = line.trim();
                trimmed.starts_with('[') && trimmed.ends_with(']')
            })
            .map(|offset| start + 1 + offset)
            .unwrap_or(lines.len());
        let mut command_found = false;
        let mut user_found = false;
        for line in &mut lines[start + 1..end] {
            let trimmed = line.trim_start();
            if trimmed
                .split_once('=')
                .is_some_and(|(key, _)| key.trim() == "command")
            {
                *line = command.clone();
                command_found = true;
            } else if trimmed
                .split_once('=')
                .is_some_and(|(key, _)| key.trim() == "user")
            {
                *line = user_line.clone();
                user_found = true;
            }
        }
        let mut additions = Vec::new();
        if !command_found {
            additions.push(command);
        }
        if !user_found {
            additions.push(user_line);
        }
        lines.splice(end..end, additions);
    } else {
        if !lines.is_empty() && !lines.last().is_some_and(String::is_empty) {
            lines.push(String::new());
        }
        lines.extend(["[default_session]".to_string(), command, user_line]);
    }

    let mut result = lines.join("\n");
    if !result.is_empty() {
        result.push('\n');
    }
    let _: toml::Value =
        toml::from_str(&result).with_context(|| format!("generated invalid {GREETD_CONFIG}"))?;
    Ok(result)
}

fn is_greetd_display_manager(unit: Option<&str>) -> bool {
    unit == Some("greetd.service")
}

fn display_manager_unit(runner: &dyn Runner) -> Result<Option<String>> {
    let output = runner.run(
        "systemctl",
        &[
            "show",
            "--property=Id",
            "--value",
            "display-manager.service",
        ],
    )?;
    if !output.success {
        return Ok(None);
    }
    let unit = output.stdout.trim();
    if unit.is_empty() || unit == "display-manager.service" {
        Ok(None)
    } else {
        Ok(Some(unit.to_string()))
    }
}

fn write_file(runner: &dyn Runner, path: &str, content: &str) -> Result<()> {
    let destination = Path::new(path);
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("/"));
    let parent = parent
        .to_str()
        .context("non-UTF-8 Greeter configuration directory")?;

    let output = runner.run("mktemp", &["-p", parent, ".noctalia-greeter.XXXXXX"])?;
    if !output.success {
        bail!("staging {path} failed: {}", output.stderr.trim());
    }
    let temporary = output.stdout.trim();
    let temporary_path = Path::new(temporary);
    if temporary.is_empty()
        || temporary_path.parent() != Some(Path::new(parent))
        || !temporary_path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(".noctalia-greeter."))
    {
        bail!("mktemp returned an unsafe Greeter staging path: {temporary}");
    }

    let result = (|| -> Result<()> {
        let output = runner.run_with_stdin("tee", &["--", temporary], content)?;
        if !output.success {
            bail!("writing staged {path} failed: {}", output.stderr.trim());
        }
        if destination.exists() {
            checked(runner, "chmod", &["--reference", path, "--", temporary])?;
        } else {
            checked(runner, "chmod", &["0644", "--", temporary])?;
        }
        checked(runner, "mv", &["-fT", "--", temporary, path])?;
        Ok(())
    })();

    if let Err(error) = result {
        return match checked(runner, "rm", &["-f", "--", temporary]) {
            Ok(()) => Err(error),
            Err(cleanup_error) => Err(error.context(format!(
                "also failed to remove staged Greeter file {temporary}: {cleanup_error:#}"
            ))),
        };
    }
    Ok(())
}

fn checked(runner: &dyn Runner, program: &str, args: &[&str]) -> Result<()> {
    let output = runner.run(program, args)?;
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

fn command_output(runner: &dyn Runner, program: &str, args: &[&str]) -> Result<String> {
    let output = runner.run(program, args)?;
    if !output.success {
        bail!("{program} failed: {}", output.stderr.trim());
    }
    Ok(output.stdout.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_installed_program_without_relying_on_process_path() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempfile::tempdir().unwrap();
        let executable = directory.path().join("noctalia-greeter-session");
        std::fs::write(&executable, "#!/bin/sh\nexit 0\n").unwrap();
        let mut permissions = std::fs::metadata(&executable).unwrap().permissions();
        permissions.set_mode(0o755);
        std::fs::set_permissions(&executable, permissions).unwrap();

        let found = find_program_in_paths(
            "noctalia-greeter-session",
            &[directory.path().to_path_buf()],
        )
        .unwrap();
        assert_eq!(
            found.as_deref(),
            executable.canonicalize().unwrap().to_str()
        );
    }

    #[test]
    fn ignores_non_executable_files_and_rejects_unsafe_names() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("not-executable"), "data").unwrap();
        assert!(
            find_program_in_paths("not-executable", &[directory.path().to_path_buf()])
                .unwrap()
                .is_none()
        );
        assert!(find_program("../noctalia-greeter-session").is_err());
    }

    #[test]
    fn only_greetd_is_accepted_as_the_selected_display_manager() {
        assert!(is_greetd_display_manager(Some("greetd.service")));
        assert!(!is_greetd_display_manager(Some("gdm.service")));
        assert!(!is_greetd_display_manager(None));
    }

    #[test]
    fn merge_preserves_other_sections_and_existing_user() {
        let input = "[terminal]\nvt = 7\n\n[default_session]\nuser = \"_greetd\"\n\n[initial_session]\ncommand = \"old\"\n";
        let result =
            merge_default_session(input, "/usr/local/bin/noctalia-greeter-session", "_greetd")
                .unwrap();
        let parsed: toml::Value = toml::from_str(&result).unwrap();
        assert_eq!(parsed["terminal"]["vt"].as_integer(), Some(7));
        assert_eq!(
            parsed["default_session"]["command"].as_str(),
            Some("/usr/local/bin/noctalia-greeter-session")
        );
        assert_eq!(parsed["default_session"]["user"].as_str(), Some("_greetd"));
        assert_eq!(parsed["initial_session"]["command"].as_str(), Some("old"));
    }

    #[test]
    fn merge_adds_missing_default_session() {
        let result = merge_default_session(
            "[terminal]\nvt = 1\n",
            "/usr/bin/noctalia-greeter-session",
            "greeter",
        )
        .unwrap();
        let parsed: toml::Value = toml::from_str(&result).unwrap();
        assert_eq!(parsed["default_session"]["user"].as_str(), Some("greeter"));
    }
    #[test]
    fn rollback_only_restores_files_that_still_match_the_installed_hash() {
        let managed = content_hash(b"installer-managed");
        let edited = content_hash(b"user-edited");
        assert!(managed_hash_matches(Some(&managed), &managed));
        assert!(!managed_hash_matches(Some(&edited), &managed));
        assert!(!managed_hash_matches(None, &managed));
    }

    #[test]
    fn greeter_rollback_state_round_trips() {
        let state = GreeterInstallState {
            schema: 1,
            config_backup: Some(
                "/var/lib/noctalia-setup/greeter-backups/greetd-config.original".to_string(),
            ),
            config_sha256: content_hash(b"managed config"),
            tmpfiles_backup: None,
            tmpfiles_sha256: content_hash(b"managed tmpfiles"),
            previous_default_target: "multi-user.target".to_string(),
            previous_display_manager: Some("lightdm.service".to_string()),
        };
        let serialized = toml::to_string(&state).unwrap();
        let restored: GreeterInstallState = toml::from_str(&serialized).unwrap();
        assert_eq!(restored.previous_default_target, "multi-user.target");
        assert_eq!(
            restored.previous_display_manager.as_deref(),
            Some("lightdm.service")
        );
        assert_eq!(restored.config_sha256, state.config_sha256);
    }
    struct MockRunner {
        commands: std::sync::Mutex<Vec<String>>,
        fail_cp_source: Option<String>,
        fail_rm_path: Option<String>,
    }

    impl MockRunner {
        fn new() -> Self {
            Self::with_failures(None, None)
        }

        fn failing_copy(source: String) -> Self {
            Self::with_failures(Some(source), None)
        }

        fn failing_remove(path: String) -> Self {
            Self::with_failures(None, Some(path))
        }

        fn with_failures(fail_cp_source: Option<String>, fail_rm_path: Option<String>) -> Self {
            Self {
                commands: std::sync::Mutex::new(Vec::new()),
                fail_cp_source,
                fail_rm_path,
            }
        }

        fn output(stdout: &str) -> crate::process::CommandOutput {
            crate::process::CommandOutput {
                success: true,
                code: Some(0),
                stdout: stdout.to_string(),
                stderr: String::new(),
            }
        }

        fn failed(stderr: &str) -> crate::process::CommandOutput {
            crate::process::CommandOutput {
                success: false,
                code: Some(1),
                stdout: String::new(),
                stderr: stderr.to_string(),
            }
        }
    }

    impl Runner for MockRunner {
        fn run(
            &self,
            program: &str,
            args: &[&str],
        ) -> anyhow::Result<crate::process::CommandOutput> {
            self.commands
                .lock()
                .unwrap()
                .push(format!("{program} {}", args.join(" ")));
            match program {
                "cp" => {
                    if self.fail_cp_source.as_deref() == Some(args[2]) {
                        return Ok(Self::failed("simulated backup restore failure"));
                    }
                    std::fs::copy(args[2], args[3])?;
                    Ok(Self::output(""))
                }
                "rm" => {
                    let separator = args
                        .iter()
                        .position(|arg| *arg == "--")
                        .unwrap_or(args.len() - 1);
                    if args
                        .iter()
                        .skip(separator + 1)
                        .any(|path| self.fail_rm_path.as_deref() == Some(*path))
                    {
                        return Ok(Self::failed("simulated backup cleanup failure"));
                    }
                    for path in args.iter().skip(separator + 1) {
                        if let Ok(metadata) = std::fs::symlink_metadata(path) {
                            if metadata.is_dir() {
                                std::fs::remove_dir_all(path)?;
                            } else {
                                std::fs::remove_file(path)?;
                            }
                        }
                    }
                    Ok(Self::output(""))
                }
                "rmdir" => {
                    std::fs::remove_dir(args[1])?;
                    Ok(Self::output(""))
                }
                "systemctl" => match args.first().copied() {
                    Some("show") => Ok(Self::output("greetd.service\n")),
                    Some("is-enabled") => Ok(Self::output("enabled\n")),
                    Some("get-default") => Ok(Self::output("graphical.target\n")),
                    _ => Ok(Self::output("")),
                },
                _ => Ok(Self::output("")),
            }
        }

        fn run_with_stdin(
            &self,
            _program: &str,
            _args: &[&str],
            _input: &str,
        ) -> anyhow::Result<crate::process::CommandOutput> {
            Ok(Self::output(""))
        }
    }

    fn fixture_install_state(
        directory: &std::path::Path,
        managed_config: &str,
        managed_tmpfiles: &str,
    ) -> (GreeterInstallState, String, String, String, String) {
        let config_path = directory.join("greetd.toml");
        let tmpfiles_path = directory.join("noctalia-greeter.conf");
        let state_path = directory.join("greeter-state.toml");
        let backup_dir = directory.join("backups");
        std::fs::create_dir_all(&backup_dir).unwrap();

        let config_backup = backup_dir.join("greetd.original");
        let tmpfiles_backup = backup_dir.join("tmpfiles.original");
        std::fs::write(&config_backup, "[default_session]\ncommand = \"agreety\"\n").unwrap();
        std::fs::write(&tmpfiles_backup, "# previous tmpfiles config\n").unwrap();
        std::fs::write(&config_path, managed_config).unwrap();
        std::fs::write(&tmpfiles_path, managed_tmpfiles).unwrap();
        std::fs::write(&state_path, "rollback state").unwrap();

        let state = GreeterInstallState {
            schema: 1,
            config_backup: Some(config_backup.to_string_lossy().into_owned()),
            config_sha256: content_hash(managed_config.as_bytes()),
            tmpfiles_backup: Some(tmpfiles_backup.to_string_lossy().into_owned()),
            tmpfiles_sha256: content_hash(managed_tmpfiles.as_bytes()),
            previous_default_target: "multi-user.target".to_string(),
            previous_display_manager: Some("lightdm.service".to_string()),
        };
        (
            state,
            config_path.to_string_lossy().into_owned(),
            tmpfiles_path.to_string_lossy().into_owned(),
            state_path.to_string_lossy().into_owned(),
            backup_dir.to_string_lossy().into_owned(),
        )
    }

    #[test]
    fn failed_configuration_restores_files_and_previous_display_manager() {
        let directory = tempfile::tempdir().unwrap();
        let managed_config = "[default_session]\ncommand = \"noctalia-greeter-session\"\n";
        let managed_tmpfiles = "d /var/lib/noctalia-greeter 0750 greeter greeter -\n";
        let (state, config, tmpfiles, state_path, backup_dir) =
            fixture_install_state(directory.path(), managed_config, managed_tmpfiles);
        let runner = MockRunner::new();

        let preserved = rollback_failed_configuration_with_paths(
            &runner,
            &state,
            &config,
            &tmpfiles,
            &state_path,
            &backup_dir,
        )
        .unwrap();

        assert!(!preserved);
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            "[default_session]\ncommand = \"agreety\"\n"
        );
        assert_eq!(
            std::fs::read_to_string(&tmpfiles).unwrap(),
            "# previous tmpfiles config\n"
        );
        assert!(!std::path::Path::new(&state_path).exists());
        let commands = runner.commands.lock().unwrap().join("\n");
        assert!(commands.contains("systemctl disable greetd.service"));
        assert!(commands.contains("systemctl enable lightdm.service"));
        assert!(commands.contains("systemctl set-default multi-user.target"));
    }

    #[test]
    fn failed_configuration_preserves_user_edits_and_keeps_rollback_state() {
        let directory = tempfile::tempdir().unwrap();
        let managed_config = "[default_session]\ncommand = \"noctalia-greeter-session\"\n";
        let managed_tmpfiles = "d /var/lib/noctalia-greeter 0750 greeter greeter -\n";
        let (state, config, tmpfiles, state_path, backup_dir) =
            fixture_install_state(directory.path(), managed_config, managed_tmpfiles);
        let user_edit = "# user-customized greetd configuration\n";
        std::fs::write(&config, user_edit).unwrap();
        let runner = MockRunner::new();

        let preserved = rollback_failed_configuration_with_paths(
            &runner,
            &state,
            &config,
            &tmpfiles,
            &state_path,
            &backup_dir,
        )
        .unwrap();

        assert!(preserved);
        assert_eq!(std::fs::read_to_string(&config).unwrap(), user_edit);
        assert_eq!(
            std::fs::read_to_string(&tmpfiles).unwrap(),
            "# previous tmpfiles config\n"
        );
        assert!(std::path::Path::new(&state_path).exists());
    }
    #[test]
    fn unconfigure_attempts_tmpfiles_restore_after_greetd_restore_failure() {
        let directory = tempfile::tempdir().unwrap();
        let managed_config = r#"[default_session]
command = "noctalia-greeter-session"
"#;
        let managed_tmpfiles = "d /var/lib/noctalia-greeter 0750 greeter greeter -\n";
        let (state, config, tmpfiles, state_path, backup_dir) =
            fixture_install_state(directory.path(), managed_config, managed_tmpfiles);
        let config_backup = state.config_backup.clone().unwrap();
        let runner = MockRunner::failing_copy(config_backup.clone());

        let result = restore_unconfigure_files_with_paths(
            &runner,
            &state,
            &config,
            &tmpfiles,
            &state_path,
            &backup_dir,
        );

        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(&config).unwrap(), managed_config);
        assert_eq!(
            std::fs::read_to_string(&tmpfiles).unwrap(),
            "# previous tmpfiles config\n"
        );
        assert!(std::path::Path::new(&state_path).exists());
        assert!(std::path::Path::new(&config_backup).exists());

        let commands = runner.commands.lock().unwrap().join("\n");
        assert!(commands.contains(&format!("cp -a -- {config_backup} {config}")));
        assert!(commands.contains(&format!(
            "cp -a -- {} {tmpfiles}",
            state.tmpfiles_backup.as_deref().unwrap()
        )));
    }

    #[test]
    fn unconfigure_keeps_state_when_backup_cleanup_fails() {
        let directory = tempfile::tempdir().unwrap();
        let managed_config = r#"[default_session]
command = "noctalia-greeter-session"
"#;
        let managed_tmpfiles = "d /var/lib/noctalia-greeter 0750 greeter greeter -\n";
        let (state, config, tmpfiles, state_path, backup_dir) =
            fixture_install_state(directory.path(), managed_config, managed_tmpfiles);
        let config_backup = state.config_backup.clone().unwrap();
        let runner = MockRunner::failing_remove(config_backup.clone());

        let preserved = restore_unconfigure_files_with_paths(
            &runner,
            &state,
            &config,
            &tmpfiles,
            &state_path,
            &backup_dir,
        )
        .unwrap();
        assert!(!preserved);

        let result =
            cleanup_unconfigure_state_with_paths(&runner, &state, &state_path, &backup_dir);

        assert!(result.is_err());
        assert_eq!(
            std::fs::read_to_string(&config).unwrap(),
            "[default_session]\ncommand = \"agreety\"\n"
        );
        assert_eq!(
            std::fs::read_to_string(&tmpfiles).unwrap(),
            "# previous tmpfiles config\n"
        );
        assert!(std::path::Path::new(&state_path).exists());
        assert!(std::path::Path::new(&config_backup).exists());

        let retry_runner = MockRunner::new();
        let preserved = restore_unconfigure_files_with_paths(
            &retry_runner,
            &state,
            &config,
            &tmpfiles,
            &state_path,
            &backup_dir,
        )
        .unwrap();
        assert!(
            !preserved,
            "already restored files must not be treated as user edits"
        );

        cleanup_unconfigure_state_with_paths(&retry_runner, &state, &state_path, &backup_dir)
            .unwrap();
        assert!(!std::path::Path::new(&state_path).exists());
        assert!(!std::path::Path::new(&config_backup).exists());
    }

    #[test]
    fn reconfiguration_rollback_keeps_last_good_greeter_and_original_uninstall_state() {
        let directory = tempfile::tempdir().unwrap();
        let previous_config = "[default_session]\ncommand = \"previous-noctalia-greeter\"\n";
        let previous_tmpfiles = "# previously managed greeter tmpfiles\n";
        let next_config = "[default_session]\ncommand = \"next-noctalia-greeter\"\n";
        let next_tmpfiles = "d /var/lib/noctalia-greeter 0750 greeter greeter -\n";
        let (saved_state, config, tmpfiles, permanent_state_path, permanent_backup_dir) =
            fixture_install_state(directory.path(), previous_config, previous_tmpfiles);
        let permanent_state_contents = std::fs::read_to_string(&permanent_state_path).unwrap();
        let original_config_backup = saved_state.config_backup.clone().unwrap();
        let original_tmpfiles_backup = saved_state.tmpfiles_backup.clone().unwrap();

        std::fs::write(&config, next_config).unwrap();
        std::fs::write(&tmpfiles, next_tmpfiles).unwrap();

        let transaction_backup_dir = directory.path().join("reconfigure-backups");
        std::fs::create_dir_all(&transaction_backup_dir).unwrap();
        let transaction_config_backup = transaction_backup_dir.join("greetd.current");
        let transaction_tmpfiles_backup = transaction_backup_dir.join("tmpfiles.current");
        std::fs::write(&transaction_config_backup, previous_config).unwrap();
        std::fs::write(&transaction_tmpfiles_backup, previous_tmpfiles).unwrap();
        let transaction_state_path = directory.path().join("reconfigure-state.toml");
        std::fs::write(&transaction_state_path, "temporary transaction state").unwrap();

        let transaction = reconfiguration_rollback_state(
            Some(transaction_config_backup.to_string_lossy().into_owned()),
            Some(transaction_tmpfiles_backup.to_string_lossy().into_owned()),
            next_config,
            next_tmpfiles,
            "graphical.target",
            Some("greetd.service".to_string()),
        );
        let runner = MockRunner::new();

        let preserved = rollback_failed_configuration_with_paths(
            &runner,
            &transaction,
            &config,
            &tmpfiles,
            transaction_state_path.to_str().unwrap(),
            transaction_backup_dir.to_str().unwrap(),
        )
        .unwrap();

        assert!(!preserved);
        assert_eq!(std::fs::read_to_string(&config).unwrap(), previous_config);
        assert_eq!(
            std::fs::read_to_string(&tmpfiles).unwrap(),
            previous_tmpfiles
        );
        assert_eq!(
            std::fs::read_to_string(&permanent_state_path).unwrap(),
            permanent_state_contents
        );
        assert_eq!(
            std::fs::read_to_string(original_config_backup).unwrap(),
            "[default_session]\ncommand = \"agreety\"\n"
        );
        assert_eq!(
            std::fs::read_to_string(original_tmpfiles_backup).unwrap(),
            "# previous tmpfiles config\n"
        );

        let commands = runner.commands.lock().unwrap().join("\n");
        assert!(commands.contains("systemctl enable greetd.service"));
        assert!(!commands.contains("systemctl enable lightdm.service"));
        assert!(!commands.contains("systemctl set-default multi-user.target"));
        assert!(!std::path::Path::new(transaction_state_path.to_str().unwrap()).exists());
        assert!(std::path::Path::new(&permanent_backup_dir).is_dir());
    }
}

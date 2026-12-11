use crate::process::{CommandOutput, Runner};
use anyhow::{bail, Context, Result};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ManagerId {
    Apt,
    Flatpak,
    AppImage,
    Nix,
    Kiri,
}

impl ManagerId {
    const ORDER: [Self; 5] = [
        Self::Apt,
        Self::Flatpak,
        Self::AppImage,
        Self::Nix,
        Self::Kiri,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageAction {
    InstallAptPackage(String),
    ConfigureFlathub,
    CreateUserDirectory(String),
    ConfigureNixMultiUser,
    InstallKiri,
    ConfigureKiri,
    ConfigureZram,
    InstallPnpm,
}

pub fn default_selection() -> Vec<ManagerId> {
    vec![
        ManagerId::Apt,
        ManagerId::Flatpak,
        ManagerId::AppImage,
        ManagerId::Nix,
        ManagerId::Kiri,
    ]
}

pub fn parse_selection(ids: &[String]) -> Result<Vec<ManagerId>> {
    let mut selected = Vec::new();
    for id in ids {
        selected.push(match id.as_str() {
            "apt" => ManagerId::Apt,
            "flatpak" => ManagerId::Flatpak,
            "appimage" => ManagerId::AppImage,
            "nix" => ManagerId::Nix,
            "kiri" => ManagerId::Kiri,
            _ => bail!("unknown package manager '{id}'"),
        });
    }
    resolve_selection(&selected)
}

pub fn resolve_selection(requested: &[ManagerId]) -> Result<Vec<ManagerId>> {
    let mut selected = requested.to_vec();
    selected.push(ManagerId::Apt);
    let mut resolved = Vec::new();
    for manager in ManagerId::ORDER {
        if selected.contains(&manager) && !resolved.contains(&manager) {
            resolved.push(manager);
        }
    }
    Ok(resolved)
}

pub fn install_plan(requested: &[ManagerId]) -> Result<Vec<PackageAction>> {
    let selected = resolve_selection(requested)?;
    let mut actions = vec![
        PackageAction::InstallAptPackage("systemd-zram-generator".into()),
        PackageAction::ConfigureZram,
        PackageAction::InstallAptPackage("nodejs".into()),
        PackageAction::InstallAptPackage("npm".into()),
        PackageAction::InstallPnpm,
    ];

    if selected.contains(&ManagerId::Flatpak) {
        actions.push(PackageAction::InstallAptPackage("flatpak".into()));
        actions.push(PackageAction::ConfigureFlathub);
    }
    if selected.contains(&ManagerId::AppImage) {
        actions.push(PackageAction::InstallAptPackage("fuse3".into()));
        actions.push(PackageAction::InstallAptPackage("libfuse2t64".into()));
        actions.push(PackageAction::CreateUserDirectory("Applications".into()));
    }
    if selected.contains(&ManagerId::Nix) {
        actions.push(PackageAction::InstallAptPackage("nix-bin".into()));
        actions.push(PackageAction::InstallAptPackage("nix-setup-systemd".into()));
        actions.push(PackageAction::ConfigureNixMultiUser);
    }
    if selected.contains(&ManagerId::Kiri) {
        actions.push(PackageAction::InstallAptPackage("curl".into()));
        actions.push(PackageAction::InstallAptPackage("ca-certificates".into()));
        actions.push(PackageAction::InstallKiri);
        actions.push(PackageAction::ConfigureKiri);
    }

    Ok(actions)
}

fn output_text(output: CommandOutput, context: &str) -> Result<String> {
    if !output.success {
        let detail = if output.stderr.trim().is_empty() {
            output.stdout.trim()
        } else {
            output.stderr.trim()
        };
        bail!("{context}: {detail}");
    }
    Ok(output.stdout)
}

fn run(runner: &dyn Runner, program: &str, args: &[&str], context: &str) -> Result<String> {
    output_text(runner.run(program, args)?, context)
}

fn privileged_command(args: &[&str], use_polkit: bool) -> Vec<String> {
    let (program, command_args) = match args.split_first() {
        Some((&"--", rest)) if !rest.is_empty() => (rest[0], &rest[1..]),
        _ => return args.iter().map(|arg| (*arg).to_string()).collect(),
    };
    let mut command = if use_polkit {
        ["pkexec", "--disable-internal-agent", program]
            .map(str::to_string)
            .to_vec()
    } else {
        ["sudo", "--", program].map(str::to_string).to_vec()
    };
    command.extend(command_args.iter().map(|arg| (*arg).to_string()));
    command
}

fn run_privileged(runner: &dyn Runner, args: &[&str], context: &str) -> Result<String> {
    let command = privileged_command(args, std::env::var_os("RICESHOWER_GUI_POLKIT").is_some());
    let (program, command_args) = command.split_first().context("empty privileged command")?;
    let command_args = command_args.iter().map(String::as_str).collect::<Vec<_>>();
    output_text(runner.run(program, &command_args)?, context)
}

fn apt_update_args() -> Vec<&'static str> {
    vec![
        "--",
        "apt-get",
        "-o",
        "APT::Update::Error-Mode=any",
        "-o",
        "Acquire::Retries=3",
        "-o",
        "Acquire::http::Timeout=20",
        "-o",
        "Acquire::https::Timeout=20",
        "update",
    ]
}

fn apt_install_args(packages: &[String]) -> Vec<&str> {
    let mut args = vec![
        "--",
        "apt-get",
        "-o",
        "Acquire::Retries=3",
        "-o",
        "Acquire::http::Timeout=20",
        "-o",
        "Acquire::https::Timeout=20",
        "install",
        "-y",
        "--no-install-recommends",
    ];
    args.extend(packages.iter().map(String::as_str));
    args
}

fn apt_error_context(error: anyhow::Error, context: &str) -> anyhow::Error {
    let details = format!("{error:#}");
    let lowered = details.to_ascii_lowercase();
    let dns_failure = [
        "temporary failure resolving",
        "could not resolve",
        "could not be resolved",
        "name or service not known",
        "getaddrinfo",
        "no address associated with hostname",
    ]
    .iter()
    .any(|marker| lowered.contains(marker));

    if dns_failure {
        anyhow::anyhow!(
            "{context}: DNS resolution for a configured Debian mirror failed. RiceShower stopped before continuing. Check the network link and route, then run `getent ahosts deb.debian.org`; inspect `resolvectl status` or `/etc/resolv.conf`. The installer will not change or overwrite DNS, VPN, or split-DNS settings automatically. Original APT error: {details}"
        )
    } else {
        error.context(context.to_string())
    }
}

fn package_installed(runner: &dyn Runner, package: &str) -> Result<bool> {
    let output = runner.run("dpkg-query", &["-W", "-f=${db:Status-Abbrev}", package])?;
    Ok(output.success && output.stdout.trim_start().starts_with("ii"))
}

fn zram_already_present(runner: &dyn Runner) -> Result<bool> {
    let swaps = runner.run("/usr/sbin/swapon", &["--show=NAME", "--noheadings"])?;
    if swaps.success
        && swaps
            .stdout
            .lines()
            .any(|line| line.trim().starts_with("/dev/zram"))
    {
        return Ok(true);
    }
    if package_installed(runner, "systemd-zram-generator")?
        || package_installed(runner, "zram-tools")?
    {
        return Ok(true);
    }
    Ok(false)
}

fn configure_zram(runner: &dyn Runner) -> Result<()> {
    run_privileged(
        runner,
        &["--", "systemctl", "daemon-reload"],
        "reloading systemd generators for zram",
    )?;
    run_privileged(
        runner,
        &["--", "systemctl", "start", "dev-zram0.swap"],
        "starting the generated zram swap",
    )?;
    let swaps = run(
        runner,
        "/usr/sbin/swapon",
        &["--show=NAME", "--noheadings"],
        "verifying zram swap activation",
    )?;
    if !swaps
        .lines()
        .any(|line| line.trim().starts_with("/dev/zram"))
    {
        bail!("systemd-zram-generator was installed, but no /dev/zram* swap became active");
    }
    println!("Zram swap is active and will be generated by systemd at boot.");
    Ok(())
}

fn appimage_directory() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("HOME is not set; cannot create ~/Applications")?;
    Ok(PathBuf::from(home).join("Applications"))
}

fn install_kiri(runner: &dyn Runner) -> Result<()> {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let temporary_directory = std::env::temp_dir().join(format!(
        "riceshower-kiri-install-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir(&temporary_directory).with_context(|| {
        format!(
            "creating private Kiri installer directory {}",
            temporary_directory.display()
        )
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&temporary_directory, std::fs::Permissions::from_mode(0o700))?;
    }
    let script = temporary_directory.join("install.sh");
    let script_path = script
        .to_str()
        .context("Kiri installer path is not valid UTF-8")?;
    let result = (|| -> Result<()> {
        run(
            runner,
            "curl",
            &[
                "--fail",
                "--location",
                "--silent",
                "--show-error",
                "--proto",
                "=https",
                "--tlsv1.2",
                "--output",
                script_path,
                "https://runkiri.com/install.sh",
            ],
            "downloading the official Kiri installer",
        )?;
        run(
            runner,
            "env",
            &["KIRI_LITE=1", "bash", script_path],
            "installing Kiri Lite with upstream checksum verification",
        )?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&temporary_directory);
    result
}

fn rollback_failed_apt_install(
    runner: &dyn Runner,
    packages: &[String],
    original: anyhow::Error,
) -> anyhow::Error {
    if packages.is_empty() {
        return original;
    }
    let mut args = vec!["--", "apt-get", "purge", "-y", "--"];
    args.extend(packages.iter().map(String::as_str));
    let command = privileged_command(&args, std::env::var_os("RICESHOWER_GUI_POLKIT").is_some());
    let (program, command_args) = command
        .split_first()
        .expect("privileged command is non-empty");
    let command_args = command_args.iter().map(String::as_str).collect::<Vec<_>>();
    match runner.run(program, &command_args) {
        Ok(output) if output.success => anyhow::anyhow!(
            "{original:#}; rolled back newly installed package-manager dependencies: {}",
            packages.join(", ")
        ),
        Ok(output) => {
            let details = if output.stderr.trim().is_empty() {
                output.stdout.trim()
            } else {
                output.stderr.trim()
            };
            anyhow::anyhow!(
                "{original:#}; package rollback failed: {details}. Manually inspect: {}",
                packages.join(", ")
            )
        }
        Err(error) => anyhow::anyhow!(
            "{original:#}; package rollback command could not run: {error:#}. Manually inspect: {}",
            packages.join(", ")
        ),
    }
}

pub fn install(requested: &[ManagerId], dry_run: bool, runner: &dyn Runner) -> Result<()> {
    install_with_package_callback(requested, dry_run, runner, |_| Ok(()))
}

pub fn install_with_package_callback(
    requested: &[ManagerId],
    dry_run: bool,
    runner: &dyn Runner,
    record_packages: impl FnOnce(&[String]) -> Result<()>,
) -> Result<()> {
    let plan = install_plan(requested)?;
    let packages = plan
        .iter()
        .filter_map(|action| match action {
            PackageAction::InstallAptPackage(package) => Some(package.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();

    println!("package manager plan:");
    println!("  required: APT");
    for manager in resolve_selection(requested)? {
        println!("  selected: {manager:?}");
    }
    for action in &plan {
        println!("  action: {action:?}");
    }

    if dry_run {
        return Ok(());
    }

    let zram_present = zram_already_present(runner)?;
    let mut missing = Vec::new();
    for package in packages {
        if package == "systemd-zram-generator" && zram_present {
            println!("Existing zram setup detected; leaving it untouched.");
            continue;
        }
        if !package_installed(runner, package)? {
            missing.push(package.to_string());
        }
    }
    if !missing.is_empty() {
        if let Err(error) = run_privileged(
            runner,
            &apt_update_args(),
            "refreshing Debian package indexes",
        ) {
            return Err(apt_error_context(
                error,
                "refreshing Debian package indexes",
            ));
        }
        if let Err(error) = run_privileged(
            runner,
            &apt_install_args(&missing),
            "installing package manager dependencies",
        ) {
            let error = apt_error_context(error, "installing package manager dependencies");
            return Err(rollback_failed_apt_install(runner, &missing, error));
        }
    }

    if let Err(error) = record_packages(&missing) {
        return Err(rollback_failed_apt_install(runner, &missing, error)
            .context("recording package-manager dependency ownership"));
    }

    for action in plan {
        match action {
            PackageAction::ConfigureFlathub => {
                run_privileged(
                    runner,
                    &[
                        "--",
                        "flatpak",
                        "remote-add",
                        "--if-not-exists",
                        "flathub",
                        "https://flathub.org/repo/flathub.flatpakrepo",
                        "--system",
                    ],
                    "configuring the Flathub system remote",
                )?;
            }
            PackageAction::CreateUserDirectory(name) if name == "Applications" => {
                let directory = appimage_directory()?;
                std::fs::create_dir_all(&directory)
                    .with_context(|| format!("creating {}", directory.display()))?;
            }
            PackageAction::ConfigureNixMultiUser => {
                let username = run(runner, "id", &["-un"], "detecting current user")?;
                let username = username.trim();
                if username.is_empty()
                    || !username
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
                {
                    bail!("current username is not safe to use for nix-users membership");
                }
                let group = runner.run("getent", &["group", "nix-users"])?;
                if !group.success {
                    run_privileged(
                        runner,
                        &["--", "groupadd", "--system", "nix-users"],
                        "creating the Nix users group",
                    )?;
                }
                let memberships = run(
                    runner,
                    "id",
                    &["-nG", username],
                    "checking Nix group membership",
                )?;
                if !memberships
                    .split_whitespace()
                    .any(|group| group == "nix-users")
                {
                    run_privileged(
                        runner,
                        &["--", "usermod", "-aG", "nix-users", username],
                        "adding the current user to nix-users",
                    )?;
                    println!("Nix group membership updated; log out and back in to activate it.");
                }
                run_privileged(
                    runner,
                    &["--", "systemctl", "enable", "--now", "nix-daemon.socket"],
                    "enabling the Nix multi-user daemon socket",
                )?;
                run(runner, "nix", &["--version"], "verifying the Nix CLI")?;
            }
            PackageAction::InstallKiri => install_kiri(runner)?,
            PackageAction::InstallPnpm => {
                let pnpm_available =
                    matches!(runner.run("pnpm", &["--version"]), Ok(output) if output.success);
                if !pnpm_available {
                    run_privileged(
                        runner,
                        &["--", "npm", "install", "--global", "pnpm"],
                        "installing pnpm through the Debian npm installation",
                    )?;
                }
                run(runner, "node", &["--version"], "verifying Node.js")?;
                run(runner, "npm", &["--version"], "verifying npm")?;
                run(runner, "pnpm", &["--version"], "verifying pnpm")?;
            }
            PackageAction::ConfigureZram => {
                if !zram_present {
                    configure_zram(runner)?;
                }
            }
            PackageAction::ConfigureKiri => {
                run_privileged(
                    runner,
                    &["--", "systemctl", "enable", "--now", "kiri.service"],
                    "enabling the Kiri engine service",
                )?;
                run(runner, "kiri", &["--version"], "verifying the Kiri CLI")?;
                println!("Kiri is running. Membership in the 'kiri' group is optional and root-equivalent; RiceShower does not grant it automatically.");
            }
            PackageAction::InstallAptPackage(_) | PackageAction::CreateUserDirectory(_) => {}
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gui_privileged_commands_use_the_session_polkit_agent() {
        assert_eq!(
            privileged_command(&["--", "apt-get", "install", "-y", "git"], true),
            [
                "pkexec",
                "--disable-internal-agent",
                "apt-get",
                "install",
                "-y",
                "git",
            ]
            .map(str::to_string)
        );
    }

    #[test]
    fn terminal_privileged_commands_keep_sudo() {
        assert_eq!(
            privileged_command(&["--", "apt-get", "install", "-y", "git"], false),
            ["sudo", "--", "apt-get", "install", "-y", "git"].map(str::to_string)
        );
    }

    #[test]
    fn default_selection_contains_the_five_user_choices_including_kiri() {
        let selected = default_selection();
        for manager in [
            ManagerId::Apt,
            ManagerId::Flatpak,
            ManagerId::AppImage,
            ManagerId::Nix,
            ManagerId::Kiri,
        ] {
            assert!(selected.contains(&manager));
        }
        assert_eq!(selected.len(), 5);
    }

    #[test]
    fn apt_is_mandatory_and_selection_is_deduplicated() {
        assert_eq!(resolve_selection(&[]).unwrap(), vec![ManagerId::Apt]);
        let selected =
            resolve_selection(&[ManagerId::Flatpak, ManagerId::Flatpak, ManagerId::Apt]).unwrap();
        assert_eq!(selected, vec![ManagerId::Apt, ManagerId::Flatpak]);
    }

    #[test]
    fn kiri_is_standalone_and_never_plans_podman_or_distrobox() {
        let selected = resolve_selection(&[ManagerId::Kiri]).unwrap();
        assert!(selected.contains(&ManagerId::Kiri));
        assert!(!candidates_contain_podman_or_distrobox(
            &install_plan(&[ManagerId::Kiri]).unwrap()
        ));
    }

    fn candidates_contain_podman_or_distrobox(plan: &[PackageAction]) -> bool {
        plan.iter().any(|action| {
            matches!(
                action,
                PackageAction::InstallAptPackage(name)
                    if ["podman", "distrobox", "uidmap", "slirp4netns", "fuse-overlayfs"]
                        .contains(&name.as_str())
            )
        })
    }

    #[test]
    fn cli_parser_rejects_unknown_manager_ids() {
        assert!(parse_selection(&["flatpak".into(), "unknown".into()]).is_err());
    }

    #[test]
    fn cli_parser_adds_apt_and_kiri_without_other_container_engines() {
        let selected = parse_selection(&["kiri".into()]).unwrap();
        assert!(selected.contains(&ManagerId::Apt));
        assert!(selected.contains(&ManagerId::Kiri));
        assert!(!candidates_contain_podman_or_distrobox(
            &install_plan(&selected).unwrap()
        ));
    }

    #[test]
    fn appimage_uses_debian_fuse_compatibility_and_user_directory() {
        let plan = install_plan(&[ManagerId::AppImage]).unwrap();
        assert!(plan.iter().any(|action| matches!(
            action,
            PackageAction::InstallAptPackage(name) if name == "libfuse2t64"
        )));
        assert!(plan.iter().any(|action| matches!(
            action,
            PackageAction::CreateUserDirectory(name) if name == "Applications"
        )));
    }

    #[test]
    fn already_installed_flatpak_is_not_reinstalled() {
        use std::sync::Mutex;

        #[derive(Default)]
        struct RecordingRunner {
            calls: Mutex<Vec<(String, Vec<String>)>>,
        }

        impl Runner for RecordingRunner {
            fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput> {
                self.calls.lock().unwrap().push((
                    program.to_string(),
                    args.iter().map(|arg| (*arg).to_string()).collect(),
                ));
                Ok(CommandOutput {
                    success: true,
                    code: Some(0),
                    stdout: if program == "dpkg-query" {
                        "ii ".into()
                    } else {
                        String::new()
                    },
                    stderr: String::new(),
                })
            }

            fn run_with_stdin(
                &self,
                program: &str,
                args: &[&str],
                _: &str,
            ) -> Result<CommandOutput> {
                self.calls.lock().unwrap().push((
                    program.to_string(),
                    args.iter().map(|arg| (*arg).to_string()).collect(),
                ));
                Ok(CommandOutput {
                    success: true,
                    code: Some(0),
                    stdout: String::new(),
                    stderr: String::new(),
                })
            }
        }

        let runner = RecordingRunner::default();
        install(&[ManagerId::Flatpak], false, &runner).unwrap();
        let calls = runner.calls.lock().unwrap();
        assert!(calls.iter().any(|(program, args)| {
            program == "sudo" && args.iter().any(|arg| arg == "remote-add")
        }));
        assert!(!calls
            .iter()
            .any(|(_, args)| { args.iter().any(|arg| arg == "apt-get") }));
    }

    #[test]
    fn zram_detection_preserves_existing_active_or_package_managed_setup() {
        struct MockRunner {
            swaps: &'static str,
            installed: &'static str,
        }

        impl Runner for MockRunner {
            fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput> {
                let (success, stdout) = match program {
                    "/usr/sbin/swapon" => (true, self.swaps.to_string()),
                    "dpkg-query" => {
                        let package = args.last().copied().unwrap_or_default();
                        (
                            package == self.installed,
                            if package == self.installed {
                                "ii ".into()
                            } else {
                                String::new()
                            },
                        )
                    }
                    _ => (false, String::new()),
                };
                Ok(CommandOutput {
                    success,
                    code: Some(if success { 0 } else { 1 }),
                    stdout,
                    stderr: String::new(),
                })
            }

            fn run_with_stdin(
                &self,
                program: &str,
                args: &[&str],
                _: &str,
            ) -> Result<CommandOutput> {
                self.run(program, args)
            }
        }

        let active = MockRunner {
            swaps: "/dev/zram0\\n",
            installed: "",
        };
        assert!(zram_already_present(&active).unwrap());

        let managed = MockRunner {
            swaps: "",
            installed: "zram-tools",
        };
        assert!(zram_already_present(&managed).unwrap());

        let absent = MockRunner {
            swaps: "",
            installed: "",
        };
        assert!(!zram_already_present(&absent).unwrap());
    }

    #[test]
    fn apt_update_uses_strict_error_mode_and_retries_transient_mirror_failures() {
        let args = apt_update_args();
        assert_eq!(args.last(), Some(&"update"));
        assert!(args.contains(&"APT::Update::Error-Mode=any"));
        assert!(args.contains(&"Acquire::Retries=3"));
        assert!(args.contains(&"Acquire::https::Timeout=20"));
    }

    #[test]
    fn apt_install_retries_transient_package_download_failures() {
        let packages = vec!["nodejs".to_string(), "npm".to_string()];
        let args = apt_install_args(&packages);
        assert_eq!(args.last(), Some(&"npm"));
        assert!(args.contains(&"Acquire::Retries=3"));
        assert!(args.contains(&"Acquire::http::Timeout=20"));
        assert!(args.contains(&"Acquire::https::Timeout=20"));
    }

    #[test]
    fn apt_dns_failures_include_safe_recovery_guidance_without_rewriting_dns() {
        let error = apt_error_context(
            anyhow::anyhow!("Temporary failure resolving 'deb.debian.org'"),
            "installing package manager dependencies",
        );
        let message = format!("{error:#}");
        assert!(message.contains("DNS resolution"));
        assert!(message.contains("getent ahosts deb.debian.org"));
        assert!(message.contains("will not change"));
        assert!(message.contains("Temporary failure resolving"));
    }

    #[test]
    fn failed_package_manager_apt_install_purges_only_new_dependencies() {
        use std::cell::RefCell;

        struct FailingAptRunner {
            calls: RefCell<Vec<String>>,
        }

        impl Runner for FailingAptRunner {
            fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput> {
                self.calls.borrow_mut().push(
                    std::iter::once(program)
                        .chain(args.iter().copied())
                        .collect::<Vec<_>>()
                        .join(" "),
                );
                let (success, stdout, stderr) = if program == "/usr/sbin/swapon" {
                    (true, String::new(), String::new())
                } else if program == "dpkg-query" {
                    let installed = args.last() == Some(&"nodejs");
                    (
                        installed,
                        if installed {
                            "ii ".into()
                        } else {
                            String::new()
                        },
                        "not installed".into(),
                    )
                } else if program == "sudo"
                    && args.get(1) == Some(&"apt-get")
                    && args.contains(&"update")
                {
                    (true, String::new(), String::new())
                } else if program == "sudo"
                    && args.get(1) == Some(&"apt-get")
                    && args.contains(&"install")
                {
                    (
                        false,
                        String::new(),
                        "simulated partial apt install failure".into(),
                    )
                } else if program == "sudo"
                    && args.get(1) == Some(&"apt-get")
                    && args.contains(&"purge")
                {
                    (true, String::new(), String::new())
                } else {
                    (false, String::new(), "unexpected command".into())
                };
                Ok(CommandOutput {
                    success,
                    code: Some(if success { 0 } else { 100 }),
                    stdout,
                    stderr,
                })
            }

            fn run_with_stdin(
                &self,
                program: &str,
                args: &[&str],
                _: &str,
            ) -> Result<CommandOutput> {
                self.run(program, args)
            }
        }

        let runner = FailingAptRunner {
            calls: RefCell::new(Vec::new()),
        };
        let error = install(&[ManagerId::Apt], false, &runner).unwrap_err();

        assert!(format!("{error:#}").contains("simulated partial apt install failure"));
        let calls = runner.calls.borrow();
        assert!(calls
            .iter()
            .any(|call| { call == "sudo -- apt-get purge -y -- systemd-zram-generator npm" }));
    }

    #[test]
    fn package_ownership_callback_runs_before_zram_configuration() {
        use std::cell::RefCell;
        use std::rc::Rc;

        struct ConfigFailureRunner {
            events: Rc<RefCell<Vec<String>>>,
        }

        impl Runner for ConfigFailureRunner {
            fn run(&self, program: &str, args: &[&str]) -> Result<CommandOutput> {
                self.events.borrow_mut().push(
                    std::iter::once(program)
                        .chain(args.iter().copied())
                        .collect::<Vec<_>>()
                        .join(" "),
                );
                let (success, stdout, stderr) = if program == "/usr/sbin/swapon" {
                    (true, String::new(), String::new())
                } else if program == "dpkg-query" {
                    (false, String::new(), "not installed".into())
                } else if program == "sudo"
                    && args.get(1) == Some(&"apt-get")
                    && (args.contains(&"update") || args.contains(&"install"))
                {
                    (true, String::new(), String::new())
                } else if program == "sudo"
                    && args.get(1) == Some(&"systemctl")
                    && args.get(2) == Some(&"daemon-reload")
                {
                    (false, String::new(), "simulated zram setup failure".into())
                } else {
                    (true, String::new(), String::new())
                };
                Ok(CommandOutput {
                    success,
                    code: Some(if success { 0 } else { 1 }),
                    stdout,
                    stderr,
                })
            }

            fn run_with_stdin(
                &self,
                program: &str,
                args: &[&str],
                _: &str,
            ) -> Result<CommandOutput> {
                self.run(program, args)
            }
        }

        let events = Rc::new(RefCell::new(Vec::new()));
        let runner = ConfigFailureRunner {
            events: events.clone(),
        };
        let recorded = Rc::new(RefCell::new(Vec::new()));
        let recorded_callback = recorded.clone();
        let callback_events = events.clone();

        let error =
            install_with_package_callback(&[ManagerId::Apt], false, &runner, move |packages| {
                *recorded_callback.borrow_mut() = packages.to_vec();
                callback_events
                    .borrow_mut()
                    .push("ownership-recorded".into());
                Ok(())
            })
            .unwrap_err();

        assert!(format!("{error:#}").contains("simulated zram setup failure"));
        assert_eq!(
            *recorded.borrow(),
            vec!["systemd-zram-generator", "nodejs", "npm"]
        );
        let events = events.borrow();
        let recorded_at = events
            .iter()
            .position(|event| event == "ownership-recorded")
            .unwrap();
        let configure_at = events
            .iter()
            .position(|event| event == "sudo -- systemctl daemon-reload")
            .unwrap();
        assert!(recorded_at < configure_at);
    }

    #[test]
    fn dry_run_does_not_call_the_runner() {
        struct NoopRunner;
        impl Runner for NoopRunner {
            fn run(&self, _: &str, _: &[&str]) -> Result<CommandOutput> {
                panic!("dry-run must not execute commands");
            }
            fn run_with_stdin(&self, _: &str, _: &[&str], _: &str) -> Result<CommandOutput> {
                panic!("dry-run must not execute commands");
            }
        }
        install(&default_selection(), true, &NoopRunner).unwrap();
    }
}

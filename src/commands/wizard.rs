use crate::apps;
use crate::distro;
use crate::hardware;
use crate::manifest::Manifest;
use crate::process::SystemRunner;
use anyhow::{bail, Context, Result};
use std::io::{self, Read, Write};
use std::path::Path;

struct RawTerminal {
    fd: libc::c_int,
    original: libc::termios,
}

impl RawTerminal {
    fn new() -> Result<Self> {
        use std::os::fd::AsRawFd;
        let fd = io::stdin().as_raw_fd();
        if unsafe { libc::isatty(fd) } != 1 {
            bail!("interactive wizard requires a TTY; use 'install --components ... --profile ...' for non-interactive use");
        }
        let mut original = unsafe { std::mem::zeroed() };
        if unsafe { libc::tcgetattr(fd, &mut original) } != 0 {
            return Err(io::Error::last_os_error()).context("reading terminal settings");
        }
        let mut raw = original;
        unsafe { libc::cfmakeraw(&mut raw) };
        raw.c_oflag |= libc::OPOST;
        if unsafe { libc::tcsetattr(fd, libc::TCSAFLUSH, &raw) } != 0 {
            return Err(io::Error::last_os_error()).context("enabling raw terminal mode");
        }
        Ok(Self { fd, original })
    }
}

impl Drop for RawTerminal {
    fn drop(&mut self) {
        unsafe {
            libc::tcsetattr(self.fd, libc::TCSAFLUSH, &self.original);
        }
        let _ = io::stdout().write_all(b"\x1b[0m\x1b[?25h\n");
        let _ = io::stdout().flush();
    }
}

struct Choice {
    value: String,
    label: String,
    description: String,
}

fn terminal_size(fd: libc::c_int) -> (usize, usize) {
    let mut size = unsafe { std::mem::zeroed::<libc::winsize>() };
    if unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut size) } == 0
        && size.ws_col >= 40
        && size.ws_row >= 12
    {
        (usize::from(size.ws_col), usize::from(size.ws_row))
    } else {
        (80, 24)
    }
}

fn fit_text(value: &str, width: usize) -> String {
    let characters = value.chars().collect::<Vec<_>>();
    if characters.len() <= width {
        return value.to_string();
    }
    if width == 0 {
        return String::new();
    }
    if width == 1 {
        return "…".to_string();
    }
    characters[..width - 1].iter().collect::<String>() + "…"
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SystemOverview {
    os: String,
    cpu: String,
    gpu: String,
    storage: String,
}

fn cpu_summary(cpuinfo: &str) -> String {
    let model = cpuinfo
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            matches!(key.trim(), "model name" | "Hardware" | "Processor")
                .then(|| value.trim().to_string())
        })
        .unwrap_or_else(|| "Unknown CPU".to_string());
    let threads = cpuinfo
        .lines()
        .filter(|line| line.starts_with("processor") && line.contains(':'))
        .count();
    let cores = cpuinfo.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        (key.trim() == "cpu cores").then(|| value.trim().to_string())
    });
    match (cores, threads) {
        (Some(cores), count) if count > 0 => format!("{model} ({cores}C/{count}T)"),
        (_, count) if count > 0 => format!("{model} ({count} threads)"),
        _ => model,
    }
}

fn root_storage_summary(df_output: &str) -> String {
    let Some(line) = df_output
        .lines()
        .rev()
        .find(|line| line.split_whitespace().last() == Some("/"))
    else {
        return "Unavailable".into();
    };
    let fields = line.split_whitespace().collect::<Vec<_>>();
    if fields.len() < 6 {
        return "Unavailable".into();
    }
    format!(
        "{} total · {} free · {} used",
        fields[1], fields[3], fields[4]
    )
}

fn collect_system_overview(
    os_name: &str,
    gpu_name: &str,
    runner: &dyn crate::process::Runner,
) -> SystemOverview {
    let cpu = std::fs::read_to_string("/proc/cpuinfo")
        .map(|text| cpu_summary(&text))
        .unwrap_or_else(|_| "Unknown CPU".into());
    let storage = runner
        .run_with_timeout("df", &["-hP", "/"], std::time::Duration::from_secs(2))
        .ok()
        .filter(|output| output.success)
        .map(|output| root_storage_summary(&output.stdout))
        .unwrap_or_else(|| "Unavailable".into());
    SystemOverview {
        os: os_name.to_string(),
        cpu,
        gpu: gpu_name.to_string(),
        storage,
    }
}

thread_local! {
    static WIZARD_OVERVIEW: std::cell::RefCell<Option<SystemOverview>> = const { std::cell::RefCell::new(None) };
}

fn progress_label(title: &str) -> &'static str {
    match title.split('·').next().unwrap_or(title).trim() {
        "1/5" => "[x----] STEP 1 OF 5",
        "2/5" => "[xx---] STEP 2 OF 5",
        "3/5" => "[xxx--] STEP 3 OF 5",
        "4/5" => "[xxxx-] STEP 4 OF 5",
        "5/5" => "[xxxxx] STEP 5 OF 5",
        _ => "[-----] SETUP",
    }
}

fn toggle_exclusive_selection(
    selected: &mut [bool],
    values: &[String],
    cursor: usize,
    exclusive_value: Option<&str>,
) {
    if selected.get(cursor).copied().unwrap_or(false) {
        selected[cursor] = false;
        return;
    }
    if let Some(exclusive) = exclusive_value {
        if values.get(cursor).is_some_and(|value| value == exclusive) {
            selected.fill(false);
        } else if let Some(index) = values.iter().position(|value| value == exclusive) {
            selected[index] = false;
        }
    }
    if let Some(value) = selected.get_mut(cursor) {
        *value = true;
    }
}

fn exclusive_select_all(values: &[String], exclusive_value: Option<&str>) -> Vec<bool> {
    if let Some(exclusive) = exclusive_value {
        return values.iter().map(|value| value == exclusive).collect();
    }
    vec![true; values.len()]
}

fn multi_select(title: &str, choices: &[Choice], defaults: &[bool]) -> Result<Option<Vec<usize>>> {
    multi_select_with_exclusive(title, choices, defaults, None)
}

fn multi_select_with_exclusive(
    title: &str,
    choices: &[Choice],
    defaults: &[bool],
    exclusive_value: Option<&str>,
) -> Result<Option<Vec<usize>>> {
    if choices.is_empty() {
        return Ok(Some(Vec::new()));
    }
    if choices.len() != defaults.len() {
        bail!("invalid wizard choice defaults");
    }
    let terminal = RawTerminal::new()?;
    let (width, height) = terminal_size(terminal.fd);
    let inner = width.saturating_sub(4);
    let mut selected = defaults.to_vec();
    let mut cursor = 0usize;
    let mut offset = 0usize;

    loop {
        let visible_rows = height.saturating_sub(20).max(1);
        if cursor < offset {
            offset = cursor;
        } else if cursor >= offset + visible_rows {
            offset = cursor + 1 - visible_rows;
        }

        let mut out = io::stdout().lock();
        write!(out, "\x1b[2J\x1b[H\x1b[?25l")?;
        let rule = "─".repeat(inner);
        let brand = fit_text("RICESHOWER", inner);
        let subtitle = fit_text("✦  DEBIAN DESKTOP INSTALLER  ✦", inner);
        writeln!(out, "\x1b[1;36m┌{}┐\x1b[0m", rule)?;
        writeln!(
            out,
            "\x1b[1;36m│\x1b[0m\x1b[1;95m{:^width$}\x1b[0m\x1b[1;36m│\x1b[0m",
            brand,
            width = inner
        )?;
        writeln!(
            out,
            "\x1b[1;36m│\x1b[0m\x1b[95m{:^width$}\x1b[0m\x1b[1;36m│\x1b[0m",
            subtitle,
            width = inner
        )?;
        writeln!(
            out,
            "\x1b[1;36m│\x1b[0m  \x1b[1;32m●\x1b[0m \x1b[32mSystem detected\x1b[0m{:pad$}\x1b[1;36m│\x1b[0m",
            "",
            pad = inner.saturating_sub(20)
        )?;
        writeln!(
            out,
            "\x1b[1;36m│\x1b[0m  \x1b[1;36m●\x1b[0m \x1b[36mReady to configure\x1b[0m{:pad$}\x1b[1;36m│\x1b[0m",
            "",
            pad = inner.saturating_sub(22)
        )?;
        let overview = WIZARD_OVERVIEW.with(|value| value.borrow().clone());
        if let Some(info) = overview {
            for (label, value) in [
                ("OS", info.os.as_str()),
                ("CPU", info.cpu.as_str()),
                ("GPU", info.gpu.as_str()),
                ("Disk /", info.storage.as_str()),
            ] {
                let line = fit_text(&format!("  {label:<6} {value}"), inner.saturating_sub(2));
                writeln!(
                    out,
                    "\x1b[1;36m│\x1b[0m {}{:pad$}\x1b[1;36m│\x1b[0m",
                    line,
                    "",
                    pad = inner.saturating_sub(line.chars().count() + 1)
                )?;
            }
        }
        writeln!(out, "\x1b[1;36m├{}┤\x1b[0m", rule)?;
        let title_line = fit_text(title, inner);
        writeln!(
            out,
            "\x1b[1;36m│\x1b[0m \x1b[1;37m{}\x1b[0m{:pad$}\x1b[1;36m│\x1b[0m",
            title_line,
            "",
            pad = inner.saturating_sub(title_line.chars().count() + 1)
        )?;
        let progress = fit_text(progress_label(title), inner.saturating_sub(2));
        writeln!(
            out,
            "\x1b[1;36m│\x1b[0m \x1b[36m{}\x1b[0m{:pad$}\x1b[1;36m│\x1b[0m",
            progress,
            "",
            pad = inner.saturating_sub(progress.chars().count() + 1)
        )?;
        writeln!(out, "\x1b[1;36m├{}┤\x1b[0m", rule)?;
        for index in offset..(offset + visible_rows).min(choices.len()) {
            let choice = &choices[index];
            let marker = if index == cursor { "›" } else { " " };
            let (check, color) = if selected[index] {
                ("[x]", "\x1b[1;32m")
            } else {
                ("[ ]", "\x1b[90m")
            };
            let prefix = format!(" {} {} ", marker, check);
            let description = if choice.description.is_empty() {
                String::new()
            } else {
                format!("  ·  {}", choice.description)
            };
            let available = inner.saturating_sub(prefix.chars().count() + 1);
            let label = fit_text(&format!("{}{}", choice.label, description), available);
            let line = format!("{prefix}{label}");
            let padding = inner.saturating_sub(line.chars().count() + 1);
            if index == cursor {
                writeln!(
                    out,
                    "\x1b[1;36m│\x1b[0m\x1b[46;30m{}\x1b[0m{:pad$}\x1b[1;36m│\x1b[0m",
                    line,
                    "",
                    pad = padding
                )?;
            } else {
                writeln!(
                    out,
                    "\x1b[1;36m│\x1b[0m {marker}{color}{check} {label}\x1b[0m{:pad$}\x1b[1;36m│\x1b[0m",
                    "",
                    pad = inner.saturating_sub(line.chars().count() + 1)
                )?;
            }
        }
        let count = selected.iter().filter(|value| **value).count();
        writeln!(out, "\x1b[1;36m├{}┤\x1b[0m", rule)?;
        let status = format!(" SELECTED  {count} / {} ", choices.len());
        let status = fit_text(&status, inner.saturating_sub(2));
        writeln!(
            out,
            "\x1b[1;36m│\x1b[0m \x1b[1;32m{}\x1b[0m{:pad$}\x1b[1;36m│\x1b[0m",
            status,
            "",
            pad = inner.saturating_sub(status.chars().count() + 1)
        )?;
        let help = "↑/↓ Move   SPACE Toggle   A All   N None   ENTER Continue   Q Quit";
        let help = fit_text(help, inner.saturating_sub(2));
        writeln!(
            out,
            "\x1b[1;36m│\x1b[0m \x1b[90m{}\x1b[0m{:pad$}\x1b[1;36m│\x1b[0m",
            help,
            "",
            pad = inner.saturating_sub(help.chars().count() + 1)
        )?;
        writeln!(out, "\x1b[1;36m└{}┘\x1b[0m", rule)?;
        if choices.len() > visible_rows {
            writeln!(
                out,
                "\x1b[90m  Showing {}–{} of {} options\x1b[0m",
                offset + 1,
                (offset + visible_rows).min(choices.len()),
                choices.len()
            )?;
        }
        out.flush()?;
        drop(out);

        match read_key()? {
            Key::Up => cursor = cursor.saturating_sub(1),
            Key::Down => cursor = (cursor + 1).min(choices.len() - 1),
            Key::Space => {
                let values = choices
                    .iter()
                    .map(|choice| choice.value.clone())
                    .collect::<Vec<_>>();
                toggle_exclusive_selection(&mut selected, &values, cursor, exclusive_value);
            }
            Key::Enter => {
                return Ok(Some(
                    selected
                        .iter()
                        .enumerate()
                        .filter_map(|(index, value)| value.then_some(index))
                        .collect(),
                ));
            }
            Key::SelectAll => {
                let values = choices
                    .iter()
                    .map(|choice| choice.value.clone())
                    .collect::<Vec<_>>();
                selected = exclusive_select_all(&values, exclusive_value);
            }
            Key::SelectNone => selected.fill(false),
            Key::ConfirmYes => {}
            Key::Cancel => return Ok(None),
            Key::Other => {}
        }
    }
}
enum Key {
    Up,
    Down,
    Space,
    Enter,
    SelectAll,
    SelectNone,
    ConfirmYes,
    Cancel,
    Other,
}

fn read_key() -> Result<Key> {
    let mut stdin = io::stdin().lock();
    let mut byte = [0u8; 1];
    stdin.read_exact(&mut byte)?;
    match byte[0] {
        b' ' => Ok(Key::Space),
        b'\r' | b'\n' => Ok(Key::Enter),
        b'a' | b'A' => Ok(Key::SelectAll),
        b'n' | b'N' => Ok(Key::SelectNone),
        b'y' | b'Y' => Ok(Key::ConfirmYes),
        b'q' | b'Q' | 3 | 27 => {
            if byte[0] == 27 {
                let mut sequence = [0u8; 2];
                if stdin.read_exact(&mut sequence).is_ok() && sequence[0] == b'[' {
                    return match sequence[1] {
                        b'A' => Ok(Key::Up),
                        b'B' => Ok(Key::Down),
                        _ => Ok(Key::Cancel),
                    };
                }
            }
            Ok(Key::Cancel)
        }
        _ => Ok(Key::Other),
    }
}

fn confirm_install() -> Result<bool> {
    let _terminal = RawTerminal::new()?;
    let mut out = io::stdout().lock();
    writeln!(out, "\x1b[2J\x1b[H\x1b[1;36mInstallation summary\x1b[0m")?;
    writeln!(
        out,
        "Press \x1b[1;32mY\x1b[0m to install, \x1b[1;31mN\x1b[0m to cancel."
    )?;
    out.flush()?;
    drop(out);
    loop {
        match read_key()? {
            Key::ConfirmYes => return Ok(true),
            Key::Cancel | Key::SelectNone => return Ok(false),
            Key::SelectAll => {}
            Key::Enter | Key::Space | Key::Up | Key::Down | Key::Other => {}
        }
    }
}

pub(super) fn wizard(
    manifest: &Manifest,
    dry_run: bool,
    yes: bool,
    dotfiles_dir: &Path,
    profiles_dir: &Path,
    apps_dir: &Path,
) -> Result<()> {
    let os = distro::read_os_release()?;
    let distro_id = distro::detect_distro(&os);
    let distro = manifest
        .distros
        .get(&distro_id)
        .with_context(|| format!("distro '{distro_id}' is not in the manifest"))?;
    println!("riceshower-debian installation wizard");
    println!(
        "distro: {}",
        os.get("PRETTY_NAME")
            .map(String::as_str)
            .unwrap_or(&distro_id)
    );
    if let Some(version) = super::version::matching_version(distro, &os) {
        println!("suite: {} (tier {})", version.id, version.tier);
    }
    let detected = hardware::detect(&SystemRunner)?;
    let gpu_summary = detected
        .gpu_devices
        .first()
        .map(|device| {
            format!(
                "{} {} ({})",
                device.vendor,
                device.device_id.as_deref().unwrap_or("device id unknown"),
                device.driver.as_deref().unwrap_or("driver unknown")
            )
        })
        .unwrap_or_else(|| detected.gpu.to_string());
    let os_name = os
        .get("PRETTY_NAME")
        .map(String::as_str)
        .unwrap_or(&distro_id);
    let overview = collect_system_overview(os_name, &gpu_summary, &SystemRunner);
    WIZARD_OVERVIEW.with(|value| *value.borrow_mut() = Some(overview));
    println!("gpu: {}", detected.gpu);
    for device in &detected.gpu_devices {
        println!(
            "  {}: {} (PCI {}:{}) driver={} drm={}",
            device.pci_address,
            device.vendor,
            device.vendor_id,
            device.device_id.as_deref().unwrap_or("unknown"),
            device.driver.as_deref().unwrap_or("unbound"),
            if device.drm_available { "yes" } else { "no" }
        );
    }

    let selections = if yes {
        let components = manifest.ecosystem.components.clone();
        let greeter = components.iter().any(|id| id == "noctalia-greeter");
        (
            components,
            Vec::new(),
            greeter,
            Vec::new(),
            crate::package_managers::default_selection(),
            true,
            crate::zapret::is_installed(),
        )
    } else {
        let component_choices = manifest
            .ecosystem
            .components
            .iter()
            .filter_map(|id| {
                manifest.components.get(id).map(|component| Choice {
                    value: id.clone(),
                    label: component.name.clone(),
                    description: format!("{} · {}", component.id, component.build_system),
                })
            })
            .collect::<Vec<_>>();
        let component_defaults = vec![true; component_choices.len()];
        let selected = multi_select(
            "1/5 · Select Noctalia components",
            &component_choices,
            &component_defaults,
        )?
        .context("wizard cancelled")?;
        if selected.is_empty() {
            bail!("select at least one component");
        }
        let components = selected
            .into_iter()
            .map(|i| component_choices[i].value.clone())
            .collect::<Vec<_>>();

        let available_profiles = crate::profile::load(profiles_dir)?;
        let profile_choices = available_profiles
            .iter()
            .map(|(id, profile)| Choice {
                value: id.clone(),
                label: profile.name.clone(),
                description: if id == "all" {
                    "preset · mutually exclusive with individual profiles".to_string()
                } else {
                    format!("individual profile · {id}")
                },
            })
            .collect::<Vec<_>>();
        let profile_defaults = profile_choices
            .iter()
            .map(|choice| choice.value == "all")
            .collect::<Vec<_>>();
        let selected = multi_select_with_exclusive(
            "2/5 · Select software profiles (All is a preset; otherwise combine individual profiles)",
            &profile_choices,
            &profile_defaults,
            Some("all"),
        )?
        .context("wizard cancelled")?;
        if selected.is_empty() {
            bail!("select at least one profile (choose 'All' to use the default set)");
        }
        let profiles = selected
            .into_iter()
            .map(|i| profile_choices[i].value.clone())
            .collect::<Vec<_>>();

        let greeter = components.iter().any(|id| id == "noctalia-greeter");

        let available_apps = apps::load(apps_dir)?;
        let app_choices = available_apps
            .iter()
            .map(|app| Choice {
                value: app.id.clone(),
                label: app.name.clone(),
                description: format!("optional app · {}", app.kind),
            })
            .collect::<Vec<_>>();
        let app_defaults = app_choices
            .iter()
            .map(|choice| choice.value == "llama-cpp")
            .collect::<Vec<_>>();
        let selected = multi_select("3/5 · Optional applications", &app_choices, &app_defaults)?
            .context("wizard cancelled")?;
        let selected_apps = selected
            .into_iter()
            .map(|i| app_choices[i].value.clone())
            .collect::<Vec<_>>();
        let package_manager_choices = vec![
            Choice {
                value: "flatpak".to_string(),
                label: "Flatpak".to_string(),
                description: "desktop apps via Flathub".to_string(),
            },
            Choice {
                value: "appimage".to_string(),
                label: "AppImage".to_string(),
                description: "portable apps · ~/Applications".to_string(),
            },
            Choice {
                value: "nix".to_string(),
                label: "Nix".to_string(),
                description: "Debian nix-bin + systemd integration".to_string(),
            },
            Choice {
                value: "kiri".to_string(),
                label: "Kiri".to_string(),
                description: "Kiri Lite container engine · no desktop UI or sample containers"
                    .to_string(),
            },
        ];
        let package_manager_selected = multi_select(
            "4/5 · Select package managers (APT required; Node.js/npm/pnpm are base tooling)",
            &package_manager_choices,
            &[true; 4],
        )?
        .context("wizard cancelled")?;
        let mut package_managers = vec![crate::package_managers::ManagerId::Apt];
        for index in package_manager_selected {
            package_managers.push(match package_manager_choices[index].value.as_str() {
                "flatpak" => crate::package_managers::ManagerId::Flatpak,
                "appimage" => crate::package_managers::ManagerId::AppImage,
                "nix" => crate::package_managers::ManagerId::Nix,
                "kiri" => crate::package_managers::ManagerId::Kiri,
                _ => unreachable!("wizard package manager choices are static"),
            });
        }
        let package_managers = crate::package_managers::resolve_selection(&package_managers)?;

        let network_choices = vec![
            Choice {
                value: "cloudflare-doh".to_string(),
                label: "Cloudflare DNS-over-HTTPS".to_string(),
                description:
                    "Cloudflare → Quad9 DoH · active health monitor · automatic failover/recovery"
                        .to_string(),
            },
            Choice {
                value: "zapret2".to_string(),
                label: "Zapret2 DPI bypass".to_string(),
                description: "optional source build · nftables · ISP-specific tuning".to_string(),
            },
        ];
        let network_defaults = [false, crate::zapret::is_installed()];
        let network_selected = multi_select(
            "5/5 · Network privacy and DPI bypass",
            &network_choices,
            &network_defaults,
        )?
        .context("wizard cancelled")?;
        let cloudflare_dns = network_selected.contains(&0);
        let zapret2 = network_selected.contains(&1);
        (
            components,
            profiles,
            greeter,
            selected_apps,
            package_managers,
            cloudflare_dns,
            zapret2,
        )
    };
    let (components, profiles, greeter, selected_apps, package_managers, cloudflare_dns, zapret2) =
        selections;

    let profile_summary = if profiles.is_empty() {
        "all (default)".to_string()
    } else {
        profiles.join(", ")
    };
    let app_summary = if selected_apps.is_empty() {
        "none".to_string()
    } else {
        selected_apps.join(", ")
    };
    println!("\nSelected components: {}", components.join(", "));
    println!("Selected profiles: {profile_summary}");
    println!("Greeter: {}", if greeter { "yes" } else { "no" });
    println!("Optional apps: {app_summary}");
    println!("Developer toolchain: Node.js + npm + pnpm (base install)");
    println!("Upstream channel: latest upstream main (nightly source builds)");
    println!(
        "Package managers: {}",
        package_managers
            .iter()
            .map(|manager| format!("{manager:?}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    println!(
        "Cloudflare DoH DNS: {}",
        if cloudflare_dns { "enabled" } else { "skipped" }
    );
    println!(
        "Zapret2 DPI bypass: {}",
        if zapret2 { "enabled" } else { "skipped" }
    );

    let options = super::install::InstallOptions {
        requested: &components,
        profiles: &profiles,
        no_greeter: !greeter,
        latest: true,
        yes: true,
        cloudflare_dns,
        zapret2,
    };
    super::install::install_plan(
        manifest,
        distro,
        &os,
        true,
        dotfiles_dir,
        profiles_dir,
        super::install::InstallOptions {
            yes: false,
            ..options
        },
    )?;
    for id in &selected_apps {
        apps::install(apps_dir, id, true, &SystemRunner)?;
    }
    super::install_package_managers(&package_managers, true, distro)?;
    if dry_run {
        super::install::finish_network_features(distro, cloudflare_dns, zapret2, true)?;
        println!("dry-run: selection and plans validated; no changes made");
        return Ok(());
    }
    if !yes && !confirm_install()? {
        println!("Installation cancelled; no changes made.");
        return Ok(());
    }
    println!("Starting installation. Privileged operations will be shown and require sudo authorization.");

    super::install::install_plan(
        manifest,
        distro,
        &os,
        false,
        dotfiles_dir,
        profiles_dir,
        options,
    )?;

    super::install_package_managers(&package_managers, false, distro)?;

    let mut app_failures = Vec::new();
    for id in &selected_apps {
        if let Err(error) = apps::install(apps_dir, id, false, &SystemRunner) {
            eprintln!("application {id} failed: {error:#}");
            app_failures.push(id.clone());
        }
    }

    super::install::finish_network_features(distro, cloudflare_dns, zapret2, false)?;
    if !app_failures.is_empty() {
        bail!(
            "desktop components and final network features installed, but {} optional application(s) failed: {}",
            app_failures.len(),
            app_failures.join(", ")
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_profile_is_mutually_exclusive_with_individual_profiles() {
        let values = vec!["all".to_string(), "base".to_string(), "gaming".to_string()];
        let mut selected = vec![true, false, false];

        super::toggle_exclusive_selection(&mut selected, &values, 1, Some("all"));
        assert_eq!(selected, vec![false, true, false]);

        super::toggle_exclusive_selection(&mut selected, &values, 2, Some("all"));
        assert_eq!(selected, vec![false, true, true]);

        super::toggle_exclusive_selection(&mut selected, &values, 0, Some("all"));
        assert_eq!(selected, vec![true, false, false]);
    }

    #[test]
    fn select_all_profiles_means_the_all_preset_only() {
        let values = vec!["all".to_string(), "base".to_string(), "gaming".to_string()];
        assert_eq!(
            super::exclusive_select_all(&values, Some("all")),
            vec![true, false, false]
        );
    }

    #[test]
    fn wizard_progress_represents_all_five_selection_steps() {
        assert_eq!(progress_label("1/5 · Components"), "[x----] STEP 1 OF 5");
        assert_eq!(progress_label("2/5 · Profiles"), "[xx---] STEP 2 OF 5");
        assert_eq!(progress_label("3/5 · Applications"), "[xxx--] STEP 3 OF 5");
        assert_eq!(
            progress_label("4/5 · Package managers"),
            "[xxxx-] STEP 4 OF 5"
        );
        assert_eq!(progress_label("5/5 · Network"), "[xxxxx] STEP 5 OF 5");
    }

    #[test]
    fn cpu_summary_reports_model_and_core_counts() {
        let info = "processor : 0\nmodel name : Example CPU\ncpu cores : 4\nprocessor : 1\n";
        assert_eq!(cpu_summary(info), "Example CPU (4C/2T)");
    }

    #[test]
    fn root_storage_summary_parses_df_output() {
        let output = "Filesystem Size Used Avail Use% Mounted on\n/dev/sda2 100G 40G 60G 40% /\n";
        assert_eq!(
            root_storage_summary(output),
            "100G total · 60G free · 40% used"
        );
    }

    #[test]
    fn fit_text_keeps_short_values_and_truncates_long_values() {
        assert_eq!(fit_text("short", 8), "short");
        assert_eq!(fit_text("long-value", 5), "long…");
        assert_eq!(fit_text("abcdef", 1), "…");
    }

    #[test]
    fn default_wizard_selection_includes_greeter_with_ecosystem() {
        let manifest =
            crate::manifest::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest")).unwrap();
        let defaults = manifest.ecosystem.components.clone();
        assert!(!defaults.is_empty());
        assert!(defaults.iter().any(|id| id == "noctalia-greeter"));
    }
    #[test]
    fn system_overview_does_not_make_unsolicited_public_ip_requests() {
        use crate::process::{CommandOutput, Runner};
        use std::cell::RefCell;
        use std::time::Duration;

        struct RecordingRunner {
            programs: RefCell<Vec<String>>,
        }

        impl Runner for RecordingRunner {
            fn run(&self, program: &str, _: &[&str]) -> anyhow::Result<CommandOutput> {
                self.programs.borrow_mut().push(program.to_string());
                Ok(CommandOutput {
                    success: false,
                    code: Some(1),
                    stdout: String::new(),
                    stderr: String::new(),
                })
            }

            fn run_with_stdin(
                &self,
                _: &str,
                _: &[&str],
                _: &str,
            ) -> anyhow::Result<CommandOutput> {
                anyhow::bail!("unexpected stdin")
            }

            fn run_with_timeout(
                &self,
                program: &str,
                _: &[&str],
                _: Duration,
            ) -> anyhow::Result<CommandOutput> {
                self.programs.borrow_mut().push(program.to_string());
                Ok(CommandOutput {
                    success: true,
                    code: Some(0),
                    stdout: if program == "df" {
                        "Filesystem Size Used Avail Use% Mounted on\\n/dev/root 20G 5G 15G 25% /\\n"
                            .into()
                    } else {
                        "203.0.113.10".into()
                    },
                    stderr: String::new(),
                })
            }
        }

        let runner = RecordingRunner {
            programs: RefCell::new(Vec::new()),
        };
        let _ = collect_system_overview("Debian", "GPU", &runner);
        assert_eq!(*runner.programs.borrow(), vec!["df".to_string()]);
    }
}

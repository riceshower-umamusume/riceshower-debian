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
        // Keep output post-processing enabled so `\n` is rendered as CRLF.
        // cfmakeraw disables OPOST, which otherwise makes each TUI line start
        // where the previous line ended on terminals that require carriage return.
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

fn multi_select(title: &str, choices: &[Choice], defaults: &[bool]) -> Result<Option<Vec<usize>>> {
    if choices.is_empty() {
        return Ok(Some(Vec::new()));
    }
    if choices.len() != defaults.len() {
        bail!("invalid wizard choice defaults");
    }
    let _terminal = RawTerminal::new()?;
    let mut selected = defaults.to_vec();
    let mut cursor = 0usize;
    loop {
        let mut out = io::stdout().lock();
        write!(out, "\x1b[2J\x1b[H\x1b[?25l")?;
        writeln!(
            out,
            "\x1b[1;36m riceshower-debian · Installation Wizard\x1b[0m"
        )?;
        writeln!(out, "\x1b[1m{title}\x1b[0m")?;
        writeln!(
            out,
            "↑/↓ move   Space toggle   Enter continue   a select all   n select none   q cancel\n"
        )?;
        for (index, choice) in choices.iter().enumerate() {
            let pointer = if index == cursor {
                "\x1b[1;36m❯"
            } else {
                " "
            };
            let checkbox = if selected[index] {
                "\x1b[1;32m[x]"
            } else {
                "\x1b[90m[ ]"
            };
            let reset = "\x1b[0m";
            writeln!(
                out,
                "{pointer}{reset} {checkbox}{reset} \x1b[1m{}\x1b[0m",
                choice.label
            )?;
            if !choice.description.is_empty() {
                writeln!(out, "      \x1b[90m{}\x1b[0m", choice.description)?;
            }
        }
        writeln!(
            out,
            "\nSelected: {}/{}",
            selected.iter().filter(|v| **v).count(),
            choices.len()
        )?;
        out.flush()?;
        drop(out);

        let key = read_key()?;
        match key {
            Key::Up => cursor = cursor.saturating_sub(1),
            Key::Down => cursor = (cursor + 1).min(choices.len() - 1),
            Key::Space => selected[cursor] = !selected[cursor],
            Key::Enter => {
                return Ok(Some(
                    selected
                        .iter()
                        .enumerate()
                        .filter_map(|(i, value)| value.then_some(i))
                        .collect(),
                ));
            }
            Key::SelectAll => selected.fill(true),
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

    let (components, profiles, greeter, selected_apps) = if yes {
        let components = manifest
            .ecosystem
            .components
            .iter()
            .filter(|id| id.as_str() != "noctalia-greeter")
            .cloned()
            .collect::<Vec<_>>();
        (components, Vec::new(), false, Vec::new())
    } else {
        let component_choices = manifest
            .ecosystem
            .components
            .iter()
            .filter(|id| id.as_str() != "noctalia-greeter")
            .filter_map(|id| {
                manifest.components.get(id).map(|component| Choice {
                    value: id.clone(),
                    label: component.name.clone(),
                    description: format!("{} · {}", component.id, component.build_system),
                })
            })
            .collect::<Vec<_>>();
        let component_defaults = component_choices
            .iter()
            .map(|choice| choice.value != "noctalia-greeter")
            .collect::<Vec<_>>();
        let selected = multi_select(
            "1/4 · Select Noctalia components",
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
                description: format!("profile: {id}"),
            })
            .collect::<Vec<_>>();
        let profile_defaults = profile_choices
            .iter()
            .map(|choice| choice.value == "all")
            .collect::<Vec<_>>();
        let selected = multi_select(
            "2/4 · Select software profiles",
            &profile_choices,
            &profile_defaults,
        )?
        .context("wizard cancelled")?;
        if selected.is_empty() {
            bail!("select at least one profile (choose 'All' to use the default set)");
        }
        let profiles = selected
            .into_iter()
            .map(|i| profile_choices[i].value.clone())
            .collect::<Vec<_>>();

        let greeter_choices = vec![Choice {
            value: "greeter".into(),
            label: "Noctalia Greeter".into(),
            description:
                "Opt-in login screen integration; may change the display manager for the next boot"
                    .into(),
        }];
        let greeter = !multi_select("3/4 · Optional login manager", &greeter_choices, &[false])?
            .context("wizard cancelled")?
            .is_empty();

        let available_apps = apps::load(apps_dir)?;
        let app_choices = available_apps
            .iter()
            .map(|app| Choice {
                value: app.id.clone(),
                label: app.name.clone(),
                description: format!("optional app · {}", app.kind),
            })
            .collect::<Vec<_>>();
        let selected = multi_select(
            "4/4 · Optional applications",
            &app_choices,
            &vec![false; app_choices.len()],
        )?
        .context("wizard cancelled")?;
        let selected_apps = selected
            .into_iter()
            .map(|i| app_choices[i].value.clone())
            .collect::<Vec<_>>();
        (components, profiles, greeter, selected_apps)
    };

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

    let options = super::install::InstallOptions {
        requested: &components,
        profiles: &profiles,
        no_greeter: !greeter,
        latest: false,
        yes: true,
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
    if dry_run {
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
    for id in selected_apps {
        apps::install(apps_dir, &id, false, &SystemRunner)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_wizard_selection_skips_opt_in_greeter() {
        let manifest =
            crate::manifest::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest")).unwrap();
        let defaults = manifest
            .ecosystem
            .components
            .iter()
            .filter(|id| id.as_str() != "noctalia-greeter")
            .cloned()
            .collect::<Vec<_>>();
        assert!(!defaults.is_empty());
        assert!(!defaults.iter().any(|id| id == "noctalia-greeter"));
    }
}

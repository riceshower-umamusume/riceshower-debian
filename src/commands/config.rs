use crate::dns;
use crate::dotfiles;
use crate::hardware;
use crate::process::{SudoRunner, SystemRunner};
use anyhow::{Context, Result};
use std::fs;
use std::path::Path;

pub(super) fn config(dotfiles_dir: &Path, dry_run: bool) -> Result<()> {
    config_for_install(dotfiles_dir, dry_run, true)
}

pub(super) fn config_for_install(
    dotfiles_dir: &Path,
    dry_run: bool,
    apply_default_dns: bool,
) -> Result<()> {
    let home = crate::xdg::home()?;
    let home = home.as_path();
    let detected = hardware::detect(&SystemRunner)?;
    println!("hardware: gpu={}", detected.gpu);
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

    for output in &detected.outputs {
        if let Some(mode) = output.best_mode() {
            println!("  {}: {}", output.connector, mode.label());
        }
    }
    println!("dotfiles:");
    dotfiles::apply(dotfiles_dir, home, dry_run)?;
    warn_unsafe_startup_sources(home);
    let display = hardware::display_toml(&detected);
    if display.is_empty() {
        println!("  display: no running Umbriel output detected");
    } else {
        let default_display = fs::read_to_string(dotfiles_dir.join("files/umbriel/display.toml"))
            .context("reading default Umbriel display layout")?;
        dotfiles::write_display(home, &display, &default_display, dry_run)?;
    }
    let sudo = SudoRunner::new(SystemRunner);
    if apply_default_dns {
        dns::apply(&sudo, dry_run)?;
    } else {
        println!("dns: skipping default resolver drop-in because Cloudflare DoH is selected");
    }
    crate::shell::ensure_zsh(&sudo, dry_run)?;
    Ok(())
}

fn warn_unsafe_startup_sources(home: &Path) {
    for name in [
        ".bash_profile",
        ".bash_login",
        ".profile",
        ".bashrc",
        ".zshenv",
        ".zprofile",
        ".zshrc",
    ] {
        let path = home.join(name);
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        for (line_number, line) in content.lines().enumerate() {
            if line.contains(".local/bin/env")
                && !line.contains("-f")
                && !line.contains("-r")
                && !line.contains("&&")
            {
                eprintln!(
                    "warning: possibly unguarded .local/bin/env source in {}:{}; guard it with [ -r \"$HOME/.local/bin/env\" ]",
                    path.display(),
                    line_number + 1
                );
            }
        }
    }
}

pub(super) fn hardware_command() -> Result<()> {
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

    println!(
        "recommended packages: {}",
        crate::hardware::recommended_packages_for_devices(&detected.gpu_devices).join(", ")
    );
    if detected.outputs.is_empty() {
        println!("outputs: unavailable (is Umbriel running?)");
    }
    for output in &detected.outputs {
        match output.best_mode() {
            Some(mode) => println!("  {}: {}", output.connector, mode.label()),
            None => println!("  {}: no modes", output.connector),
        }
    }
    let display = hardware::display_toml(&detected);
    if !display.is_empty() {
        println!("\nsuggested display config:\n{display}");
    }
    Ok(())
}

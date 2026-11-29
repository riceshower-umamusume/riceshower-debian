use crate::dns;
use crate::dotfiles;
use crate::hardware;
use crate::process::{SudoRunner, SystemRunner};
use anyhow::Result;
use std::path::Path;

pub(super) fn config(dotfiles_dir: &Path, dry_run: bool) -> Result<()> {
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
    let display = hardware::display_toml(&detected);
    if display.is_empty() {
        println!("  display: no running Umbriel output detected");
    } else {
        dotfiles::write_display(home, &display, dry_run)?;
    }
    let sudo = SudoRunner::new(SystemRunner);
    dns::apply(&sudo, dry_run)?;
    crate::shell::ensure_zsh(&sudo, dry_run)?;
    Ok(())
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
        detected.gpu.recommended_packages().join(", ")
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

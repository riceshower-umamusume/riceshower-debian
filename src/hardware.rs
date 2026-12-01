use crate::process::Runner;
use anyhow::Result;
use std::fmt;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GpuVendor {
    Amd,
    Intel,
    Nvidia,
    Unknown,
}

impl GpuVendor {
    pub fn recommended_packages(self) -> &'static [&'static str] {
        match self {
            GpuVendor::Amd => &[
                "firmware-amd-graphics",
                "mesa-vulkan-drivers",
                "vulkan-tools",
            ],
            GpuVendor::Intel => &[
                "firmware-intel-graphics",
                "intel-media-va-driver",
                "mesa-vulkan-drivers",
                "vulkan-tools",
            ],
            GpuVendor::Nvidia => &["nvidia-driver", "nvidia-vulkan-icd"],
            GpuVendor::Unknown => &[],
        }
    }
}

impl fmt::Display for GpuVendor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            GpuVendor::Amd => "amd",
            GpuVendor::Intel => "intel",
            GpuVendor::Nvidia => "nvidia",
            GpuVendor::Unknown => "unknown",
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    pub refresh: f64,
}

impl Mode {
    pub fn label(&self) -> String {
        let refresh = if self.refresh.fract() == 0.0 {
            format!("{}", self.refresh as u64)
        } else {
            format!("{}", self.refresh)
        };
        format!("{}x{}@{}", self.width, self.height, refresh)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub connector: String,
    pub modes: Vec<Mode>,
}

impl Output {
    pub fn best_mode(&self) -> Option<&Mode> {
        self.modes.iter().max_by_key(|mode| {
            (
                mode.width.saturating_mul(mode.height),
                (mode.refresh * 1000.0) as u64,
            )
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GpuDevice {
    pub pci_address: String,
    pub vendor: GpuVendor,
    pub vendor_id: String,
    pub device_id: Option<String>,
    pub driver: Option<String>,
    pub drm_available: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hardware {
    pub gpu: GpuVendor,
    pub gpu_devices: Vec<GpuDevice>,
    pub outputs: Vec<Output>,
}

pub fn detect(runner: &dyn Runner) -> Result<Hardware> {
    let gpu_devices = detect_gpu_devices(
        Path::new("/sys/class/drm"),
        Path::new("/sys/bus/pci/devices"),
    );
    let gpu = gpu_devices
        .iter()
        .find(|device| device.vendor != GpuVendor::Unknown)
        .map(|device| device.vendor)
        .unwrap_or(GpuVendor::Unknown);
    let outputs = match runner.run("umbriel", &["outputs"]) {
        Ok(output) if output.success => parse_umbriel_outputs(&output.stdout),
        _ => Vec::new(),
    };
    Ok(Hardware {
        gpu,
        gpu_devices,
        outputs,
    })
}

pub fn detect_gpu(drm_root: &Path) -> GpuVendor {
    let no_pci_root = drm_root.join(".no-pci-sysfs");
    detect_gpu_devices(drm_root, &no_pci_root)
        .into_iter()
        .find(|device| device.vendor != GpuVendor::Unknown)
        .map(|device| device.vendor)
        .unwrap_or(GpuVendor::Unknown)
}

pub fn recommended_packages_for_devices(devices: &[GpuDevice]) -> Vec<&'static str> {
    let mut packages = Vec::new();
    for device in devices {
        for package in device.vendor.recommended_packages() {
            if !packages.contains(package) {
                packages.push(*package);
            }
        }
    }
    packages.sort_unstable();
    packages
}

pub fn detect_gpu_devices(drm_root: &Path, pci_root: &Path) -> Vec<GpuDevice> {
    let drm_devices = drm_device_paths(drm_root);
    let mut devices = Vec::new();

    if let Ok(entries) = std::fs::read_dir(pci_root) {
        for entry in entries.flatten() {
            let device_path = entry.path();
            let class = read_trimmed(&device_path.join("class"));
            if !class.as_deref().is_some_and(is_display_class) {
                continue;
            }
            let Some(vendor_id) = read_trimmed(&device_path.join("vendor")) else {
                continue;
            };
            let vendor = parse_gpu_vendor(&vendor_id);
            let device_id = read_trimmed(&device_path.join("device"));
            let driver = std::fs::read_link(device_path.join("driver"))
                .ok()
                .and_then(|path| {
                    path.file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                });
            let canonical = device_path.canonicalize().ok();
            let drm_available = canonical
                .as_ref()
                .is_some_and(|path| drm_devices.contains(path));
            devices.push(GpuDevice {
                pci_address: entry.file_name().to_string_lossy().into_owned(),
                vendor,
                vendor_id,
                device_id,
                driver,
                drm_available,
            });
        }
    }

    if devices.is_empty() {
        if let Ok(entries) = std::fs::read_dir(drm_root) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !is_drm_card(&name) {
                    continue;
                }
                let device_path = entry.path().join("device");
                let Some(vendor_id) = read_trimmed(&device_path.join("vendor")) else {
                    continue;
                };
                let canonical = device_path.canonicalize().ok();
                let pci_address = canonical
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| name.clone());
                let driver = std::fs::read_link(device_path.join("driver"))
                    .ok()
                    .and_then(|path| {
                        path.file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                    });
                devices.push(GpuDevice {
                    pci_address,
                    vendor: parse_gpu_vendor(&vendor_id),
                    vendor_id,
                    device_id: read_trimmed(&device_path.join("device")),
                    driver,
                    drm_available: true,
                });
            }
        }
    }

    devices.sort_by(|left, right| left.pci_address.cmp(&right.pci_address));
    devices.dedup_by(|left, right| left.pci_address == right.pci_address);
    devices
}

fn drm_device_paths(drm_root: &Path) -> std::collections::HashSet<std::path::PathBuf> {
    let mut paths = std::collections::HashSet::new();
    let Ok(entries) = std::fs::read_dir(drm_root) else {
        return paths;
    };
    for entry in entries.flatten() {
        if !is_drm_card(&entry.file_name().to_string_lossy()) {
            continue;
        }
        if let Ok(path) = entry.path().join("device").canonicalize() {
            paths.insert(path);
        }
    }
    paths
}

fn is_drm_card(name: &str) -> bool {
    name.strip_prefix("card")
        .is_some_and(|suffix| !suffix.is_empty() && suffix.chars().all(|ch| ch.is_ascii_digit()))
}

fn is_display_class(class: &str) -> bool {
    u32::from_str_radix(class.trim_start_matches("0x"), 16).is_ok_and(|value| value >> 16 == 0x03)
}

fn read_trimmed(path: &Path) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty())
}

fn parse_gpu_vendor(vendor: &str) -> GpuVendor {
    match vendor.trim().to_ascii_lowercase().as_str() {
        "0x1002" | "1002" => GpuVendor::Amd,
        "0x8086" | "8086" => GpuVendor::Intel,
        "0x10de" | "10de" => GpuVendor::Nvidia,
        _ => GpuVendor::Unknown,
    }
}

pub fn parse_umbriel_outputs(text: &str) -> Vec<Output> {
    let mut outputs = Vec::new();
    let mut current: Option<Output> = None;
    for line in text.lines() {
        let indented = line.starts_with(' ') || line.starts_with('\t');
        let trimmed = line.trim();
        if !indented {
            if let Some(output) = current.take() {
                outputs.push(output);
            }
            if let Some(connector) = trimmed.split_whitespace().next() {
                if !connector.is_empty() {
                    current = Some(Output {
                        connector: connector.to_string(),
                        modes: Vec::new(),
                    });
                }
            }
            continue;
        }
        let Some(output) = current.as_mut() else {
            continue;
        };
        let Some((resolution, rest)) = trimmed.split_once(" @ ") else {
            continue;
        };
        let Some((width, height)) = resolution.split_once('x') else {
            continue;
        };
        let Some(refresh) = rest.split_whitespace().next() else {
            continue;
        };
        let (Ok(width), Ok(height), Ok(refresh)) = (
            width.parse::<u32>(),
            height.parse::<u32>(),
            refresh.parse::<f64>(),
        ) else {
            continue;
        };
        output.modes.push(Mode {
            width,
            height,
            refresh,
        });
    }
    if let Some(output) = current {
        outputs.push(output);
    }
    outputs
}

pub fn display_toml(hardware: &Hardware) -> String {
    let mut result = String::new();
    let mut horizontal_position = 0_u64;
    for output in &hardware.outputs {
        if let Some(mode) = output.best_mode() {
            result.push_str(&format!(
                "[output.{}]\nmode = \"{}\"\nposition = [{horizontal_position}, 0]\nscale = 1.0\n\n",
                output.connector,
                mode.label()
            ));
            horizontal_position += u64::from(mode.width);
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const OUTPUTS: &str = r#"DP-1 "Acer Technologies KB242Y P6 1522085FC4216 (DP-1)"
  Enabled: yes
  Modes:
    1920x1080 @ 60.000 Hz (preferred, current)
    1920x1080 @ 144.000 Hz
    1920x1080 @ 119.880 Hz
    1680x1050 @ 59.954 Hz
"#;

    #[test]
    fn parses_outputs_and_picks_highest_refresh_at_native_resolution() {
        let outputs = parse_umbriel_outputs(OUTPUTS);
        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0].connector, "DP-1");
        assert_eq!(outputs[0].modes.len(), 4);
        assert_eq!(outputs[0].best_mode().unwrap().label(), "1920x1080@144");
    }

    #[test]
    fn detects_intel_and_nvidia_gpu_from_sysfs() {
        for vendor in ["0x8086", "0x10de"] {
            let directory = tempfile::tempdir().unwrap();
            let device = directory.path().join("card0/device");
            fs::create_dir_all(&device).unwrap();
            fs::write(device.join("vendor"), format!("{vendor}\n")).unwrap();
            let expected = if vendor == "0x8086" {
                GpuVendor::Intel
            } else {
                GpuVendor::Nvidia
            };
            assert_eq!(detect_gpu(directory.path()), expected);
        }
    }

    #[test]
    fn detects_amd_gpu_from_sysfs() {
        let directory = tempfile::tempdir().unwrap();
        let device = directory.path().join("card0/device");
        fs::create_dir_all(&device).unwrap();
        fs::write(device.join("vendor"), "0x1002\n").unwrap();
        assert_eq!(detect_gpu(directory.path()), GpuVendor::Amd);
    }

    #[test]
    fn detects_gpu_from_pci_when_drm_has_no_cards() {
        let directory = tempfile::tempdir().unwrap();
        let pci = directory.path().join("pci");
        let drm = directory.path().join("drm");
        let device = pci.join("0000:03:00.0");
        fs::create_dir_all(&device).unwrap();
        fs::create_dir_all(&drm).unwrap();
        fs::write(device.join("class"), "0x030000\n").unwrap();
        fs::write(device.join("vendor"), "0x1002\n").unwrap();
        fs::write(device.join("device"), "0x6fdf\n").unwrap();

        let devices = detect_gpu_devices(&drm, &pci);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].vendor, GpuVendor::Amd);
        assert_eq!(devices[0].pci_address, "0000:03:00.0");
        assert_eq!(devices[0].device_id.as_deref(), Some("0x6fdf"));
        assert_eq!(devices[0].driver, None);
        assert!(!devices[0].drm_available);
    }

    #[test]
    fn ignores_pci_audio_functions_and_non_display_devices() {
        let directory = tempfile::tempdir().unwrap();
        let pci = directory.path().join("pci");
        let drm = directory.path().join("drm");
        let gpu = pci.join("0000:03:00.0");
        let audio = pci.join("0000:03:00.1");
        fs::create_dir_all(&gpu).unwrap();
        fs::create_dir_all(&audio).unwrap();
        fs::write(gpu.join("class"), "0x030000").unwrap();
        fs::write(gpu.join("vendor"), "0x1002").unwrap();
        fs::write(audio.join("class"), "0x040300").unwrap();
        fs::write(audio.join("vendor"), "0x1002").unwrap();

        let devices = detect_gpu_devices(&drm, &pci);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].pci_address, "0000:03:00.0");
    }

    #[test]
    fn reports_driver_and_drm_state_for_pci_gpu() {
        let directory = tempfile::tempdir().unwrap();
        let pci = directory.path().join("pci");
        let drm = directory.path().join("drm");
        let device = pci.join("0000:03:00.0");
        let driver = directory.path().join("drivers/amdgpu");
        fs::create_dir_all(&device).unwrap();
        fs::create_dir_all(&driver).unwrap();
        fs::write(device.join("class"), "0x030000").unwrap();
        fs::write(device.join("vendor"), "0x1002").unwrap();
        std::os::unix::fs::symlink(&driver, device.join("driver")).unwrap();
        fs::create_dir_all(drm.join("card0")).unwrap();
        std::os::unix::fs::symlink(&device, drm.join("card0/device")).unwrap();

        let devices = detect_gpu_devices(&drm, &pci);
        assert_eq!(devices[0].driver.as_deref(), Some("amdgpu"));
        assert!(devices[0].drm_available);
    }

    #[test]
    fn recommends_amd_graphics_packages() {
        assert!(GpuVendor::Amd
            .recommended_packages()
            .contains(&"mesa-vulkan-drivers"));
    }

    #[test]
    fn combines_driver_packages_for_every_detected_gpu_without_duplicates() {
        let devices = vec![
            GpuDevice {
                pci_address: "0000:00:02.0".into(),
                vendor: GpuVendor::Intel,
                vendor_id: "0x8086".into(),
                device_id: None,
                driver: None,
                drm_available: false,
            },
            GpuDevice {
                pci_address: "0000:01:00.0".into(),
                vendor: GpuVendor::Nvidia,
                vendor_id: "0x10de".into(),
                device_id: None,
                driver: None,
                drm_available: false,
            },
        ];
        let packages = recommended_packages_for_devices(&devices);
        assert!(packages.contains(&"firmware-intel-graphics"));
        assert!(packages.contains(&"intel-media-va-driver"));
        assert!(packages.contains(&"nvidia-driver"));
        assert!(packages.contains(&"nvidia-vulkan-icd"));
        assert_eq!(
            packages
                .iter()
                .filter(|package| **package == "mesa-vulkan-drivers")
                .count(),
            1
        );
    }

    #[test]
    fn display_toml_contains_output_mode() {
        let hardware = Hardware {
            gpu: GpuVendor::Amd,
            gpu_devices: Vec::new(),
            outputs: parse_umbriel_outputs(OUTPUTS),
        };
        let toml = display_toml(&hardware);
        assert!(toml.contains("[output.DP-1]"));
        assert!(toml.contains("mode = \"1920x1080@144\""));
    }
}

#[cfg(test)]
mod multi_monitor_layout_tests {
    use super::*;

    #[test]
    fn places_detected_monitors_side_by_side_without_overlapping() {
        let hardware = Hardware {
            gpu: GpuVendor::Intel,
            gpu_devices: Vec::new(),
            outputs: vec![
                Output {
                    connector: "DP-1".into(),
                    modes: vec![Mode {
                        width: 1920,
                        height: 1080,
                        refresh: 60.0,
                    }],
                },
                Output {
                    connector: "HDMI-A-1".into(),
                    modes: vec![Mode {
                        width: 1280,
                        height: 1024,
                        refresh: 60.0,
                    }],
                },
            ],
        };

        let config = display_toml(&hardware);
        assert!(config.contains("[output.DP-1]\nmode = \"1920x1080@60\"\nposition = [0, 0]"));
        assert!(config.contains("[output.HDMI-A-1]\nmode = \"1280x1024@60\"\nposition = [1920, 0]"));
    }
}

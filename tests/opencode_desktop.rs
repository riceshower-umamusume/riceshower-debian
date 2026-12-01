use std::fs;
use std::path::Path;

#[test]
fn opencode_desktop_uses_official_deb_channel_for_both_architectures() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("apps/opencode-desktop.toml")).unwrap();
    let parsed: toml::Value = toml::from_str(&manifest).unwrap();

    assert_eq!(parsed["id"].as_str(), Some("opencode-desktop"));
    assert_eq!(parsed["kind"].as_str(), Some("desktop_deb"));
    assert_eq!(
        parsed["deb_url_by_arch"]["amd64"].as_str(),
        Some("https://opencode.ai/update/api/latest/desktop/opencode/opencode-desktop-linux-amd64.deb")
    );
    assert_eq!(
        parsed["deb_url_by_arch"]["arm64"].as_str(),
        Some("https://opencode.ai/update/api/latest/desktop/opencode/opencode-desktop-linux-arm64.deb")
    );
    assert!(!manifest.contains("@opencode/cli"));
}

#[test]
fn opencode_desktop_installer_checks_package_name_version_and_architecture() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = fs::read_to_string(root.join("src/apps.rs")).unwrap();
    assert!(source.contains("\"desktop_deb\""));
    assert!(source.contains("dpkg-deb"));
    assert!(source.contains("package_name.trim() != \"opencode\""));
    assert!(source.contains("package_arch.trim() != arch"));
    assert!(source.contains("apt-get"));
    let script = fs::read_to_string(root.join("scripts/install-opencode-desktop.sh")).unwrap();
    assert!(script.contains("install-app opencode-desktop"));
    assert!(script.contains("--dry-run"));
    assert!(!script.contains("@opencode/cli"));
}

use std::fs;
use std::path::Path;

#[test]
fn opencode_desktop_uses_the_official_update_channel_for_both_debian_architectures() {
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
    assert!(parsed.get("github_release_api").is_none());
    assert!(!manifest.contains("@opencode/cli"));
}

#[test]
fn opencode_desktop_installer_validates_package_identity_and_architecture() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = fs::read_to_string(root.join("src/apps.rs")).unwrap();
    assert!(source.contains("\"desktop_deb\""));
    assert!(source.contains("dpkg-deb"));
    assert!(source.contains("Architecture"));
    assert!(source.contains("package_name.trim() != \"opencode\""));
    assert!(source.contains("package_arch.trim() != arch"));
    assert!(source.contains("apt-get"));
    assert!(!source.contains("github_release_api"));
    let script = fs::read_to_string(root.join("scripts/install-opencode-desktop.sh")).unwrap();
    assert!(script.contains("install-app opencode-desktop"));
    assert!(script.contains("--dry-run"));
    assert!(!script.contains("@opencode/cli"));
}

use std::fs;
use std::path::Path;

#[test]
fn opencode_desktop_uses_official_release_assets_for_both_debian_architectures() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("apps/opencode-desktop.toml")).unwrap();
    let parsed: toml::Value = toml::from_str(&manifest).unwrap();

    assert_eq!(parsed["id"].as_str(), Some("opencode-desktop"));
    assert_eq!(parsed["kind"].as_str(), Some("github-deb"));
    assert_eq!(
        parsed["github_release_api"].as_str(),
        Some("https://api.github.com/repos/anomalyco/opencode/releases?per_page=30")
    );
    assert_eq!(
        parsed["github_deb_assets"]["amd64"].as_str(),
        Some("opencode-desktop-linux-amd64.deb")
    );
    assert_eq!(
        parsed["github_deb_assets"]["arm64"].as_str(),
        Some("opencode-desktop-linux-arm64.deb")
    );
    assert!(!manifest.contains("@opencode/cli"));
}

#[test]
fn opencode_desktop_installer_verifies_release_digest_and_package_identity() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = fs::read_to_string(root.join("src/apps.rs")).unwrap();
    assert!(source.contains("\"github-deb\""));
    assert!(source.contains("sha256sum"));
    assert!(source.contains("apt-get"));
    assert!(source.contains("package_name != \"opencode\""));
    let script = fs::read_to_string(root.join("scripts/install-opencode-desktop.sh")).unwrap();
    assert!(script.contains("install-app opencode-desktop"));
    assert!(script.contains("--dry-run"));
    assert!(!script.contains("@opencode/cli"));
}

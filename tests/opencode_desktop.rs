use std::fs;
use std::path::Path;

#[test]
fn opencode_desktop_is_a_separate_optional_desktop_app() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = fs::read_to_string(root.join("apps/opencode-desktop.toml")).unwrap();
    assert!(manifest.contains("id = \"opencode-desktop\""));
    assert!(manifest.contains("kind = \"github-deb\""));
    assert!(manifest.contains("https://api.github.com/repos/anomalyco/opencode/releases/latest"));
    assert!(manifest.contains("opencode-desktop-linux-amd64.deb"));
    assert!(manifest.contains("opencode-desktop-linux-arm64.deb"));
    assert!(!manifest.contains("@opencode/cli"));
}

#[test]
fn opencode_desktop_installer_verifies_official_release_digest() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = fs::read_to_string(root.join("src/apps.rs")).unwrap();
    assert!(source.contains("\"github-deb\""));
    assert!(source.contains("sha256sum"));
    assert!(source.contains("apt-get"));
    let script = fs::read_to_string(root.join("scripts/install-opencode-desktop.sh")).unwrap();
    assert!(script.contains("install-app opencode-desktop"));
    assert!(!script.contains("@opencode/cli"));
}

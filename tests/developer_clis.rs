use std::fs;
use std::path::Path;

fn app_manifest(name: &str) -> toml::Value {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = fs::read_to_string(root.join("apps").join(name)).unwrap();
    toml::from_str(&source).unwrap()
}

#[test]
fn github_cli_uses_the_native_debian_package_and_verifies_installation() {
    let app = app_manifest("gh-cli.toml");
    assert_eq!(app["id"].as_str(), Some("gh-cli"));
    assert_eq!(app["kind"].as_str(), Some("apt"));
    assert_eq!(app["packages"][0].as_str(), Some("gh"));
    assert!(app.get("apt_source").is_none());
    assert_eq!(app["verify_command"][0].as_str(), Some("gh"));
    assert_eq!(app["verify_command"][1].as_str(), Some("--version"));
}

#[test]
fn cloudflare_cf_cli_uses_the_official_npm_package_and_node_22_or_newer() {
    let app = app_manifest("cloudflare-cli.toml");
    assert_eq!(app["id"].as_str(), Some("cloudflare-cli"));
    assert_eq!(app["kind"].as_str(), Some("npm_global"));
    assert_eq!(app["npm_package"].as_str(), Some("cf"));
    assert_eq!(app["min_node_major"].as_integer(), Some(22));
    assert_eq!(app["verify_command"][0].as_str(), Some("cf"));
    assert_eq!(app["verify_command"][1].as_str(), Some("--version"));
    assert!(app["notes"].as_str().unwrap().contains("Node.js 22"));
}

#[test]
fn wizard_installs_the_base_toolchain_before_optional_cli_apps() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = fs::read_to_string(root.join("src/commands/wizard.rs")).unwrap();
    let start = source.find("Starting installation").unwrap();
    let package_managers = source[start..]
        .find("crate::package_managers::install(&package_managers, false")
        .unwrap();
    let optional_apps = source[start..]
        .find("apps::install(apps_dir, id, false")
        .unwrap();
    assert!(
        package_managers < optional_apps,
        "Node.js/npm must be provisioned before the selected Cloudflare CLI is installed"
    );
}

#[test]
fn cli_app_catalog_does_not_install_authentication_credentials() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for name in ["gh-cli.toml", "cloudflare-cli.toml"] {
        let source = fs::read_to_string(root.join("apps").join(name)).unwrap();
        assert!(!source.contains("token"));
        assert!(!source.contains("login"));
        assert!(!source.contains("secret"));
    }
}

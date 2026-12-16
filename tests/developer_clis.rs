use std::fs;
use std::path::Path;

fn app_manifest(name: &str) -> toml::Value {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = fs::read_to_string(root.join("apps").join(name)).unwrap();
    toml::from_str(&source).unwrap()
}

#[test]
fn github_cli_is_built_from_pinned_source_and_installed_user_locally() {
    let app = app_manifest("gh-cli.toml");
    assert_eq!(app["id"].as_str(), Some("gh-cli"));
    assert_eq!(app["kind"].as_str(), Some("source"));
    assert_eq!(
        app["git_commit"].as_str(),
        Some("529111a21612ff1e29dc45e567a157df24e0e243")
    );
    assert_eq!(
        app["source_url"].as_str(),
        Some("https://github.com/cli/cli.git")
    );
    let build = app["build_command"].as_array().unwrap();
    let build = build
        .iter()
        .filter_map(toml::Value::as_str)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(build.contains("GOTOOLCHAIN=auto"));
    assert!(build.contains("go mod download"));
    assert!(build.contains("go test -p 8 ./..."));
    assert!(build.contains("TMPDIR="));
    assert!(build.contains("GOCACHE="));
    assert!(build.contains("GOMODCACHE="));
    assert!(build.contains("GOFLAGS=-p=8"));
    assert!(build.contains("GOMAXPROCS=8"));
    assert!(build.contains("GH_VERSION=2.106.0"));
    assert!(build.contains("make bin/gh manpages completions"));
    assert!(!build.contains("apt-get install -y gh"));
    let install = app["install_command"].as_array().unwrap();
    assert!(install.iter().any(|command| {
        command
            .as_str()
            .is_some_and(|command| command.contains("make install prefix="))
    }));
    assert_eq!(app["verify_command"][0].as_str(), Some("sh"));
    assert_eq!(app["verify_command"][1].as_str(), Some("-c"));
    assert!(app["verify_command"][2]
        .as_str()
        .unwrap()
        .contains("$HOME/.local/bin/gh"));
}

#[test]
fn github_cli_source_build_is_exercised_by_the_debian_sid_smoke_test() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let script = fs::read_to_string(root.join("tests/gh-cli-source-build.sh")).unwrap();
    assert!(script.contains("529111a21612ff1e29dc45e567a157df24e0e243"));
    assert!(script.contains("GOTOOLCHAIN=auto go test -p 8 ./..."));
    assert!(script.contains("GOCACHE="));
    assert!(script.contains("GOMODCACHE="));
    assert!(script.contains("GOFLAGS=-p=8"));
    assert!(script.contains("make bin/gh manpages completions"));
    assert!(script.contains(r#"make install prefix="$stage/usr/local""#));
    assert!(!script.contains("DESTDIR="));
    assert!(script.contains("gh version 2.106.0"));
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
        .find("super::install_package_managers(&package_managers, false")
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

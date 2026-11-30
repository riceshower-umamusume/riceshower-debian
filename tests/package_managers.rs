use noctalia_setup::package_managers::{
    default_selection, install_plan, resolve_selection, ManagerId, PackageAction,
};

#[test]
fn default_selection_includes_all_five_confirmed_managers() {
    let selected = default_selection();
    for manager in [
        ManagerId::Apt,
        ManagerId::Flatpak,
        ManagerId::AppImage,
        ManagerId::Nix,
        ManagerId::Distrobox,
    ] {
        assert!(selected.contains(&manager), "missing {manager:?}");
    }
}

#[test]
fn apt_is_always_required_even_when_not_selected() {
    let selected = resolve_selection(&[]).unwrap();
    assert_eq!(selected, vec![ManagerId::Apt]);
}

#[test]
fn distrobox_selection_adds_podman_as_a_dependency() {
    let selected = resolve_selection(&[ManagerId::Distrobox]).unwrap();
    assert!(selected.contains(&ManagerId::Distrobox));
    assert!(selected.contains(&ManagerId::Podman));
    assert!(selected.contains(&ManagerId::Apt));
}

#[test]
fn install_plan_uses_debian_packages_and_never_docker() {
    let plan = install_plan(&[
        ManagerId::Apt,
        ManagerId::Flatpak,
        ManagerId::AppImage,
        ManagerId::Nix,
        ManagerId::Distrobox,
    ])
    .unwrap();
    let packages = plan
        .iter()
        .filter_map(|action| match action {
            PackageAction::InstallAptPackage(name) => Some(name.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    for package in [
        "flatpak",
        "fuse3",
        "libfuse2t64",
        "nix-bin",
        "nix-setup-systemd",
        "podman",
        "distrobox",
        "uidmap",
        "slirp4netns",
        "fuse-overlayfs",
    ] {
        assert!(packages.contains(&package), "missing package {package}");
    }
    assert!(!packages.iter().any(|package| package.contains("docker")));
}

#[test]
fn appimage_is_runtime_support_not_a_fake_repository_manager() {
    let plan = install_plan(&[ManagerId::AppImage]).unwrap();
    assert!(plan.iter().any(|action| matches!(
        action,
        PackageAction::CreateUserDirectory(path) if path == "Applications"
    )));
    assert!(plan.iter().any(|action| matches!(
        action,
        PackageAction::InstallAptPackage(name) if name == "libfuse2t64"
    )));
}

#[test]
fn podman_is_configured_rootless_and_no_container_is_created() {
    let plan = install_plan(&[ManagerId::Distrobox]).unwrap();
    assert!(plan
        .iter()
        .any(|action| matches!(action, PackageAction::ConfigureRootlessPodman)));
    assert!(!plan
        .iter()
        .any(|action| matches!(action, PackageAction::CreateContainer(_))));
}

# RiceShower desktop application and CLI

RiceShower ships two native Rust executables backed by the same installer engine:

- riceshower: terminal CLI and interactive TUI wizard.
- riceshower-gui: desktop GUI for mouse-driven setup and maintenance.

The GUI delegates operations to the CLI with explicit manifest and data paths. This keeps install, update, repair, diagnostics and uninstall behavior in one implementation rather than duplicating system-changing logic in the UI.

## One-time installation

From a fresh Debian checkout, run:

    ./install.sh

The installer builds both release binaries, launches the TUI wizard, and after a successful setup installs:

- ~/.local/bin/riceshower
- ~/.local/bin/riceshower-gui
- the app catalog, profiles, manifest and scripts under XDG_DATA_HOME/riceshower (or ~/.local/share/riceshower)
- a desktop launcher under XDG_DATA_HOME/applications/riceshower.desktop (or ~/.local/share/applications)

The desktop launcher is named RiceShower. The GUI also has a separate graphical sudo askpass window, so privileged actions do not require a terminal to be open.

## CLI examples

    riceshower wizard
    riceshower install --components noctalia,umbriel --managers apt,flatpak,appimage,nix,kiri
    riceshower update
    riceshower update --latest
    riceshower doctor
    riceshower repair
    riceshower uninstall --dry-run
    riceshower uninstall
    riceshower install-app gh-cli
    riceshower package-managers --managers flatpak,nix,kiri

Omitting --managers from install preserves the default package-manager selection. APT is always included; optional integrations can be selected explicitly.

## GUI capabilities

- Select Noctalia components, greeter, profile, package managers and optional apps.
- Install the selected configuration while watching live output.
- Update installed ecosystem components, optionally following upstream latest refs.
- Repair the installation and run the system doctor.
- Preview and confirm full RiceShower uninstall.

The GUI deliberately does not purge system packages or delete user data as part of the default uninstall. The app manager itself remains installed so the user can reinstall or inspect the system afterward.

## Updating the manager itself

riceshower update updates the installed desktop ecosystem. To rebuild and refresh the RiceShower CLI and GUI binaries from a source checkout, run:

    ./install.sh update

No README file is maintained; the operational documentation lives in docs/.

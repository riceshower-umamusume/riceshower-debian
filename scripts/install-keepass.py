#!/usr/bin/env python3
import hashlib
import os
import pathlib
import shutil
import stat
import sys
import tempfile
import urllib.request
import zipfile

VERSION = "2.62"
ARCHIVE_URL = "https://sourceforge.net/projects/keepass/files/KeePass%202.x/2.62/KeePass-2.62.zip/download"
ARCHIVE_SHA256 = "49b008e4ca9e9db9cb22e1173ec0f7676235b5309d7b47213cf81010cd1bbeed"


def install() -> None:
    home = pathlib.Path.home()
    root = home / ".local/opt/noctalia-apps/keepass"
    release = root / VERSION
    root.mkdir(parents=True, exist_ok=True)

    marker = release / ".riceshower-archive-sha256"
    if release.is_dir() and marker.is_file():
        if marker.read_text(encoding="ascii").strip() != ARCHIVE_SHA256:
            raise RuntimeError(f"existing KeePass {VERSION} directory has an unexpected checksum marker: {release}")
        if not (release / "KeePass.exe").is_file():
            raise RuntimeError(f"existing KeePass {VERSION} directory is incomplete: {release}")
    elif release.exists():
        raise RuntimeError(f"refusing to overwrite an untracked KeePass directory: {release}")
    else:
        fd, archive_name = tempfile.mkstemp(prefix=".keepass-download-", suffix=".zip", dir=root)
        archive_path = pathlib.Path(archive_name)
        try:
            digest = hashlib.sha256()
            request = urllib.request.Request(
                ARCHIVE_URL,
                headers={"User-Agent": "RiceShower-Setup/1.0"},
            )
            with os.fdopen(fd, "wb") as output, urllib.request.urlopen(request, timeout=60) as response:
                if not response.geturl().startswith("https://"):
                    raise RuntimeError("KeePass download redirected to a non-HTTPS URL")
                while True:
                    chunk = response.read(1024 * 1024)
                    if not chunk:
                        break
                    digest.update(chunk)
                    output.write(chunk)
                output.flush()
                os.fsync(output.fileno())

            if digest.hexdigest() != ARCHIVE_SHA256:
                raise RuntimeError(
                    f"KeePass archive SHA-256 mismatch: expected {ARCHIVE_SHA256}, got {digest.hexdigest()}"
                )

            staging = pathlib.Path(tempfile.mkdtemp(prefix=f".{VERSION}.staging-", dir=root))
            try:
                with zipfile.ZipFile(archive_path) as archive:
                    for member in archive.infolist():
                        member_path = pathlib.PurePosixPath(member.filename)
                        if member_path.is_absolute() or ".." in member_path.parts:
                            raise RuntimeError(f"unsafe path in KeePass archive: {member.filename}")
                    archive.extractall(staging)
                executable = staging / "KeePass.exe"
                if not executable.is_file():
                    raise RuntimeError("official KeePass archive does not contain KeePass.exe at its root")
                (staging / ".riceshower-archive-sha256").write_text(
                    ARCHIVE_SHA256 + "\n", encoding="ascii"
                )
                os.replace(staging, release)
            except BaseException:
                shutil.rmtree(staging, ignore_errors=True)
                raise
        finally:
            archive_path.unlink(missing_ok=True)

    current = root / "current"
    if current.exists() and not current.is_symlink():
        raise RuntimeError(f"refusing to replace a non-symlink KeePass current path: {current}")
    temporary_link = root / f".current-{os.getpid()}"
    temporary_link.unlink(missing_ok=True)
    temporary_link.symlink_to(VERSION)
    os.replace(temporary_link, current)

    bin_dir = home / ".local/bin"
    config_dir = pathlib.Path(os.environ.get("XDG_CONFIG_HOME", home / ".config")) / "KeePass"
    desktop_dir = home / ".local/share/applications"
    bin_dir.mkdir(parents=True, exist_ok=True)
    config_dir.mkdir(parents=True, exist_ok=True)
    desktop_dir.mkdir(parents=True, exist_ok=True)

    wrapper = bin_dir / "keepass"
    wrapper_content = (
        "#!/bin/sh\n"
        "set -eu\n"
        'app="$HOME/.local/opt/noctalia-apps/keepass/current/KeePass.exe"\n'
        'config="${XDG_CONFIG_HOME:-$HOME/.config}/KeePass/KeePass.config.xml"\n'
        'exec mono "$app" "-cfg-local:$config" "$@"\n'
    )
    write_atomic(wrapper, wrapper_content, 0o755)

    desktop = desktop_dir / "keepass.desktop"
    desktop_content = (
        "[Desktop Entry]\n"
        "Type=Application\n"
        "Name=KeePass 2\n"
        "Comment=Original KeePass Password Safe\n"
        "Exec=keepass %F\n"
        "Terminal=false\n"
        "Categories=Utility;Security;\n"
        "MimeType=application/x-keepass2;\n"
    )
    write_atomic(desktop, desktop_content, 0o644)
    print(f"Installed original KeePass {VERSION}; user settings are stored under {config_dir}")


def write_atomic(path: pathlib.Path, content: str, mode: int) -> None:
    fd, temporary_name = tempfile.mkstemp(prefix=f".{path.name}.", dir=path.parent)
    temporary = pathlib.Path(temporary_name)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as output:
            output.write(content)
            output.flush()
            os.fsync(output.fileno())
        os.chmod(temporary, mode)
        os.replace(temporary, path)
    except BaseException:
        temporary.unlink(missing_ok=True)
        raise


if __name__ == "__main__":
    if sys.argv[1:] == ["--check"]:
        print(f"KeePass {VERSION} SHA-256 pin: {ARCHIVE_SHA256}")
    elif sys.argv[1:]:
        raise SystemExit("usage: install-keepass.py [--check]")
    else:
        install()

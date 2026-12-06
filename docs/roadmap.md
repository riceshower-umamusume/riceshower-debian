# Roadmap

Mỗi giai đoạn chỉ được coi là xong khi tiêu chí nghiệm thu đã chạy trên Debian thật.
Repo này mới bắt đầu lại lịch sử; không mang roadmap đa distro cũ sang.

## Giai đoạn 0 — Manifest Debian-only

- [x] 5 component manifest, `build_requirements`, `cxx_standard`.
- [x] `debian-stable`, `debian-testing`, `debian-sid`.
- [x] Stable private dependency list; testing/sid system libraries.
- [x] Prefix `/usr/local`; component build artifacts.
- [x] Xác minh tên package/version thật trên VM Debian 13/testing/sid.

## Giai đoạn 1 — Preflight

- [x] APT/dpkg, pkg-config, compiler standard.
- [x] Báo cáo installed/installable/missing/version/private; install thật dừng khi blocking.
- [x] Preflight chạy trong VM Debian 13/testing/sid.

## Giai đoạn 2 — Source

- [x] Cache XDG theo component/SHA, verify HEAD, allowlist GitHub, timeout, chống cache bẩn.
- [x] Từ chối submodule/git-lfs.
- [ ] Fetch upstream `main` mặc định khi cài (hiện build command dùng lock).

## Giai đoạn 3 — Build/staging

- [x] Meson setup/compile/test/install `--destdir`; staging inventory SHA256.
- [x] Prefix `/usr/local`; chặn path/symlink escape.
- [x] 5/5 component build/staging đã chạy thật trên host Debian sid cũ.
- [x] Build 5/5 trong VM Debian 13/testing/sid (5/5 deploy `/usr/local`).

## Dotfiles/hardware đã có bản đầu tiên: config Umbriel/Noctalia/fcitx5/shell, backup/state,
display 1920x1080@144, app catalog, `install-app` apt và GPU package profiles.
DNS, display, wizard full, uninstall/update/repair và engine install/deploy đã có.

Giai đoạn 4 — Stable private dependency builder

- [x] Pin source/SHA và recipe cho wlroots, wayland stack, libinput, xkbcommon,
  libdisplay-info, libei, sdbus-c++, WirePlumber.
- [x] Build vào `/opt/noctalia/deps`; pkg-config, RPATH runtime.
- [x] Không nhiễm môi trường ứng dụng khác.

## Giai đoạn 5 — Deploy transaction

- [x] Deploy writer cho `/usr/local`; inventory; file/symlink; backup/state/rollback.
- [x] Package manager apt idempotent; không tự thêm repo.
- [x] Unit test temp root; dry-run plan trong `install --dry-run`.
- [x] Chạy thật trên VM sạch /usr/local; binary chạy với private libs.
- [ ] Kiểm tra login/logout và greeter thật (VM không có GPU/seat).

## Giai đoạn 6 — Wizard, `--yes`, greeter

- [x] Wizard mặc định (không subcommand): distro/GPU/output/DNS/dotfiles/apps.
- [x] `--dry-run` in kế hoạch; `--yes` áp dụng dotfiles/display.
- [x] Wizard `--yes` chạy luôn full install.
- [x] Greeter được chọn mặc định cùng hệ sinh thái; có thể bỏ qua bằng `--no-greeter`.
- [x] Khi cài Greeter, cấu hình greetd làm display manager cho lần boot tiếp theo; lưu trạng thái và backup để rollback.
- [ ] Nghiệm thu login/logout, PAM và chuyển DM trên máy thật (CI không có GPU/seat).

## Giai đoạn 7 — Update/repair/uninstall

- [x] Update mặc định giữ commit pin; `update --latest` mới resolve upstream ref và chỉ lưu lockfile sau deploy thành công.
- [ ] Chính sách last-good/rollback phiên bản component và nghiệm thu lỗi update trên máy thật.
- [x] Repair/uninstall chỉ file do installer sở hữu; giữ config user.

## Giai đoạn 8 — Validation và CI

- [x] CI matrix container Debian 13/testing/sid.
- [x] VM sạch: clone, wizard/`--yes`, 5/5 (sid/testing/stable).
- [ ] Login/logout và greeter thật.
- [ ] Release x86_64 với SHA256/attestation.

Các mục còn lại: login/greeter thật trên phần cứng, release có attestation và hoàn thiện GUI.

## Giai đoạn 10 — DNS privacy và resilience

- [x] Hai instance dnscrypt-proxy độc lập: Cloudflare primary và Quad9 no-filter secondary.
- [x] systemd-resolved → dnsmasq local; không cấu hình plaintext FallbackDNS.
- [x] Active health monitor probe trực tiếp hai upstream; failover, 3-success recovery và fail-closed.
- [x] systemd timer 30 giây, trạng thái runtime và hiển thị trong `doctor`.
- [x] Tùy biến Private DoH bằng DNS stamp trong instance primary; installer giữ file người dùng đã chỉnh.
- [x] ShellCheck, cargo fmt, cargo check, clippy, test, build và CI matrix Debian 13/testing/sid.
- [x] Regression tests test-first cho deadlock khi restart dnsmasq, recovery khi service inactive và đối số `--initialize`.
- [x] Shell integration tests cho failover Cloudflare → Quad9, fail-closed, 3-probe recovery, retry khi restart lỗi và kiểm tra A/AAAA.
- [x] Strict DNS egress opt-in riêng: nftables table độc lập, IPv4/IPv6 TCP/UDP 53 + 853, loopback allow, không flush ruleset.
- [x] Preflight từ chối DHCP/VPN per-link DNS và split-DNS routing domains; guard timer rollback khi topology đổi hoặc không đọc được.
- [x] Shell simulation tests cho clean, DHCP, VPN, split DNS, pre-existing nft table, nft apply failure và explicit rollback.
- [ ] Runtime acceptance trên máy thật: reconnect VPN/DHCP, kiểm tra race trong chu kỳ guard, DNSSEC, Zapret2 và rollback sau reboot. Strict mode vẫn không bật mặc định.
- [ ] Kiểm thử thật: SERVFAIL, timeout, DNSSEC, reconnect mạng, reboot, split DNS/VPN và đồng thời bật Zapret2.
- [ ] Xác minh uninstall/rollback khi monitor timer đang chạy và khi upstream offline.

## Giai đoạn 9 — Gaming, GPU và terminal

- [x] Profiles `base`, `terminal`, `gaming`, `all`; `--profile` trong install/wizard/update/repair.
- [x] Tự bật `contrib`/`non-free`, i386 multiarch, microcode theo CPU, apt update.
- [x] Steam/gamescope/MangoHud/GameMode/Lutris/Wine/i386 Mesa-Vulkan.
- [x] zsh + starship + autosuggestions + syntax-highlighting + fzf/eza/bat/fd/rg/zoxide.
- [x] Starship build từ source bằng cargo vào `/usr/local`; dotfiles zsh/starship/MangoHud.
- [x] Verify full gaming/terminal install trên VM sid; dry-run stable/testing.
- [x] Engine source-tool path verified: GameMode + Gamescope deploy qua install;
  MangoHud deploy qua `build --tool mangohud --deploy`.
- [ ] Verify full gaming/terminal install trên VM stable/testing.
- [x] Source recipe pinned cho gamescope 3.17.0, MangoHud 0.8.4, GameMode 1.8.2;
  build deps + apt fallback; test source pass trong VM sid.
- [x] GPU detection thật trên host AMD RX 580 (RADV/Mesa 26.2.7, DP-1 144Hz).
- [ ] Steam first-run, 32-bit Vulkan và GPU vendor trên máy thật.


## Giai đoạn 11 — Package manager suite

- [x] Chốt APT bắt buộc + Flatpak + AppImage + Nix + Kiri theo lựa chọn người dùng.
- [x] Zram nền tảng cho cả Wizard và CLI `install --yes`: systemd-zram-generator tự cài nếu chưa có zram; giữ nguyên zram-tools/generator hiện hữu; kích hoạt và xác minh swap.
- [x] Test contract cho default selection, APT dependency, zram plan/detection, Kiri standalone,
  Debian package plan, AppImage FUSE compatibility và dry-run không có side effect.
- [x] Package manager planner/installer ban đầu và CLI `package-managers`.
- [x] Wizard chọn 4 module tùy chọn; APT luôn được giữ. `--yes` chọn đủ cả 5.
- [x] Debian package path cho Nix multi-user; không dùng unpinned pipe-to-shell installer.
- [x] Node.js + npm từ Debian; pnpm cài global qua npm nếu chưa có.
- [x] Script source-build TwinDesk đúng `full-kvm` edition, chỉ cài package `.deb` sau khi build thành công; Full KVM service cần người dùng bật/chấp thuận trong app.
- [x] CI Debian Sid amd64 build và cài gói TwinDesk Full KVM từ upstream source; giữ privileged service opt-in.
- [ ] Nghiệm thu Simple mode, uinput và lock-screen trên máy thật.
- [x] Cargo fmt/check/Clippy/test/release build và CI matrix Debian 13/testing/sid xanh (workflow #47652941792).
- [ ] VM acceptance: Flatpak remote, AppImage FUSE 2, Nix daemon/group sau logout-login,
  Kiri Lite service, socket và container smoke test.
- [ ] Test lỗi mạng, apt package đã cài, apt install thất bại, Flathub đã tồn tại,
  user thiếu subuid/subgid; xác nhận retry idempotent và không purge dependency.
- [ ] Hoàn thiện doctor/status và lifecycle/update policy cho từng module.

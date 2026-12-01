# Thiết kế riceshower-debian

Tài liệu này ghi các quyết định đã chốt cho repo mới. Repo cũ và toàn bộ lịch sử cũ
đã bị xoá; đây là lịch sử mới, không import commit cũ.

## 1. Phạm vi

- Chỉ Debian: stable 13/trixie, testing 14/forky, sid.
- Đúng 5 component hiện tại: Umbriel, Noctalia Shell, xdg-desktop-portal-umbriel,
  Luciole, Noctalia Greeter.
- Component tương lai thêm bằng manifest/hook; không thêm backend distro khác.
- Không hỗ trợ Ubuntu, Mint, Fedora, Arch, CachyOS, NixOS, CaramOS.

## 2. Nguồn và tính tái lập

- Component luôn build từ source upstream, không dùng package Noctalia native.
- Quyết định hiện tại: resolve upstream `main` khi cài; **không last-good, không
  rollback**. Đây là rủi ro đã được người dùng chấp nhận; không tự đổi sang lockfile.
- Lockfile hiện chỉ phục vụ lệnh `build`/snapshot, không phải nguồn cài mặc định.

## 3. Prefix và tác động hệ thống

- Component cài vào `/usr/local`.
- Stable thiếu floor của wlroots 0.20, wayland-protocols 1.49, libinput 1.29,
  libdisplay-info 0.3, xkbcommon 1.10, libei 1.3, sdbus-c++ 2.x, WirePlumber 0.5.
  Các lib này build từ source vào `/opt/noctalia/deps`; không ghi đè `/usr`.
- Testing/sid dùng library hệ thống Debian.
- Không thay kernel, GPU driver/firmware, bootloader, Mesa, glibc, systemd, dbus,
  PipeWire core.
- Apt chỉ dùng repo Debian chính thức; không repo bên thứ ba, không `--nogpgcheck`.

## 4. UX

- Mặc định là wizard; `--yes` chạy hoàn toàn tự động với default đã ghi trong README.
- Sudo một lần qua kitty popup nếu có; fallback terminal.
- Trong Wizard, Greeter được chọn mặc định cùng hệ sinh thái; người dùng có thể bỏ tick.
  Khi Greeter được chọn, greetd trở thành display manager mặc định cho lần boot tiếp theo:
  disable DM cũ (nếu có), đặt `graphical.target`, enable greetd và xác minh alias
  `display-manager.service`. Không stop phiên DM hiện tại, không sửa PAM của Debian,
  không disable getty và không cấp group `input`.
- Không tự migrate/xoá bản Noctalia cũ ở `/usr` trên host hiện tại. Test v1 trên VM
  sạch Debian stable/testing/sid.

## 5. Trạng thái engine

Đã port từ repo cũ: manifest, preflight APT/pkg-config/compiler, source cache theo SHA,
Meson build/staging/inventory, tests. Chưa có: deploy transaction, private dependency
builder cho stable, wizard, greeter setup, update/repair/uninstall, CI matrix và release.

## 6. Wizard

`./install.sh` không truyền subcommand sẽ chạy wizard: distro/suite, GPU, output/best
mode, DNS hiện tại, dotfiles và app catalog. Mặc định chỉ in kế hoạch; `--yes` áp dụng
dotfiles/display. Install Noctalia vẫn là lệnh `install` riêng vì cần quyền/VM.

## 7. DNS privacy và failover

- Local topology: systemd-resolved global DNS → dnsmasq `127.0.2.10:53` → một upstream DoH đã được health monitor chọn.
- Caveat: `systemd-resolved` có thể ưu tiên DNS server per-link khi có routing domain cụ thể hơn (thường do DHCP/VPN cung cấp). `doctor` hiển thị DNS server và routing domain per-link; không tuyên bố strict no-leak khi các route này tồn tại. Ép mọi truy vấn qua DoH cần một chính sách mạng tương thích split DNS/VPN.
- Cloudflare DoH là primary; Quad9 no-filter là secondary. Mỗi upstream chạy trong một dnscrypt-proxy instance/service riêng.
- Monitor probe trực tiếp từng loopback upstream bằng truy vấn A và AAAA, yêu cầu RCODE NOERROR mỗi 30 giây. Primary fail → secondary; primary cần 3 probe thành công liên tiếp để phục hồi vai trò primary.
- Cả hai upstream fail → không có upstream plaintext; fail-closed.
- Monitor dùng restart không chặn (`systemctl restart --no-block`) để không deadlock với `ExecStartPre` lấy cùng khóa; nếu dnsmasq inactive, chu kỳ kế tiếp sẽ thử khởi động lại.
- Private DoH được cấu hình bằng DNS stamp trong file instance primary; file đã chỉnh sửa được installer bảo toàn.
- Zapret2 phải loại trừ IP DoH khỏi NFQUEUE, hoặc người dùng chủ động tinh chỉnh chiến lược theo ISP.
- Strict DNS egress là script opt-in riêng, không tham gia install plan: `scripts/riceshower-dns-egress`. Chỉ thêm nftables table `inet riceshower_dns_egress` cho OUTPUT, allow loopback, drop TCP/UDP 53 và 853 (IPv4/IPv6); không flush ruleset. Preflight/guard từ chối per-link DNS, routing domains hoặc resolver state không đọc được. Guard timer 5 giây rollback table riêng khi topology thay đổi; có độ trễ nên không cam kết zero-window khi VPN/DHCP vừa kết nối. nftables table là runtime-only; guard khởi chạy sau `OnBootSec=30s`, vì vậy boot window cũng chưa được lọc và không thể tuyên bố zero-leak qua reboot. Không chặn DoH trên HTTPS/443, DoQ dùng cổng khác 853 hoặc forwarded/container DNS; UDP/853 (DoQ mặc định) bị chặn cùng TCP/UDP 53/853.
- DNS health monitor chưa được xem là nghiệm thu cho đến khi chạy trên Debian 13/testing/Sid, reboot, reconnect, SERVFAIL và Zapret2 thực tế.

## 8. Dotfiles, hardware và app catalog

- `dotfiles/manifest.toml` quản lý config cá nhân: Umbriel (keybinds + display include),
  Noctalia config/palette Catppuccin Mocha Sapphire, fcitx5-lotus, shell dotfiles.
- `config` copy file với backup/state; không ghi đè im lặng; dry-run in kế hoạch.
- `hardware` đọc GPU từ `/sys/class/drm`, chạy `umbriel outputs`, chọn mode cao nhất
  theo resolution rồi refresh; hiện tại DP-1 1920x1080@144.
- `config` sinh `~/.config/umbriel/display.toml`, Umbriel include file này.
- `apps/*.toml` là catalog app; hiện có fcitx5-lotus và Brave Origin Nightly.
  `install-app <id>` cài bằng `sudo apt-get` từ repo mà catalog khai báo; dry-run
  in lệnh. Chưa hỗ trợ source build cho app.
- Zram là cấu hình nền tảng độc lập với lựa chọn package manager: nếu chưa có swap zram và chưa cài `zram-tools`/`systemd-zram-generator`, cài `systemd-zram-generator`, reload systemd generators, bật `dev-zram0.swap` và xác minh `/dev/zram*`. Không sửa cấu hình hoặc cài chồng nếu phát hiện zram hiện hữu. Dùng default config Debian.
- Package manager suite: APT bắt buộc; Flatpak, AppImage, Nix và Kiri được chọn
  mặc định trong Wizard nhưng có thể bỏ chọn. Flatpak dùng package Debian và Flathub
  system remote; AppImage dùng `fuse3` + `libfuse2t64` + `~/Applications`; Nix dùng
  `nix-bin` + `nix-setup-systemd`, nhóm `nix-users` và `nix-daemon.socket`; Kiri Lite
  dùng installer upstream có xác minh SHA-256 và systemd service. Không cài Podman,
  Docker hoặc Distrobox; không tạo container/image mẫu.
- `package-managers` CLI hỗ trợ xem trước và cài module. Package đã có thì bỏ qua;
  không tự purge khi lỗi cấu hình về sau vì package có thể đang được ứng dụng khác
  sử dụng. Kiri Lite chạy qua systemd; không tự thêm user vào nhóm `kiri` vì nhóm
  này root-equivalent. Nix cần logout/login nếu user vừa được thêm vào `nix-users`.
- `hardware` in thêm package GPU đề xuất theo vendor (AMD/Intel/NVIDIA); chưa tự
  cài driver/package.
- Không đưa DNS/private value hoặc token vào repo public; module DNS/private sẽ có
  local override riêng.


## 9. Package manager suite

- APT luôn là package nền tảng và không thể bỏ chọn.
- Wizard và lệnh `install` trực tiếp mặc định chọn Flatpak, AppImage, Nix và Kiri.
  `package-managers --managers ...` cho phép cài riêng các module sau này.
- Flatpak, FUSE 2 compatibility và Nix dùng package Debian; Kiri Lite dùng installer
  chính thức upstream vì Kiri chưa phát hành APT repository.
- Flathub system remote thêm bằng `remote-add --if-not-exists`.
- Nix ưu tiên Debian `nix-bin` + `nix-setup-systemd`; không chạy installer dạng
  pipe-to-shell và không build Nix từ source. Cấu hình multi-user thêm user hiện tại
  vào `nix-users` và enable `nix-daemon.socket`.
- AppImage được xem là định dạng portable, không có daemon/repository. Tạo
  `~/Applications`, không tự tải app mẫu.
- Kiri Lite chạy `kiri.service` bằng systemd; không cài Podman, Docker hoặc Distrobox.
  Không thêm user vào nhóm `kiri` tự động vì nhóm này root-equivalent; người dùng
  chủ động cấp quyền sau khi hiểu rủi ro. Không tạo container/image mẫu.
- Cài đặt idempotent: kiểm tra dpkg trước, chỉ cài package thiếu, không ghi đè
  Flathub remote hiện hữu. Không purge package khi cấu hình hậu cài thất bại.
- Không tác động DNS, nftables, display manager, GRUB hoặc dữ liệu app người dùng.

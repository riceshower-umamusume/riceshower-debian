# riceshower-debian

Bộ cài đặt và quản lý hệ sinh thái **Noctalia trên Debian**, bao gồm Umbriel Wayland compositor, Noctalia Shell, portal, Luciole và Noctalia Greeter. Các component Noctalia được build từ source upstream; package hệ thống được cài bằng APT, còn một số dependency thiếu version trên Debian stable được build riêng vào `/opt/noctalia/deps`.

> **Phạm vi hỗ trợ:** Debian 13 (stable / trixie), Debian 14 (testing / forky) và Debian Sid (unstable). Không hỗ trợ Ubuntu, Linux Mint, Fedora, Arch hoặc các distro khác.

## Mục lục

- [Tổng quan](#tổng-quan)
- [Yêu cầu trước khi cài](#yêu-cầu-trước-khi-cài)
- [Cài đặt nhanh](#cài-đặt-nhanh)
- [Repo cài những gì](#repo-cài-những-gì)
- [Cấu hình hệ thống được thay đổi](#cấu-hình-hệ-thống-được-thay-đổi)
- [GPU và màn hình](#gpu-và-màn-hình)
- [Greeter, greetd và đăng nhập](#greeter-greetd-và-đăng-nhập)
- [Quản lý ứng dụng tùy chọn](#quản-lý-ứng-dụng-tùy-chọn)
- [Các lệnh](#các-lệnh)
- [Cập nhật, sửa chữa và gỡ cài đặt](#cập-nhật-sửa-chữa-và-gỡ-cài-đặt)
- [Nâng cấp Debian lên Sid](#nâng-cấp-debian-lên-sid)
- [Vị trí cài đặt và dữ liệu](#vị-trí-cài-đặt-và-dữ-liệu)
- [Kiến trúc repository](#kiến-trúc-repository)
- [Giới hạn và lưu ý an toàn](#giới-hạn-và-lưu-ý-an-toàn)

## Tổng quan

Repository cung cấp một installer viết bằng Rust, được khởi chạy qua `install.sh` (Bash). Installer thực hiện các bước chính:

1. Nhận diện Debian suite và kiểm tra phiên bản được hỗ trợ.
2. Phân tích manifest để tạo kế hoạch component, package và profile.
3. Kiểm tra compiler, build tools, package, `pkg-config` và version dependency.
4. Chuẩn bị APT, architecture và CPU microcode theo profile.
5. Cài package cần thiết bằng APT.
6. Build các dependency riêng trên Debian stable khi thư viện hệ thống chưa đạt version yêu cầu.
7. Tải source theo commit SHA, build và staging component.
8. Deploy component vào `/usr/local`, lưu inventory và trạng thái.
9. Áp dụng dotfiles, cấu hình màn hình được phát hiện, DNS drop-in và Zsh.

Manifest là nguồn dữ liệu chính cho component, distro, package và profile. Các đường dẫn manifest được liệt kê ở phần [Kiến trúc repository](#kiến-trúc-repository).

## Yêu cầu trước khi cài

- Một bản Debian được hỗ trợ ở trên.
- Tài khoản người dùng thông thường có quyền `sudo`. **Không chạy installer trực tiếp bằng root.**
- Git, `sudo` và Rust toolchain (`rustc` + Cargo, MSRV 1.80).
- Trên Debian Sid mới cài, chuẩn bị một lần trước khi chạy installer:
  ```bash
  # Nếu sudo đã dùng được:
  sudo apt-get update && sudo apt-get install -y git rustc cargo

  # Nếu sudo chưa được cài: chạy từ tài khoản thường có mật khẩu root
  su -c "apt-get update && apt-get install -y sudo git rustc cargo && usermod -aG sudo $(id -un)"
  ```
  Sau khi thêm nhóm `sudo`, đăng xuất/đăng nhập lại. Nếu đã có `sudo`, Git và Rust thì bỏ qua bước này.
- `install.sh` ưu tiên build CLI từ source bằng Cargo; nó không tự cài Rust hay Git.
- Kết nối Internet để lấy package và source upstream.
- Dung lượng đĩa đủ cho compiler, source cache, build tree và staging.
- APT sources Debian đang hoạt động.

Installer dùng quyền sudo cho các thao tác hệ thống. Khi gọi qua `install.sh`, chương trình từ chối chạy bằng root; nếu được gọi qua sudo từ một user, nó chuyển lại về user ban đầu.

## Cài đặt nhanh

Clone repository và chạy bằng user thông thường:

```bash
git clone https://github.com/riceshower-umamusume/riceshower-debian.git
cd riceshower-debian

# Kiểm tra hệ thống và xem thông tin wizard (chỉ đọc)
./install.sh

# Xem trước toàn bộ kế hoạch, không thay đổi hệ thống
./install.sh install --dry-run

# Cài tất cả component mặc định và cả ba profile
./install.sh install --yes

# CLI không tương tác: bật Greeter rõ ràng để chọn greetd làm display manager
./install.sh install --yes --greeter

# Build từ HEAD mới nhất của upstream main và lưu pin sau khi deploy thành công
./install.sh install --yes --greeter --latest

# Cài thêm Zapret2 DPI bypass (nftables, build từ source)
./install.sh install --yes --greeter --zapret2
```

Lệnh `./install.sh` hoặc `./install.sh wizard` mở TUI tương tác bằng bàn phím: chọn component trong toàn bộ hệ sinh thái Noctalia (bao gồm Greeter), profile và ứng dụng tùy chọn. Mặc định cả 5 component Noctalia đều được tick; bỏ tick Greeter nếu không muốn cài màn hình đăng nhập. Wizard mặc định lấy latest upstream `main` (nightly) và build source; app bên ngoài vẫn không được chọn sẵn. Wizard có bước chọn profile, app tùy chọn, Cloudflare DoH (bật mặc định) và Zapret2 DPI bypass (tắt mặc định vì cần kiểm tra/tinh chỉnh theo ISP). Dùng ↑/↓ để di chuyển, Space để bật/tắt, Enter để tiếp tục, `a`/`n` để chọn/bỏ chọn tất cả và `q` để hủy. Wizard hiển thị kế hoạch trước khi hỏi xác nhận cài đặt. App catalog vẫn mặc định không được chọn.

`./install.sh --dry-run` mở cùng TUI và chỉ kiểm tra/in kế hoạch. `./install.sh --yes` dùng mặc định đã tài liệu hóa cho Wizard (cả 5 component, profile `all`, không cài app tùy chọn). Với lệnh CLI `install --yes`, dùng `--greeter` để yêu cầu cài Greeter và chuyển greetd thành display manager mặc định.

### Zram (tự động cho mọi kiểu cài đặt)

Zram là thành phần nền tảng, không phải lựa chọn tùy chọn trong Wizard. Cả `install --yes`, Wizard và lệnh `package-managers` đều kiểm tra zram trước khi cài:

- Nếu đã có zram swap đang hoạt động, giữ nguyên.
- Nếu máy đã dùng `zram-tools` hoặc `systemd-zram-generator`, không cài thêm một trình quản lý zram khác và không ghi đè cấu hình hiện tại.
- Nếu chưa có zram, cài `systemd-zram-generator` từ Debian, yêu cầu systemd tạo `dev-zram0.swap`, rồi xác minh swap zram đã hoạt động.
- `--dry-run` chỉ hiển thị kế hoạch; không cài package, reload systemd hay bật swap.

Installer không tự đặt lại kích thước zram hoặc thay đổi cấu hình zram do người dùng quản lý. Sau khi cài, có thể kiểm tra bằng `swapon --show` và `zramctl`.

## Repo cài những gì

### 1. Năm component Noctalia

| Component | Vai trò | Build system |
| --- | --- | --- |
| [Umbriel](https://github.com/noctalia-dev/umbriel) | Wayland compositor, quản lý output và cửa sổ | Meson / Ninja |
| [Noctalia Shell](https://github.com/noctalia-dev/noctalia) | Desktop shell và giao diện Noctalia | Meson / Ninja |
| [xdg-desktop-portal-umbriel](https://github.com/noctalia-dev/xdg-desktop-portal-umbriel) | XDG Desktop Portal tích hợp Umbriel | Meson / Ninja |
| [Luciole](https://github.com/noctalia-dev/luciole) | File manager | Meson / Ninja |
| [Noctalia Greeter](https://github.com/noctalia-dev/noctalia-greeter) | Greeter dành cho greetd | Meson / Ninja |

### Phím tắt Umbriel và Noctalia

Cấu hình mặc định trong `dotfiles/files/umbriel/config.toml` kết hợp các thao tác quen thuộc của desktop Linux với điều khiển tiling của Umbriel. Các phím IPC gọi trực tiếp Noctalia Shell; không cần cài thêm launcher, clipboard manager hay screenshot tool bên ngoài.

| Phím | Chức năng |
| --- | --- |
| `Super` | Noctalia Launcher |
| `Super + Enter` | Kitty |
| `Alt + Tab` / `Alt + Shift + Tab` | Chuyển ứng dụng tiến/lùi (giữ phím để chọn) |
| `Alt + F4` / `Super + Q` | Đóng cửa sổ |
| `Super + S` | Control Center |
| `Super + Shift + ,` | Noctalia Settings |
| `Super + V` | Clipboard history |
| `Super + Shift + W` | Wallpaper picker |
| `Super + Shift + L` | Khóa màn hình Noctalia |
| `Print` | Chụp vùng màn hình |
| `Super + Shift + A` | Chụp màn hình và mở annotation editor |
| `Super + Ctrl + A` | Annotation overlay trực tiếp |
| `Super + H/J/K/L` hoặc arrows | Focus cửa sổ theo hướng |
| `Super + Shift + arrows` | Di chuyển cửa sổ/cột |
| `Super + 1–9` | Chuyển workspace |
| `Super + Shift + 1–9` | Chuyển cửa sổ sang workspace |
| `Super + O` | Overview |
| `Super + P` | Pin cửa sổ |
| `Super + W` | Tab group |
| `Super + Space` | Scratchpad |

Các phím tiling hiện có được giữ nguyên; các chức năng Shell được gán vào tổ hợp không xung đột. Các phím media và brightness vẫn gọi Noctalia OSD, đồng thời tiếp tục hoạt động ở màn hình khóa khi được compositor cho phép. Xem [Umbriel keybinds](https://docs.noctalia.dev/umbriel/keybinds/) và [Noctalia IPC keybind integration](https://docs.noctalia.dev/noctalia/compositor-settings/umbriel/).

Các component được build từ source upstream. Commit cài đặt mặc định được lấy từ `manifest/lock/ecosystem.lock.toml`, không tự động trỏ theo HEAD mới nhất của `main`. Dùng `install --latest` để resolve HEAD của upstream `main`; lockfile chỉ được cập nhật sau khi source build và deploy thành công. Với hệ thống đã cài, dùng `update --latest` để refresh lockfile rồi triển khai lại.

Các build dependency gồm toolchain C/C++ (C++20/C++23 tùy component), Meson, Ninja, `just`, `pkg-config`, Wayland scanner và các thư viện phát triển liên quan đến Wayland, wlroots, libinput, xkbcommon, DRM, XCB, Cairo, Pango, GLib, PipeWire, Polkit, font/rendering, JSON và TOML. Danh sách version floor và package mapping chính xác nằm trong:

- `manifest/components/*.toml`
- `manifest/distros/debian-*.toml`

### 2. Các profile mặc định

Nếu không chỉ định `--profile`, installer dùng profile `all`, bao gồm `base`, `terminal` và `gaming`.

#### Base

| Package / nhóm | Mục đích |
| --- | --- |
| `firmware-linux`, `firmware-misc-nonfree` | Firmware phần cứng |
| CPU microcode | Microcode theo hãng CPU được phát hiện |
| `earlyoom` | Xử lý tình trạng thiếu bộ nhớ |
| `timeshift` | Snapshot hệ thống |
| `build-essential` | Toolchain build cơ bản |
| `curl`, `wget`, `git`, `ca-certificates`, `gnupg` | Công cụ tải và xác minh nguồn |
| `btop`, `fastfetch` | Theo dõi và hiển thị thông tin hệ thống |

Profile này bật APT components `contrib`, `non-free` và `non-free-firmware` để cài firmware cho GPU/thiết bị trên Debian 12 trở lên.

#### Terminal

- Zsh, Zsh autosuggestions và syntax highlighting.
- Starship prompt (có APT package fallback; installer có recipe build Starship từ source bằng Cargo).
- fzf, eza, bat, fd-find, ripgrep và zoxide.
- Cargo, rustc và CMake phục vụ build.
- Neovim và bộ công cụ lập trình: Tree-sitter CLI, clipboard Wayland/X11, Node.js/npm và Python.

**RiceShower Neovim** là cấu hình Lua tự quản lý, không phải LazyVim. `lazy.nvim` chỉ được dùng làm plugin manager. Bộ plugin gồm nvim-lspconfig + Mason cho LSP, Blink.cmp cho completion, nvim-treesitter cho syntax, Conform cho format, Snacks.picker cho tìm kiếm và tiện ích giao diện, Oil cho file explorer, mini.nvim cho text objects/pairs/icons/statusline/indent guides, Gitsigns, Which-key và TokyoNight.

Lần mở Neovim đầu tiên cần Internet để tải plugin, language server, formatter và parser. Mason tự cài các LSP server/formatter đã khai báo; Treesitter tự cài parser cho Bash, C/C++, HTML, JSON, Lua, Markdown, Python, Rust, TOML, Vim và YAML. Trên Neovim 0.12 trở lên dùng Treesitter API mới; phiên bản cũ dùng nhánh tương thích. LSP dùng API native từ Neovim 0.11 và tương thích ngược với 0.10.

Phím tắt chính (leader là Space):

| Phím | Tác vụ |
| --- | --- |
| `Space ff` | Tìm file bằng Snacks.picker |
| `Space fg` | Tìm nội dung trong project bằng Snacks.picker |
| `Space fb` | Chọn buffer |
| `Space e` | Mở Oil file explorer |
| `gd` / `gr` / `K` | Go to definition / references / hover |
| `Space ca` / `Space rn` | Code action / rename symbol |
| `Space f` | Format buffer |

Có thể dùng `:Lazy`, `:Mason`, `:checkhealth` để quản lý plugin, language server và kiểm tra môi trường.

Sau khi áp dụng cấu hình, installer đặt Zsh làm login shell nếu `/usr/bin/zsh` tồn tại. Cần đăng xuất/đăng nhập lại hoặc chạy `exec zsh`.

Phím tắt được cấu hình trong Zsh:

| Phím | Tác vụ |
| --- | --- |
| Ctrl-R | Tìm lịch sử bằng fzf |
| Ctrl-T | Chọn file bằng fzf |
| Alt-C | Chọn thư mục bằng fzf |
| Right / End | Chấp nhận gợi ý autosuggestion |
| Tab | Completion |
| `z <dir>` / `zi` | Điều hướng với zoxide |

#### Gaming

Các package và thư viện chính:

- Steam: `steam-installer`, `steam-devices`.
- Lutris, Wine và Winetricks.
- Gamescope, MangoHud và GameMode.
- Vulkan tools, Mesa Vulkan, Vulkan loader và Mesa OpenGL.
- Các gói Mesa/Vulkan i386 để hỗ trợ game 32-bit.
- Bộ thư viện phát triển cần thiết để build Gamescope, MangoHud, GameMode và các component desktop.

Profile bật APT `contrib`, `non-free` và `non-free-firmware`, thêm kiến trúc `i386`, sau đó chạy `apt-get update`. Các source tool Gamescope, MangoHud và GameMode có recipe build từ source; package APT được giữ làm phương án dự phòng. Danh sách đầy đủ, bao gồm các gói `-dev`, nằm trong `profiles/gaming.toml`.

### 3. Source tools

Ngoài năm component Noctalia, profile có thể build các tool từ source:

| Tool | Nguồn / cách build |
| --- | --- |
| Starship | Rust / Cargo, commit pin trong `manifest/tools/starship.toml` |
| Gamescope | Source recipe trong app/tool manifest |
| MangoHud | Source recipe trong app/tool manifest |
| GameMode | Source recipe trong app/tool manifest |

Build tool trong quá trình cài profile có thể thất bại mà không làm mất package APT fallback; installer in cảnh báo và tiếp tục.

### 4. Dependency riêng cho Debian stable

Debian stable có thể thiếu một số version thư viện cần thiết. Installer build dependency riêng vào:

```text
/opt/noctalia/deps
```

Nhóm này gồm Wayland/wlroots stack, Wayland protocols, libinput, xkbcommon, pixman, libdrm, libdisplay-info, libei, sdbus-c++ và WirePlumber theo pin trong `manifest/private/*.toml`.

Các dependency riêng không được cài đè vào `/usr`. Debian testing và Sid dùng package/thư viện hệ thống theo distro manifest.

### 5. App catalog (cài riêng, không nằm trong profile mặc định)

| ID | Ứng dụng | Nguồn |
| --- | --- | --- |
| `brave-origin-nightly` | Brave Origin Nightly | APT repository Nightly của Brave |
| `firefox-nightly` | Firefox Nightly | APT repository chính thức của Mozilla, xác minh fingerprint khóa ký |
| `fcitx5-lotus` | Fcitx5 Lotus | Build source C++20/Qt6, cài module dưới `/usr/local`; APT chỉ cung cấp build/runtime dependencies |
| `gh-cli` | GitHub CLI (`gh`) | Build source Go từ commit pin v2.106.0; cài binary, man page và completions vào `~/.local` |
| `cloudflare-cli` | Cloudflare CLI (`cf`) | npm package chính thức `cf`, cần Node.js ≥22, cài trong `~/.local` |
| `opencode-desktop` | OpenCode Desktop (GUI, không phải CLI) | Build source pin bằng Bun; tạo `.deb` cục bộ theo kiến trúc, Electron runtime dùng binary upstream |
| `oh-my-pi` | Oh My Pi (omp) | Installer chính thức, build source từ nhánh upstream main, Bun ≥1.4.4 |
| `orca` | Orca Desktop | AppImage Linux chính thức x64/ARM64, tự cập nhật, cài user-local |
| `hermes-agent` | Hermes Agent CLI | Installer source chính thức, upstream main |
| `hermes-desktop` | Hermes Agent Desktop | Build Electron app unpacked từ source; mở bằng `hermes desktop` |
| `harness2` | Google Research Harness² | CLI research/benchmark, source pin, Python 3.12 qua uv |
| `deepseek-harness-desktop` | DeepSeek Harness Desktop | Electron desktop source-run trên Linux; upstream chưa có release target Linux |
| `neohtop` | NeoHtop Desktop | Rust/Tauri + Svelte build from source, cài user-local |

Cài OpenCode Desktop riêng sau khi clone repo:

```bash
sh scripts/install-opencode-desktop.sh --dry-run
sh scripts/install-opencode-desktop.sh
```

Hoặc chọn **OpenCode Desktop** trong bước Optional applications của Wizard. Installer checkout commit pin, build CLI và desktop shell từ source bằng Bun 1.4.4, tạo `.deb` cục bộ rồi kiểm tra package name và architecture trước khi dùng APT cài dependencies. Electron/Chromium runtime vẫn là binary upstream theo lockfile; RiceShower không biên dịch Chromium.

Có thể cài riêng hai developer CLI bằng `./install.sh install-app gh-cli` và `./install.sh install-app cloudflare-cli`, hoặc chọn trong bước Optional applications của Wizard. `gh` được build từ source Go đã pin và cài user-local; Cloudflare `cf` dùng Node.js ≥22 và npm, không chạy lệnh đăng nhập hay ghi token.

App catalog engine hiện hỗ trợ APT, Git/source build có cache, Cargo, Flatpak per-user, AppImage có SHA-256, AppImage latest có kiểm tra ELF/architecture, upstream installer được allowlist và desktop `.deb` kiểm tra package identity. Backend npm global cài package trong `~/.local` và xác minh executable sau cài đặt. Wizard mặc định build ecosystem từ upstream `main` mới nhất (nightly); lệnh CLI có thể bật bằng `--latest`.

### Oh My Pi + Orca

Chọn cả **Oh My Pi** và **Orca Desktop** trong bước Optional applications để dùng cùng nhau:

- Oh My Pi được cài từ source upstream can1357/oh-my-pi nhánh main qua installer chính thức. Installer tự bootstrap Bun nếu thiếu, yêu cầu Bun ≥1.4.4, build native modules và cài lệnh omp trong user space. Sau cài đặt, installer xác minh bằng omp --version.
- Orca được cài dưới dạng AppImage chính thức vào ~/.local/opt/noctalia-apps/orca.AppImage; installer xác minh ELF payload, đặt quyền thực thi và tạo desktop entry tại ~/.local/share/applications/orca.desktop. AppImage được chọn vì Orca tự cập nhật trên Linux; gói .deb không tự cập nhật.
- Orca chính thức liệt kê cả Hermes Agent và Oh My Pi là các agent được hỗ trợ. Sau khi cài CLI tương ứng và Orca, mở Orca rồi chọn **Hermes Agent** hoặc **oh-my-pi** trong agent picker. Không cần cài thêm adapter hoặc sửa cấu hình agent nội bộ của Orca.
- Orca dùng tên lệnh orca-ide cho CLI trên Linux để tránh xung đột với GNOME Orca screen reader. Installer chỉ thêm desktop app, không chiếm lệnh orca.
- Cài riêng hoặc xem trước:

  ```bash
  ./install.sh install-app oh-my-pi --dry-run
  ./install.sh install-app orca --dry-run
  ./install.sh install-app oh-my-pi
  ./install.sh install-app orca
  ```

  Cả hai vẫn là app tùy chọn và không được cài mặc định trong profile hệ thống.

## Cấu hình hệ thống được thay đổi

### APT và kiến trúc

Tùy profile, installer có thể:

- Bật `contrib` và `non-free` trong Debian archive entries đang hoạt động.
- Thêm kiến trúc `i386` cho gaming.
- Chạy `apt-get update`.
- Cài CPU microcode phù hợp với CPU được phát hiện.
- Cài package GPU được khuyến nghị theo GPU phát hiện được.

Installer sửa các APT source Debian đang có; hãy kiểm tra cấu hình APT của máy trước khi chạy nếu bạn có mirror hoặc source tùy chỉnh.

### Dotfiles và shell

Các file trong `dotfiles/files/` được copy vào HOME theo `dotfiles/manifest.toml`, gồm:

- `~/.config/umbriel/`
- `~/.config/noctalia/`
- `~/.config/starship.toml`
- `~/.config/fcitx5/`
- `~/.config/environment.d/`
- `~/.zshrc`, `~/.bashrc`, `~/.profile`
- `~/.gitconfig`, `~/.npmrc`

Khi target đã tồn tại và nội dung khác, installer tạo backup trước khi ghi file. Trạng thái dotfiles được lưu riêng. Các file giống hệt nội dung nguồn được bỏ qua.

### DNS-over-HTTPS và DNS failover

Wizard chọn Cloudflare DoH mặc định. Khi bật, installer cài hai instance `dnscrypt-proxy` độc lập, `dnsmasq-base` và một health monitor chủ động:

- Cloudflare DoH và Quad9 DoH no-filter chạy độc lập tại `127.0.2.2:5353` và `127.0.2.3:5353`; `dnsmasq` nhận truy vấn local tại `127.0.2.10:53`.
- Script `scripts/riceshower-dns-monitor` kiểm tra trực tiếp từng upstream bằng truy vấn A và AAAA, xác nhận RCODE NOERROR mỗi 30 giây. Khi Cloudflare lỗi (bao gồm SERVFAIL), monitor chuyển sang Quad9; khi Cloudflare phục hồi, cần 3 lần probe liên tiếp thành công mới quay lại primary để tránh flapping.
- Khi cả hai upstream không trả lời, monitor bỏ upstream khỏi cấu hình runtime của dnsmasq. Không thêm DNS plaintext; hệ thống fail-closed.
- Khi đổi upstream, monitor dùng `systemctl restart --no-block` để không chờ `dnsmasq` chạy lại trong lúc đang giữ khóa mà `ExecStartPre` cần lấy. Nếu `dnsmasq` inactive hoặc restart bị từ chối, monitor thử lại ở chu kỳ kế tiếp.
- DNS global của `systemd-resolved` trỏ tới `127.0.2.10`, không cấu hình `FallbackDNS`. Lưu ý: DNS per-link và routing domain cụ thể nhận từ DHCP/NetworkManager vẫn có thể được `systemd-resolved` ưu tiên cho split DNS; `doctor` hiển thị các DNS server/domain per-link để phát hiện cấu hình này. Vì vậy `~.` global không đồng nghĩa với cam kết tuyệt đối không có truy vấn DNS đi ra resolver của mạng.
- DNS stamps chứa IP và TLS hostname để bootstrap DoH không cần truy vấn DNS plaintext. Health monitor và timer được cài qua systemd; `doctor` báo trạng thái service/timer và upstream đang chọn.
- Cấu hình và `/etc/resolv.conf` được snapshot trước khi thay đổi; installer kiểm tra TOML, script probe, cấu hình dnsmasq và truy vấn DNS sau khi bật dịch vụ.

**Giới hạn routing cần biết:** `systemd-resolved` chọn DNS server theo routing domain cụ thể nhất. Nếu DHCP hoặc NetworkManager cấp một domain per-link cụ thể (ví dụ `corp.example`) cùng DNS server của router, truy vấn domain đó có thể đi tới resolver per-link thay vì DNS global của RiceShower. `./install.sh doctor` sẽ liệt kê các DNS server và routing domain per-link hiện có; kiểm tra chúng trước khi coi máy là không rò DNS. Muốn đảm bảo mọi truy vấn unicast DNS đều đi qua DoH cần chính sách chặn/ép DNS per-link ở tầng mạng, phần này chưa được tự động áp dụng vì có thể phá split DNS của mạng doanh nghiệp/VPN.

### Strict DNS Egress (opt-in, không tự bật)

Đây là lớp firewall độc lập, không được bật bởi Wizard, `install`, `config`, `repair` hay update. Chỉ cân nhắc khi máy dùng RiceShower local DNS proxy và bạn chủ động chấp nhận chính sách chặn DNS truyền thống ra ngoài:

```bash
# Chỉ kiểm tra điều kiện, không sửa firewall
sudo sh ./scripts/riceshower-dns-egress preflight

# Bật có chủ đích
sudo sh ./scripts/riceshower-dns-egress enable

# Xem trạng thái / rollback ngay
sudo sh ./scripts/riceshower-dns-egress status
sudo sh ./scripts/riceshower-dns-egress disable
```

Tính năng tạo riêng nftables table `inet riceshower_dns_egress`, chỉ xử lý OUTPUT của host: cho phép loopback, chặn TCP/UDP port 53 và 853 (DoT), áp dụng cho IPv4 và IPv6. Không flush ruleset, không thay chain/table của nftables khác. Guard systemd kiểm tra mỗi 5 giây; nếu thấy DNS per-link, routing domain hoặc không thể đọc topology resolver, nó xóa table riêng và tắt trạng thái opt-in. Guard cũng phục hồi table sau reboot nếu preflight vẫn sạch. Lưu ý: table nftables không được persist trực tiếp; timer bắt đầu kiểm tra sau `OnBootSec=30s`, nên có khoảng thời gian đầu boot chưa được lọc. Đây không phải cam kết zero-leak xuyên suốt reboot.

**Không bật trên mạng doanh nghiệp/VPN hoặc split DNS.** Preflight từ chối khi DHCP/VPN cấp DNS hoặc routing domain per-link. Guard polling có độ trễ tối đa theo chu kỳ; nó không thể bảo đảm zero-window khi VPN/DHCP xuất hiện đột ngột, vì vậy đây không phải giải pháp an toàn cho laptop thường xuyên roaming giữa các mạng. Hãy tắt strict mode trước khi kết nối VPN hoặc dùng mạng có split DNS.

Giới hạn: không chặn DoH trên HTTPS/443 hoặc DoQ dùng cổng khác 853, không kiểm soát DNS forwarded/container traffic, không ngăn ứng dụng dùng resolver DoH riêng. Đây là chặn egress DNS cổ điển/DoT của host, không phải chứng nhận “không rò DNS” tuyệt đối. Nếu guard không chạy hoặc topology không rõ, tính năng ưu tiên rollback thay vì tiếp tục giữ firewall block.

**Phân biệt quan trọng:** NXDOMAIN và NOERROR/NODATA là câu trả lời DNS hợp lệ, không phải lỗi upstream. Health monitor kiểm tra khả năng phân giải độc lập với câu trả lời của truy vấn ứng dụng; vì vậy một upstream có thể trả lời SERVFAIL cho một tên miền riêng mà vẫn vượt qua probe `example.com`. Đây là health-based failover, không phải kiểm tra chính sách/độ đúng của mọi domain.

Các file cấu hình được quản lý:

```text
/etc/dnscrypt-proxy/riceshower-cloudflare.toml
/etc/dnscrypt-proxy/riceshower-quad9.toml
/etc/riceshower-debian/dnsmasq.conf
/usr/libexec/riceshower-dns-monitor
/etc/systemd/system/riceshower-dns-monitor.service
/etc/systemd/system/riceshower-dns-monitor.timer
/etc/systemd/system/riceshower-dnscrypt-cloudflare.service
/etc/systemd/system/riceshower-dnscrypt-quad9.service
/etc/systemd/system/riceshower-dnsmasq.service
/etc/systemd/resolved.conf.d/90-riceshower-debian.conf
/etc/systemd/system/systemd-resolved.service.d/90-riceshower-dns.conf
/etc/riceshower-debian/dns-state
/etc/resolv.conf -> /run/systemd/resolve/stub-resolv.conf
```

#### Dùng Private DoH endpoint

Có thể thay Cloudflare primary bằng DoH server riêng mà không thay đổi local topology. Tạo DNS stamp DoH cho endpoint của bạn (nên chứa IP cố định, hostname dùng làm TLS SNI và path; certificate hash pinning nếu hạ tầng cung cấp). Sau đó chỉnh `/etc/dnscrypt-proxy/riceshower-cloudflare.toml`: đổi `server_names = ['cloudflare']` thành tên riêng, đổi section `[static.'cloudflare']` cùng `stamp` tương ứng. Kiểm tra rồi restart:

```bash
sudo dnscrypt-proxy -check -config /etc/dnscrypt-proxy/riceshower-cloudflare.toml
sudo systemctl restart riceshower-dnscrypt-cloudflare.service
sudo systemctl status riceshower-dnscrypt-cloudflare.service
```

Installer nhận diện file đã chỉnh sửa và sẽ không tự ghi đè; nếu muốn quay về mặc định, khôi phục backup do installer tạo hoặc tự đưa file về nội dung mặc định trước khi chạy `repair`. Nếu bật Zapret2, thêm IP endpoint riêng vào `/etc/zapret2/riceshower-doh-exclude.txt` để tránh NFQUEUE can thiệp DoH. DNS stamp format và cách tạo được mô tả trong [DNSCrypt Stamps](https://github.com/DNSCrypt/dnscrypt-proxy/wiki/Stamps).
### Zapret2 DPI bypass (tùy chọn)

Wizard có mục **Zapret2 DPI bypass**, mặc định tắt. Khi bật, installer:

- Cài build dependencies và tải một commit upstream `bol-van/zapret2` đã pin.
- Build `nfqws2` từ source với systemd support.
- Dùng nftables và unit riêng `riceshower-zapret2.service`; chỉ quản lý table `inet zapret2`, không flush toàn bộ ruleset nftables.
- Loại trừ IP DoH mặc định `1.0.0.1` và `9.9.9.10` khỏi NFQUEUE để Zapret2 không làm hỏng kết nối DNS mã hóa. Nếu đổi sang DoH server riêng, thêm IP của server đó vào `/etc/zapret2/riceshower-doh-exclude.txt`. Nếu ISP chặn chính endpoint DoH, bỏ IP đó khỏi danh sách loại trừ rồi kiểm tra lại bằng `blockcheck2.sh`; khi đó Zapret2 sẽ can thiệp cả kết nối DoH và có thể cần tinh chỉnh để tránh mất DNS.
- Giữ cấu hình trong `/etc/zapret2/config`, tách khỏi source tree tại `/opt/riceshower-zapret2`.
- Nếu config hoặc service unit đã được người dùng chỉnh sửa, installer sẽ bảo toàn thay vì ghi đè.

Cấu hình mặc định áp dụng chiến lược upstream trên các cổng HTTP/HTTPS/QUIC phổ biến. Hiệu quả phụ thuộc ISP, mạng, router và phiên bản kernel; không có chiến lược nào bảo đảm vượt mọi kiểu chặn. Sau khi cài, có thể chạy `blockcheck2.sh` để kiểm tra/tinh chỉnh:

```bash
sudo systemctl status riceshower-zapret2.service
sudo systemctl stop riceshower-zapret2.service
sudo env ZAPRET_RW=/etc/zapret2 /opt/riceshower-zapret2/current/blockcheck2.sh
# Sau khi tinh chỉnh /etc/zapret2/config:
sudo systemctl start riceshower-zapret2.service
```

Nên thực hiện kiểm tra chiến lược khi không có phiên tải xuống quan trọng. Nếu service gây lỗi kết nối, tắt ngay bằng:

```bash
sudo systemctl disable --now riceshower-zapret2.service
```

`zapret2` là packet-level DPI circumvention, không phải VPN và không mã hóa lưu lượng web. Nó không thay thế DoH: DoH xử lý DNS, còn Zapret2 xử lý một số kỹ thuật DPI trên TCP/QUIC. Không nên bật đồng thời các công cụ khác cũng tự sửa nftables/NFQUEUE nếu chưa kiểm tra tương thích.

### Noctalia privacy settings

Dotfile Noctalia hiện đặt:

- `external_ip_enabled = true`
- `telemetry_enabled = true`

Đây là lựa chọn cấu hình được repo cung cấp. Nếu không muốn các tính năng này, hãy chỉnh `dotfiles/files/noctalia/config.toml` trước khi chạy `config` hoặc cài đặt.

## GPU và màn hình

Installer nhận diện vendor GPU từ sysfs PCI vendor ID:

| Vendor | Package được đề xuất |
| --- | --- |
| AMD | `firmware-amd-graphics`, `mesa-vulkan-drivers`, `vulkan-tools` |
| Intel | `firmware-intel-graphics`, `intel-media-va-driver`, `mesa-vulkan-drivers`, `vulkan-tools` |
| NVIDIA | `nvidia-driver`, `nvidia-vulkan-icd` |
| Không nhận diện | Không thêm package GPU đề xuất |

Trong lệnh install, các package GPU đề xuất được thêm vào kế hoạch cài đặt theo kết quả phát hiện phần cứng, kể cả khi bạn chọn riêng một profile. Trên máy nhiều GPU, logic hiện tại lấy vendor đầu tiên được tìm thấy trong `/sys/class/drm`; hãy kiểm tra bằng `./install.sh hardware` và xem kế hoạch `--dry-run` trước khi cài.

Nếu Umbriel đang chạy, lệnh hardware đọc output/mode từ `umbriel outputs`. Khi áp dụng cấu hình, repo chọn mode có độ phân giải pixel cao nhất, sau đó ưu tiên refresh rate cao nhất, rồi tạo `~/.config/umbriel/display.toml`. Cấu hình sinh ra sẽ thay thế template mặc định do repo quản lý; nếu file đã được người dùng tùy chỉnh, installer giữ nguyên để tránh ghi đè layout cá nhân.

## Greeter, greetd và đăng nhập

Noctalia Greeter được chọn mặc định trong Wizard và có thể bỏ tick. Với lệnh CLI không tương tác, thêm `--greeter` để cài Greeter:

```bash
./install.sh install --dry-run --greeter
./install.sh install --yes --greeter
```

Component Greeter khai báo runtime packages `greetd` và `dbus` trên cả Debian stable, testing và Sid. Khi chạy `install --yes --greeter`, installer sẽ thực hiện tích hợp greetd sau khi build/deploy Greeter:

1. Tìm đúng executable `noctalia-greeter-session` trong PATH; greetd phải chạy wrapper này, không chạy trực tiếp `noctalia-greeter`.
2. Merge `command` và `user` vào section `[default_session]` của `/etc/greetd/config.toml`. Các section khác và tài khoản greeter hiện có được giữ nguyên. Bản gốc và display manager/default target trước đó được ghi vào rollback state riêng trước khi thay đổi.
3. Tạo tmpfiles rule và `/var/lib/noctalia-greeter` với quyền `0750`, owner/group theo tài khoản greetd đang dùng. Nếu helper `noctalia-greeter-apply-appearance` có sẵn, installer gọi helper để khởi tạo state.
4. Phát hiện display manager đang được trỏ bởi `display-manager.service`; nếu đó là manager khác greetd, installer disable manager cũ cho lần boot tiếp theo.
5. Đặt systemd default target thành `graphical.target`, enable `greetd.service` và xác minh `display-manager.service` thực sự trỏ tới `greetd.service`. Nếu xác minh thất bại, installer disable greetd và cố gắng khôi phục DM/default target cũ.

Installer không stop display manager đang chạy và không cắt phiên desktop hiện tại; thay đổi login manager có hiệu lực sau khi reboot. Installer không tự sửa PAM và không disable các getty TTY. Nếu cấu hình greetd hoặc service không hợp lệ, lệnh sẽ báo lỗi thay vì tuyên bố cài thành công. Giữ một TTY hoặc shell quản trị dự phòng trong lần chuyển display manager đầu tiên.

Wizard mặc định chọn Noctalia Greeter; bỏ tick để không cài hoặc không đổi display manager. Khi Greeter được chọn, greetd là display manager mặc định cho lần boot tiếp theo. Dùng `./install.sh doctor` để xem command greetd, trạng thái service và default target.

## Quản lý ứng dụng tùy chọn

```bash
# Liệt kê app catalog
./install.sh list-apps

# Xem trước cài Brave Origin Nightly
./install.sh install-app brave-origin-nightly --dry-run

# Cài Brave Origin Nightly
./install.sh install-app brave-origin-nightly

# Xem trước/cài Fcitx5 Lotus
./install.sh install-app fcitx5-lotus --dry-run
./install.sh install-app fcitx5-lotus

# Xem trước OpenCode Desktop (GUI, không phải CLI)
./install.sh install-app opencode-desktop --dry-run

# Build và cài OpenCode Desktop GUI từ source pin
./install.sh install-app opencode-desktop

# Script tiện ích tương đương
bash scripts/install-opencode-desktop.sh --dry-run
bash scripts/install-opencode-desktop.sh
```

OpenCode Desktop là ứng dụng GUI riêng, không phải OpenCode CLI. RiceShower build ứng dụng và CLI từ commit OpenCode đã pin, chỉ đóng gói `.deb` cho amd64/arm64 đang chạy; package được kiểm tra tên và kiến trúc trước khi cài qua APT. Electron/Chromium runtime vẫn là binary upstream, không build Chromium từ source. Ứng dụng là tùy chọn trong Wizard, không tự cài trên mọi máy. Cần đăng nhập vào phiên đồ họa Noctalia/Wayland để mở giao diện.

Hermes CLI và Hermes Desktop là hai lựa chọn độc lập. Cả hai theo upstream main và giữ nguyên dữ liệu `~/.hermes`. Desktop trên Linux được build thành Electron app unpacked trong source checkout, không phải AppImage hay stable bundle. Sau khi cài, chạy `hermes desktop` để mở; upstream CLI sẽ tự tạo application-menu entry sau lần mở thành công đầu tiên. Harness² là CLI nghiên cứu, không phải GUI; cài package Python 3.12 nhưng không tự tải benchmark data, không yêu cầu đăng nhập Google Cloud và không khởi chạy Docker. Orca Desktop tiếp tục dùng AppImage chính thức có self-update.

DeepSeek Harness Desktop hiện ở developer preview. Upstream chỉ khai báo package targets cho macOS và Windows; Linux chưa có release package chính thức. RiceShower build artifacts và Electron shell từ source đã pin, rồi tạo launcher user-local dùng `start:desktop` để chạy lại artifacts đã build mà không compile lại mỗi lần mở; yêu cầu Node.js ^24.22.3 hoặc ≥26.13.1 và pnpm 11.28.5 qua npm/npx. Đây là desktop source-run, không được coi là gói Linux production. Xem [chi tiết app catalog](docs/app-catalog.md#agent-clis-and-desktop-applications).

Cài thử riêng hoặc chọn trong bước Optional applications của Wizard:

```bash
./install.sh install-app hermes-agent --dry-run
./install.sh install-app hermes-desktop --dry-run
./install.sh install-app harness2 --dry-run
./install.sh install-app orca --dry-run
./install.sh install-app deepseek-harness-desktop --dry-run
```

Kiến trúc được lấy bằng `dpkg --print-architecture`. App install thành công được ghi vào:

```text
~/.local/state/noctalia-setup/apps.toml
```

Các backend source/Cargo/AppImage có quy tắc pin commit hoặc kiểm tra SHA-256. Source build recipe là lệnh shell tin cậy được duy trì trong repository, không phải sandbox.


Fcitx5 Lotus được build từ commit upstream pin, gồm Fcitx addon, dictionary, Qt6 settings GUI và uinput server. Toàn bộ file do Lotus cài đặt nằm dưới `/usr/local`; installer tạo sysuser, nạp uinput/udev, bật `fcitx5-lotus-server@<user>` và thêm `/usr/local/lib/fcitx5` vào addon search path riêng của user. Sau cài đặt cần đăng xuất/đăng nhập lại rồi restart Fcitx5 để nhận addon.

## Package managers

Zram là thành phần nền tảng: nếu máy chưa có zram, RiceShower cài `systemd-zram-generator` và kích hoạt swap. Wizard mặc định chọn APT (bắt buộc), Flatpak, AppImage, Nix và Kiri.
Có thể bỏ chọn từng tích hợp trong bước Package Managers; APT luôn được giữ làm nền
tảng của Debian. Cả Wizard và lệnh `install --yes` đều chọn đủ các module theo mặc định.
Chạy `./install.sh --yes` sẽ áp dụng lựa chọn mặc định này.

| Thành phần | Cách cài / cấu hình |
| --- | --- |
| APT | Giữ nguyên APT của Debian làm nền tảng hệ thống |
| Zram | Tự cài `systemd-zram-generator` nếu chưa có zram; dùng cấu hình mặc định Debian, bật swap và xác minh `/dev/zram*` |
| Flatpak | Cài package Debian `flatpak`, thêm Flathub system remote bằng `--if-not-exists` |
| AppImage | Cài `fuse3` + `libfuse2t64` để hỗ trợ AppImage cũ và tạo `~/Applications`; không có daemon/repository riêng |
| Nix | Cài `nix-bin` + `nix-setup-systemd` từ Debian, thêm user hiện tại vào `nix-users` và bật `nix-daemon.socket` |
| Kiri | Cài Kiri Lite từ installer chính thức có xác minh SHA-256; bật `kiri.service`; không cài Podman, Docker hoặc Distrobox |
| Node.js + npm | Cài package `nodejs` và `npm` từ Debian để có runtime JavaScript và npm CLI |
| pnpm | Cài pnpm global qua npm nếu chưa có; xác minh `node`, `npm`, `pnpm` sau cài đặt |

Nix dùng tích hợp multi-user do Debian đóng gói thay vì pipe một installer không pin
vào shell. Sau lần cài Nix đầu tiên, nếu RiceShower vừa thêm user vào nhóm
`nix-users`, hãy đăng xuất rồi đăng nhập lại để nhóm có hiệu lực.

Zram dùng systemd generator với cấu hình mặc định của Debian (kích thước mặc định tối đa 4 GiB hoặc 50% RAM, tùy giá trị thấp hơn). RiceShower nhận diện swap zram đang hoạt động hoặc `zram-tools`/`systemd-zram-generator` đã cài và không cài chồng, không sửa cấu hình hiện hữu.

Kiri chạy daemon hệ thống qua systemd. RiceShower không tự thêm user vào nhóm
`kiri`, vì nhóm này có quyền tương đương root và có thể mount mọi đường dẫn host
vào container. Nếu bạn chủ động chấp nhận quyền đó, hãy tự chạy
`sudo usermod -aG kiri "$USER"` rồi đăng xuất/đăng nhập lại. Có thể dùng
`sudo kiri ps` mà không cần cấp quyền nhóm. RiceShower dùng Kiri Lite để tránh
cài cửa sổ desktop và không tạo container/image mẫu.

AppImage là định dạng executable portable, không phải repository package manager.
RiceShower chuẩn bị FUSE 2 compatibility cho các AppImage cũ; ứng dụng mới có thể
đóng gói runtime FUSE riêng. Không tự tải AppImage mẫu. Kiri không tự tạo container hoặc tải image mẫu.


### TwinDesk Full KVM (source build)

RiceShower có script riêng để build **đúng Full KVM edition** từ upstream
[InukaAsith/TwinDesk](https://github.com/InukaAsith/TwinDesk), không tải nhầm bản
Linux thường. Script cài build dependencies, chạy `npm ci`, build Linux helpers,
chạy `TWINDESK_EDITION=full-kvm npm run dist`, rồi cài gói
`TwinDesk-FullKVM-*.deb`.

```bash
# Chỉ xem kế hoạch, không cài package, clone source hay build
bash scripts/install-twindesk-fullkvm.sh --dry-run

# Build main upstream và cài bản Full KVM
bash scripts/install-twindesk-fullkvm.sh

# Có thể chọn branch/tag/commit upstream cụ thể
TWINDESK_REF=main bash scripts/install-twindesk-fullkvm.sh
```

Script hiện chỉ đóng gói amd64 theo giới hạn workflow Linux upstream. Ứng dụng
được cài nhưng **dịch vụ đặc quyền Full KVM không tự bật**: mở TwinDesk → Full
KVM để chủ động cài dịch vụ và chấp thuận quyền truy cập input ở cấp hệ thống.
Bản upstream hiện mô tả Linux Simple mode cho lock screen; chế độ System-wide
để điều khiển greeter/login screen vẫn đang trong giai đoạn hoàn thiện theo
tài liệu upstream. Không bật System-wide mặc định và không tự sửa PAM.

Lệnh quản lý:

```bash
# Xem trước kế hoạch cài đủ các module
./install.sh package-managers --dry-run

# Cài đủ các module mặc định
./install.sh package-managers

# Chỉ cài Flatpak và Nix (APT vẫn luôn được giữ)
./install.sh package-managers --managers flatpak,nix --dry-run
./install.sh package-managers --managers flatpak,nix

# Chỉ cài Kiri Lite (APT vẫn luôn được giữ)
./install.sh package-managers --managers kiri --dry-run
./install.sh package-managers --managers kiri

# Xem trợ giúp
./install.sh package-managers --help
```

Lệnh này có tính idempotent ở mức package và Flathub remote: chỉ cài package còn
thiếu, không ghi đè remote đã tồn tại, không xóa package hoặc dữ liệu người dùng.
Nếu một bước cấu hình sau APT thất bại, package đã cài vẫn được giữ để lần chạy sau
tiếp tục an toàn; RiceShower không tự purge dependency để giả lập rollback vì có
thể gỡ nhầm package mà ứng dụng khác đang dùng.

## Yazi — terminal-only file browser, Neovim system editor

Profile `terminal` build **Yazi từ source** tại commit đã pin trong
`manifest/tools/yazi.toml`, gồm cả binary `yazi` và CLI `ya`. Hai package
được build trong cùng một Cargo workspace và dùng chung build cache để tránh
compile lặp lại dependency.

- Trong terminal, chạy `y` để mở Yazi; khi thoát bằng `q`, shell tự chuyển
  sang thư mục cuối cùng. Dùng `Q` trong Yazi nếu muốn thoát mà không đổi thư mục.
- Trong Neovim, nhấn `Space e` để mở Yazi tại file hiện tại, hoặc `Space E`
  để mở tại working directory. Chọn file trong Yazi sẽ mở file đó trong Neovim;
  việc đổi tên/di chuyển/xóa file được đồng bộ với buffer và LSP bởi `yazi.nvim`.
- `Space e o` vẫn mở Oil như lựa chọn phụ.
- Yazi dùng Neovim làm editor cho file text và `xdg-open` cho loại file khác. Yazi chỉ được gọi chủ động trong terminal bằng `y` hoặc từ Neovim; không được đăng ký làm file manager mặc định, không thay thế Luciole hay portal picker.

**Luciole vẫn là file manager mặc định của desktop Noctalia.** Dotfiles đặt MIME handler `inode/directory` về Luciole, đồng thời tạo handler Neovim chạy trong terminal mặc định của desktop cho các loại tệp văn bản phổ biến. Vì vậy mở thư mục từ desktop vẫn vào Luciole, còn mở source/text file sẽ vào Neovim. Trong Luciole, Open With dùng handler Neovim; terminal actions (Open Terminal Here / Run in Terminal) dùng terminal do người dùng chọn hoặc Luciole tự phát hiện.

Neovim được đặt làm `EDITOR`, `VISUAL` và `SUDO_EDITOR` trong Bash, Zsh, login profile và systemd user environment. Profile terminal cài Kitty như một terminal emulator có sẵn, nhưng không ép biến `TERMINAL` hay ghi đè lựa chọn của người dùng; Luciole tự phát hiện terminal hoặc dùng giá trị trong Settings → General → Terminal. Yazi dùng `$EDITOR` cho thao tác Edit.

Yazi config bật file ẩn, sắp xếp thư mục trước và hiển thị kích thước. Profile
terminal bổ sung helper preview: `file`, `ffmpeg`, `7zip`, `jq`,
`poppler-utils` và `xdg-utils`; `fd`, `ripgrep`, `fzf`, `zoxide` đã có
trong terminal combo. Preview video/PDF/archive cần các helper này; preview ảnh
inline còn phụ thuộc khả năng của terminal emulator.

Sau khi cập nhật repo, chạy `./install.sh config` để áp dụng shell, Neovim và
Yazi dotfiles. Khởi động lại shell hoặc source file cấu hình; Neovim sẽ tự tải
plugin qua lazy.nvim khi mở lần đầu.

## Các lệnh

Tất cả lệnh đều có thể nhận `--dry-run` ở cấp global để xem kế hoạch mà không thực hiện thay đổi được hỗ trợ bởi lệnh đó.

| Lệnh | Chức năng |
| --- | --- |
| `./install.sh` | Hiển thị thông tin hệ thống, hardware và app catalog |
| `./install.sh doctor` | Kiểm tra distro, manifest, lockfile, state và preflight |
| `./install.sh hardware` | Hiển thị GPU, output và mode |
| `./install.sh list-components` | Liệt kê component |
| `./install.sh list-apps` | Liệt kê ứng dụng tùy chọn |
| `./install.sh install --dry-run` | Xem kế hoạch cài đặt |
| `./install.sh install --yes` | Cài component và profile |
| `./install.sh install --yes --profile base` | Chỉ cài profile base cùng component |
| `./install.sh install --yes --profile terminal` | Chỉ cài profile terminal cùng component |
| `./install.sh install --yes --profile gaming` | Chỉ cài profile gaming cùng component |
| `./install.sh install --yes --greeter` | Cài thêm Greeter theo commit pin |
| `./install.sh install --yes --greeter --latest` | Cài Greeter và các component theo HEAD upstream mới nhất |
| `./install.sh build umbriel` | Build và staging component, không deploy |
| `./install.sh build --tool starship` | Build và staging source tool |
| `./install.sh build --tool starship --deploy` | Build và deploy source tool |
| `./install.sh config` | Áp dụng dotfiles, tạo display config ban đầu nếu chưa tùy chỉnh, DNS và Zsh |
| `./install.sh doctor` | Kiểm tra service DNS, timer health monitor và upstream đang chọn |
| `./install.sh install-app <id>` | Cài app catalog theo ID |
| `./install.sh update` | Dùng commit pin hiện tại và cài/deploy lại |
| `./install.sh update --latest --yes` | Resolve upstream ref mới, build/deploy rồi mới lưu lockfile |
| `./install.sh repair` | Chạy lại install plan theo lockfile hiện tại |
| `./install.sh uninstall --dry-run` | Xem trước file/package được gỡ |
| `./install.sh uninstall` | Gỡ file component được ghi nhận trong state |
| `./install.sh uninstall --purge` | Gỡ file component và purge các package mới được installer cài |
| `./install.sh boot --dry-run` | Xem kế hoạch cài/sửa GRUB |
| `./install.sh boot --yes` | Cài/sửa GRUB trên disk được phát hiện hoặc chỉ định; tự tải wallpaper từ Dropbox và cấu hình menu |

Khi chạy `boot --yes`, công cụ tải ảnh JPEG từ link Dropbox công khai về `/boot/grub/riceshower-wallpaper.jpg`, kiểm tra chữ ký JPEG, backup `/etc/default/grub` rồi đặt `GRUB_BACKGROUND` và chạy `update-grub`. Nếu Dropbox không truy cập được hoặc ảnh tải lỗi, công cụ cảnh báo và tiếp tục cài GRUB mà không thay đổi wallpaper hiện tại. `boot --dry-run` không tải ảnh và không ghi cấu hình.

Ví dụ chọn nhiều profile:

```bash
./install.sh install --dry-run --profile base,terminal
./install.sh install --yes --profile base,terminal
```

Lưu ý: profile chỉ chọn nhóm package/source tools; component Noctalia được chọn riêng trong bước đầu của Wizard. Wizard mặc định chọn cả Greeter; với CLI không tương tác, Greeter vẫn cần bật rõ ràng bằng `--greeter`.

## Cập nhật, sửa chữa và gỡ cài đặt

### Update

- `update`: sử dụng commit SHA đang có trong lockfile, sau đó chạy lại install/deploy.
- `update --latest`: chỉ cập nhật các ecosystem component đã được cài và các profile đã lưu; resolve commit mới, build/deploy thành công rồi mới ghi lockfile tương ứng.
- `update --latest --dry-run`: xem kế hoạch cập nhật cho component đã cài, không ghi lockfile và không cài đặt.

### Repair

`repair` chạy lại install plan theo lockfile hiện tại.

### Uninstall safety

- Installer mới ghi nhận riêng các package chưa được cài trước đó; `uninstall --purge` chỉ purge danh sách này, không chủ động gỡ package đã có sẵn trước khi chạy installer.
- Nếu DNS hoặc Zapret2 có cấu hình người dùng chỉnh sửa, installer bảo toàn file và bỏ qua package purge để tránh làm hỏng dịch vụ còn tham chiếu tới chúng.
- State file từ các phiên bản cũ không có dấu xác nhận ownership; `uninstall --purge` sẽ từ chối tự động purge để tránh gỡ nhầm package cài sẵn. Hãy chạy `uninstall` không kèm `--purge`, sau đó tự kiểm tra danh sách package trước khi gỡ thủ công.
 Nếu state ghi nhận Greeter đã được cài, `update` và `repair` sẽ tiếp tục build/deploy Greeter; nếu chưa cài thì vẫn bỏ qua.

### Uninstall

Uninstaller dựa trên state tại `/var/lib/noctalia-setup/state.toml`. Với Greeter được cài bởi phiên bản có rollback metadata, uninstaller sẽ disable greetd, khôi phục display manager/default target trước đó và chỉ khôi phục `/etc/greetd/config.toml` cùng tmpfiles rule nếu nội dung vẫn khớp bản installer đã ghi. File đã bị người dùng sửa sẽ được giữ nguyên; session binary của Greeter cũng được giữ nếu cấu hình tùy chỉnh còn có thể tham chiếu tới nó. Nếu bản cài cũ không có rollback metadata trong khi greetd đang là display manager, uninstaller sẽ dừng an toàn thay vì xóa session và làm máy mất màn hình đăng nhập.

Uninstall vẫn không phải công cụ khôi phục toàn bộ máy về trạng thái ban đầu: dotfiles trong HOME, backup, app catalog installs/state, source/build cache và thay đổi login shell không được tự động hoàn nguyên. `--purge` chỉ gỡ package mới được installer ghi nhận; nếu cấu hình DNS, Zapret hoặc Greeter phải được giữ lại, package purge sẽ bị chặn.

## Nâng cấp Debian lên Sid

Có script riêng, không chạy trong quá trình cài Noctalia:

```bash
# Chỉ xem thay đổi dự kiến
sudo ./scripts/upgrade-to-sid.sh --dry-run

# Xác nhận chuyển sang Sid
sudo ./scripts/upgrade-to-sid.sh --yes

# Chỉ dùng khi bạn chủ động muốn reboot sau nâng cấp
sudo ./scripts/upgrade-to-sid.sh --yes --reboot
```

Script backup Debian source files vào `/var/backups/upgrade-to-sid-<timestamp>`, thay Debian archive sources bằng Sid, chạy `apt-get update` và `apt-get full-upgrade`, sau đó kiểm tra suite. Đây là thay đổi lớn, có thể làm hệ thống không khởi động được; backup dữ liệu và đọc script trước khi chạy. Không dùng như bước cài desktop thông thường.

## Vị trí cài đặt và dữ liệu

| Đường dẫn | Nội dung |
| --- | --- |
| `/usr/local` | Binary, library và data của component/source tool được deploy |
| `/opt/noctalia/deps` | Dependency build riêng cho Debian stable |
| `/var/lib/noctalia-setup/state.toml` | State component/package và file inventory |
| `/var/lib/noctalia-setup/backups/` | Backup file cũ khi deploy component |
| `~/.cache/noctalia-setup/` | Source cache, build tree, staging và inventory |
| `~/.local/state/riceshower-debian/dotfiles.toml` | State áp dụng dotfiles |
| `~/.local/state/riceshower-debian/backups/` | Backup dotfiles trước khi thay |
| `~/.local/state/noctalia-setup/apps.toml` | State app catalog |
| `/etc/systemd/resolved.conf.d/90-riceshower-debian.conf` | DNS drop-in do lệnh config tạo |

## Kiến trúc repository

```text
.
├── install.sh
├── Cargo.toml
├── src/                       # Rust CLI, planner, preflight, build/deploy
├── manifest/
│   ├── ecosystem.toml         # Danh sách component/distro
│   ├── components/            # 5 component Noctalia
│   ├── distros/               # Debian stable/testing/sid và package map
│   ├── lock/                  # Commit SHA dùng cho cài đặt mặc định
│   ├── private/               # Dependency build riêng cho stable
│   └── tools/                 # Source tools như Starship
├── profiles/
│   ├── all.toml
│   ├── base.toml
│   ├── terminal.toml
│   └── gaming.toml
├── apps/
│   ├── *.toml                 # App catalog
│   └── keys/                  # Keyring nguồn APT ứng dụng
├── dotfiles/
│   ├── manifest.toml
│   └── files/                 # Umbriel, Noctalia, shell, Fcitx5...
├── scripts/
│   ├── riceshower-dns-monitor  # Active Cloudflare/Quad9 DoH health monitor
│   ├── install-twindesk-fullkvm.sh # Build/install upstream Full KVM edition
│   └── upgrade-to-sid.sh
└── docs/
    ├── design.md
    └── roadmap.md
```

Các file manifest/profile là nguồn chuẩn cho danh sách package và dependency. Khi danh sách thay đổi, hãy cập nhật manifest tương ứng thay vì chỉ sửa README.

## Giới hạn và lưu ý an toàn

- Chỉ hỗ trợ các suite Debian được khai báo trong manifest; không suy rộng sang distro khác.
- Build source upstream có rủi ro tương thích theo thời gian. Cài đặt mặc định dùng SHA pin; `install --latest` chỉ ghi pin mới sau khi deploy thành công.
- Cài đặt đầy đủ cần mạng, thời gian build và dung lượng đáng kể.
- GPU detection hiện chọn vendor đầu tiên tìm thấy; máy hybrid/multi-GPU cần xem trước package plan.
- Khi Greeter được chọn, greetd được đặt làm display manager mặc định cho lần boot tiếp theo; phiên DM hiện tại không bị dừng. Installer không sửa PAM và không disable các getty TTY.
- `config` có thể thay dotfiles, login shell và DNS drop-in; đọc các file trong `dotfiles/files/` trước khi áp dụng.
- Noctalia config hiện bật telemetry và external IP feature theo file cấu hình mặc định của repo.
- App catalog có thể thêm third-party APT source và keyring; chỉ cài ứng dụng mà bạn tin cậy.
- `boot --yes` thay đổi GRUB; `upgrade-to-sid.sh` thay đổi Debian suite. Hai thao tác này không thuộc cài desktop thông thường.
- Giữ backup và xem `--dry-run` trước các thao tác ghi hệ thống.

## Tài liệu liên quan

- [Thiết kế repository](docs/design.md)
- [Roadmap](docs/roadmap.md)
- [Component manifests](manifest/components/)
- [Debian distro manifests](manifest/distros/)
- [Install profiles](profiles/)
- [App catalog](apps/)

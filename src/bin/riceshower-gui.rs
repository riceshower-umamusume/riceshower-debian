use eframe::egui;
use noctalia_setup::manifest;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

#[derive(Clone)]
struct Choice {
    id: String,
    name: String,
    description: String,
    selected: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Install,
    Manage,
    Diagnostics,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TaskKind {
    Install,
    Update,
    Repair,
    Diagnostics,
    UninstallPreview,
    Uninstall,
}

enum Event {
    Log(String),
    Finished(TaskKind, bool, String),
}

struct RiceShowerApp {
    cli: PathBuf,
    manifest_dir: PathBuf,
    dotfiles_dir: PathBuf,
    profiles_dir: PathBuf,
    apps_dir: PathBuf,
    components: Vec<Choice>,
    managers: Vec<Choice>,
    apps: Vec<Choice>,
    profiles: Vec<String>,
    profile: String,
    page: Page,
    latest: bool,
    confirm_uninstall: bool,
    uninstall_previewed: bool,
    busy: bool,
    status: String,
    log: String,
    receiver: Option<Receiver<Event>>,
}

impl RiceShowerApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let root = data_root();
        let manifest_dir = root.join("manifest");
        let dotfiles_dir = root.join("dotfiles");
        let profiles_dir = root.join("profiles");
        let apps_dir = root.join("apps");
        let components = load_components(&manifest_dir);
        let managers = default_managers();
        let apps = load_apps(&apps_dir);
        let profiles = load_profiles(&profiles_dir);
        let status = format!(
            "Sẵn sàng · {} thành phần · {} ứng dụng tùy chọn",
            components.len(),
            apps.len()
        );
        Self {
            cli: find_cli(),
            manifest_dir,
            dotfiles_dir,
            profiles_dir,
            apps_dir,
            components,
            managers,
            apps,
            profiles,
            profile: "all".into(),
            page: Page::Install,
            latest: false,
            confirm_uninstall: false,
            uninstall_previewed: false,
            busy: false,
            status,
            log: "Chào mừng đến với RiceShower. Chọn thao tác ở thanh bên trái.\n".into(),
            receiver: None,
        }
    }

    fn start(&mut self, kind: TaskKind, commands: Vec<Vec<String>>) {
        if self.busy || commands.is_empty() {
            return;
        }
        if !self.cli.is_file() {
            self.status = format!("Không tìm thấy CLI: {}", self.cli.display());
            return;
        }
        let cli = self.cli.clone();
        let dirs = [
            self.manifest_dir.clone(),
            self.dotfiles_dir.clone(),
            self.profiles_dir.clone(),
            self.apps_dir.clone(),
        ];
        let (tx, rx) = mpsc::channel();
        self.receiver = Some(rx);
        self.busy = true;
        self.status = "Đang thực hiện…".into();
        self.log.clear();
        thread::spawn(move || {
            for args in commands {
                let mut cmd = Command::new(&cli);
                cmd.env("RICESHOWER_GUI_ASKPASS", "1");
                if let Ok(askpass) = std::env::current_exe() {
                    cmd.env("SUDO_ASKPASS", askpass);
                }
                cmd.arg("--manifest-dir")
                    .arg(&dirs[0])
                    .arg("--dotfiles-dir")
                    .arg(&dirs[1])
                    .arg("--profiles-dir")
                    .arg(&dirs[2])
                    .arg("--apps-dir")
                    .arg(&dirs[3]);
                if matches!(
                    kind,
                    TaskKind::Install | TaskKind::Update | TaskKind::Repair | TaskKind::Uninstall
                ) {
                    cmd.arg("--yes");
                }
                if kind == TaskKind::UninstallPreview {
                    cmd.arg("--dry-run");
                }
                let mut child = match cmd
                    .args(args)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                {
                    Ok(child) => child,
                    Err(error) => {
                        let _ = tx.send(Event::Finished(
                            kind,
                            false,
                            format!("Không chạy được lệnh: {error}"),
                        ));
                        return;
                    }
                };
                let out = child.stdout.take().expect("piped stdout");
                let err = child.stderr.take().expect("piped stderr");
                let tx_out = tx.clone();
                let out_thread = thread::spawn(move || forward(out, tx_out));
                let tx_err = tx.clone();
                let err_thread = thread::spawn(move || forward(err, tx_err));
                let result = child.wait();
                let _ = out_thread.join();
                let _ = err_thread.join();
                match result {
                    Ok(status) if status.success() => {}
                    Ok(status) => {
                        let code = status
                            .code()
                            .map_or_else(|| "unknown".into(), |n| n.to_string());
                        let _ = tx.send(Event::Finished(
                            kind,
                            false,
                            format!("Thao tác thất bại (exit {code})"),
                        ));
                        return;
                    }
                    Err(error) => {
                        let _ = tx.send(Event::Finished(
                            kind,
                            false,
                            format!("Lỗi tiến trình: {error}"),
                        ));
                        return;
                    }
                }
            }
            let _ = tx.send(Event::Finished(kind, true, "Hoàn tất thành công".into()));
        });
    }

    fn install_selected(&mut self) {
        let ids = self
            .components
            .iter()
            .filter(|x| x.selected)
            .map(|x| x.id.clone())
            .collect::<Vec<_>>();
        if ids.is_empty() {
            self.status = "Hãy chọn ít nhất một thành phần.".into();
            return;
        }
        let manager_ids = self
            .managers
            .iter()
            .filter(|item| item.selected)
            .map(|item| item.id.clone())
            .collect::<Vec<_>>();
        let mut install = vec![
            "install".into(),
            "--components".into(),
            ids.join(","),
            "--managers".into(),
            manager_ids.join(","),
        ];
        if self
            .components
            .iter()
            .any(|x| x.id == "noctalia-greeter" && x.selected)
        {
            install.push("--greeter".into());
        }
        install.extend(["--profile".into(), self.profile.clone()]);
        let mut commands = vec![install];
        commands.extend(
            self.apps
                .iter()
                .filter(|x| x.selected)
                .map(|x| vec!["install-app".into(), x.id.clone()]),
        );
        self.start(TaskKind::Install, commands);
    }

    fn update_installed(&mut self) {
        let mut args = vec!["update".into()];
        if self.latest {
            args.push("--latest".into());
        }
        self.start(TaskKind::Update, vec![args]);
    }

    fn doctor(&mut self) {
        self.start(TaskKind::Diagnostics, vec![vec!["doctor".into()]]);
    }
    fn repair(&mut self) {
        self.start(TaskKind::Repair, vec![vec!["repair".into()]]);
    }
    fn preview_uninstall(&mut self) {
        self.uninstall_previewed = false;
        self.start(TaskKind::UninstallPreview, vec![vec!["uninstall".into()]]);
    }
    fn uninstall(&mut self) {
        if self.uninstall_previewed && self.confirm_uninstall {
            self.start(TaskKind::Uninstall, vec![vec!["uninstall".into()]]);
        }
    }

    fn open_cli_wizard(&mut self) {
        let args = [
            "--manifest-dir".to_string(),
            self.manifest_dir.display().to_string(),
            "--dotfiles-dir".to_string(),
            self.dotfiles_dir.display().to_string(),
            "--profiles-dir".to_string(),
            self.profiles_dir.display().to_string(),
            "--apps-dir".to_string(),
            self.apps_dir.display().to_string(),
            "wizard".to_string(),
        ];
        for terminal in ["kitty", "foot", "x-terminal-emulator", "xterm"] {
            if Command::new(terminal)
                .arg("-e")
                .arg(&self.cli)
                .args(&args)
                .spawn()
                .is_ok()
            {
                self.status = format!("Đã mở CLI wizard bằng {terminal}.");
                return;
            }
        }
        self.status =
            "Không tìm thấy terminal emulator; chạy riceshower wizard trong terminal.".into();
    }

    fn poll(&mut self) {
        let mut finished = None;
        if let Some(rx) = &self.receiver {
            while let Ok(event) = rx.try_recv() {
                match event {
                    Event::Log(line) => {
                        self.log.push_str(&line);
                        if self.log.len() > 700_000 {
                            let cut = self.log.len() - 700_000;
                            let boundary = self
                                .log
                                .char_indices()
                                .find(|(i, _)| *i >= cut)
                                .map(|(i, _)| i)
                                .unwrap_or(0);
                            self.log.drain(..boundary);
                        }
                    }
                    Event::Finished(kind, success, message) => {
                        finished = Some((kind, success, message))
                    }
                }
            }
        }
        if let Some((kind, success, message)) = finished {
            self.busy = false;
            self.status = message;
            if kind == TaskKind::UninstallPreview {
                self.uninstall_previewed = success;
            }
            self.receiver = None;
        }
    }
}

fn forward<R: Read>(stream: R, tx: Sender<Event>) {
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                if tx.send(Event::Log(line.clone())).is_err() {
                    break;
                }
            }
        }
    }
}

fn data_root() -> PathBuf {
    if let Some(value) = std::env::var_os("RICESHOWER_DATA_DIR") {
        let path = PathBuf::from(value);
        if path.join("manifest/ecosystem.toml").is_file() {
            return path;
        }
    }
    if let Ok(path) = std::env::current_dir() {
        if path.join("manifest/ecosystem.toml").is_file() {
            return path;
        }
    }
    let mut roots = Vec::new();
    if let Some(data_home) = std::env::var_os("XDG_DATA_HOME") {
        roots.push(PathBuf::from(data_home).join("riceshower"));
    } else if let Some(home) = std::env::var_os("HOME") {
        roots.push(PathBuf::from(home).join(".local/share/riceshower"));
    }
    roots.push(PathBuf::from("/usr/local/share/riceshower"));
    roots.push(PathBuf::from("/usr/share/riceshower"));
    roots
        .into_iter()
        .find(|p| p.join("manifest/ecosystem.toml").is_file())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn find_cli() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            let sibling = parent.join("riceshower");
            if sibling.is_file() {
                return sibling;
            }
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("riceshower");
            if candidate.is_file() {
                return candidate;
            }
        }
    }
    PathBuf::from("riceshower")
}

fn default_managers() -> Vec<Choice> {
    vec![
        Choice {
            id: "apt".into(),
            name: "APT (bắt buộc)".into(),
            description: "Gói hệ thống Debian; luôn được giữ lại".into(),
            selected: true,
        },
        Choice {
            id: "flatpak".into(),
            name: "Flatpak".into(),
            description: "Ứng dụng desktop sandbox".into(),
            selected: true,
        },
        Choice {
            id: "appimage".into(),
            name: "AppImage".into(),
            description: "Ứng dụng portable độc lập".into(),
            selected: true,
        },
        Choice {
            id: "nix".into(),
            name: "Nix".into(),
            description: "Package manager và môi trường tái lập".into(),
            selected: true,
        },
        Choice {
            id: "kiri".into(),
            name: "Kiri".into(),
            description: "Package manager Kiri".into(),
            selected: true,
        },
    ]
}

fn load_components(dir: &Path) -> Vec<Choice> {
    let Ok(manifest) = manifest::load(dir) else {
        return Vec::new();
    };
    manifest
        .ecosystem
        .components
        .iter()
        .filter_map(|id| {
            manifest.components.get(id).map(|component| Choice {
                id: id.clone(),
                name: component.name.clone(),
                description: format!("{} · {}", component.build_system, component.repo),
                selected: true,
            })
        })
        .collect()
}

fn load_apps(dir: &Path) -> Vec<Choice> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut items = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|x| x.to_str()) != Some("toml") {
            continue;
        }
        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        let Ok(value) = toml::from_str::<toml::Value>(&content) else {
            continue;
        };
        let Some(id) = value.get("id").and_then(toml::Value::as_str) else {
            continue;
        };
        let name = value
            .get("name")
            .and_then(toml::Value::as_str)
            .unwrap_or(id);
        let description = value
            .get("notes")
            .and_then(toml::Value::as_str)
            .unwrap_or("Ứng dụng tùy chọn");
        items.push(Choice {
            id: id.into(),
            name: name.into(),
            description: description.into(),
            selected: false,
        });
    }
    items.sort_by(|a, b| a.name.cmp(&b.name));
    items
}

fn load_profiles(dir: &Path) -> Vec<String> {
    let mut values = fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            (path.extension().and_then(|x| x.to_str()) == Some("toml"))
                .then(|| path.file_stem()?.to_str().map(str::to_string))
                .flatten()
        })
        .collect::<Vec<_>>();
    values.sort();
    if values.is_empty() {
        values.push("all".into());
    }
    values
}

impl eframe::App for RiceShowerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        egui::TopBottomPanel::top("header").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(egui::RichText::new("RiceShower").size(28.0).strong());
                ui.label("Debian Desktop Manager");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.busy {
                        ui.spinner();
                        ui.label("Đang chạy");
                    } else {
                        ui.label(
                            egui::RichText::new("● Sẵn sàng")
                                .color(egui::Color32::from_rgb(130, 220, 160)),
                        );
                    }
                });
            });
            ui.label("Cài đặt và quản lý Noctalia, ứng dụng, cấu hình và hệ thống Debian.");
        });
        egui::SidePanel::left("navigation")
            .resizable(false)
            .default_width(185.0)
            .show(ctx, |ui| {
                ui.add_space(12.0);
                ui.selectable_value(&mut self.page, Page::Install, "  Cài đặt");
                ui.selectable_value(&mut self.page, Page::Manage, "  Quản lý");
                ui.selectable_value(&mut self.page, Page::Diagnostics, "  Chẩn đoán");
                ui.separator();
                if ui
                    .add_enabled(!self.busy, egui::Button::new("Mở terminal wizard"))
                    .clicked()
                {
                    self.open_cli_wizard();
                }
            });
        egui::CentralPanel::default().show(ctx, |ui| match self.page {
            Page::Install => {
                ui.heading("Cài đặt RiceShower");
                ui.label("Chọn thành phần desktop. Greeter được chọn mặc định và có thể bỏ chọn.");
                ui.label(egui::RichText::new("Hệ sinh thái Noctalia").strong());
                egui::ScrollArea::vertical().max_height(210.0).show(ui, |ui| {
                    for item in &mut self.components {
                        ui.checkbox(&mut item.selected, format!("{} ({})", item.name, item.id));
                        ui.indent(&item.id, |ui| { ui.label(egui::RichText::new(&item.description).small().weak()); });
                    }
                });
                ui.separator();
                ui.label(egui::RichText::new("Package managers").strong());
                ui.label("APT luôn bắt buộc; các tích hợp khác có thể bỏ chọn.");
                ui.horizontal_wrapped(|ui| {
                    for item in &mut self.managers {
                        let response = if item.id == "apt" {
                            ui.add_enabled(
                                false,
                                egui::Checkbox::new(&mut item.selected, &item.name),
                            )
                        } else {
                            ui.checkbox(&mut item.selected, &item.name)
                        };
                        response.on_hover_text(&item.description);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Profile:");
                    egui::ComboBox::from_id_salt("profile").selected_text(&self.profile).show_ui(ui, |ui| {
                        for profile in &self.profiles { ui.selectable_value(&mut self.profile, profile.clone(), profile); }
                    });
                });
                ui.separator();
                ui.label(egui::RichText::new("Ứng dụng tùy chọn").strong());
                egui::ScrollArea::vertical().max_height(130.0).show(ui, |ui| {
                    for item in &mut self.apps {
                        ui.checkbox(&mut item.selected, &item.name);
                        ui.indent(format!("app-{}", item.id), |ui| { ui.label(egui::RichText::new(&item.description).small().weak()); });
                    }
                });
                if ui.add_enabled(!self.busy && !self.components.is_empty(), egui::Button::new("Cài đặt lựa chọn").fill(egui::Color32::from_rgb(42, 112, 82))).clicked() { self.install_selected(); }
            }
            Page::Manage => {
                ui.heading("Quản lý hệ thống");
                ui.label("Cập nhật các thành phần desktop đã cài. Để cập nhật chính RiceShower CLI/GUI từ source checkout, chạy install.sh update.");
                ui.checkbox(&mut self.latest, "Cập nhật lên upstream mới nhất");
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.busy, egui::Button::new("Cập nhật hệ sinh thái")).clicked() { self.update_installed(); }
                    if ui.add_enabled(!self.busy, egui::Button::new("Repair")).clicked() { self.repair(); }
                });
                ui.separator();
                ui.heading("Uninstall");
                ui.label("Xem trước kế hoạch trước khi gỡ. File đã bị chỉnh sửa sẽ được giữ lại; package không bị purge mặc định.");
                if ui.add_enabled(!self.busy, egui::Button::new("Xem trước kế hoạch gỡ")).clicked() { self.preview_uninstall(); }
                ui.add_enabled_ui(self.uninstall_previewed && !self.busy, |ui| {
                    ui.checkbox(&mut self.confirm_uninstall, "Tôi đã xem kế hoạch và đồng ý gỡ các thành phần do RiceShower quản lý.");
                    if ui.add_enabled(self.confirm_uninstall, egui::Button::new("Xác nhận gỡ RiceShower").fill(egui::Color32::from_rgb(120, 35, 40))).clicked() { self.uninstall(); }
                });
            }
            Page::Diagnostics => {
                ui.heading("Diagnostics");
                ui.label("Kiểm tra Debian, trạng thái cài đặt, dịch vụ, DNS và khả năng bảo mật PQC.");
                if ui.add_enabled(!self.busy, egui::Button::new("Chạy doctor")).clicked() { self.doctor(); }
            }
        });
        egui::TopBottomPanel::bottom("activity")
            .resizable(true)
            .default_height(180.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Nhật ký hoạt động").strong());
                    if ui
                        .add_enabled(!self.busy, egui::Button::new("Xóa nhật ký"))
                        .clicked()
                    {
                        self.log.clear();
                    }
                });
                ui.label(&self.status);
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.log)
                                .code_editor()
                                .desired_rows(8)
                                .interactive(false)
                                .desired_width(f32::INFINITY),
                        );
                    });
            });
        if self.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}

struct AskpassApp {
    password: String,
}

impl eframe::App for AskpassApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut submit = false;
        let mut cancel = false;
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Xác thực quản trị");
            ui.label("RiceShower cần quyền quản trị để thay đổi hệ thống.");
            ui.add(
                egui::TextEdit::singleline(&mut self.password)
                    .password(true)
                    .desired_width(f32::INFINITY)
                    .hint_text("Mật khẩu sudo"),
            );
            ui.horizontal(|ui| {
                submit = ui.button("Tiếp tục").clicked();
                cancel = ui.button("Hủy").clicked();
            });
        });
        if submit {
            let mut stdout = std::io::stdout().lock();
            let _ = writeln!(stdout, "{}", self.password);
            let _ = stdout.flush();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if cancel {
            std::process::exit(1);
        }
    }
}

fn run_askpass() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([420.0, 170.0])
            .with_min_inner_size([420.0, 170.0]),
        ..Default::default()
    };
    eframe::run_native(
        "RiceShower authorization",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(AskpassApp {
                password: String::new(),
            }))
        }),
    )
}

fn main() -> eframe::Result<()> {
    if std::env::args().any(|arg| arg == "--askpass") {
        return run_askpass();
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 760.0])
            .with_min_inner_size([900.0, 620.0]),
        ..Default::default()
    };
    eframe::run_native(
        "RiceShower",
        options,
        Box::new(|cc| Ok(Box::new(RiceShowerApp::new(cc)))),
    )
}

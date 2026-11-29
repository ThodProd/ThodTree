#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod scan;
mod shell;
mod ui;
mod worker;

use eframe::egui::{self, Context, Key};
use scan::{Counts, Node};
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const MAX_SEARCH_ROWS: usize = 100_000;

// ───────────────────────── сообщения из фоновых потоков ─────────────────────────

enum Msg {
    Deleted {
        path: PathBuf,
        res: Result<(), String>,
    },
}

struct Scanning {
    job: worker::Job,
    target: PathBuf,
    is_root: bool,
}

struct PendingDelete {
    path: PathBuf,
    is_dir: bool,
    size: u64,
    files: u64,
    permanent: bool,
}

// ───────────────────────── плоская строка таблицы ─────────────────────────

struct Row {
    path: PathBuf,
    name: String,
    size: u64,
    files: u64,
    is_dir: bool,
    depth: usize,
    frac: f32, // доля от родителя
    open: bool,
    expandable: bool,
    hit: bool, // совпадение с поиском
}

enum Action {
    Toggle(PathBuf),
    Select(PathBuf),
    Delete(PathBuf, bool),
    OpenLoc(PathBuf),
    Open(PathBuf),
    Rescan(PathBuf),
    Copy(PathBuf),
}

// ───────────────────────── приложение ─────────────────────────

struct App {
    root: Option<Node>,
    root_path: PathBuf,
    path_input: String,
    expanded: HashSet<PathBuf>,
    rows: Vec<Row>,
    dirty: bool,
    selected: Option<PathBuf>,

    search: String,
    search_seen: String,
    search_changed: Instant,
    search_pending: bool,
    only_dirs: bool,
    focus_search: bool,

    scanning: Option<Scanning>,
    scan_secs: f32,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,

    pending_delete: Option<PendingDelete>,
    deleting: bool,
    status: String,
    registered: bool,
    drives: Vec<String>,
}

fn main() -> eframe::Result<()> {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let option = args.first().and_then(|arg| arg.to_str());
    let hook = match option {
        Some("--install") => Some(shell::set_enabled(true)),
        Some("--register-integrations") => Some(shell::configure()),
        Some("--uninstall") => Some(shell::cleanup()),
        Some("--scan-worker") => {
            match args.get(1) {
                Some(path) => complete_command(worker::run(
                    Path::new(path),
                    args.get(2).is_some_and(|arg| arg == "root"),
                )),
                None => std::process::exit(2),
            }
            return Ok(());
        }
        _ => None,
    };
    if let Some(result) = hook {
        complete_command(result);
        return Ok(());
    }
    let initial = args
        .get(usize::from(option == Some("--target")))
        .map(PathBuf::from);
    let icon = ico::IconDir::read(std::io::Cursor::new(include_bytes!(
        "../assets/thodtree.ico"
    )))
    .ok()
    .and_then(|dir| {
        dir.entries()
            .iter()
            .find(|entry| entry.width() == 64)?
            .decode()
            .ok()
    })
    .map(|image| egui::IconData {
        width: image.width(),
        height: image.height(),
        rgba: image.rgba_data().to_vec(),
    })
    .unwrap_or_default();

    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1100.0, 720.0])
            .with_min_inner_size([720.0, 560.0])
            .with_icon(icon)
            .with_title("ThodTree"),
        ..Default::default()
    };
    eframe::run_native(
        "ThodTree",
        opts,
        Box::new(move |cc| Ok(Box::new(App::new(cc, initial)))),
    )
}

fn complete_command(result: Result<(), impl std::fmt::Display>) {
    if let Err(error) = result {
        eprintln!("ThodTree: {error}");
        std::process::exit(1);
    }
}

#[cfg(windows)]
fn list_drives() -> Vec<String> {
    (b'A'..=b'Z')
        .map(|c| format!("{}:\\", c as char))
        .filter(|p| Path::new(p).exists())
        .collect()
}
#[cfg(not(windows))]
fn list_drives() -> Vec<String> {
    vec!["/".to_string()]
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, initial: Option<PathBuf>) -> Self {
        cc.egui_ctx
            .set_visuals_of(egui::Theme::Light, ui::visuals(false));
        cc.egui_ctx
            .set_visuals_of(egui::Theme::Dark, ui::visuals(true));
        if let Some(font) = std::env::var_os("WINDIR")
            .and_then(|dir| std::fs::read(PathBuf::from(dir).join("Fonts/segoeui.ttf")).ok())
        {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("Segoe UI".into(), egui::FontData::from_owned(font));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "Segoe UI".into());
            cc.egui_ctx.set_fonts(fonts);
        }
        let (tx, rx) = mpsc::channel();
        let mut app = App {
            root: None,
            root_path: PathBuf::new(),
            path_input: String::new(),
            expanded: HashSet::new(),
            rows: Vec::new(),
            dirty: false,
            selected: None,
            search: String::new(),
            search_seen: String::new(),
            search_changed: Instant::now(),
            search_pending: false,
            only_dirs: false,
            focus_search: false,
            scanning: None,
            scan_secs: 0.0,
            tx,
            rx,
            pending_delete: None,
            deleting: false,
            status: String::new(),
            registered: shell::is_registered(),
            drives: list_drives(),
        };
        if let Some(p) = initial {
            app.start_scan(p, true);
        }
        app
    }

    // ───── сканирование ─────

    fn busy(&self) -> bool {
        self.scanning.is_some() || self.deleting || self.pending_delete.is_some()
    }

    fn start_scan(&mut self, target: PathBuf, is_root: bool) {
        if self.busy() || target.as_os_str().is_empty() {
            return;
        }
        match worker::Job::start(&target, is_root) {
            Ok(job) => {
                self.scanning = Some(Scanning {
                    job,
                    target,
                    is_root,
                });
                self.status.clear();
            }
            Err(error) => self.status = format!("Ошибка запуска сканирования: {error}"),
        }
    }

    fn poll_scan(&mut self) {
        let Some(scan) = &mut self.scanning else {
            return;
        };
        let Some(result) = scan.job.poll() else {
            return;
        };
        let scan = self.scanning.take().expect("запущенное сканирование");
        let (node, Counts { skipped, .. }) = match result {
            Ok(result) => result,
            Err(error) => {
                self.status = format!("Ошибка сканирования: {error}");
                return;
            }
        };
        if scan.is_root {
            if self.root_path != scan.target {
                self.expanded.clear();
                self.selected = None;
            }
            self.path_input = scan.target.display().to_string();
            self.expanded.insert(scan.target.clone());
            self.root_path = scan.target;
            self.scan_secs = scan.job.progress().1.as_secs_f32();
            self.root = Some(node);
        } else if let Some(root) = &mut self.root {
            root.replace(&comps_of(&self.root_path, &scan.target), node);
        }
        if skipped > 0 {
            self.status = format!("Пропущено недоступных элементов: {}", fmt_num(skipped));
        }
        self.dirty = true;
    }

    fn run_delete(&mut self, pd: PendingDelete, ctx: &Context) {
        self.deleting = true;
        let root = self.root_path.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let res = shell::validate_deletion(&root, &pd.path, pd.is_dir)
                .map_err(|e| e.to_string())
                .and_then(|()| {
                    if pd.permanent {
                        if pd.is_dir {
                            std::fs::remove_dir_all(&pd.path)
                        } else {
                            std::fs::remove_file(&pd.path)
                        }
                        .map_err(|e| e.to_string())
                    } else {
                        trash::delete(&pd.path).map_err(|e| e.to_string())
                    }
                });
            let _ = tx.send(Msg::Deleted { path: pd.path, res });
            ctx.request_repaint();
        });
    }

    fn handle_msg(&mut self, m: Msg) {
        match m {
            Msg::Deleted { path, res } => {
                self.deleting = false;
                match res {
                    Ok(()) => {
                        let comps = comps_of(&self.root_path, &path);
                        let freed = self.root.as_mut().and_then(|r| r.remove(&comps));
                        if self
                            .selected
                            .as_ref()
                            .map_or(false, |s| s.starts_with(&path))
                        {
                            self.selected = None;
                        }
                        self.expanded.retain(|e| !e.starts_with(&path));
                        self.status = format!(
                            "Удалено: {}{}",
                            path.display(),
                            freed
                                .map(|f| format!(" · {}", fmt_size(f.0)))
                                .unwrap_or_default()
                        );
                        self.dirty = true;
                    }
                    Err(e) => self.status = format!("Ошибка удаления: {e}"),
                }
            }
        }
    }

    // ───── плоский список ─────

    fn rebuild(&mut self) {
        self.rows.clear();
        let Some(root) = &self.root else { return };
        let q = self.search.trim().to_lowercase();
        if q.is_empty() {
            flatten(
                root,
                self.root_path.clone(),
                0,
                root.size,
                &self.expanded,
                self.only_dirs,
                &mut self.rows,
            );
        } else {
            flatten_search(
                root,
                self.root_path.clone(),
                0,
                root.size,
                &q,
                self.only_dirs,
                &mut self.rows,
            );
        }
    }

    fn ask_delete(&mut self, path: PathBuf, permanent: bool) {
        if self.busy() || path == self.root_path {
            return;
        }
        if let Some(r) = self.rows.iter().find(|r| r.path == path) {
            self.pending_delete = Some(PendingDelete {
                path,
                is_dir: r.is_dir,
                size: r.size,
                files: r.files,
                permanent,
            });
        }
    }

    fn apply(&mut self, a: Action, ctx: &Context) {
        match a {
            Action::Toggle(p) => {
                if !self.expanded.remove(&p) {
                    self.expanded.insert(p.clone());
                }
                self.selected = Some(p);
                self.dirty = true;
            }
            Action::Select(p) => self.selected = Some(p),
            Action::Delete(p, permanent) => self.ask_delete(p, permanent),
            Action::OpenLoc(p) => shell::open_location(&p),
            Action::Open(p) => shell::open_item(&p),
            Action::Rescan(p) => {
                let is_root = p == self.root_path;
                self.start_scan(p, is_root);
            }
            Action::Copy(p) => ctx.copy_text(p.display().to_string()),
        }
    }

    fn handle_keys(&mut self, ctx: &Context) {
        if self.pending_delete.is_some() {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::F5)) && self.root.is_some() {
            let p = self.root_path.clone();
            self.start_scan(p, true);
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::F)) {
            self.focus_search = true;
        }
        if !ctx.wants_keyboard_input() && ctx.input(|i| i.key_pressed(Key::Delete)) {
            let shift = ctx.input(|i| i.modifiers.shift);
            if let Some(sel) = self.selected.clone() {
                self.ask_delete(sel, shift);
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.poll_scan();
        while let Ok(m) = self.rx.try_recv() {
            self.handle_msg(m);
        }

        // перетаскивание папки в окно
        let dropped = ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone()));
        if let Some(p) = dropped.filter(|_| !self.busy()) {
            let dir = if p.is_dir() {
                p
            } else {
                p.parent().map(|x| x.to_path_buf()).unwrap_or(p)
            };
            self.path_input = dir.display().to_string();
            self.start_scan(dir, true);
        }

        self.handle_keys(ctx);

        // поиск с небольшой задержкой, чтобы не пересчитывать на каждую букву
        if self.search != self.search_seen {
            self.search_seen = self.search.clone();
            self.search_changed = Instant::now();
            self.search_pending = true;
        }
        if self.search_pending {
            if self.search_changed.elapsed() >= Duration::from_millis(180) {
                self.search_pending = false;
                self.dirty = true;
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
        if self.scanning.is_some() {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
        if self.dirty {
            self.rebuild();
            self.dirty = false;
        }

        self.top_panel(ctx);
        self.bottom_panel(ctx);
        self.central(ctx);
        self.delete_dialog(ctx);
    }
}

// ───────────────────────── построение списка ─────────────────────────

fn ratio(a: u64, b: u64) -> f32 {
    if b == 0 {
        0.0
    } else {
        (a as f64 / b as f64) as f32
    }
}

fn flatten(
    n: &Node,
    path: PathBuf,
    depth: usize,
    parent: u64,
    exp: &HashSet<PathBuf>,
    only_dirs: bool,
    out: &mut Vec<Row>,
) {
    let open = n.is_dir && exp.contains(&path);
    out.push(Row {
        path: path.clone(),
        name: n.name.to_string_lossy().into_owned(),
        size: n.size,
        files: n.files,
        is_dir: n.is_dir,
        depth,
        frac: ratio(n.size, parent),
        open,
        expandable: n.is_dir && n.children.iter().any(|c| !only_dirs || c.is_dir),
        hit: false,
    });
    if open {
        for c in &n.children {
            if only_dirs && !c.is_dir {
                continue;
            }
            flatten(
                c,
                path.join(&c.name),
                depth + 1,
                n.size,
                exp,
                only_dirs,
                out,
            );
        }
    }
}

fn flatten_search(
    n: &Node,
    path: PathBuf,
    depth: usize,
    parent: u64,
    q: &str,
    only_dirs: bool,
    out: &mut Vec<Row>,
) -> bool {
    let idx = out.len();
    let name = n.name.to_string_lossy();
    let hit = depth > 0 && contains_ci(&name, q);
    out.push(Row {
        path: path.clone(),
        name: name.into_owned(),
        size: n.size,
        files: n.files,
        is_dir: n.is_dir,
        depth,
        frac: ratio(n.size, parent),
        open: false,
        expandable: false,
        hit,
    });
    let mut any = false;
    if n.is_dir {
        for c in &n.children {
            if only_dirs && !c.is_dir {
                continue;
            }
            if out.len() > MAX_SEARCH_ROWS {
                break;
            }
            if flatten_search(c, path.join(&c.name), depth + 1, n.size, q, only_dirs, out) {
                any = true;
            }
        }
    }
    if hit || any {
        out[idx].open = any;
        out[idx].expandable = any;
        true
    } else {
        out.truncate(idx);
        false
    }
}

fn contains_ci(hay: &str, needle_lower: &str) -> bool {
    if hay.is_ascii() && needle_lower.is_ascii() {
        let (h, n) = (hay.as_bytes(), needle_lower.as_bytes());
        n.len() <= h.len() && h.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n))
    } else {
        hay.to_lowercase().contains(needle_lower)
    }
}

fn comps_of(root: &Path, p: &Path) -> Vec<OsString> {
    p.strip_prefix(root)
        .map(|r| {
            r.components()
                .map(|c| c.as_os_str().to_os_string())
                .collect()
        })
        .unwrap_or_default()
}

// ───────────────────────── рисование и форматирование ─────────────────────────

fn fmt_size(b: u64) -> String {
    const U: [&str; 5] = ["Б", "КБ", "МБ", "ГБ", "ТБ"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < 4 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} Б")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

fn fmt_num(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{202F}');
        }
        out.push(ch);
    }
    out
}

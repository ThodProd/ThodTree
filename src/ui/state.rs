use super::{fmt_num, sorting::Sort, Action, App, Msg, Row, Scanning, PATH_EDIT, SEARCH_EDIT};
use crate::{
    scan::{Counts, Node},
    settings, shell, worker,
};
use eframe::egui::{self, Context, Key};
use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

const MAX_SEARCH_ROWS: usize = 100_000;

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
    pub(crate) fn new(cc: &eframe::CreationContext<'_>, initial: Option<PathBuf>) -> Self {
        let (preferences, status) = match settings::Preferences::load() {
            Ok(preferences) => (preferences, String::new()),
            Err(error) => (
                settings::Preferences::default(),
                format!("Ошибка чтения настроек: {error}"),
            ),
        };
        super::theme::configure(&cc.egui_ctx, preferences.theme);
        let (tx, rx) = mpsc::channel();
        let mut app = App {
            root: None,
            root_path: PathBuf::new(),
            path_input: String::new(),
            expanded: HashSet::new(),
            rows: Vec::new(),
            dirty: false,
            selection: Default::default(),
            sort: Sort::default(),
            documents: Default::default(),
            search: String::new(),
            search_seen: String::new(),
            search_changed: Instant::now(),
            search_pending: false,
            preferences,
            settings_open: false,
            focus_search: false,
            scanning: None,
            scan_secs: 0.0,
            tx,
            rx,
            pending_delete: None,
            deleting: false,
            status,
            registered: shell::is_registered(),
            drives: list_drives(),
        };
        if let Some(p) = initial {
            app.start_scan(p, true);
        }
        app
    }

    // ───── сканирование ─────

    pub(super) fn start_scan(&mut self, target: PathBuf, is_root: bool) {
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
                self.selection = Default::default();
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

    fn handle_msg(&mut self, message: Msg) {
        let Msg::Deleted(report) = message;
        self.deleting = false;
        for path in &report.removed {
            let components = comps_of(&self.root_path, path);
            if let Some(root) = &mut self.root {
                root.remove(&components);
            }
        }
        let removed: HashSet<_> = report.removed.iter().map(PathBuf::as_path).collect();
        self.expanded
            .retain(|path| !path.ancestors().any(|parent| removed.contains(parent)));
        self.dirty |= !removed.is_empty();
        self.status = if let Some(error) = report.first_error {
            format!(
                "Ошибка удаления · удалено {} · не удалось удалить {} · {error}",
                fmt_num(removed.len()),
                fmt_num(report.failed)
            )
        } else {
            format!("Удалено элементов {}", fmt_num(removed.len()))
        };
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
                self.preferences.only_dirs,
                self.sort,
                &mut self.rows,
            );
        } else {
            flatten_search(
                root,
                self.root_path.clone(),
                0,
                root.size,
                &q,
                self.preferences.only_dirs,
                self.sort,
                &mut self.rows,
            );
        }
        self.selection.keep_visible(&self.rows);
    }

    pub(super) fn apply(&mut self, a: Action, ctx: &Context) {
        match a {
            Action::Toggle(p) => {
                if !self.expanded.remove(&p) {
                    self.expanded.insert(p.clone());
                }
                self.dirty = true;
            }
            Action::Select(index, modifiers) => self.selection.click(&self.rows, index, modifiers),
            Action::Delete(path) => {
                if !self.selection.contains(&path) {
                    if let Some(index) = self.rows.iter().position(|row| row.path == path) {
                        self.selection
                            .click(&self.rows, index, egui::Modifiers::NONE);
                    }
                }
                self.ask_delete(false);
            }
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
        if self.settings_open {
            if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                self.settings_open = false;
            }
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::F5)) && self.root.is_some() {
            let p = self.root_path.clone();
            self.start_scan(p, true);
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::F)) {
            self.focus_search = true;
        }
        let editing = ctx.memory(|memory| {
            memory.focused().is_some_and(|id| {
                id == egui::Id::new(PATH_EDIT) || id == egui::Id::new(SEARCH_EDIT)
            })
        });
        if !editing && ctx.input(|i| i.key_pressed(Key::Delete)) {
            self.ask_delete(ctx.input(|i| i.modifiers.shift));
        }
    }
}

impl App {
    pub(super) fn update_state(&mut self, ctx: &Context) {
        if self.deleting && ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        self.poll_scan();
        while let Ok(m) = self.rx.try_recv() {
            self.handle_msg(m);
        }

        // перетаскивание папки в окно
        let dropped = ctx.input(|i| i.raw.dropped_files.iter().find_map(|f| f.path.clone()));
        if let Some(p) = dropped.filter(|_| !self.busy() && !self.settings_open) {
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
    sort: Sort,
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
        for c in sort.children(n) {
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
                sort,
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
    sort: Sort,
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
        for c in sort.children(n) {
            if only_dirs && !c.is_dir {
                continue;
            }
            if out.len() > MAX_SEARCH_ROWS {
                break;
            }
            if flatten_search(
                c,
                path.join(&c.name),
                depth + 1,
                n.size,
                q,
                only_dirs,
                sort,
                out,
            ) {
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

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// Узел дерева (файл или папка). Дети отсортированы по размеру (убывание).
#[derive(Serialize, Deserialize)]
pub struct Node {
    pub name: OsString,
    pub size: u64,
    pub files: u64,
    pub is_dir: bool,
    pub children: Vec<Node>,
}

#[derive(Default)]
pub struct Progress {
    files: AtomicU64,
    dirs: AtomicU64,
    bytes: AtomicU64,
    skipped: AtomicU64,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Counts {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub skipped: u64,
}

impl Progress {
    pub fn counts(&self) -> Counts {
        Counts {
            files: self.files.load(Ordering::Relaxed),
            dirs: self.dirs.load(Ordering::Relaxed),
            bytes: self.bytes.load(Ordering::Relaxed),
            skipped: self.skipped.load(Ordering::Relaxed),
        }
    }
}

fn sort_children(v: &mut [Node]) {
    v.sort_unstable_by(|a, b| b.size.cmp(&a.size));
}

impl Node {
    /// Удаляет узел по относительному пути, возвращает (размер, файлов).
    pub fn remove(&mut self, comps: &[OsString]) -> Option<(u64, u64)> {
        let (first, rest) = comps.split_first()?;
        let idx = self.children.iter().position(|c| c.name == *first)?;
        let res = if rest.is_empty() {
            let c = self.children.remove(idx);
            (c.size, c.files)
        } else {
            self.children[idx].remove(rest)?
        };
        self.size = self.size.saturating_sub(res.0);
        self.files = self.files.saturating_sub(res.1);
        sort_children(&mut self.children);
        Some(res)
    }

    /// Заменяет поддерево (после пересканирования папки), пересчитывает предков.
    pub fn replace(&mut self, comps: &[OsString], new: Node) -> Option<()> {
        let (first, rest) = comps.split_first()?;
        let idx = self.children.iter().position(|c| c.name == *first)?;
        let old = (self.children[idx].size, self.children[idx].files);
        if rest.is_empty() {
            self.children[idx] = new;
        } else {
            self.children[idx].replace(rest, new)?;
        }
        self.size = self.size - old.0 + self.children[idx].size;
        self.files = self.files - old.1 + self.children[idx].files;
        sort_children(&mut self.children);
        Some(())
    }
}

#[cfg(windows)]
fn is_reparse_dir(metadata: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    // FILE_ATTRIBUTE_REPARSE_POINT: junction / mount point — пропускаем, чтобы не уйти в циклы
    metadata.file_attributes() & 0x400 != 0
}
#[cfg(not(windows))]
fn is_reparse_dir(_: &fs::Metadata) -> bool {
    false
}

fn scan_dir(entries: fs::ReadDir, name: OsString, prog: &Progress) -> Node {
    let mut node = Node {
        name,
        size: 0,
        files: 0,
        is_dir: true,
        children: Vec::new(),
    };
    let mut subdirs = Vec::new();
    prog.dirs.fetch_add(1, Ordering::Relaxed);
    for entry in entries {
        let Ok((entry, meta)) = entry.and_then(|entry| Ok((entry.path(), entry.metadata()?)))
        else {
            prog.skipped.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        if meta.is_symlink() || (meta.is_dir() && is_reparse_dir(&meta)) {
            continue;
        }
        let Some(name) = entry.file_name().map(|name| name.to_os_string()) else {
            continue;
        };
        if meta.is_dir() {
            subdirs.push((entry, name));
        } else {
            let size = meta.len();
            prog.files.fetch_add(1, Ordering::Relaxed);
            prog.bytes.fetch_add(size, Ordering::Relaxed);
            node.size += size;
            node.files += 1;
            node.children.push(Node {
                name,
                size,
                files: 1,
                is_dir: false,
                children: Vec::new(),
            });
        }
    }

    let subs: Vec<Node> = subdirs
        .into_par_iter()
        .map(|(path, name)| match fs::read_dir(path) {
            Ok(entries) => scan_dir(entries, name, prog),
            Err(_) => {
                prog.skipped.fetch_add(1, Ordering::Relaxed);
                Node {
                    name,
                    size: 0,
                    files: 0,
                    is_dir: true,
                    children: Vec::new(),
                }
            }
        })
        .collect();
    for s in subs {
        node.size += s.size;
        node.files += s.files;
        node.children.push(s);
    }
    sort_children(&mut node.children);
    node.children.shrink_to_fit();
    node
}

/// Параллельный скан (work-stealing по папкам).
pub fn scan(root: &Path, name: OsString, prog: &Progress) -> io::Result<Node> {
    let entries = fs::read_dir(root)?;
    let n = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let threads = (n * 2).clamp(4, 32); // I/O-bound: потоков больше, чем ядер
    Ok(
        match rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .stack_size(16 << 20)
            .build()
        {
            Ok(pool) => pool.install(|| scan_dir(entries, name, prog)),
            Err(_) => scan_dir(entries, name, prog),
        },
    )
}

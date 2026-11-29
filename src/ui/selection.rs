use super::Row;
use eframe::egui::Modifiers;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(super) struct Selection {
    paths: HashSet<PathBuf>,
    anchor: Option<PathBuf>,
}

impl Selection {
    pub fn contains(&self, path: &Path) -> bool {
        self.paths.contains(path)
    }

    pub fn len(&self) -> usize {
        self.paths.len()
    }

    pub fn single(&self) -> Option<&Path> {
        (self.paths.len() == 1)
            .then(|| self.paths.iter().next())
            .flatten()
            .map(PathBuf::as_path)
    }

    pub fn click(&mut self, rows: &[Row], index: usize, modifiers: Modifiers) {
        let path = &rows[index].path;
        if modifiers.shift {
            let anchor = self
                .anchor
                .as_ref()
                .and_then(|anchor| rows.iter().position(|row| &row.path == anchor));
            let anchor = anchor.unwrap_or(index);
            self.anchor = Some(rows[anchor].path.clone());
            if !modifiers.ctrl {
                self.paths.clear();
            }
            let range = anchor.min(index)..=anchor.max(index);
            self.paths
                .extend(rows[range].iter().map(|row| row.path.clone()));
        } else {
            self.anchor = Some(path.clone());
            if modifiers.ctrl {
                if !self.paths.remove(path) {
                    self.paths.insert(path.clone());
                }
            } else {
                self.paths.clear();
                self.paths.insert(path.clone());
            }
        }
    }

    pub fn keep_visible(&mut self, rows: &[Row]) {
        if !self.paths.is_empty() {
            self.paths = rows
                .iter()
                .filter(|row| self.contains(&row.path))
                .map(|row| row.path.clone())
                .collect();
        }
        if self
            .anchor
            .as_ref()
            .is_some_and(|anchor| !rows.iter().any(|row| &row.path == anchor))
        {
            self.anchor = None;
        }
    }
}

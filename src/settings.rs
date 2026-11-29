use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::PathBuf;

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

impl From<Theme> for eframe::egui::ThemePreference {
    fn from(theme: Theme) -> Self {
        match theme {
            Theme::System => Self::System,
            Theme::Light => Self::Light,
            Theme::Dark => Self::Dark,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: Theme,
    pub only_dirs: bool,
}

impl Preferences {
    pub fn load() -> io::Result<Self> {
        match std::fs::read(data_dir()?.join("appearance.json")) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(self) -> io::Result<()> {
        let dir = data_dir()?;
        std::fs::create_dir_all(&dir)?;
        let mut file = tempfile::NamedTempFile::new_in(&dir)?;
        serde_json::to_writer(file.as_file_mut(), &self)?;
        file.flush()?;
        file.persist(dir.join("appearance.json"))?;
        Ok(())
    }
}

pub fn data_dir() -> io::Result<PathBuf> {
    std::env::var_os("THODHUB_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("ThodHUB/Data/thodtree"))
        })
        .ok_or_else(|| io::Error::other("каталог данных ThodTree недоступен"))
}

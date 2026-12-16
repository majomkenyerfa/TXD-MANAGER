use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Session {
    pub folder: PathBuf,
    pub file: Option<PathBuf>,
    pub selected: Option<String>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            folder: default_folder(),
            file: None,
            selected: None,
        }
    }
}

impl Session {
    pub fn load() -> Self {
        let path = store_path();
        let Ok(bytes) = std::fs::read(&path) else {
            return Self::default();
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = store_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| format!("Could not create {}: {err}", parent.display()))?;
        }
        let bytes = serde_json::to_vec_pretty(self).map_err(|err| err.to_string())?;
        std::fs::write(&path, bytes).map_err(|err| format!("Could not write {}: {err}", path.display()))
    }

    pub fn remember_file(&mut self, path: &Path, selected: Option<String>) {
        if let Some(parent) = path.parent().filter(|parent| parent.is_dir()) {
            self.folder = parent.to_path_buf();
        }
        self.file = Some(path.to_path_buf());
        self.selected = selected;
    }

    pub fn touch_selection(&mut self, selected: Option<String>) {
        self.selected = selected;
    }
}

pub fn store_path() -> PathBuf {
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("txd-manager/session.json");
        }
    }
    default_folder().join(".local/share/txd-manager/session.json")
}

fn default_folder() -> PathBuf {
    std::env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_remembers_the_last_file() {
        let root = std::env::temp_dir().join(format!("txd-manager-session-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut session = Session::default();
        let path = root.join("infernus.txd");
        session.remember_file(&path, Some("vehicle".into()));
        assert_eq!(session.folder, root);
        assert_eq!(session.file.as_deref(), Some(path.as_path()));
        assert_eq!(session.selected.as_deref(), Some("vehicle"));
        let decoded: Session = serde_json::from_slice(&serde_json::to_vec(&session).unwrap()).unwrap();
        assert_eq!(decoded, session);
        let _ = std::fs::remove_dir_all(&root);
    }
}

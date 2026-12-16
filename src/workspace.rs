use std::ffi::OsStr;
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

/// Path passed by the file manager or a shell, if the launch should open that file
/// instead of the last session.
pub fn launch_file<I, S>(args: I) -> Option<PathBuf>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    args.into_iter().find_map(|arg| file_arg(arg.as_ref()))
}

fn file_arg(arg: &OsStr) -> Option<PathBuf> {
    let text = arg.to_str()?;
    if text.is_empty() || text.starts_with('-') {
        return None;
    }
    if text.starts_with("file:") {
        return file_uri(text);
    }
    Some(PathBuf::from(arg))
}

fn file_uri(text: &str) -> Option<PathBuf> {
    let rest = text.strip_prefix("file:")?;
    let rest = rest.trim_start_matches("//localhost").trim_start_matches("//");
    let decoded = percent_decode(rest);
    if decoded.is_empty() {
        None
    } else {
        Some(PathBuf::from(decoded))
    }
}

fn percent_decode(input: &str) -> std::ffi::OsString {
    use std::os::unix::ffi::OsStringExt;

    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let (Some(high), Some(low)) = (from_hex(bytes[index + 1]), from_hex(bytes[index + 2])) {
                out.push((high << 4) | low);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    std::ffi::OsString::from_vec(out)
}

fn from_hex(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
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

    #[test]
    fn launch_file_uses_the_path_the_file_manager_passed() {
        let path = launch_file(["/games/infernus.txd"]).unwrap();
        assert_eq!(path, PathBuf::from("/games/infernus.txd"));
    }

    #[test]
    fn launch_file_decodes_a_file_uri() {
        let path = launch_file(["file:///games/vice%20city/infernus.txd"]).unwrap();
        assert_eq!(path, PathBuf::from("/games/vice city/infernus.txd"));
        let local = launch_file(["file://localhost/games/infernus.txd"]).unwrap();
        assert_eq!(local, PathBuf::from("/games/infernus.txd"));
    }

    #[test]
    fn launch_file_skips_flags_and_keeps_the_first_path() {
        assert!(launch_file(["--help", "-v"]).is_none());
        let path = launch_file(["--ignored", "/games/a.txd", "/games/b.txd"]).unwrap();
        assert_eq!(path, PathBuf::from("/games/a.txd"));
    }
}

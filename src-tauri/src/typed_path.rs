use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};

use crate::error::IpcError;

/// Understands `~`, and puts bare file names in Downloads because an app launched from Finder
/// runs in `/`, where nothing can be saved.
pub fn resolve_typed_path(app: &AppHandle, typed_path: &str) -> Result<PathBuf, IpcError> {
    let home_dir = app.path().home_dir().map_err(unknown_folder)?;
    let downloads_dir = app.path().download_dir().map_err(unknown_folder)?;
    Ok(resolve_against(typed_path, &home_dir, &downloads_dir))
}

fn unknown_folder(error: tauri::Error) -> IpcError {
    IpcError::new("io_error", error.to_string(), None)
}

fn resolve_against(typed_path: &str, home_dir: &Path, downloads_dir: &Path) -> PathBuf {
    let typed_path = Path::new(typed_path.trim());
    match typed_path.strip_prefix("~") {
        Ok(path_in_home) => home_dir.join(path_in_home),
        Err(_) => downloads_dir.join(typed_path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_paths_resolve_like_people_expect() {
        let home_dir = Path::new("/Users/someone");
        let downloads_dir = Path::new("/Users/someone/Downloads");
        for (typed_path, expected_path) in [
            ("/tmp/a.mandar", "/tmp/a.mandar"),
            ("~/Desktop/a.mandar", "/Users/someone/Desktop/a.mandar"),
            (" a.mandar ", "/Users/someone/Downloads/a.mandar"),
        ] {
            assert_eq!(
                resolve_against(typed_path, home_dir, downloads_dir),
                Path::new(expected_path)
            );
        }
    }
}

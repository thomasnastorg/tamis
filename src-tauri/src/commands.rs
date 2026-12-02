//! Commandes appelées par l'interface.

use crate::{AppState, db, scan};
use std::path::{Path, PathBuf};
use tauri::{AppHandle, State};

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderInfo {
    #[serde(flatten)]
    folder: db::Folder,
    scanning: bool,
}

#[tauri::command]
pub async fn list_folders(state: State<'_, AppState>) -> CmdResult<Vec<FolderInfo>> {
    let folders = db::list_folders(&state.db.lock().unwrap()).map_err(err)?;
    let scans = state.scans.lock().unwrap();
    Ok(folders
        .into_iter()
        .map(|f| FolderInfo { scanning: scans.contains_key(&f.id), folder: f })
        .collect())
}

#[tauri::command]
pub async fn add_folder(app: AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<i64> {
    let path = Path::new(&path).canonicalize().map_err(|_| "Ce dossier est introuvable.".to_string())?;
    if !path.is_dir() {
        return Err("Ce chemin n'est pas un dossier.".into());
    }
    let path_str = path.to_str().ok_or("Le nom de ce dossier contient des caractères non pris en charge.")?.to_string();

    let id = {
        let conn = state.db.lock().unwrap();
        for f in db::list_folders(&conn).map_err(err)? {
            let existing = Path::new(&f.path);
            if path.starts_with(existing) {
                return Err(format!("Ce dossier est déjà inclus dans « {} ».", f.path));
            }
            if existing.starts_with(&path) {
                return Err(format!("Ce dossier contient « {} », déjà suivi. Retire-le d'abord.", f.path));
            }
        }
        db::insert_folder(&conn, &path_str).map_err(err)?
    };
    scan::spawn_scan(app, id, path, false);
    Ok(id)
}

#[tauri::command]
pub async fn rescan_folder(app: AppHandle, state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    let path = db::folder_path(&state.db.lock().unwrap(), id).map_err(err)?.ok_or("Dossier inconnu.")?;
    scan::spawn_scan(app.clone(), id, PathBuf::from(path), true);
    Ok(())
}

/// Retire un dossier de la bibliothèque. Les photos sur disque ne sont jamais touchées.
#[tauri::command]
pub async fn remove_folder(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    if let Some(flag) = state.scans.lock().unwrap().get(&id) {
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    let keys = db::delete_folder(&state.db.lock().unwrap(), id).map_err(err)?;
    for key in keys {
        let _ = std::fs::remove_file(state.thumb_path(&key));
    }
    Ok(())
}

#[tauri::command]
pub async fn count_photos(state: State<'_, AppState>, folder_id: Option<i64>) -> CmdResult<i64> {
    db::count_photos(&state.db.lock().unwrap(), folder_id).map_err(err)
}

#[tauri::command]
pub async fn list_photos(
    state: State<'_, AppState>,
    folder_id: Option<i64>,
    offset: i64,
    limit: i64,
) -> CmdResult<Vec<db::PhotoSummary>> {
    db::list_photos(&state.db.lock().unwrap(), folder_id, offset, limit.clamp(1, 1000)).map_err(err)
}

#[tauri::command]
pub async fn get_photo(state: State<'_, AppState>, id: i64) -> CmdResult<Option<db::PhotoDetail>> {
    db::get_photo(&state.db.lock().unwrap(), id).map_err(err)
}

//! Scan incrémental d'un dossier : découverte des fichiers, analyse en parallèle, écriture par lots.

use crate::{AppState, db, media};
use anyhow::{Result, bail};
use rayon::prelude::*;
use serde::Serialize;
use std::{
    collections::HashSet,
    panic::AssertUnwindSafe,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::UNIX_EPOCH,
};
use tauri::{AppHandle, Emitter, Manager};
use walkdir::{DirEntry, WalkDir};

/// Nombre de fichiers traités entre deux écritures en base (et deux événements de progression).
const BATCH: usize = 48;

#[derive(Debug, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub folder_id: i64,
    /// `discovering` | `indexing` | `done` | `cancelled` | `error`
    pub phase: &'static str,
    pub processed: usize,
    pub total: usize,
    pub errors: usize,
    pub removed: usize,
    pub message: Option<String>,
}

fn emit(app: &AppHandle, p: &ScanProgress) {
    let _ = app.emit("scan-progress", p);
}

/// Lance un scan en arrière-plan. Ne fait rien si ce dossier est déjà en cours de scan.
/// `retry_errors` : réessaie aussi les fichiers qui avaient échoué au scan précédent.
pub fn spawn_scan(app: AppHandle, folder_id: i64, root: PathBuf, retry_errors: bool) {
    let cancel = {
        let state = app.state::<AppState>();
        let mut scans = state.scans.lock().unwrap();
        if scans.contains_key(&folder_id) {
            return;
        }
        let flag = Arc::new(AtomicBool::new(false));
        scans.insert(folder_id, flag.clone());
        flag
    };
    std::thread::spawn(move || {
        let result = run_scan(&app, folder_id, &root, retry_errors, &cancel);
        app.state::<AppState>().scans.lock().unwrap().remove(&folder_id);
        let p = result.unwrap_or_else(|e| ScanProgress {
            folder_id,
            phase: "error",
            message: Some(e.to_string()),
            ..Default::default()
        });
        emit(&app, &p);
    });
}

struct FoundFile {
    path: PathBuf,
    path_str: String,
    kind: media::Kind,
    size: i64,
    mtime: i64,
}

fn run_scan(
    app: &AppHandle,
    folder_id: i64,
    root: &Path,
    retry_errors: bool,
    cancel: &AtomicBool,
) -> Result<ScanProgress> {
    let state = app.state::<AppState>();
    let mut p = ScanProgress { folder_id, phase: "discovering", ..Default::default() };
    emit(app, &p);

    // Disque débranché ou dossier renommé : on garde l'index intact plutôt que de tout effacer.
    if !root.is_dir() {
        bail!("Dossier introuvable : {}", root.display());
    }

    let files = discover(root, cancel);
    if cancel.load(Ordering::Relaxed) {
        p.phase = "cancelled";
        return Ok(p);
    }

    let mut conn = db::open(&state.db_path)?;
    let existing = db::folder_entries(&conn, folder_id)?;

    let mut seen = HashSet::with_capacity(files.len());
    let mut to_process = Vec::new();
    for f in files {
        seen.insert(f.path_str.clone());
        let unchanged = existing
            .get(&f.path_str)
            .is_some_and(|e| e.size == f.size && e.mtime == f.mtime && !(retry_errors && e.has_error));
        if !unchanged {
            to_process.push(f);
        }
    }

    // Fichiers disparus du disque : on les retire de l'index avec leur miniature.
    let removed: Vec<(&str, &str)> = existing
        .iter()
        .filter(|(path, _)| !seen.contains(*path))
        .map(|(path, e)| (path.as_str(), e.thumb_key.as_str()))
        .collect();
    if !removed.is_empty() {
        db::delete_paths(&mut conn, &removed.iter().map(|(p, _)| *p).collect::<Vec<_>>())?;
        for (_, key) in &removed {
            let _ = std::fs::remove_file(state.thumb_path(key));
        }
    }

    p.phase = "indexing";
    p.total = to_process.len();
    p.removed = removed.len();
    emit(app, &p);

    for chunk in to_process.chunks(BATCH) {
        if cancel.load(Ordering::Relaxed) {
            p.phase = "cancelled";
            return Ok(p);
        }
        let records: Vec<db::PhotoRecord> = chunk.par_iter().map(|f| process_file(&state, f)).collect();

        // Fichier modifié : sa miniature a changé de clé, on supprime l'ancienne.
        for r in &records {
            if let Some(old) = existing.get(&r.path).filter(|e| e.thumb_key != r.thumb_key) {
                let _ = std::fs::remove_file(state.thumb_path(&old.thumb_key));
            }
        }

        db::upsert_photos(&mut conn, folder_id, &records)?;
        p.processed += records.len();
        p.errors += records.iter().filter(|r| r.error.is_some()).count();
        emit(app, &p);
    }

    db::touch_folder_scan(&conn, folder_id)?;
    p.phase = "done";
    Ok(p)
}

fn is_skipped(entry: &DirEntry) -> bool {
    if entry.depth() == 0 {
        return false;
    }
    let name = entry.file_name().to_string_lossy();
    // Fichiers cachés (dont les « ._xxx » de macOS), bibliothèque Apple Photos et dossier de travail de Tamis.
    name.starts_with('.')
        || (entry.file_type().is_dir() && (name.ends_with(".photoslibrary") || name == "_Tamis"))
}

fn discover(root: &Path, cancel: &AtomicBool) -> Vec<FoundFile> {
    WalkDir::new(root)
        .follow_links(false)
        .into_iter()
        .filter_entry(|e| !is_skipped(e))
        .take_while(|_| !cancel.load(Ordering::Relaxed))
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_file())
        .filter_map(|e| {
            let kind = media::Kind::from_path(e.path())?;
            let path_str = e.path().to_str()?.to_string();
            let md = e.metadata().ok()?;
            let mtime = md.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
            Some(FoundFile { path: e.into_path(), path_str, kind, size: md.len() as i64, mtime })
        })
        .collect()
}

/// Clé de miniature stable : FNV-1a 64 bits du chemin, de la taille et de la date de modification.
/// Un fichier modifié obtient donc une nouvelle clé (et le cache du navigateur reste valide).
fn thumb_key(f: &FoundFile) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let input = format!("{}\0{}\0{}", f.path_str, f.size, f.mtime);
    for b in input.bytes() {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn process_file(state: &AppState, f: &FoundFile) -> db::PhotoRecord {
    let mut meta = media::read_metadata(&f.path);
    let key = thumb_key(f);
    let out = state.thumb_path(&key);

    let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        media::make_thumbnail(&f.path, f.kind, meta.orientation, &out)
    }));
    let (thumb_ok, error) = match result {
        Ok(Ok(dims)) => {
            if let Some((w, h)) = dims {
                meta.width = Some(w);
                meta.height = Some(h);
            }
            (true, None)
        }
        Ok(Err(e)) => (false, Some(format!("{e:#}"))),
        Err(_) => (false, Some("erreur inattendue pendant le décodage".to_string())),
    };

    // Dimensions telles qu'affichées (orientations 5 à 8 = rotation de 90°).
    if matches!(meta.orientation, Some(5..=8)) {
        std::mem::swap(&mut meta.width, &mut meta.height);
    }

    db::PhotoRecord {
        file_name: f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        path: f.path_str.clone(),
        kind: f.kind.as_str(),
        size: f.size,
        mtime: f.mtime,
        sort_ts: meta.taken_ts.unwrap_or(f.mtime),
        meta,
        thumb_key: key,
        thumb_ok,
        error,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::HashMap, sync::Mutex};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tamis-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn discover_and_process_files() {
        let root = temp_dir("scan");
        let photos = root.join("photos");
        std::fs::create_dir_all(photos.join("sous-dossier")).unwrap();
        std::fs::create_dir_all(photos.join(".cache")).unwrap();

        let img = image::RgbImage::from_fn(1200, 800, |x, y| image::Rgb([(x % 255) as u8, (y % 255) as u8, 90]));
        img.save(photos.join("a.jpg")).unwrap();
        img.save(photos.join("sous-dossier/b.png")).unwrap();
        img.save(photos.join(".cache/cachee.jpg")).unwrap();
        img.save(photos.join("._a.jpg")).unwrap();
        std::fs::write(photos.join("casse.jpg"), b"pas une image").unwrap();
        std::fs::write(photos.join("notes.txt"), b"ignore").unwrap();
        #[cfg(target_os = "macos")]
        {
            let ok = std::process::Command::new("/usr/bin/sips")
                .args(["-s", "format", "heic"])
                .arg(photos.join("a.jpg"))
                .arg("--out")
                .arg(photos.join("c.heic"))
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            assert!(ok, "sips doit pouvoir créer un HEIC de test");
        }

        let cancel = AtomicBool::new(false);
        let mut found = discover(&photos, &cancel);
        found.sort_by(|a, b| a.path.cmp(&b.path));
        let names: Vec<_> = found.iter().map(|f| f.path.file_name().unwrap().to_str().unwrap()).collect();
        #[cfg(target_os = "macos")]
        assert_eq!(names, ["a.jpg", "c.heic", "casse.jpg", "b.png"]);

        let db_path = root.join("t.sqlite");
        let state = AppState {
            db: Mutex::new(db::open(&db_path).unwrap()),
            db_path: db_path.clone(),
            thumbs_dir: root.join("thumbs"),
            scans: Mutex::new(HashMap::new()),
        };
        let records: Vec<_> = found.par_iter().map(|f| process_file(&state, f)).collect();
        for r in &records {
            let ok = !r.file_name.starts_with("casse");
            assert_eq!(r.thumb_ok, ok, "{} : {:?}", r.file_name, r.error);
            if ok {
                let thumb = image::open(state.thumb_path(&r.thumb_key)).unwrap();
                assert_eq!((thumb.width(), thumb.height()), (media::THUMB_SIZE, 320), "{}", r.file_name);
            }
        }
        let jpeg = records.iter().find(|r| r.file_name == "a.jpg").unwrap();
        assert_eq!((jpeg.meta.width, jpeg.meta.height), (Some(1200), Some(800)));

        let mut conn = db::open(&db_path).unwrap();
        let folder = db::insert_folder(&conn, photos.to_str().unwrap()).unwrap();
        db::upsert_photos(&mut conn, folder, &records).unwrap();
        db::upsert_photos(&mut conn, folder, &records).unwrap(); // idempotent
        assert_eq!(db::count_photos(&conn, Some(folder)).unwrap(), records.len() as i64);
        let page = db::list_photos(&conn, None, 0, 2).unwrap();
        assert_eq!(page.len(), 2);
        let keys = db::delete_folder(&conn, folder).unwrap();
        assert_eq!(keys.len(), records.len());
        assert_eq!(db::count_photos(&conn, None).unwrap(), 0);

        let _ = std::fs::remove_dir_all(&root);
    }
}

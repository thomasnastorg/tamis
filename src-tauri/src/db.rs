//! Base SQLite locale : dossiers suivis et index des photos.

use crate::media::Metadata;
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::{collections::HashMap, path::Path};

pub fn open(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )?;
    migrate(&conn)?;
    Ok(conn)
}

fn migrate(conn: &Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    if version < 1 {
        conn.execute_batch(
            "BEGIN;
             CREATE TABLE folders (
               id           INTEGER PRIMARY KEY,
               path         TEXT NOT NULL UNIQUE,
               added_at     INTEGER NOT NULL,
               last_scan_at INTEGER
             );
             CREATE TABLE photos (
               id           INTEGER PRIMARY KEY,
               folder_id    INTEGER NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
               path         TEXT NOT NULL UNIQUE,
               file_name    TEXT NOT NULL,
               kind         TEXT NOT NULL,
               size         INTEGER NOT NULL,
               mtime        INTEGER NOT NULL,
               width        INTEGER,
               height       INTEGER,
               taken_at     TEXT,
               sort_ts      INTEGER NOT NULL,
               camera_make  TEXT,
               camera_model TEXT,
               lens         TEXT,
               iso          INTEGER,
               exposure     TEXT,
               aperture     REAL,
               focal_length REAL,
               gps_lat      REAL,
               gps_lon      REAL,
               orientation  INTEGER,
               thumb_key    TEXT NOT NULL,
               thumb_ok     INTEGER NOT NULL,
               error        TEXT,
               indexed_at   INTEGER NOT NULL
             );
             CREATE INDEX photos_sort ON photos(sort_ts DESC, id DESC);
             CREATE INDEX photos_folder_sort ON photos(folder_id, sort_ts DESC, id DESC);
             PRAGMA user_version = 1;
             COMMIT;",
        )?;
    }
    Ok(())
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

// --- Dossiers ---------------------------------------------------------------

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: i64,
    pub path: String,
    pub photo_count: i64,
    pub last_scan_at: Option<i64>,
}

pub fn list_folders(conn: &Connection) -> Result<Vec<Folder>> {
    let mut stmt = conn.prepare(
        "SELECT f.id, f.path, f.last_scan_at, COUNT(p.id)
         FROM folders f LEFT JOIN photos p ON p.folder_id = f.id
         GROUP BY f.id ORDER BY f.path",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(Folder { id: r.get(0)?, path: r.get(1)?, last_scan_at: r.get(2)?, photo_count: r.get(3)? })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn folder_path(conn: &Connection, id: i64) -> Result<Option<String>> {
    Ok(conn.query_row("SELECT path FROM folders WHERE id = ?1", [id], |r| r.get(0)).optional()?)
}

pub fn insert_folder(conn: &Connection, path: &str) -> Result<i64> {
    conn.execute("INSERT INTO folders (path, added_at) VALUES (?1, ?2)", params![path, now()])?;
    Ok(conn.last_insert_rowid())
}

/// Supprime le dossier de l'index (les fichiers sur disque ne sont pas touchés).
/// Renvoie les clés de miniatures à effacer.
pub fn delete_folder(conn: &Connection, id: i64) -> Result<Vec<String>> {
    let keys = conn
        .prepare("SELECT thumb_key FROM photos WHERE folder_id = ?1")?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    conn.execute("DELETE FROM folders WHERE id = ?1", [id])?;
    Ok(keys)
}

pub fn touch_folder_scan(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("UPDATE folders SET last_scan_at = ?2 WHERE id = ?1", params![id, now()])?;
    Ok(())
}

// --- Index des photos (scan) --------------------------------------------------

pub struct Existing {
    pub size: i64,
    pub mtime: i64,
    pub thumb_key: String,
    pub has_error: bool,
}

pub fn folder_entries(conn: &Connection, folder_id: i64) -> Result<HashMap<String, Existing>> {
    let mut stmt = conn.prepare(
        "SELECT path, size, mtime, thumb_key, error IS NOT NULL FROM photos WHERE folder_id = ?1",
    )?;
    let rows = stmt.query_map([folder_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Existing { size: r.get(1)?, mtime: r.get(2)?, thumb_key: r.get(3)?, has_error: r.get(4)? },
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub struct PhotoRecord {
    pub path: String,
    pub file_name: String,
    pub kind: &'static str,
    pub size: i64,
    pub mtime: i64,
    pub meta: Metadata,
    pub sort_ts: i64,
    pub thumb_key: String,
    pub thumb_ok: bool,
    pub error: Option<String>,
}

pub fn upsert_photos(conn: &mut Connection, folder_id: i64, records: &[PhotoRecord]) -> Result<()> {
    let tx = conn.transaction()?;
    {
        let mut stmt = tx.prepare_cached(
            "INSERT INTO photos (
               folder_id, path, file_name, kind, size, mtime, width, height, taken_at, sort_ts,
               camera_make, camera_model, lens, iso, exposure, aperture, focal_length,
               gps_lat, gps_lon, orientation, thumb_key, thumb_ok, error, indexed_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24)
             ON CONFLICT(path) DO UPDATE SET
               folder_id=excluded.folder_id, file_name=excluded.file_name, kind=excluded.kind,
               size=excluded.size, mtime=excluded.mtime, width=excluded.width, height=excluded.height,
               taken_at=excluded.taken_at, sort_ts=excluded.sort_ts, camera_make=excluded.camera_make,
               camera_model=excluded.camera_model, lens=excluded.lens, iso=excluded.iso,
               exposure=excluded.exposure, aperture=excluded.aperture, focal_length=excluded.focal_length,
               gps_lat=excluded.gps_lat, gps_lon=excluded.gps_lon, orientation=excluded.orientation,
               thumb_key=excluded.thumb_key, thumb_ok=excluded.thumb_ok, error=excluded.error,
               indexed_at=excluded.indexed_at",
        )?;
        let now = now();
        for r in records {
            let m = &r.meta;
            stmt.execute(params![
                folder_id, r.path, r.file_name, r.kind, r.size, r.mtime, m.width, m.height,
                m.taken_at, r.sort_ts, m.camera_make, m.camera_model, m.lens, m.iso, m.exposure,
                m.aperture, m.focal_length, m.gps_lat, m.gps_lon, m.orientation, r.thumb_key,
                r.thumb_ok, r.error, now
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn delete_paths(conn: &mut Connection, paths: &[&str]) -> Result<()> {
    let tx = conn.transaction()?;
    {
        let mut stmt = tx.prepare_cached("DELETE FROM photos WHERE path = ?1")?;
        for p in paths {
            stmt.execute([p])?;
        }
    }
    tx.commit()?;
    Ok(())
}

// --- Lecture pour l'interface ------------------------------------------------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoSummary {
    pub id: i64,
    pub file_name: String,
    pub kind: String,
    pub taken_at: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub thumb_key: String,
    pub thumb_ok: bool,
}

pub fn count_photos(conn: &Connection, folder_id: Option<i64>) -> Result<i64> {
    Ok(match folder_id {
        Some(id) => conn.query_row("SELECT COUNT(*) FROM photos WHERE folder_id = ?1", [id], |r| r.get(0))?,
        None => conn.query_row("SELECT COUNT(*) FROM photos", [], |r| r.get(0))?,
    })
}

/// Photos triées de la plus récente à la plus ancienne (date de prise de vue, sinon date du fichier).
pub fn list_photos(conn: &Connection, folder_id: Option<i64>, offset: i64, limit: i64) -> Result<Vec<PhotoSummary>> {
    const COLS: &str = "id, file_name, kind, taken_at, width, height, thumb_key, thumb_ok";
    let map = |r: &rusqlite::Row| {
        Ok(PhotoSummary {
            id: r.get(0)?,
            file_name: r.get(1)?,
            kind: r.get(2)?,
            taken_at: r.get(3)?,
            width: r.get(4)?,
            height: r.get(5)?,
            thumb_key: r.get(6)?,
            thumb_ok: r.get(7)?,
        })
    };
    let rows = match folder_id {
        Some(id) => conn
            .prepare_cached(&format!(
                "SELECT {COLS} FROM photos WHERE folder_id = ?1 ORDER BY sort_ts DESC, id DESC LIMIT ?2 OFFSET ?3"
            ))?
            .query_map(params![id, limit, offset], map)?
            .collect::<rusqlite::Result<_>>()?,
        None => conn
            .prepare_cached(&format!("SELECT {COLS} FROM photos ORDER BY sort_ts DESC, id DESC LIMIT ?1 OFFSET ?2"))?
            .query_map(params![limit, offset], map)?
            .collect::<rusqlite::Result<_>>()?,
    };
    Ok(rows)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhotoDetail {
    pub id: i64,
    pub path: String,
    pub file_name: String,
    pub kind: String,
    pub size: i64,
    pub mtime: i64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub taken_at: Option<String>,
    pub camera_make: Option<String>,
    pub camera_model: Option<String>,
    pub lens: Option<String>,
    pub iso: Option<u32>,
    pub exposure: Option<String>,
    pub aperture: Option<f64>,
    pub focal_length: Option<f64>,
    pub gps_lat: Option<f64>,
    pub gps_lon: Option<f64>,
    pub thumb_key: String,
    pub thumb_ok: bool,
    pub error: Option<String>,
}

pub fn get_photo(conn: &Connection, id: i64) -> Result<Option<PhotoDetail>> {
    Ok(conn
        .query_row(
            "SELECT id, path, file_name, kind, size, mtime, width, height, taken_at, camera_make,
                    camera_model, lens, iso, exposure, aperture, focal_length, gps_lat, gps_lon,
                    thumb_key, thumb_ok, error
             FROM photos WHERE id = ?1",
            [id],
            |r| {
                Ok(PhotoDetail {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    file_name: r.get(2)?,
                    kind: r.get(3)?,
                    size: r.get(4)?,
                    mtime: r.get(5)?,
                    width: r.get(6)?,
                    height: r.get(7)?,
                    taken_at: r.get(8)?,
                    camera_make: r.get(9)?,
                    camera_model: r.get(10)?,
                    lens: r.get(11)?,
                    iso: r.get(12)?,
                    exposure: r.get(13)?,
                    aperture: r.get(14)?,
                    focal_length: r.get(15)?,
                    gps_lat: r.get(16)?,
                    gps_lon: r.get(17)?,
                    thumb_key: r.get(18)?,
                    thumb_ok: r.get(19)?,
                    error: r.get(20)?,
                })
            },
        )
        .optional()?)
}

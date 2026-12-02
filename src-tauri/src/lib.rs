mod commands;
mod db;
mod media;
mod scan;

use rusqlite::Connection;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, atomic::AtomicBool},
};
use tauri::{
    Manager,
    http::{Response, StatusCode, header},
};

pub struct AppState {
    /// Connexion utilisée par les commandes de l'interface. Les scans ouvrent leur propre connexion.
    pub db: Mutex<Connection>,
    pub db_path: PathBuf,
    pub thumbs_dir: PathBuf,
    /// Scans en cours, avec leur drapeau d'annulation.
    pub scans: Mutex<HashMap<i64, Arc<AtomicBool>>>,
}

impl AppState {
    pub fn thumb_path(&self, key: &str) -> PathBuf {
        self.thumbs_dir.join(&key[..2.min(key.len())]).join(format!("{key}.jpg"))
    }
}

fn is_thumb_key(key: &str) -> bool {
    key.len() == 16 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        // Les miniatures sont servies par un protocole dédié : thumb://localhost/<clé>
        .register_asynchronous_uri_scheme_protocol("thumb", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            let key = request.uri().path().trim_start_matches('/').to_string();
            std::thread::spawn(move || {
                let bytes = is_thumb_key(&key)
                    .then(|| std::fs::read(app.state::<AppState>().thumb_path(&key)).ok())
                    .flatten();
                let response = match bytes {
                    Some(bytes) => Response::builder()
                        .header(header::CONTENT_TYPE, "image/jpeg")
                        .header(header::CACHE_CONTROL, "max-age=31536000, immutable")
                        .body(bytes),
                    None => Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()),
                };
                responder.respond(response.expect("réponse HTTP valide"));
            });
        })
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let thumbs_dir = data_dir.join("thumbnails");
            std::fs::create_dir_all(&thumbs_dir)?;
            let db_path = data_dir.join("tamis.sqlite");
            let conn = db::open(&db_path)?;
            let folders = db::list_folders(&conn)?;
            app.manage(AppState {
                db: Mutex::new(conn),
                db_path,
                thumbs_dir,
                scans: Mutex::new(HashMap::new()),
            });

            // Au démarrage, on rattrape les changements faits sur le disque depuis la dernière ouverture.
            for f in folders {
                scan::spawn_scan(app.handle().clone(), f.id, PathBuf::from(f.path), false);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_folders,
            commands::add_folder,
            commands::rescan_folder,
            commands::remove_folder,
            commands::count_photos,
            commands::list_photos,
            commands::get_photo,
        ])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de Tamis");
}

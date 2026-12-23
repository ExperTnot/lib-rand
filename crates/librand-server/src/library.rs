//! State, settings, folders and scans.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, Uri};
use librand_core::compat::norm_case;
use librand_core::constants::{GRID_PRESETS, RESCAN_INTERVALS, THUMB_QUALITY};
use librand_core::{Filters, ScanStatus};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::api::query_value;
use crate::app::App;
use crate::body::{self, Body};
use crate::error::{ApiError, Reply, done, reply};
use crate::paths::{PathError, identity};
use crate::settings;

pub async fn state(State(app): State<Arc<App>>) -> Reply {
    reply(move || {
        let folder = |path: &String| {
            json!({ "path": app.root.relative(path), "exists": Path::new(path).is_dir() })
        };
        Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "settings": settings::all(&app.settings),
            "folders": app.folders().iter().map(folder).collect::<Vec<_>>(),
            "total": app.library.total_count()?,
            "kinds": app.library.kind_counts()?,
            "rolls": app.history.lock().count(),
            "scan": app.scanner.status(),
            "ffmpeg": app.thumbs.tools().0.is_some(),
            "auth": app.auth_required,
            "presets": GRID_PRESETS,
            "rescan_intervals": RESCAN_INTERVALS,
            "thumb_quality": THUMB_QUALITY,
        }))
    })
    .await
}

pub async fn set_settings(
    State(app): State<Arc<App>>,
    Body(values): Body<Map<String, Value>>,
) -> Reply {
    reply(move || {
        let clean = settings::validate(&app.settings, values)?;
        let changed = app.settings.set_many(clean);
        let has = |key: &str| changed.iter().any(|changed| changed == key);
        if has("thumb_width") {
            app.thumbs.clear_failures()?;
        }
        if has("thumb_width") || has("thumb_prepare") {
            app.preparer.poke();
        }
        Ok(json!({ "changed": changed }))
    })
    .await
}

fn yes() -> bool {
    true
}

/// Which items take part, as the page sends it.
#[derive(Deserialize)]
pub struct FiltersBody {
    #[serde(default)]
    query: String,
    #[serde(default = "yes", deserialize_with = "body::flag")]
    ignore_case: bool,
    #[serde(default = "yes", deserialize_with = "body::flag")]
    video: bool,
    #[serde(default = "yes", deserialize_with = "body::flag")]
    audio: bool,
}

impl From<FiltersBody> for Filters {
    fn from(body: FiltersBody) -> Self {
        Self {
            query: body.query,
            ignore_case: body.ignore_case,
            audio: body.audio,
            video: body.video,
        }
    }
}

pub async fn count(State(app): State<Arc<App>>, Body(filters): Body<FiltersBody>) -> Reply {
    let filters = Filters::from(filters);
    reply(move || {
        let matched = app.pools.count(&filters)?;
        Ok(json!({ "matched": matched, "total": app.library.total_count()? }))
    })
    .await
}

pub async fn scan(State(app): State<Arc<App>>) -> Result<Json<ScanStatus>, ApiError> {
    if app.folders().is_empty() {
        return Err(ApiError::refused(
            StatusCode::CONFLICT,
            "Add a folder first",
        ));
    }
    app.scanner.start();
    Ok(Json(app.scanner.status()))
}

pub async fn scan_status(State(app): State<Arc<App>>) -> Json<ScanStatus> {
    Json(app.scanner.status())
}

pub async fn browse(State(app): State<Arc<App>>, uri: Uri) -> Reply {
    let path = query_value(&uri, "path").unwrap_or_default();
    reply(move || list(&app, &path)).await
}

fn refused(error: PathError) -> ApiError {
    ApiError::bad(error.to_string())
}

fn folder(app: &App, path: &str) -> Result<PathBuf, ApiError> {
    let target = app.root.resolve(path).map_err(refused)?;
    if target.is_dir() {
        Ok(target)
    } else {
        Err(ApiError::missing("Folder not found"))
    }
}

fn list(app: &App, path: &str) -> Result<Value, ApiError> {
    let target = folder(app, path)?;
    let folders: HashSet<String> = app
        .folders()
        .iter()
        .map(|folder| identity(Path::new(folder)))
        .collect();
    let mut dirs = subfolders(app, &target, &folders).map_err(|error| {
        let detail = format!("Cannot read folder: {}", reason(&error));
        ApiError::refused(StatusCode::FORBIDDEN, detail)
    })?;
    dirs.sort_by_cached_key(|(name, _)| name.to_lowercase());
    let path = app.root.relative(&target.to_string_lossy());
    let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
    Ok(json!({
        "path": path,
        "parent": (!path.is_empty()).then_some(parent),
        "in_library": folders.contains(&norm_case(&target.to_string_lossy())),
        "dirs": dirs.into_iter().map(|(_, dir)| dir).collect::<Vec<_>>(),
    }))
}

/// The visible folders in `target`, whose own path is free of links, by name.
fn subfolders(
    app: &App,
    target: &Path,
    folders: &HashSet<String>,
) -> io::Result<Vec<(String, Value)>> {
    let mut dirs = Vec::new();
    for entry in fs::read_dir(target)? {
        let entry = entry?;
        let path = entry.path();
        // Names that are not Unicode could not be sent back to us.
        let (Some(name), Some(text)) =
            (entry.file_name().to_str().map(str::to_owned), path.to_str())
        else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let id = match entry.file_type() {
            Ok(kind) if kind.is_symlink() && path.is_dir() => identity(&path),
            Ok(kind) if kind.is_dir() => norm_case(text),
            _ => continue,
        };
        let path = app.root.relative(text);
        let dir = json!({ "name": name, "path": path, "in_library": folders.contains(&id) });
        dirs.push((name, dir));
    }
    Ok(dirs)
}

/// The system's message without Rust's error number.
fn reason(error: &io::Error) -> String {
    let text = error.to_string();
    let text = text.split(" (os error").next().unwrap_or_default();
    text.trim_end_matches(['.', ' ']).to_owned()
}

#[derive(Deserialize)]
pub struct FolderBody {
    path: String,
}

pub async fn add_folder(State(app): State<Arc<App>>, Body(body): Body<FolderBody>) -> Reply {
    reply(move || {
        let target = folder(&app, &body.path)?;
        let text = target.to_str().ok_or_else(|| refused(PathError::Invalid))?;
        let id = identity(&target);
        {
            let _guard = app.settings.lock();
            let mut folders = app.folders();
            if folders.iter().any(|known| identity(Path::new(known)) == id) {
                return Err(ApiError::refused(
                    StatusCode::CONFLICT,
                    "That folder is already in your library.",
                ));
            }
            folders.push(text.to_owned());
            app.settings.set("paths", folders);
        }
        tracing::info!(folder = text, "folder added");
        app.scanner.start();
        Ok(done())
    })
    .await
}

pub async fn remove_folder(State(app): State<Arc<App>>, Body(body): Body<FolderBody>) -> Reply {
    reply(move || {
        let wanted = app.root.resolve(&body.path).ok();
        let wanted = wanted.map(|target| identity(&target));
        {
            let _guard = app.settings.lock();
            let mut folders = app.folders();
            let before = folders.len();
            folders.retain(|folder| {
                app.root.relative(folder) != body.path
                    && wanted.as_ref() != Some(&identity(Path::new(folder)))
            });
            if folders.len() == before {
                return Err(ApiError::missing("Folder is not in the library"));
            }
            app.settings.set("paths", folders);
        }
        tracing::info!(folder = body.path, "folder removed");
        app.scanner.start();
        Ok(done())
    })
    .await
}

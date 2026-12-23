//! State, settings, folders and scans.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, Uri};
use librand_core::compat::norm_case;
use librand_core::constants::{GRID_PRESETS, RESCAN_INTERVALS, THUMB_QUALITY};
use librand_core::{Filters, Kind, ScanStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::api::{Done, done, query_value};
use crate::app::App;
use crate::body::{self, Body};
use crate::error::{ApiError, Reply, blocking};
use crate::paths::{PathError, identity};
use crate::settings;

#[derive(Serialize)]
pub struct StateJson {
    version: &'static str,
    settings: Map<String, Value>,
    folders: Vec<FolderJson>,
    total: u64,
    kinds: BTreeMap<Kind, u64>,
    rolls: usize,
    scan: ScanStatus,
    ffmpeg: bool,
    auth: bool,
    presets: [(u32, u32); GRID_PRESETS.len()],
    rescan_intervals: [(&'static str, u32); RESCAN_INTERVALS.len()],
    thumb_quality: [(&'static str, u32); THUMB_QUALITY.len()],
}

#[derive(Serialize)]
struct FolderJson {
    path: String,
    exists: bool,
}

pub async fn state(State(app): State<Arc<App>>) -> Reply<StateJson> {
    let state = blocking(move || {
        let folders = app.folders();
        Ok(StateJson {
            version: env!("CARGO_PKG_VERSION"),
            settings: settings::all(&app.settings),
            folders: folders
                .iter()
                .map(|path| FolderJson {
                    path: app.root.relative(path),
                    exists: Path::new(path).is_dir(),
                })
                .collect(),
            total: app.library.total_count()?,
            kinds: app.library.kind_counts()?,
            rolls: app.history.lock().count(),
            scan: app.scanner.status(),
            ffmpeg: app.thumbs.tools().0.is_some(),
            auth: app.auth_required,
            presets: GRID_PRESETS,
            rescan_intervals: RESCAN_INTERVALS,
            thumb_quality: THUMB_QUALITY,
        })
    });
    state.await.map(Json)
}

#[derive(Serialize)]
pub struct Changed {
    changed: Vec<String>,
}

pub async fn set_settings(
    State(app): State<Arc<App>>,
    Body(values): Body<Map<String, Value>>,
) -> Reply<Changed> {
    let changed = blocking(move || {
        let clean = settings::validate(&app.settings, values)?;
        let changed = app.settings.set_many(clean);
        let has = |key: &str| changed.iter().any(|changed| changed == key);
        if has("thumb_width") {
            app.thumbs.clear_failures()?;
        }
        if has("thumb_width") || has("thumb_prepare") {
            app.preparer.poke();
        }
        Ok(changed)
    });
    Ok(Json(Changed {
        changed: changed.await?,
    }))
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

#[derive(Serialize)]
pub struct Count {
    matched: u64,
    total: u64,
}

pub async fn count(State(app): State<Arc<App>>, Body(filters): Body<FiltersBody>) -> Reply<Count> {
    let filters = Filters::from(filters);
    let count = blocking(move || {
        Ok(Count {
            matched: app.pools.count(&filters)?,
            total: app.library.total_count()?,
        })
    });
    count.await.map(Json)
}

pub async fn scan(State(app): State<Arc<App>>) -> Reply<ScanStatus> {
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

#[derive(Serialize)]
pub struct Listing {
    path: String,
    parent: Option<String>,
    in_library: bool,
    dirs: Vec<DirJson>,
}

#[derive(Serialize)]
struct DirJson {
    name: String,
    path: String,
    in_library: bool,
}

pub async fn browse(State(app): State<Arc<App>>, uri: Uri) -> Reply<Listing> {
    let path = query_value(&uri, "path").unwrap_or_default();
    blocking(move || list(&app, &path)).await.map(Json)
}

fn refused(error: PathError) -> ApiError {
    ApiError::bad(error.to_string())
}

fn no_folder() -> ApiError {
    ApiError::missing("Folder not found")
}

fn list(app: &App, path: &str) -> Result<Listing, ApiError> {
    let target = app.root.resolve(path).map_err(refused)?;
    if !target.is_dir() {
        return Err(no_folder());
    }
    let folders: HashSet<String> = app
        .folders()
        .iter()
        .map(|folder| identity(Path::new(folder)))
        .collect();
    let mut dirs = subfolders(app, &target, &folders).map_err(|error| {
        let detail = format!("Cannot read folder: {}", reason(&error));
        ApiError::refused(StatusCode::FORBIDDEN, detail)
    })?;
    dirs.sort_by_cached_key(|dir| dir.name.to_lowercase());
    let path = app.root.relative(&target.to_string_lossy());
    Ok(Listing {
        parent: (!path.is_empty()).then(|| {
            let parent = path.rsplit_once('/').map(|(parent, _)| parent);
            parent.unwrap_or_default().to_owned()
        }),
        path,
        in_library: folders.contains(&norm_case(&target.to_string_lossy())),
        dirs,
    })
}

/// The visible folders in `target`, whose own path is free of links.
fn subfolders(app: &App, target: &Path, folders: &HashSet<String>) -> io::Result<Vec<DirJson>> {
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
        dirs.push(DirJson {
            name,
            path: app.root.relative(text),
            in_library: folders.contains(&id),
        });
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

pub async fn add_folder(State(app): State<Arc<App>>, Body(body): Body<FolderBody>) -> Reply<Done> {
    let added = blocking(move || {
        let target = app.root.resolve(&body.path).map_err(refused)?;
        if !target.is_dir() {
            return Err(no_folder());
        }
        let text = target
            .to_str()
            .ok_or_else(|| refused(PathError::Invalid))?
            .to_owned();
        {
            let _guard = app.settings.lock();
            let mut folders = app.folders();
            let id = identity(&target);
            if folders.iter().any(|known| identity(Path::new(known)) == id) {
                return Err(ApiError::refused(
                    StatusCode::CONFLICT,
                    "That folder is already in your library.",
                ));
            }
            folders.push(text);
            app.settings.set("paths", folders);
        }
        tracing::info!(folder = %target.display(), "folder added");
        app.scanner.start();
        Ok(())
    });
    done(added.await)
}

pub async fn remove_folder(
    State(app): State<Arc<App>>,
    Body(body): Body<FolderBody>,
) -> Reply<Done> {
    let removed = blocking(move || {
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
        Ok(())
    });
    done(removed.await)
}

//! `settings.json` and `history.json`.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use parking_lot::{RwLock, RwLockUpgradableReadGuard};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::compat::{JsonStyle, is_truthy, same_value, to_float, to_int, to_json};
use crate::constants::{GRID_PRESETS, MAX_HISTORY_BATCHES, default_settings};

const MAX_SHOWN: usize = 200;

#[derive(Debug, thiserror::Error)]
#[error("could not write {}", path.display())]
pub struct StoreError {
    path: PathBuf,
    source: io::Error,
}

/// Replaces `path` with `data` in one step; readers never see a half-written file.
pub fn atomic_write(path: &Path, data: &[u8]) -> io::Result<()> {
    let folder = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(folder)?;
    let mut file = tempfile::Builder::new()
        .suffix(".tmp")
        .tempfile_in(folder)?;
    file.write_all(data)?;
    file.persist(path)?;
    Ok(())
}

fn load_json(path: &Path) -> Option<Value> {
    let shown = path.display();
    let data = match fs::read(path) {
        Ok(data) => data,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            tracing::info!(path = %shown, "file does not exist yet");
            return None;
        }
        Err(error) => {
            tracing::warn!(path = %shown, %error, "could not read file");
            return None;
        }
    };
    serde_json::from_slice(&data)
        .inspect_err(|error| tracing::warn!(path = %shown, %error, "file is not valid JSON"))
        .ok()
}

/// JSON-backed settings with defaults. Unknown keys are kept. Shared between threads.
#[derive(Debug)]
pub struct SettingsStore {
    path: PathBuf,
    /// Writers hold an upgradable lock until the file is written; readers need not wait.
    values: RwLock<Map<String, Value>>,
}

type Values<'a> = RwLockUpgradableReadGuard<'a, Map<String, Value>>;

impl SettingsStore {
    /// Loads the file on top of the defaults; a missing or damaged file counts as empty.
    #[must_use]
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let mut values = default_settings();
        if let Some(Value::Object(stored)) = load_json(&path) {
            values.extend(stored);
        }
        Self {
            path,
            values: RwLock::new(values),
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes the file. A failure is logged; the values stay in effect.
    pub fn save(&self) {
        self.write(&self.values.upgradable_read());
    }

    fn write(&self, values: &Values<'_>) {
        let text = to_json(&json!(**values), JsonStyle::Pretty);
        if let Err(error) = atomic_write(&self.path, text.as_bytes()) {
            tracing::warn!(path = %self.path.display(), %error, "could not save settings");
        }
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<Value> {
        self.values.read().get(key).cloned()
    }

    /// Every setting, defaults included.
    #[must_use]
    pub fn all(&self) -> Map<String, Value> {
        self.values.read().clone()
    }

    /// Whether the setting is on (not missing, null, false, zero or empty).
    #[must_use]
    pub fn flag(&self, key: &str) -> bool {
        self.values.read().get(key).is_some_and(is_truthy)
    }

    /// A whole-number setting; `default` when it is unset, zero or not a number.
    #[must_use]
    pub fn int_or(&self, key: &str, default: i64) -> i64 {
        self.set_value(key)
            .and_then(|value| to_int(&value))
            .unwrap_or(default)
    }

    /// A numeric setting; `default` when it is unset, zero or not a number.
    #[must_use]
    pub fn float_or(&self, key: &str, default: f64) -> f64 {
        self.set_value(key)
            .and_then(|value| to_float(&value))
            .unwrap_or(default)
    }

    /// A text setting; `default` when it is unset, empty or not text.
    #[must_use]
    pub fn text_or(&self, key: &str, default: &str) -> String {
        match self.set_value(key) {
            Some(Value::String(text)) => text,
            _ => default.to_owned(),
        }
    }

    /// A list of texts, such as `paths`; anything else in it is left out.
    #[must_use]
    pub fn texts(&self, key: &str) -> Vec<String> {
        texts(self.values.read().get(key))
    }

    /// Changes a list of texts, unless `change` fails; nothing else can change it meanwhile.
    pub fn update_texts<E>(
        &self,
        key: &str,
        change: impl FnOnce(&mut Vec<String>) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut values = self.values.upgradable_read();
        let mut list = texts(values.get(key));
        change(&mut list)?;
        self.change(&mut values, [(key.to_owned(), list.into())]);
        Ok(())
    }

    fn set_value(&self, key: &str) -> Option<Value> {
        self.get(key).filter(is_truthy)
    }

    /// Changes one setting. Returns whether it was different.
    pub fn set(&self, key: &str, value: impl Into<Value>) -> bool {
        !self.set_many([(key.to_owned(), value.into())]).is_empty()
    }

    /// Changes several settings with one disk write. Returns the keys that were different.
    pub fn set_many(&self, new: impl IntoIterator<Item = (String, Value)>) -> Vec<String> {
        self.change(&mut self.values.upgradable_read(), new)
    }

    fn change(
        &self,
        values: &mut Values<'_>,
        new: impl IntoIterator<Item = (String, Value)>,
    ) -> Vec<String> {
        let mut changed = Vec::new();
        values.with_upgraded(|values| {
            for (key, value) in new {
                if same_value(values.get(&key).unwrap_or(&Value::Null), &value) {
                    continue;
                }
                tracing::info!(key, value = shown(&key, &value), "setting changed");
                values.insert(key.clone(), value);
                changed.push(key);
            }
        });
        if !changed.is_empty() {
            self.write(values);
        }
        changed
    }
}

fn texts(value: Option<&Value>) -> Vec<String> {
    let items = value.and_then(Value::as_array).into_iter().flatten();
    items.filter_map(Value::as_str).map(str::to_owned).collect()
}

fn shown(key: &str, value: &Value) -> String {
    if key == "win_geometry" {
        return "<blob>".to_owned();
    }
    let text = value.to_string();
    match text.char_indices().nth(MAX_SHOWN) {
        Some((end, _)) => format!("{}...", &text[..end]),
        None => text,
    }
}

/// One roll: the files it showed, its layout and how it was made.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Batch {
    pub paths: Vec<String>,
    pub rows: u32,
    pub cols: u32,
    /// Query, filters, randomness and so on, passed through untouched.
    pub info: Map<String, Value>,
}

impl Batch {
    fn parse(raw: &Value) -> Option<Self> {
        let raw = raw.as_object()?;
        let paths = raw
            .get("paths")?
            .as_array()
            .filter(|paths| !paths.is_empty())?;
        let side = |key| u32::try_from(to_int(raw.get(key)?)?).ok();
        let (rows, cols) = (side("rows")?, side("cols")?);
        if !GRID_PRESETS.contains(&(rows, cols)) {
            return None;
        }
        let info = raw
            .get("info")?
            .as_object()
            .filter(|info| !info.is_empty())?;
        Some(Self {
            paths: paths.iter().map(path_text).collect(),
            rows,
            cols,
            info: info.clone(),
        })
    }
}

fn path_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "None".to_owned(),
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        other => to_json(other, JsonStyle::Pretty),
    }
}

/// Past rolls, oldest first, saved after every change.
#[derive(Debug)]
pub struct History {
    path: PathBuf,
    batches: Vec<Batch>,
}

impl History {
    /// Loads the file; damaged entries are dropped, a missing or damaged file is empty.
    #[must_use]
    pub fn open(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let data = load_json(&path);
        let raw = data
            .as_ref()
            .and_then(|data| data.get("batches")?.as_array());
        let raw = raw.map_or(&[][..], Vec::as_slice);
        let batches: Vec<Batch> = raw.iter().filter_map(Batch::parse).collect();
        let dropped = raw.len() - batches.len();
        if dropped > 0 {
            tracing::warn!(dropped, "ignored invalid history entries");
        }
        Self { path, batches }
    }

    #[must_use]
    pub fn batches(&self) -> &[Batch] {
        &self.batches
    }

    /// Adds a roll and returns its index. The oldest rolls beyond
    /// [`MAX_HISTORY_BATCHES`] are dropped. On an error the roll is still in memory.
    pub fn append(&mut self, batch: Batch) -> Result<usize, StoreError> {
        tracing::info!(
            paths = batch.paths.len(),
            batch.rows,
            batch.cols,
            "roll added"
        );
        self.batches.push(batch);
        let excess = self.batches.len().saturating_sub(MAX_HISTORY_BATCHES);
        self.batches.drain(..excess);
        self.save()?;
        Ok(self.batches.len() - 1)
    }

    /// Changes the layout a roll is shown in. Returns whether it was different.
    pub fn set_batch_layout(
        &mut self,
        index: usize,
        rows: u32,
        cols: u32,
    ) -> Result<bool, StoreError> {
        match self.batches.get_mut(index) {
            Some(batch) if (batch.rows, batch.cols) != (rows, cols) => {
                batch.rows = rows;
                batch.cols = cols;
            }
            _ => return Ok(false),
        }
        self.save()?;
        Ok(true)
    }

    /// Removes every roll. Returns whether there were any.
    pub fn clear(&mut self) -> Result<bool, StoreError> {
        if self.batches.is_empty() {
            return Ok(false);
        }
        tracing::info!(rolls = self.batches.len(), "history cleared");
        self.batches.clear();
        self.save()?;
        Ok(true)
    }

    fn save(&self) -> Result<(), StoreError> {
        let data = json!({ "version": 2, "batches": self.batches });
        let text = to_json(&data, JsonStyle::Ascii);
        atomic_write(&self.path, text.as_bytes()).map_err(|source| StoreError {
            path: self.path.clone(),
            source,
        })
    }
}

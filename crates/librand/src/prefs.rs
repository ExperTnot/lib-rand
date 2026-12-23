//! The settings as the interface sees them: read from memory, written in the background.

use std::sync::Arc;

use librand_core::{
    SettingsStore,
    compat::{is_truthy, same_value, to_float, to_int},
};
use librand_shell::CustomPlayer;
use serde_json::{Map, Value};

use crate::jobs::Jobs;

/// Every setting by name.
pub type Values = Map<String, Value>;

/// A copy of the settings that also passes changes on to the store.
#[derive(Debug, Clone)]
pub struct Prefs {
    values: Values,
    store: Arc<SettingsStore>,
    jobs: Jobs,
}

impl Prefs {
    #[must_use]
    pub fn new(store: Arc<SettingsStore>, jobs: Jobs) -> Self {
        Self {
            values: store.all(),
            store,
            jobs,
        }
    }

    #[must_use]
    pub fn values(&self) -> &Values {
        &self.values
    }

    #[must_use]
    pub fn get(&self, key: &str) -> &Value {
        self.values.get(key).unwrap_or(&Value::Null)
    }

    /// Whether the setting is on.
    #[must_use]
    pub fn flag(&self, key: &str) -> bool {
        flag(&self.values, key)
    }

    #[must_use]
    pub fn int(&self, key: &str) -> i64 {
        int(&self.values, key)
    }

    #[must_use]
    pub fn text(&self, key: &str) -> &str {
        text(&self.values, key)
    }

    #[must_use]
    pub fn texts(&self, key: &str) -> Vec<String> {
        texts(&self.values, key)
    }

    /// Changes one setting. Returns whether it was different.
    pub fn set(&mut self, key: &str, value: impl Into<Value>) -> bool {
        !self.set_many([(key, value.into())]).is_empty()
    }

    /// Changes several settings with one write. Returns the names that were different.
    pub fn set_many<K: Into<String>>(
        &mut self,
        new: impl IntoIterator<Item = (K, Value)>,
    ) -> Vec<String> {
        let changed: Vec<_> = new
            .into_iter()
            .map(|(key, value)| (key.into(), value))
            .filter(|(key, value)| !same_value(self.get(key), value))
            .collect();
        for (key, value) in &changed {
            self.values.insert(key.clone(), value.clone());
        }
        let names = changed.iter().map(|(key, _)| key.clone()).collect();
        if !changed.is_empty() {
            let store = Arc::clone(&self.store);
            self.jobs.post(move || {
                store.set_many(changed);
            });
        }
        names
    }
}

#[must_use]
pub fn flag(values: &Values, key: &str) -> bool {
    values.get(key).is_some_and(is_truthy)
}

/// A whole number; 0 when it is unset or not a number.
#[must_use]
pub fn int(values: &Values, key: &str) -> i64 {
    values.get(key).and_then(to_int).unwrap_or_default()
}

/// A number; `None` when it is unset, zero or not a number.
#[must_use]
pub fn float(values: &Values, key: &str) -> Option<f64> {
    values
        .get(key)
        .filter(|value| is_truthy(value))
        .and_then(to_float)
}

/// A text; empty when it is unset or not a text.
#[must_use]
pub fn text<'a>(values: &'a Values, key: &str) -> &'a str {
    values.get(key).and_then(Value::as_str).unwrap_or_default()
}

/// The texts in a list; anything else in it is left out.
#[must_use]
pub fn texts(values: &Values, key: &str) -> Vec<String> {
    let list = values.get(key).and_then(Value::as_array);
    list.into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// The players added by the user; damaged entries are left out.
#[must_use]
pub fn custom_players(values: &Values) -> Vec<CustomPlayer> {
    let list = values.get("custom_players").and_then(Value::as_array);
    list.into_iter()
        .flatten()
        .filter_map(|entry| {
            let cmd = entry.get("cmd")?.as_array()?;
            Some(CustomPlayer {
                name: entry.get("name")?.as_str()?.to_owned(),
                cmd: cmd
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[gpui_kit::test]
    fn changes_reach_the_file_and_unknown_settings_stay(cx: &mut gpui_kit::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"theme": "dark", "win_geometry": "blob"}"#).unwrap();
        let mut prefs = Prefs::new(
            Arc::new(SettingsStore::open(&path)),
            Jobs::new(&cx.executor()),
        );
        assert_eq!(prefs.text("theme"), "dark");
        assert!(prefs.flag("ignore_case"), "defaults are filled in");
        assert!(prefs.set("theme", "light"));
        assert!(!prefs.set("theme", "light"));
        assert_eq!(prefs.text("theme"), "light");
        cx.run_until_parked();
        let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["theme"], "light");
        assert_eq!(saved["win_geometry"], "blob");
    }

    #[test]
    fn damaged_custom_players_are_skipped() {
        let Value::Object(values) = json!({
            "custom_players": [{"name": "A", "cmd": ["a.exe", "-x"]}, {"name": 1}, 3]
        }) else {
            unreachable!()
        };
        let players = custom_players(&values);
        assert_eq!(players.len(), 1);
        assert_eq!(players[0].cmd, ["a.exe", "-x"]);
    }
}

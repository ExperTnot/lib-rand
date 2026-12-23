//! Search queries over titles and paths, and the filters they are part of.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::compat::is_space;
use crate::library::{Kind, Library, LibraryError, MediaItem};

/// Whether upper and lower case matter in a search.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Case {
    Ignore,
    Match,
}

/// A parsed query: OR-groups of AND-terms, so `a b | c` means (a and b) or c.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Query {
    groups: Vec<Vec<String>>,
    case: Case,
}

impl Query {
    #[must_use]
    pub fn parse(text: &str, case: Case) -> Self {
        let term = |term: &str| match case {
            Case::Ignore => term.to_lowercase(),
            Case::Match => term.to_owned(),
        };
        let groups = text
            .split('|')
            .map(|group| {
                group
                    .split(is_space)
                    .filter(|t| !t.is_empty())
                    .map(term)
                    .collect()
            })
            .filter(|terms: &Vec<String>| !terms.is_empty())
            .collect();
        Self { groups, case }
    }

    /// True when the query has no terms and matches everything.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.groups.is_empty()
    }

    #[must_use]
    pub fn groups(&self) -> &[Vec<String>] {
        &self.groups
    }

    #[must_use]
    pub fn matches(&self, title: &str, path: &str) -> bool {
        self.matches_in(&mut String::new(), title, path)
    }

    /// [`Query::matches`] for many items, with one `hay` for all of them.
    fn matches_in(&self, hay: &mut String, title: &str, path: &str) -> bool {
        if self.groups.is_empty() {
            return true;
        }
        hay.clear();
        hay.extend([title, " ", path]);
        if self.case == Case::Ignore {
            if hay.is_ascii() {
                hay.make_ascii_lowercase();
            } else {
                *hay = hay.to_lowercase();
            }
        }
        self.groups
            .iter()
            .any(|terms| terms.iter().all(|term| hay.contains(term.as_str())))
    }
}

/// Which items take part in a roll or a feed.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Filters {
    pub query: String,
    pub ignore_case: bool,
    pub audio: bool,
    pub video: bool,
}

impl Default for Filters {
    fn default() -> Self {
        Self {
            query: String::new(),
            ignore_case: true,
            audio: true,
            video: true,
        }
    }
}

impl Filters {
    #[must_use]
    pub fn kinds(&self) -> Vec<Kind> {
        let wanted = |kind: &Kind| match kind {
            Kind::Video => self.video,
            Kind::Audio => self.audio,
        };
        Kind::ALL.into_iter().filter(wanted).collect()
    }

    fn parsed_query(&self) -> Query {
        let case = if self.ignore_case {
            Case::Ignore
        } else {
            Case::Match
        };
        Query::parse(&self.query, case)
    }

    /// The `items` these filters let through.
    pub fn select<'a>(&self, items: &'a [MediaItem]) -> impl Iterator<Item = &'a MediaItem> {
        let (kinds, query) = (self.kinds(), self.parsed_query());
        let mut hay = String::new();
        items.iter().filter(move |item| {
            kinds.contains(&item.kind) && query.matches_in(&mut hay, &item.title, &item.path)
        })
    }

    /// The library items these filters let through.
    pub fn pool(&self, library: &Library) -> Result<Arc<[MediaItem]>, LibraryError> {
        let items = library.items()?;
        if self.parsed_query().is_empty() && self.kinds().len() == Kind::ALL.len() {
            return Ok(items);
        }
        Ok(self.select(&items).cloned().collect())
    }

    /// How many library items these filters let through; `counts` has all of them by kind.
    pub fn count(
        &self,
        library: &Library,
        counts: &BTreeMap<Kind, u64>,
    ) -> Result<u64, LibraryError> {
        if self.parsed_query().is_empty() {
            let kinds = self.kinds();
            return Ok(kinds.iter().filter_map(|kind| counts.get(kind)).sum());
        }
        Ok(self.select(&library.items()?).count() as u64)
    }
}

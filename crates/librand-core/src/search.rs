//! Search queries over titles and paths.

use crate::compat::is_space;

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
        if self.groups.is_empty() {
            return true;
        }
        let mut hay = format!("{title} {path}");
        if self.case == Case::Ignore {
            hay = hay.to_lowercase();
        }
        self.groups
            .iter()
            .any(|terms| terms.iter().all(|term| hay.contains(term.as_str())))
    }
}

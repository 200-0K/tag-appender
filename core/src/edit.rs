//! A change to make to the tags of one or many files.

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Edit {
    /// Every file ends up with exactly `on`, plus those of its own tags that are in `keep`.
    Set { on: Vec<String>, keep: Vec<String> },
    /// Replaces one tag with another wherever it occurs, or removes it.
    Replace { from: String, to: Option<String> },
}

impl Edit {
    pub fn apply(&self, current: &[String]) -> Vec<String> {
        let mut tags: Vec<String> = match self {
            Edit::Set { on, keep } => {
                current.iter().filter(|t| keep.contains(t)).chain(on).cloned().collect()
            }
            Edit::Replace { from, to } => current
                .iter()
                .filter_map(|t| if t == from { to.clone() } else { Some(t.clone()) })
                .collect(),
        };
        tags.sort();
        tags.dedup();
        tags
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Vec<String> {
        crate::tagfile::split(s)
    }

    #[test]
    fn one_file_gets_exactly_the_selection() {
        let edit = Edit::Set { on: v("blurry"), keep: vec![] };
        assert_eq!(edit.apply(&v("dog,park,sunny")), v("blurry"));
    }

    #[test]
    fn many_files_keep_the_tags_only_some_of_them_have() {
        let edit = Edit::Set { on: v("dawn,mountain"), keep: v("coast,desert") };
        assert_eq!(edit.apply(&v("mountain,coast,old")), v("coast,dawn,mountain"));
        assert_eq!(edit.apply(&v("mountain")), v("dawn,mountain"));
    }

    #[test]
    fn replaces_and_removes() {
        assert_eq!(Edit::Replace { from: "a".into(), to: Some("b".into()) }.apply(&v("a,b,c")), v("b,c"));
        assert_eq!(Edit::Replace { from: "a".into(), to: None }.apply(&v("a,c")), v("c"));
    }
}

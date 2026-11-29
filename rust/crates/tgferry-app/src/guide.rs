//! The guide: `docs/GUIDE.md` (Ukrainian) and `docs/GUIDE.en.md`, the same files that sit in the repo, embedded so
//! the Guide screen and the documents cannot drift.

use crate::dto::Lang;

const UA_MD: &str = include_str!("../../../../docs/GUIDE.md");
const EN_MD: &str = include_str!("../../../../docs/GUIDE.en.md");

/// The markdown of the guide in `lang`.
#[must_use]
pub fn markdown(lang: Lang) -> &'static str {
    match lang {
        Lang::Ua => UA_MD,
        Lang::En => EN_MD,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headings(md: &str) -> Vec<usize> {
        md.lines()
            .filter(|l| l.starts_with('#'))
            .map(|l| l.chars().take_while(|c| *c == '#').count())
            .collect()
    }

    #[test]
    fn both_guides_have_the_same_outline() {
        assert_eq!(headings(markdown(Lang::Ua)), headings(markdown(Lang::En)));
        assert!(headings(markdown(Lang::En)).len() >= 6);
    }

    #[test]
    fn the_guide_has_the_sections_the_app_links_to() {
        for md in [markdown(Lang::Ua), markdown(Lang::En)] {
            for id in ["why-two", "keys", "login", "move", "problems", "data"] {
                assert!(md.contains(&format!("{{#{id}}}")), "missing section {id}");
            }
            assert!(md.contains("https://my.telegram.org/apps"));
            for word in ["WebKitGTK", "tar.gz", ".zip", "cargo"] {
                assert!(!md.contains(word), "the guide must not mention {word}");
            }
        }
    }

    #[test]
    fn the_guide_is_short_and_free_of_jargon() {
        for md in [markdown(Lang::Ua), markdown(Lang::En)] {
            assert!(md.lines().count() < 80, "a guide stays under 80 lines");
            for word in ["MTProto", "FLOOD_WAIT", "session file", "CLI"] {
                assert!(
                    !md.contains(word),
                    "the guide must not use the jargon {word}"
                );
            }
        }
    }
}

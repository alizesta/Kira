//! OPT-065 tier 1: pick a target element by name, role and ordinal. Pure; never guesses.
use crate::backend::Element;

#[derive(Debug, Eq, PartialEq)]
pub enum Resolution<'a> {
    Found(&'a Element),
    Ambiguous(usize),
    NotFound,
}

/// Lowercase, unify Arabic/Persian letters and digits, drop harakat, collapse punctuation.
fn normalize(text: &str) -> String {
    let mapped: String = text
        .chars()
        .filter(|c| !matches!(c, '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{0640}'))
        .map(|c| match c {
            'ي' | 'ى' => 'ی',
            'ك' => 'ک',
            '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (c as u32 - 0x06F0) as u8),
            '\u{0660}'..='\u{0669}' => char::from(b'0' + (c as u32 - 0x0660) as u8),
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .flat_map(char::to_lowercase)
        .collect();
    mapped.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `ordinal` is 1-based, in snapshot order. Exact name matches win over partial ones.
/// An empty `name` needs a role, so "second button" works but "anything" does not.
pub fn resolve<'a>(
    elements: &'a [Element],
    name: &str,
    role: Option<&str>,
    ordinal: Option<usize>,
) -> Resolution<'a> {
    let wanted = normalize(name);
    if wanted.is_empty() && role.is_none() {
        return Resolution::NotFound;
    }
    let words: Vec<&str> = wanted.split(' ').collect();
    let (mut exact, mut partial) = (Vec::new(), Vec::new());
    for element in elements {
        if element.secure
            || !element.enabled
            || role.is_some_and(|r| !element.role.eq_ignore_ascii_case(r))
        {
            continue;
        }
        let have = normalize(&element.name);
        if wanted.is_empty() || have == wanted {
            exact.push(element);
        } else if words.iter().all(|w| have.split(' ').any(|h| h == *w)) {
            partial.push(element);
        }
    }
    let matches = if exact.is_empty() { partial } else { exact };
    match ordinal {
        Some(n) => n
            .checked_sub(1)
            .and_then(|i| matches.get(i))
            .map_or(Resolution::NotFound, |e| Resolution::Found(e)),
        None => match matches.as_slice() {
            [] => Resolution::NotFound,
            [only] => Resolution::Found(only),
            many => Resolution::Ambiguous(many.len()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::Rect;

    fn el(id: &str, name: &str, secure: bool) -> Element {
        Element {
            id: id.into(),
            role: "button".into(),
            name: name.into(),
            rect: Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            enabled: true,
            secure,
        }
    }

    #[test]
    fn ordinal_ambiguous_secure_and_persian_names() {
        let list = [
            el("1", "Open file", false),
            el("2", "Open folder", false),
            el("3", "Password", true),
            el("4", "جستجوي كتاب", false),
        ];
        assert_eq!(resolve(&list, "open", None, None), Resolution::Ambiguous(2));
        assert_eq!(
            resolve(&list, "open", None, Some(2)),
            Resolution::Found(&list[1])
        );
        assert_eq!(resolve(&list, "open", None, Some(0)), Resolution::NotFound);
        assert_eq!(resolve(&list, "password", None, None), Resolution::NotFound);
        assert_eq!(
            resolve(&list, "جستجوی کتاب", Some("Button"), None),
            Resolution::Found(&list[3])
        );
        assert_eq!(resolve(&list, "", None, Some(1)), Resolution::NotFound);
    }
}

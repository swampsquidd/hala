//! Removes local paths and names from text that goes into reports.
//!
//! Redact strings before they are serialized: JSON escapes such as `\u0027` would hide word boundaries.

use std::env;
use std::path::Path;

use serde_json::Value;

/// Shipped file names that contain a word which may also be a user name.
const KEEP: [&str; 2] = ["hala-32.png", "hala-logo.png"];
const PRODUCTS: [&str; 3] = ["halabrowser", "halaengine", "halacapture"];

#[derive(Debug, Default)]
pub struct Redactor {
    paths: Vec<(Vec<char>, String)>,
    computer: Option<Vec<char>>,
    user: Option<Vec<char>>,
}

impl Redactor {
    /// Always covers the user profile, temp folder and computer name.
    pub fn new() -> Self {
        let mut redactor = Self::default();
        if let Some(computer) = env::var("COMPUTERNAME").ok().filter(|name| {
            let lower = name.to_lowercase();
            name.len() >= 4 && !PRODUCTS.iter().any(|product| lower.contains(product))
        }) {
            redactor.computer = Some(computer.chars().collect());
        }
        redactor
    }

    /// Earlier paths win, so add the most specific ones first.
    #[must_use]
    pub fn path(mut self, path: &Path, tag: &str) -> Self {
        let text: Vec<char> = path.to_string_lossy().replace('/', "\\").trim_end_matches('\\').chars().collect();
        // Skip drive roots: replacing "C:" everywhere would destroy the text.
        if text.len() >= 4 {
            self.paths.push((text, tag.to_owned()));
        }
        self
    }

    #[must_use]
    pub fn environment(self) -> Self {
        let temp = env::temp_dir();
        let redactor = self.path(&temp, "<TEMP>");
        match env::var_os("USERPROFILE") {
            Some(home) => redactor.path(Path::new(&home), "<USERPROFILE>"),
            None => redactor,
        }
    }

    /// Also hides the user name as a whole word. Product names that merely contain it are kept.
    #[must_use]
    pub fn user_name(mut self) -> Self {
        self.user = env::var("USERNAME").ok().filter(|name| !name.is_empty()).map(|name| name.chars().collect());
        self
    }

    pub fn text(&self, text: &str) -> String {
        let mut chars: Vec<char> = text.chars().collect();
        for (path, tag) in &self.paths {
            chars = replace(&chars, tag, |text, at| {
                let end = match_path(text, at, path)?;
                (!text.get(end).is_some_and(|c| c.is_alphanumeric())).then_some(end)
            });
        }
        chars = replace(&chars, "<USERPROFILE>", match_any_profile);
        if let Some(name) = &self.computer {
            chars = replace(&chars, "<COMPUTER>", |text, at| match_word(text, at, name));
        }
        if let Some(name) = &self.user {
            chars = replace(&chars, "<USER>", |text, at| {
                if KEEP.iter().any(|keep| starts_with(text, at, keep)) { None } else { match_word(text, at, name) }
            });
        }
        chars.into_iter().collect()
    }

    pub fn json(&self, value: &mut Value) {
        match value {
            Value::String(text) => *text = self.text(text),
            Value::Array(items) => items.iter_mut().for_each(|item| self.json(item)),
            Value::Object(map) => map.values_mut().for_each(|item| self.json(item)),
            _ => {}
        }
    }
}

fn replace(text: &[char], tag: &str, find: impl Fn(&[char], usize) -> Option<usize>) -> Vec<char> {
    let mut out = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        match find(text, at) {
            Some(end) if end > at => {
                out.extend(tag.chars());
                at = end;
            }
            _ => {
                out.push(text[at]);
                at += 1;
            }
        }
    }
    out
}

fn starts_with(text: &[char], at: usize, expected: &str) -> bool {
    let boundary = at == 0 || !text[at - 1].is_alphanumeric();
    let mut end = at;
    for c in expected.chars() {
        if text.get(end) != Some(&c) {
            return false;
        }
        end += 1;
    }
    boundary && !text.get(end).is_some_and(|c| c.is_alphanumeric())
}

fn same(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

/// Reads a `%XX` escape.
fn escape(text: &[char], at: usize) -> Option<u8> {
    match text.get(at..at + 3)? {
        ['%', high, low] => Some((high.to_digit(16)? * 16 + low.to_digit(16)?) as u8),
        _ => None,
    }
}

/// One or more separators in any form: `\`, `\\`, `/`, `%5C`, `%2F`.
fn separators(text: &[char], mut at: usize) -> Option<usize> {
    let start = at;
    loop {
        if matches!(text.get(at), Some('\\' | '/')) {
            at += 1;
        } else if matches!(escape(text, at), Some(b'\\' | b'/')) {
            at += 3;
        } else {
            return (at > start).then_some(at);
        }
    }
}

/// One expected character, plain or percent-encoded, ignoring case.
fn character(text: &[char], at: usize, expected: char) -> Option<usize> {
    if text.get(at).is_some_and(|&c| same(c, expected)) {
        return Some(at + 1);
    }
    let mut end = at;
    for byte in expected.encode_utf8(&mut [0; 4]).bytes() {
        if !escape(text, end)?.eq_ignore_ascii_case(&byte) {
            return None;
        }
        end += 3;
    }
    Some(end)
}

fn match_path(text: &[char], at: usize, path: &[char]) -> Option<usize> {
    let mut end = at;
    let mut expected = path.iter().peekable();
    while let Some(&c) = expected.next() {
        if c == '\\' {
            while expected.next_if_eq(&&'\\').is_some() {}
            end = separators(text, end)?;
        } else {
            end = character(text, end, c)?;
        }
    }
    Some(end)
}

/// Any `X:\Users\<name>`, whoever it belongs to.
fn match_any_profile(text: &[char], at: usize) -> Option<usize> {
    let drive = text.get(at).filter(|c| c.is_ascii_alphabetic())?;
    let prefix: Vec<char> = std::iter::once(*drive).chain(":\\Users\\".chars()).collect();
    let start = match_path(text, at, &prefix)?;
    let mut end = start;
    while text.get(end).is_some_and(|c| !c.is_whitespace() && !"\\/\"'<>|".contains(*c))
        && separators(text, end).is_none()
    {
        end += 1;
    }
    (end > start).then_some(end)
}

fn match_word(text: &[char], at: usize, word: &[char]) -> Option<usize> {
    let after_escape = at >= 3 && escape(text, at - 3).is_some();
    if at > 0 && text[at - 1].is_alphanumeric() && !after_escape {
        return None;
    }
    let mut end = at;
    for &c in word {
        if !same(*text.get(end)?, c) {
            return None;
        }
        end += 1;
    }
    (!text.get(end).is_some_and(|c| c.is_alphanumeric())).then_some(end)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn root() -> Redactor {
        Redactor::default().path(Path::new(r"C:\Users\Jane Doe\my repo"), "<ROOT>")
    }

    #[test]
    fn redacts_the_root_in_every_spelling() {
        for (input, expected) in [
            (r"C:\Users\Jane Doe\my repo\a.txt", r"<ROOT>\a.txt"),
            (r"c:\USERS\jane doe\MY REPO\a.txt", r"<ROOT>\a.txt"),
            (r"C:\\Users\\Jane Doe\\my repo\\a.txt", r"<ROOT>\\a.txt"),
            ("C:/Users/Jane Doe/my repo/a.txt", "<ROOT>/a.txt"),
            ("file:///C:/Users/Jane%20Doe/my%20repo/a.txt", "file:///<ROOT>/a.txt"),
            ("FILE:///c:/users/jane%20doe/MY%20repo/a.txt", "FILE:///<ROOT>/a.txt"),
            ("C%3A%5CUsers%5CJane%20Doe%5Cmy%20repo%5Ca", "<ROOT>%5Ca"),
            (r#"open "C:\Users\Jane Doe\my repo""#, r#"open "<ROOT>""#),
        ] {
            assert_eq!(root().text(input), expected);
        }
    }

    #[test]
    fn does_not_match_a_longer_folder_name() {
        let other = Redactor::default().path(Path::new(r"D:\hala"), "<ROOT>");
        assert_eq!(other.text(r"D:\hala2\x D:\hala\x"), r"D:\hala2\x <ROOT>\x");
    }

    #[test]
    fn redacts_other_profiles() {
        let r = Redactor::default();
        assert_eq!(r.text(r"at C:\Users\bob\x"), r"at <USERPROFILE>\x");
        assert_eq!(r.text("d:/users/bob"), "<USERPROFILE>");
        assert_eq!(r.text("'C:\\Users\\BOB~1\\x'"), "'<USERPROFILE>\\x'");
        assert_eq!(r.text("https://example.com/Users/bob"), "https://example.com/Users/bob");
    }

    #[test]
    fn hides_names_as_whole_words_only() {
        let r = Redactor {
            user: Some("hala".chars().collect()),
            computer: Some("DESK-01".chars().collect()),
            ..Redactor::default()
        };
        assert_eq!(r.text("denied for 'Hala' on desk-01"), "denied for '<USER>' on <COMPUTER>");
        assert_eq!(r.text("user:\nhala x%5Chala%5Cy"), "user:\n<USER> x%5C<USER>%5Cy");
        assert_eq!(r.text(r"HalaBrowser\hala-32.png hala-logo.png"), r"HalaBrowser\hala-32.png hala-logo.png");
        assert_eq!(r.text("hala-33.png"), "<USER>-33.png");
    }

    #[test]
    fn redacts_nested_json_and_keeps_its_shape() {
        let mut value = json!({"a": [], "b": [{"p": r"C:\Users\Jane Doe\my repo\x", "n": 1, "z": null}]});
        root().json(&mut value);
        assert_eq!(value, json!({"a": [], "b": [{"p": r"<ROOT>\x", "n": 1, "z": null}]}));
    }
}

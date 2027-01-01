//! Workshop scripts in any language of the game.
//!
//! The client exports a script with its own names: a Chinese client writes `规则` where an English
//! one writes `rule`. [`ScriptNames`] recognizes the language and turns such a script into the
//! English one the parser reads. The languages are data; nothing here knows a particular one.

use std::{
    borrow::Cow,
    collections::{BTreeMap, HashMap, HashSet},
};

use serde::Deserialize;

/// How a script uses a word; it tells two meanings of one localized word apart.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ScriptNameUse {
    /// Opens a block or a list: `rule`, `actions`.
    Block,
    /// Takes arguments: `Health(...)`.
    Call,
    /// Stands alone: `Event Player`, `Team 1`.
    Plain,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
pub struct ScriptName {
    /// The word in the client's language.
    pub name: String,
    pub english: String,
    pub r#use: ScriptNameUse,
}

/// The script words of every language, by locale.
#[derive(Clone, Debug, Default)]
pub struct ScriptNames {
    languages: Vec<Language>,
    /// The English words in lower case. In a script they tell nothing about its language.
    english: HashSet<String>,
}

impl ScriptNames {
    pub fn new(languages: BTreeMap<String, Vec<ScriptName>>) -> Self {
        let english: HashMap<&str, ScriptNameUse> = languages
            .values()
            .flatten()
            .map(|name| (name.english.as_str(), name.r#use))
            .collect();
        Self {
            languages: languages
                .values()
                .map(|names| Language::new(names, &english))
                .collect(),
            english: english.keys().map(|name| name.to_lowercase()).collect(),
        }
    }

    /// `source` in English. Strings, comments, line breaks and the script's own variables stay as
    /// they are, and so does a script without a word of another language.
    pub fn to_english<'a>(&self, source: &'a str) -> Cow<'a, str> {
        let mut best = (0, Cow::Borrowed(source));
        for language in &self.languages {
            let (english, foreign) = language.to_english(source, &self.english);
            if foreign > best.0 {
                best = (foreign, Cow::Owned(english));
            }
        }
        best.1
    }
}

/// The words of one language. Many languages leave part of the words in English, so the English
/// ones are listed too; otherwise a word could match in the middle of an English name.
#[derive(Clone, Debug)]
struct Language {
    /// By first character, the longest name first.
    by_first: HashMap<char, Vec<ScriptName>>,
}

impl Language {
    fn new(names: &[ScriptName], english: &HashMap<&str, ScriptNameUse>) -> Self {
        let mut by_first: HashMap<char, Vec<ScriptName>> = HashMap::new();
        let mut listed = HashSet::new();
        let mut add = |name: &str, english: &str, used| {
            let name = one_quote(name);
            if let Some(first) = name.chars().next() {
                by_first.entry(first).or_default().push(ScriptName {
                    name,
                    english: english.to_owned(),
                    r#use: used,
                });
            }
        };
        for name in names {
            listed.insert(name.name.as_str());
            add(&name.name, &name.english, name.r#use);
        }
        for (name, used) in english {
            if !listed.contains(name) {
                add(name, name, *used);
            }
        }
        for names in by_first.values_mut() {
            names.sort_by_key(|name| std::cmp::Reverse(name.name.len()));
        }
        Self { by_first }
    }

    /// `source` with the names of this language in English, and how many of them are no English
    /// words.
    fn to_english(&self, source: &str, english: &HashSet<String>) -> (String, usize) {
        let mut foreign = 0;
        let own = own_names(source);
        let quoted = one_quote(source);
        let mut out = String::with_capacity(source.len());
        let mut pos = 0;
        while let Some(ch) = source[pos..].chars().next() {
            let len = verbatim_len(&source[pos..]);
            if len > 0 {
                out.push_str(&source[pos..pos + len]);
                pos += len;
                continue;
            }
            if !is_word(ch) && (ch.is_ascii() || !self.by_first.contains_key(&one_quote_char(ch))) {
                out.push(ch);
                pos += ch.len_utf8();
                continue;
            }
            let word = word_len(&source[pos..]).max(ch.len_utf8());
            let after_dot = out.ends_with('.');
            let called = source[pos + word..].trim_start().starts_with('(');
            let is_own = after_dot || (!called && own.contains(&source[pos..pos + word]));
            let len = match self.name_at(&quoted[pos..]) {
                Some(name) if !is_own => {
                    out.push_str(&name.english);
                    foreign += usize::from(!english.contains(&name.name.to_lowercase()));
                    name.name.len()
                }
                _ => {
                    out.push_str(&source[pos..pos + word]);
                    word
                }
            };
            pos += len;
        }
        (out, foreign)
    }

    /// The longest name `rest` starts with, in the meaning that fits what follows it.
    fn name_at(&self, rest: &str) -> Option<&ScriptName> {
        let names = self.by_first.get(&rest.chars().next()?)?;
        let longest = names.iter().find(|name| {
            rest.strip_prefix(name.name.as_str()).is_some_and(|after| {
                let ends_in_word = name.name.chars().next_back().is_some_and(is_word);
                !(ends_in_word && after.chars().next().is_some_and(is_word))
            })
        })?;
        let wanted = match rest[longest.name.len()..].trim_start().chars().next() {
            Some('{' | ':') => ScriptNameUse::Block,
            Some('(') => ScriptNameUse::Call,
            _ => ScriptNameUse::Plain,
        };
        names
            .iter()
            .filter(|name| name.name == longest.name)
            .find(|name| name.r#use == wanted)
            // `rule(` opens a block; a value or an action always has its arguments.
            .or((longest.r#use != ScriptNameUse::Call).then_some(longest))
    }
}

/// Versions of the client disagree on which way the curly quotes around a word face. Both quotes
/// take the same number of bytes, so positions in the text stay.
fn one_quote(text: &str) -> String {
    text.chars().map(one_quote_char).collect()
}

fn one_quote_char(ch: char) -> char {
    if ch == '”' { '“' } else { ch }
}

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn word_len(text: &str) -> usize {
    text.find(|ch| !is_word(ch)).unwrap_or(text.len())
}

/// The length of the string or comment `text` starts with, or 0.
fn verbatim_len(text: &str) -> usize {
    if text.starts_with("//") {
        return text.find('\n').unwrap_or(text.len());
    }
    if let Some(body) = text.strip_prefix("/*") {
        return body.find("*/").map_or(text.len(), |end| end + 4);
    }
    if !text.starts_with('"') {
        return 0;
    }
    let mut escaped = false;
    for (index, ch) in text.char_indices().skip(1) {
        match ch {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return index + 1,
            _ => {}
        }
    }
    text.len()
}

/// The variables and subroutines a script declares, one `0: Name` a line.
fn own_names(source: &str) -> HashSet<&str> {
    source
        .lines()
        .filter_map(|line| {
            let (index, name) = line.split_once(':')?;
            index.trim().parse::<u16>().ok()?;
            let name = name.trim();
            Some(&name[..word_len(name)])
        })
        .filter(|name| !name.is_empty())
        .collect()
}

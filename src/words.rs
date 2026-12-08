//! Word lists, guess checking and hint masks.

use std::sync::OnceLock;

const DEFAULT_LIST: &str = include_str!("../words/en.txt");

/// The built-in word list, parsed once.
pub fn default_words() -> &'static [String] {
    static WORDS: OnceLock<Vec<String>> = OnceLock::new();
    WORDS.get_or_init(|| {
        DEFAULT_LIST
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .map(str::to_string)
            .collect()
    })
}

pub const MIN_WORD_CHARS: usize = 2;
pub const MAX_WORD_CHARS: usize = 32;
pub const MAX_CUSTOM_WORDS: usize = 1000;

/// Parse the host's custom words: comma or newline separated, trimmed,
/// de-duplicated, and limited in length and count.
pub fn parse_custom(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in input.split([',', '\n']) {
        let w: String = clean_text(raw);
        let n = w.chars().count();
        if !(MIN_WORD_CHARS..=MAX_WORD_CHARS).contains(&n) {
            continue;
        }
        if !w.chars().any(char::is_alphanumeric) {
            continue;
        }
        if out.iter().any(|o| normalize(o) == normalize(&w)) {
            continue;
        }
        out.push(w);
        if out.len() >= MAX_CUSTOM_WORDS {
            break;
        }
    }
    out
}

/// Strip control characters and collapse runs of whitespace.
pub fn clean_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if c.is_whitespace() {
            space = true;
            continue;
        }
        if c.is_control() || is_invisible(c) {
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    out
}

fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2064}' | '\u{FEFF}'
    )
}

/// Comparison form of a word or guess: lower case, hyphens as spaces,
/// single spaces, no surrounding space.
pub fn normalize(s: &str) -> String {
    let lowered: String = s
        .chars()
        .map(|c| if c == '-' || c == '_' { ' ' } else { c })
        .flat_map(char::to_lowercase)
        .collect();
    lowered.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Edit distance, used to tell a guesser they are close.
pub fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// True when a wrong guess is one edit away from the word.
pub fn is_close(guess: &str, word: &str) -> bool {
    let g = normalize(guess);
    let w = normalize(word);
    w.chars().count() >= 4 && g != w && levenshtein(&g, &w) == 1
}

/// True when chat text gives the word away (the drawer may not say it).
pub fn contains_word(text: &str, word: &str) -> bool {
    let t: String = normalize(text)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let w: String = normalize(word)
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    !w.is_empty() && t.contains(&w)
}

/// Positions of the characters a hint may reveal (letters and digits).
pub fn hideable_positions(word: &str) -> Vec<usize> {
    word.chars()
        .enumerate()
        .filter(|(_, c)| c.is_alphanumeric())
        .map(|(i, _)| i)
        .collect()
}

/// How many letters may be revealed in total: never more than half.
pub fn max_reveals(word: &str, hints: u32) -> usize {
    (hideable_positions(word).len() / 2).min(hints as usize)
}

/// The word as guessers see it: hidden letters become `_`.
pub fn mask(word: &str, revealed: &[usize]) -> String {
    word.chars()
        .enumerate()
        .map(|(i, c)| {
            if c.is_alphanumeric() && !revealed.contains(&i) {
                '_'
            } else {
                c
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_loads_and_is_clean() {
        let w = default_words();
        assert!(w.len() > 300);
        assert!(w.iter().all(|x| x == &clean_text(x)));
        assert!(w.iter().all(|x| x.chars().count() <= MAX_WORD_CHARS));
    }

    #[test]
    fn normalize_matches_variants() {
        assert_eq!(normalize("  Hot-Dog "), "hot dog");
        assert_eq!(normalize("HOT   dog"), "hot dog");
    }

    #[test]
    fn close_guesses() {
        assert!(!is_close("pengiun", "penguin")); // two edits
        assert!(is_close("penguen", "penguin"));
        assert!(!is_close("penguin", "penguin"));
        assert!(!is_close("cat", "car")); // too short to hint
    }

    #[test]
    fn drawer_cannot_leak() {
        assert!(contains_word("it is a hot dog lol", "hot dog"));
        assert!(contains_word("HOTDOG", "hot dog"));
        assert!(!contains_word("sausage", "hot dog"));
    }

    #[test]
    fn masks() {
        assert_eq!(mask("hot dog", &[]), "___ ___");
        assert_eq!(mask("yo-yo", &[0]), "y_-__");
        assert_eq!(max_reveals("cat", 5), 1);
        assert_eq!(max_reveals("ab", 0), 0);
    }

    #[test]
    fn custom_parsing() {
        let w = parse_custom("cat, Cat ,\n dog,a, ,x\u{200B}yz,  big   ship ");
        assert_eq!(w, vec!["cat", "dog", "xyz", "big ship"]);
    }
}

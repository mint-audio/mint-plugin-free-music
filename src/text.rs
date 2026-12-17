//! Titles and names as people should read them, and comparing them.

use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

/// One tidy line: no HTML entities, no doubly encoded letters, no extra spaces.
pub fn tidy(text: &str) -> String {
    let mut text = repaired(text);
    for (entity, letter) in [("&quot;", "\""), ("&#39;", "'"), ("&#039;", "'"), ("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")] {
        text = text.replace(entity, letter);
    }
    // Some uploaders wrote "\#" for "#".
    text = text.replace('\\', "");
    if !text.contains(' ') {
        text = text.replace('_', " ");
    }
    let shown: String = text.chars().map(|c| if c.is_control() || matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{feff}') { ' ' } else { c }).collect();
    shown.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "IrÃ²i" was "Iròi", before somebody read its UTF-8 as Latin-1.
fn repaired(text: &str) -> String {
    let once = || String::from_utf8(text.chars().map(|c| u8::try_from(c as u32).ok()).collect::<Option<_>>()?).ok();
    if text.contains(['Ã', 'Â']) { once() } else { None }.unwrap_or_else(|| text.to_owned())
}

const UNFIT: [&str; 13] =
    ["porn", "hentai", "lolicon", "loli", "nazi", "wanks", "fetish", "rape", "cum", "incest", "feces", "pussy", "fuck"];

/// Nothing that a family's server shouldn't offer by itself.
pub fn is_fit(text: &str) -> bool {
    !has_any(&UNFIT, &[text])
}

/// What is left of a text when two spellings of it are compared.
pub fn key(text: &str) -> String {
    let mut key = String::new();
    for c in text.nfkd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            key.push(c);
        } else if !matches!(c, '\'' | '’' | '.') && !key.ends_with(' ') && !key.is_empty() {
            key.push(' ');
        }
    }
    key.trim_end().to_owned()
}

pub fn same(one: &str, other: &str) -> bool {
    key(one) == key(other)
}

/// Whether every word of a search is there.
pub fn has_all(words: &[String], texts: &[&str]) -> bool {
    let all = key(&texts.join(" "));
    words.iter().all(|word| all.contains(word.as_str()))
}

pub fn has_any(words: &[&str], texts: &[&str]) -> bool {
    key(&texts.join(" ")).split(' ').any(|word| words.contains(&word))
}

/// Takes `first` and a dash from the front: "Ada - Song" is "Song".
pub fn without_front<'a>(text: &'a str, first: &str) -> Option<&'a str> {
    if first.is_empty() {
        return None;
    }
    let first = key(first);
    let bare = |name: &str| name.strip_prefix("the ").unwrap_or(name).to_owned();
    [" - ", " – ", " — ", ": ", "- ", " -"].into_iter().find_map(|dash| {
        let (front, rest) = text.split_once(dash)?;
        let rest = rest.trim();
        (!rest.is_empty() && (bare(&key(front)) == bare(&first))).then_some(rest)
    })
}

/// Takes the number of a track from the front: "02. Song" is "Song", "99 Balloons" stays.
pub fn without_number(text: &str, track: Option<u32>) -> &str {
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=3).contains(&digits) {
        return text;
    }
    let (number, rest) = text.split_at(digits);
    let marked = rest.trim_start().strip_prefix(['.', ')', '-', '_']).map(str::trim_start);
    let sure = number.starts_with('0') || number.parse().ok() == track;
    match marked {
        Some(rest) if !rest.is_empty() && !rest.starts_with(|c: char| c.is_ascii_digit()) => rest,
        None if sure && rest.starts_with(' ') && !rest.trim().is_empty() => rest.trim(),
        _ => text,
    }
}

/// Takes a label's number from a title, such as "[BadPanda089]" of the item "badpanda089".
pub fn without_tag(text: &str, item: &str) -> String {
    let item = key(item).replace(' ', "");
    let is_tag = |text: &str| {
        let tag = key(text).replace(' ', "");
        tag.len() > 3 && tag.bytes().any(|b| b.is_ascii_digit()) && (item.contains(&tag) || tag.contains(&item))
    };
    let mut left = text.to_owned();
    for (open, close) in [('[', ']'), ('(', ')')] {
        let Some(start) = left.find(open) else { continue };
        let Some(end) = left[start..].find(close).map(|at| start + at) else { continue };
        if is_tag(&left[start + 1..end]) {
            left = format!("{} {}", &left[..start], &left[end + 1..]);
        }
    }
    let left = left.trim();
    let first = left.split(' ').next().unwrap_or_default();
    let rest = left[first.len()..].trim_start();
    let left = if is_tag(first) && !rest.is_empty() { rest } else { left };
    left.trim_matches([' ', '-', '–']).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_become_tidy() {
        assert_eq!(tidy(" Rock &amp; Roll\n  &quot;live&quot; "), "Rock & Roll \"live\"");
        assert_eq!(tidy("IrÃ²i"), "Iròi");
        assert_eq!(tidy("Ã la carte – 3"), "Ã la carte – 3");
        assert_eq!(tidy("the_new_rasputin"), "the new rasputin");
        assert_eq!(key("Beyoncé’s  “Déjà-Vu” (Live!)"), "beyonces deja vu live");
        assert!(has_all(&["josh".into(), "dreamers".into()], &["The Dreamers", "Josh Woodward"]));
        assert!(!has_all(&["josh".into(), "wake".into()], &["The Dreamers", "Josh Woodward"]));
    }

    #[test]
    fn only_whole_words_are_unfit() {
        assert!(is_fit("Document of a Grape Harvest") && !is_fit("Music for PORN!"));
    }

    #[test]
    fn numbers_names_and_tags_go() {
        assert_eq!(without_number("02. Plumy Tale", None), "Plumy Tale");
        assert_eq!(without_number("01.Greek Tragedy", None), "Greek Tragedy");
        assert_eq!(without_number("01 Lullaby", None), "Lullaby");
        assert_eq!(without_number("7 Steps", Some(7)), "Steps");
        for stays in ["99 Balloons", "7 Steps", "1984", "2011 - A Year", "3.14", "12"] {
            assert_eq!(without_number(stays, Some(3)), stays);
        }
        assert_eq!(without_front("Dumbo Gets Mad - Plumy Tale", "dumbo gets mad"), Some("Plumy Tale"));
        assert_eq!(without_front("Dumbo Gets Mad - Plumy Tale", "Dumbo"), None);
        assert_eq!(without_front("Underscore Orkestra - Balancing Act", "The Underscore Orkestra"), Some("Balancing Act"));
        for (text, item, left) in [
            ("The Underscore Orkestra - Balancing Act [BadPanda009]", "badpanda009", "The Underscore Orkestra - Balancing Act"),
            ("Roadkill (aaahh.009)", "Somebody-Roadkillaaahh.009", "Roadkill"),
            ("[SCL129] intouch - Heaven", "SCL129", "intouch - Heaven"),
            ("MNF033 - AFM - Sometimes EP", "MNF033_AFM--Sometimes_EP", "AFM - Sometimes EP"),
            ("Soft & Slow 2 (Vol. 2)", "jamendo-112591", "Soft & Slow 2 (Vol. 2)"),
        ] {
            assert_eq!(without_tag(text, item), left);
        }
    }
}

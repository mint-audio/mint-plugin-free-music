//! Which licences are free enough. Everything that isn't known here is left out.

#[derive(Clone, Debug, PartialEq)]
pub struct Licence {
    pub name: String,
    pub url: String,
}

/// What somebody rightly complained about: the ids of songs and albums, as in the addresses of this
/// program, such as `ia:jamendo-1`, `ia:jamendo-1/01-song.mp3`, `oa:1` or `oa album:1`.
const TAKEN_OUT: &[&str] = &[];

pub fn taken_out(id: &str) -> bool {
    TAKEN_OUT.contains(&id)
}

/// Reads the address of a licence. `commercial`: the server earns money, so "non-commercial" is out.
/// NoDerivatives is always out, because Mint may convert a song; so are the old sampling licences.
pub fn allowed(url: &str, commercial: bool) -> Option<Licence> {
    let url = url.trim().to_ascii_lowercase();
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let path = rest.strip_prefix("www.").unwrap_or(rest).strip_prefix("creativecommons.org/")?;
    let path = path.split(['?', '#']).next()?;
    let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let address = |path: &str| format!("https://creativecommons.org/{path}/");
    match parts[..] {
        ["publicdomain", "zero", "1.0", ..] => Some(Licence { name: "CC0 1.0".into(), url: address("publicdomain/zero/1.0") }),
        ["publicdomain", "mark", "1.0", ..] => Some(Licence { name: "Public domain".into(), url: address("publicdomain/mark/1.0") }),
        ["licenses", "publicdomain", ..] => Some(Licence { name: "Public domain".into(), url: address("licenses/publicdomain") }),
        ["licenses", kind, version, ref more @ ..] => {
            let free = match kind {
                "by" | "by-sa" => true,
                "by-nc" | "by-nc-sa" => !commercial,
                _ => false,
            };
            if !free || !["1.0", "2.0", "2.1", "2.5", "3.0", "4.0"].contains(&version) {
                return None;
            }
            let country = more.first().filter(|text| is_country(text));
            let name = format!("CC {} {version}", kind.to_uppercase());
            Some(match country {
                Some(country) => Licence {
                    name: format!("{name} {}", country.to_uppercase()),
                    url: address(&format!("licenses/{kind}/{version}/{country}")),
                },
                None => Licence { name, url: address(&format!("licenses/{kind}/{version}")) },
            })
        }
        _ => None,
    }
}

fn is_country(text: &str) -> bool {
    matches!(text, "scotland" | "igo") || text.len() == 2 && text.bytes().all(|b| b.is_ascii_lowercase())
}

/// Reads a short code such as `cc-by-nc-sa-3.0-us` or `cc0-1.0`, and gives the address it stands for.
pub fn address_of(code: &str) -> Option<String> {
    if code == "cc0-1.0" {
        return Some("https://creativecommons.org/publicdomain/zero/1.0/".into());
    }
    let code = code.strip_prefix("cc-")?;
    let at = code.find(|c: char| c.is_ascii_digit())?;
    let kind = code[..at].strip_suffix('-')?;
    let (version, country) = code[at..].split_once('-').unwrap_or((&code[at..], ""));
    Some(format!("https://creativecommons.org/licenses/{kind}/{version}/{country}"))
}

/// The first Creative Commons address in a text.
pub fn address_in(text: &str) -> Option<&str> {
    let at = text.find("creativecommons.org/")?;
    let start = text[..at].rfind("http")?;
    let found = text[start..].split(|c: char| c.is_whitespace() || "\"'<>()".contains(c)).next()?;
    Some(found.trim_end_matches(['.', ',', ';']))
}

/// `by-nc-sa` of an address, to compare two statements about the same song.
pub fn kind(licence: &Licence) -> &str {
    licence.url.split('/').nth(4).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_free_licences_are_let_in() {
        let name = |url, commercial| allowed(url, commercial).map(|licence| licence.name);
        for (url, expected) in [
            ("http://creativecommons.org/licenses/by/3.0/", "CC BY 3.0"),
            ("https://www.creativecommons.org/licenses/by-sa/4.0/deed.en", "CC BY-SA 4.0"),
            ("http://creativecommons.org/licenses/by-sa/2.0/de/", "CC BY-SA 2.0 DE"),
            ("http://creativecommons.org/licenses/by/2.5/scotland/", "CC BY 2.5 SCOTLAND"),
            ("http://creativecommons.org/publicdomain/zero/1.0/", "CC0 1.0"),
            ("https://creativecommons.org/publicdomain/mark/1.0/", "Public domain"),
            ("http://creativecommons.org/licenses/publicdomain/", "Public domain"),
        ] {
            assert_eq!(name(url, true).as_deref(), Some(expected), "{url}");
            assert_eq!(name(url, false).as_deref(), Some(expected), "{url}");
        }
        for url in ["http://creativecommons.org/licenses/by-nc/3.0/", "https://creativecommons.org/licenses/by-nc-sa/4.0/"] {
            assert!(name(url, false).is_some() && name(url, true).is_none(), "{url}");
        }
        for url in [
            "",
            "All rights reserved",
            "http://creativecommons.org/licenses/by-nd/3.0/",
            "http://creativecommons.org/licenses/by-nc-nd/3.0/",
            "http://creativecommons.org/licenses/nd-nc/1.0/",
            "http://creativecommons.org/licenses/sampling+/1.0/",
            "http://creativecommons.org/licenses/nc-sampling+/1.0/",
            "http://creativecommons.org/licenses/by/",
            "http://creativecommons.org/licenses/by/9.0/",
            "http://creativecommons.org/",
            "http://creativecommons.org.example/licenses/by/3.0/",
            "http://example.org/creativecommons.org/licenses/by/3.0/",
            "https://www.gnu.org/licenses/gpl-3.0.html",
        ] {
            assert_eq!(name(url, false), None, "{url}");
        }
    }

    #[test]
    fn the_address_is_tidy() {
        let url = |given| allowed(given, false).unwrap().url;
        assert_eq!(url("http://creativecommons.org/licenses/by-nc-sa/3.0/us/legalcode"), "https://creativecommons.org/licenses/by-nc-sa/3.0/us/");
        assert_eq!(url("http://creativecommons.org/licenses/by/3.0/deed.de"), "https://creativecommons.org/licenses/by/3.0/");
    }

    #[test]
    fn codes_and_texts_lead_to_addresses() {
        let name = |code| allowed(&address_of(code)?, false).map(|licence| licence.name);
        assert_eq!(name("cc-by-4.0").as_deref(), Some("CC BY 4.0"));
        assert_eq!(name("cc-by-nc-sa-3.0-us").as_deref(), Some("CC BY-NC-SA 3.0 US"));
        assert_eq!(name("cc0-1.0").as_deref(), Some("CC0 1.0"));
        for code in ["cc-by-nc-nd-4.0", "cc-by-nd-3.0", "LAL-1.3", "cc-by", ""] {
            assert_eq!(name(code), None, "{code}");
        }
        let text = "Attribution 3.0 International: http://creativecommons.org/licenses/by/3.0/. Enjoy";
        assert_eq!(address_in(text), Some("http://creativecommons.org/licenses/by/3.0/"));
        assert_eq!(address_in("(c) 2012 Somebody"), None);
        assert_eq!(kind(&allowed("http://creativecommons.org/licenses/by-nc/3.0/de/", false).unwrap()), "by-nc");
    }
}

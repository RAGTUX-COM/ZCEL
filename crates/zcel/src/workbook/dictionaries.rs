//! The dictionaries the spelling checker reads: the English one zcel comes
//! with, the Hunspell dictionaries the system has, and the user's own words
//! (the custom dictionary), which zcel keeps in a file beside its settings.
//! Office's dictionaries are not looked at.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};

use gpui::SharedString;
use zcel_core::spelling::Dictionary;

use super::recent::config_dir;

/// The code of the dictionary zcel comes with.
pub(super) const OWN: &str = "en_US";

const AFF: &str = include_str!("../../../../assets/dictionaries/en_US/en_US.aff");
const DIC: &str = include_str!("../../../../assets/dictionaries/en_US/en_US.dic");
const MORE: &str = include_str!("../../../../assets/dictionaries/en_US/zcel.txt");

/// A dictionary there is.
pub(super) struct Language {
    /// Its file's name: `en_GB`.
    pub(super) code: String,
    /// "English (United Kingdom)".
    pub(super) name: SharedString,
    /// Its `.aff` file, beside which its `.dic` is; `None` for zcel's own.
    file: Option<PathBuf>,
}

/// The dictionaries there are, zcel's own first and the system's by name.
/// They are looked for once.
pub(super) fn languages() -> &'static [Language] {
    static FOUND: LazyLock<Vec<Language>> = LazyLock::new(|| {
        // Tests have zcel's alone, whatever the machine has.
        let folders = if cfg!(test) { Vec::new() } else { folders() };
        find(&folders)
    });
    &FOUND
}

/// The place in [`languages`] of the dictionary `code`, or of zcel's own.
pub(super) fn place_of(code: &str) -> usize {
    let at = languages().iter().position(|l| l.code == code);
    at.unwrap_or(0)
}

fn find(folders: &[PathBuf]) -> Vec<Language> {
    let mut files = BTreeMap::new();
    for folder in folders {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let aff = entry.path();
            if aff.extension().is_none_or(|e| e != "aff") || !aff.with_extension("dic").is_file() {
                continue;
            }
            let Some(code) = aff.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let code = code.replace('-', "_");
            if code != OWN {
                files.entry(code).or_insert(aff);
            }
        }
    }
    let mut found: Vec<Language> = files
        .into_iter()
        .map(|(code, aff)| Language {
            name: name_of(&code).into(),
            code,
            file: Some(aff),
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    let own = Language {
        code: OWN.to_owned(),
        name: name_of(OWN).into(),
        file: None,
    };
    found.insert(0, own);
    found
}

/// Where Hunspell dictionaries are kept: a folder of the user's own beside
/// zcel's settings, those Linux distributions and macOS use, and
/// LibreOffice's.
fn folders() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    out.extend(config_dir().map(|d| d.join("dictionaries")));
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut office = Vec::new();
    if cfg!(target_os = "windows") {
        for var in ["ProgramFiles", "ProgramFiles(x86)"] {
            let dir = std::env::var_os(var).map(PathBuf::from);
            office.extend(dir.map(|d| d.join("LibreOffice/share/extensions")));
        }
    } else if cfg!(target_os = "macos") {
        out.extend(home.map(|h| h.join("Library/Spelling")));
        out.push("/Library/Spelling".into());
        office.push("/Applications/LibreOffice.app/Contents/Resources/extensions".into());
    } else {
        let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
        let data = data.or_else(|| home.map(|h| h.join(".local/share")));
        out.extend(data.map(|d| d.join("hunspell")));
        out.push("/usr/share/hunspell".into());
        out.push("/usr/share/myspell".into());
        out.push("/usr/share/myspell/dicts".into());
        office.push("/usr/lib/libreoffice/share/extensions".into());
        office.push("/usr/lib64/libreoffice/share/extensions".into());
    }
    for extensions in office {
        for entry in std::fs::read_dir(extensions)
            .into_iter()
            .flatten()
            .flatten()
        {
            if entry.file_name().to_string_lossy().starts_with("dict-") {
                out.push(entry.path());
            }
        }
    }
    out
}

/// The text of a dictionary's file in the encoding its `.aff` names, UTF-8
/// or Latin; `None` in one zcel does not read.
fn decoded(bytes: &[u8], encoding: &str) -> Option<String> {
    match encoding.to_ascii_uppercase().as_str() {
        "UTF-8" => String::from_utf8(bytes.to_vec()).ok(),
        // Hunspell takes files that name none for Latin-1.
        "" | "ISO8859-1" | "ISO-8859-1" => Some(bytes.iter().map(|b| char::from(*b)).collect()),
        "ISO8859-15" | "ISO-8859-15" => Some(
            bytes
                .iter()
                .map(|b| match b {
                    0xA4 => '\u{20ac}',
                    0xA6 => '\u{160}',
                    0xA8 => '\u{161}',
                    0xB4 => '\u{17d}',
                    0xB8 => '\u{17e}',
                    0xBC => '\u{152}',
                    0xBD => '\u{153}',
                    0xBE => '\u{178}',
                    b => char::from(*b),
                })
                .collect(),
        ),
        _ => None,
    }
}

fn read(aff: &Path) -> Result<Dictionary, String> {
    let read = |path: &Path| std::fs::read(path).map_err(|e| e.to_string());
    let (rules, words) = (read(aff)?, read(&aff.with_extension("dic"))?);
    let ascii = String::from_utf8_lossy(&rules);
    let set = ascii
        .lines()
        .find_map(|l| l.trim_start_matches('\u{feff}').strip_prefix("SET "));
    let set = set.unwrap_or_default().trim().to_owned();
    let text = |bytes: &[u8]| {
        decoded(bytes, &set).ok_or_else(|| format!("its encoding ({set}) is not one zcel reads"))
    };
    Dictionary::new(&text(&rules)?, &text(&words)?)
}

/// The dictionary at `place` of [`languages`]. The last one read is kept.
pub(super) fn load(place: usize) -> Result<Arc<Dictionary>, String> {
    static LAST: Mutex<Option<(usize, Arc<Dictionary>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, dictionary)) = &*last
        && *at == place
    {
        return Ok(dictionary.clone());
    }
    let dictionary = match languages().get(place).and_then(|l| l.file.as_deref()) {
        None => Dictionary::new(AFF, DIC).map(|d| d.with_words(MORE)),
        Some(aff) => read(aff),
    };
    let dictionary = Arc::new(dictionary?);
    *last = Some((place, dictionary.clone()));
    Ok(dictionary)
}

fn custom_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("custom.dic"))
}

/// The words of the custom dictionary: a word to a line, in UTF-8.
pub(super) fn custom_words() -> HashSet<String> {
    let text = custom_file().and_then(|f| std::fs::read(f).ok());
    let text = String::from_utf8_lossy(text.as_deref().unwrap_or_default()).into_owned();
    text.trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Adds words to the custom dictionary and takes others out, leaving what
/// another window put there meanwhile.
pub(super) fn change_custom_words(
    add: impl IntoIterator<Item = String>,
    remove: &HashSet<String>,
) -> std::io::Result<()> {
    let Some(file) = custom_file() else {
        return Ok(());
    };
    let mut words = custom_words();
    words.extend(add);
    let mut words: Vec<String> = words.into_iter().filter(|w| !remove.contains(w)).collect();
    words.sort_by_cached_key(|w| (w.to_lowercase(), w.clone()));
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(
        file,
        words.iter().map(|w| format!("{w}\n")).collect::<String>(),
    )
}

/// "English (United Kingdom)" for `en_GB`; a code unknown stands as it is.
fn name_of(code: &str) -> String {
    let mut parts = code.split('_');
    let language = parts.next().unwrap_or_default();
    let Some((_, name)) = LANGUAGES.iter().find(|(c, _)| *c == language) else {
        return code.to_owned();
    };
    let rest: Vec<&str> = parts
        .map(|part| {
            let found = COUNTRIES.iter().find(|(c, _)| *c == part);
            found.map_or(part, |(_, name)| name)
        })
        .collect();
    if rest.is_empty() {
        (*name).to_owned()
    } else {
        format!("{name} ({})", rest.join(", "))
    }
}

const LANGUAGES: [(&str, &str); 62] = [
    ("af", "Afrikaans"),
    ("an", "Aragonese"),
    ("ar", "Arabic"),
    ("be", "Belarusian"),
    ("bg", "Bulgarian"),
    ("bn", "Bangla"),
    ("br", "Breton"),
    ("bs", "Bosnian"),
    ("ca", "Catalan"),
    ("cs", "Czech"),
    ("cy", "Welsh"),
    ("da", "Danish"),
    ("de", "German"),
    ("el", "Greek"),
    ("en", "English"),
    ("eo", "Esperanto"),
    ("es", "Spanish"),
    ("et", "Estonian"),
    ("eu", "Basque"),
    ("fa", "Persian"),
    ("fr", "French"),
    ("ga", "Irish"),
    ("gd", "Scottish Gaelic"),
    ("gl", "Galician"),
    ("gu", "Gujarati"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("hr", "Croatian"),
    ("hu", "Hungarian"),
    ("hy", "Armenian"),
    ("id", "Indonesian"),
    ("is", "Icelandic"),
    ("it", "Italian"),
    ("kk", "Kazakh"),
    ("ko", "Korean"),
    ("la", "Latin"),
    ("lb", "Luxembourgish"),
    ("lt", "Lithuanian"),
    ("lv", "Latvian"),
    ("mk", "Macedonian"),
    ("mn", "Mongolian"),
    ("nb", "Norwegian Bokm\u{e5}l"),
    ("ne", "Nepali"),
    ("nl", "Dutch"),
    ("nn", "Norwegian Nynorsk"),
    ("oc", "Occitan"),
    ("pl", "Polish"),
    ("pt", "Portuguese"),
    ("ro", "Romanian"),
    ("ru", "Russian"),
    ("si", "Sinhala"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("sq", "Albanian"),
    ("sr", "Serbian"),
    ("sv", "Swedish"),
    ("sw", "Swahili"),
    ("te", "Telugu"),
    ("th", "Thai"),
    ("tr", "Turkish"),
    ("uk", "Ukrainian"),
    ("vi", "Vietnamese"),
];

const COUNTRIES: [(&str, &str); 44] = [
    ("AR", "Argentina"),
    ("AT", "Austria"),
    ("AU", "Australia"),
    ("BE", "Belgium"),
    ("BR", "Brazil"),
    ("CA", "Canada"),
    ("CH", "Switzerland"),
    ("CL", "Chile"),
    ("CO", "Colombia"),
    ("CZ", "Czechia"),
    ("DE", "Germany"),
    ("DK", "Denmark"),
    ("EE", "Estonia"),
    ("ES", "Spain"),
    ("FR", "France"),
    ("GB", "United Kingdom"),
    ("GR", "Greece"),
    ("HR", "Croatia"),
    ("HU", "Hungary"),
    ("IE", "Ireland"),
    ("IL", "Israel"),
    ("IN", "India"),
    ("IT", "Italy"),
    ("LT", "Lithuania"),
    ("LU", "Luxembourg"),
    ("LV", "Latvia"),
    ("MX", "Mexico"),
    ("NL", "Netherlands"),
    ("NO", "Norway"),
    ("NZ", "New Zealand"),
    ("PE", "Peru"),
    ("PL", "Poland"),
    ("PT", "Portugal"),
    ("RO", "Romania"),
    ("RS", "Serbia"),
    ("RU", "Russia"),
    ("SE", "Sweden"),
    ("SI", "Slovenia"),
    ("SK", "Slovakia"),
    ("TR", "T\u{fc}rkiye"),
    ("UA", "Ukraine"),
    ("US", "United States"),
    ("VE", "Venezuela"),
    ("ZA", "South Africa"),
];

#[cfg(test)]
mod tests {
    use zcel_core::spelling::{Speller, SpellingOptions};

    use super::*;

    #[test]
    fn dictionaries_of_the_system_are_found_and_read() {
        let folder = std::env::temp_dir().join(format!("zcel-hunspell-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, bytes: &[u8]| std::fs::write(folder.join(name), bytes).unwrap();
        write("de_DE.aff", b"SET ISO8859-1\n");
        write("de_DE.dic", b"2\nStra\xDFe\nM\xFCller\n");
        write("en-GB.aff", b"SET UTF-8\n");
        write("en-GB.dic", b"1\ncolour\n");
        write("pl_PL.aff", b"SET KOI8-R\n");
        write("pl_PL.dic", b"1\nx\n");
        // One without its words, and one zcel has.
        write("fr_FR.aff", b"SET UTF-8\n");
        write("en_US.aff", b"SET UTF-8\n");
        write("en_US.dic", b"1\nx\n");
        let found = find(&[folder.join("none"), folder.clone()]);
        let names: Vec<&str> = found.iter().map(|l| l.name.as_ref()).collect();
        assert_eq!(
            names,
            [
                "English (United States)",
                "English (United Kingdom)",
                "German (Germany)",
                "Polish (Poland)"
            ]
        );
        assert!(found[0].file.is_none());
        let german = read(found[2].file.as_deref().unwrap()).unwrap();
        let mut speller =
            Speller::new(Arc::new(german), SpellingOptions::default(), HashSet::new());
        assert!(speller.is_right("Stra\u{df}e M\u{fc}ller"));
        assert!(!speller.is_right("Strasse"));
        let refused = read(found[3].file.as_deref().unwrap()).unwrap_err();
        assert!(refused.contains("KOI8-R"), "{refused}");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn codes_are_named() {
        assert_eq!(name_of("sv"), "Swedish");
        assert_eq!(name_of("pt_BR"), "Portuguese (Brazil)");
        assert_eq!(name_of("de_DE_frami"), "German (Germany, frami)");
        assert_eq!(name_of("tlh"), "tlh");
    }

    #[test]
    fn the_custom_dictionary_is_kept() {
        let words = ["zcelword", "Abcxqz"].map(str::to_owned);
        change_custom_words(words.clone(), &HashSet::new()).unwrap();
        let kept = custom_words();
        assert!(words.iter().all(|w| kept.contains(w)));
        change_custom_words([], &HashSet::from(words)).unwrap();
        assert!(!custom_words().contains("zcelword"));
    }
}

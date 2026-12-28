//! A theme in a package: the theme part of a workbook with the pictures
//! its effects fill with, theme files (`.thmx`), which hold a theme part
//! of their own, and the files a set of colours or fonts is kept in.

use std::path::Path;
use std::sync::Arc;

use zcel_core::{Picture, Theme, ThemeColors, ThemeFonts};

use super::slicers::dir_of;
use super::*;
use crate::theme;

const IMAGE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
const THEME_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme";
const DOCUMENT_REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
const MANAGER: &str = "theme/theme/themeManager.xml";
const MANAGER_TYPE: &str = "application/vnd.openxmlformats-officedocument.themeManager+xml";
const FILE_THEME: &str = "theme/theme/theme1.xml";
const THEME_TYPE: &str = "application/vnd.openxmlformats-officedocument.theme+xml";
const RELS_TYPE: &str = "application/vnd.openxmlformats-package.relationships+xml";
const PROLOG: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const DRAWINGML: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";

/// The pictures of the theme part `part`, by relationship, `bytes` giving
/// what an entry holds.
fn picture_of(
    rels: Option<&Rels>,
    part: &str,
    id: &str,
    bytes: impl FnOnce(&str) -> Option<Vec<u8>>,
) -> Option<Arc<Picture>> {
    let rel = rels?.by_id(id).filter(|r| !r.external)?;
    let name = rel.part(dir_of(part));
    let extension = name.rsplit_once('.').map(|(_, e)| e.to_owned());
    Picture::from_bytes(bytes(&name)?, extension.as_deref()).map(Arc::new)
}

/// The theme of the part `part` of `archive`, with its pictures.
pub(crate) fn read(archive: &Archive, part: &str) -> Option<Theme> {
    let xml = archive.read_entry(part)?;
    let rels = archive
        .read_entry(&rels_part(part))
        .as_deref()
        .and_then(Rels::parse);
    Some(theme::read_with(&xml, &mut |id| {
        picture_of(rels.as_ref(), part, id, |name| {
            archive.stream(name, |r| {
                let mut bytes = Vec::new();
                r.read_to_end(&mut bytes).ok().map(|_| bytes)
            })?
        })
    }))
}

/// `package` with its theme part saying `theme`, when it says another.
pub(crate) fn apply(package: Vec<u8>, theme: &Theme) -> Result<Vec<u8>, Error> {
    let mut zip = ZipArchive::new(Cursor::new(&package[..])).map_err(zip_error)?;
    let Some(xml) = text(&mut zip, THEME) else {
        return Ok(package);
    };
    let rels_name = rels_part(THEME);
    let rels = text(&mut zip, &rels_name).as_deref().and_then(Rels::parse);
    let was = theme::read_with(&xml, &mut |id| {
        picture_of(rels.as_ref(), THEME, id, |name| {
            bytes_of(&mut zip, name).ok()
        })
    });
    if was.is_same(theme) {
        return Ok(package);
    }
    let mut theme = theme.clone();
    let mut replaced = HashMap::new();
    let mut added = Vec::new();
    let mut removed = HashSet::new();
    let moved = !was.effects.is_same(&theme.effects) && theme.effects.scheme.is_some();
    if moved && !(was.effects.pictures.is_empty() && theme.effects.pictures.is_empty()) {
        let mut rels = rels.unwrap_or_else(Rels::empty);
        let mut types = Types::parse(&required(&mut zip, CONTENT_TYPES)?)
            .ok_or_else(|| malformed(CONTENT_TYPES))?;
        let names = entry_names(&mut zip)?;
        // The pictures of the effects there were go, with their parts
        // unless something else shows them.
        for (id, _) in &was.effects.pictures {
            let part = rels.by_id(id).map(|r| r.part(dir_of(THEME)));
            rels.remove(|r| r.id == *id);
            if let Some(part) = part.filter(|p| !is_named(&mut zip, &names, p, &rels_name)) {
                types.remove_part(&part);
                removed.insert(part);
            }
        }
        let mut taken: HashSet<String> = names.into_iter().collect();
        let pictures = std::mem::take(&mut theme.effects.pictures);
        for (id, picture) in pictures {
            let extension = picture.format.extension();
            let part = (1..)
                .map(|n| format!("xl/media/image{n}.{extension}"))
                .find(|p| !super::is_taken(&taken, p))
                .expect("there is always a further number");
            taken.insert(part.clone());
            let id = if rels.by_id(&id).is_none() {
                id
            } else {
                // Another relationship of the part has the id.
                let fresh = rels.fresh_id();
                let named = |id: &str| format!(":embed=\"{id}\"");
                let scheme = theme.effects.scheme.as_deref().unwrap_or_default();
                let scheme = scheme.replace(&named(&id), &named(&fresh));
                theme.effects.scheme = Some(scheme.into());
                fresh
            };
            rels.add(&id, IMAGE_REL, &format!("../{}", &part["xl/".len()..]));
            if types.type_of(&part).is_none() {
                types.add_default(extension, picture.format.mime());
            }
            added.push((part, picture.bytes.to_vec()));
        }
        if rels.doc.children.is_empty() {
            removed.insert(rels_name);
        } else {
            replaced.insert(rels_name, rels.to_xml().into_bytes());
        }
        replaced.insert(CONTENT_TYPES.to_owned(), types.to_xml().into_bytes());
    }
    let xml = theme::rewritten(&xml, &theme);
    replaced.insert(THEME.to_owned(), xml.into_bytes());
    rewrite_zip(&mut zip, replaced, &removed, added)
}

/// Whether a relationship in the package names `part`, but for those of
/// `except`.
fn is_named(zip: &mut Zip<'_>, names: &[String], part: &str, except: &str) -> bool {
    let file = part.rsplit('/').next().unwrap_or(part);
    let mut rels = names
        .iter()
        .filter(|n| n.ends_with(".rels") && *n != except);
    rels.any(|n| text(zip, n).is_some_and(|xml| xml.contains(file)))
}

fn no_theme() -> Error {
    Error::Corrupt("the file holds no theme".to_owned())
}

/// The theme of the file at `path`: a theme file, or a workbook, document
/// or presentation in a theme.
pub fn read_theme(path: &Path) -> Result<Theme, Error> {
    let archive = Archive::open(path)?;
    let rels = |part: &str| {
        let xml = archive.read_entry(&rels_part(part))?;
        Rels::parse(&xml)
    };
    // The package names its document, a theme manager in a theme file,
    // and that names its theme.
    let of = |rels: &Rels, dir: &str, kind: &str| {
        let kind = kind.rsplit('/').next().unwrap_or(kind);
        let named = |r: &Rel| !r.external && r.kind.rsplit('/').next() == Some(kind);
        rels.all().iter().find(|r| named(r)).map(|r| r.part(dir))
    };
    let found = archive
        .read_entry("_rels/.rels")
        .and_then(|xml| Rels::parse(&xml))
        .and_then(|root| of(&root, "", DOCUMENT_REL))
        .and_then(|document| of(&rels(&document)?, dir_of(&document), THEME_REL))
        .and_then(|part| {
            let xml = archive.read_entry(&part)?;
            // Its text goes into workbooks, so it must be whole.
            let whole = Doc::parse(&xml).is_some_and(|d| d.root.name == "a:theme");
            let theme = whole.then(|| read(&archive, &part)).flatten()?;
            (theme.effects.scheme.is_some() && theme.fonts.scheme.is_some()).then_some(theme)
        });
    archive.check()?;
    found.ok_or_else(no_theme)
}

/// Writes `theme` to `path` as a theme file (`.thmx`), without the
/// pictures of itself that Office's have.
pub fn write_theme(theme: &Theme, path: &Path) -> Result<(), Error> {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut put = |name: &str, bytes: &[u8]| -> Result<(), Error> {
        zip.start_file(name, SimpleFileOptions::default())
            .map_err(zip_error)?;
        Ok(zip.write_all(bytes)?)
    };
    let mut types = Types {
        doc: Doc {
            prolog: PROLOG.to_owned(),
            root: Tag {
                name: "Types".to_owned(),
                attrs: vec![(
                    "xmlns".to_owned(),
                    "http://schemas.openxmlformats.org/package/2006/content-types".to_owned(),
                )],
            },
            children: Vec::new(),
        },
    };
    types.add_default("rels", RELS_TYPE);
    types.add_default("xml", "application/xml");
    let mut pictures = Rels::empty();
    let mut parts = Vec::new();
    for (i, (id, picture)) in theme.effects.pictures.iter().enumerate() {
        let extension = picture.format.extension();
        let part = format!("theme/media/image{}.{extension}", i + 1);
        if types.type_of(&part).is_none() {
            types.add_default(extension, picture.format.mime());
        }
        pictures.add(id, IMAGE_REL, &format!("../{}", &part["theme/".len()..]));
        parts.push((part, &picture.bytes));
    }
    types.add_override(MANAGER, MANAGER_TYPE);
    types.add_override(FILE_THEME, THEME_TYPE);
    let one = |kind: &str, target: &str| {
        let mut rels = Rels::empty();
        rels.add("rId1", kind, target);
        rels.to_xml()
    };
    put(CONTENT_TYPES, types.to_xml().as_bytes())?;
    put("_rels/.rels", one(DOCUMENT_REL, MANAGER).as_bytes())?;
    let manager = format!(r#"{PROLOG}<a:themeManager xmlns:a="{DRAWINGML}"/>"#);
    put(MANAGER, manager.as_bytes())?;
    put(&rels_part(MANAGER), one(THEME_REL, "theme1.xml").as_bytes())?;
    put(FILE_THEME, theme::part(theme).as_bytes())?;
    if !parts.is_empty() {
        put(&rels_part(FILE_THEME), pictures.to_xml().as_bytes())?;
    }
    for (part, bytes) in parts {
        put(&part, bytes)?;
    }
    let bytes = zip.finish().map_err(zip_error)?.into_inner();
    crate::replace_file(path, &bytes)
}

/// The text of the file of a set at `path`, whose root is `root`.
fn set_file(path: &Path, root: &str) -> Result<String, Error> {
    let xml = std::fs::read_to_string(path)?;
    let whole = Doc::parse(&xml).is_some_and(|d| d.root.name == root);
    if whole { Ok(xml) } else { Err(no_theme()) }
}

/// `scheme`, an element of DrawingML's, as a file of its own.
fn alone(scheme: &str) -> String {
    let name = scheme.find([' ', '>']).unwrap_or(scheme.len());
    let (open, rest) = scheme.split_at(name);
    format!(r#"{PROLOG}{open} xmlns:a="{DRAWINGML}"{rest}"#)
}

/// The set of colours kept in the file at `path`, as Excel keeps those
/// Customize Colors makes.
pub fn read_colors(path: &Path) -> Result<ThemeColors, Error> {
    let xml = set_file(path, "a:clrScheme")?;
    theme::colors_of(&xml).ok_or_else(no_theme)
}

pub fn write_colors(colors: &ThemeColors, path: &Path) -> Result<(), Error> {
    crate::replace_file(path, alone(&theme::color_scheme(colors)).as_bytes())
}

/// The pair of fonts kept in the file at `path`, as Excel keeps those
/// Customize Fonts makes.
pub fn read_fonts(path: &Path) -> Result<ThemeFonts, Error> {
    let xml = set_file(path, "a:fontScheme")?;
    let fonts = theme::fonts_of(&xml).ok_or_else(no_theme)?;
    let scheme = theme::element(&xml, "a:fontScheme").ok_or_else(no_theme)?;
    let declared = format!(r#" xmlns:a="{DRAWINGML}""#);
    Ok(ThemeFonts {
        scheme: Some(scheme.replacen(&declared, "", 1).into()),
        ..fonts
    })
}

pub fn write_fonts(fonts: &ThemeFonts, path: &Path) -> Result<(), Error> {
    let known = |f: &ThemeFonts| f.scheme.clone();
    let scheme = known(fonts)
        .or_else(|| known(&theme::own_fonts(&fonts.name, &fonts.major, &fonts.minor)))
        .unwrap_or_default();
    crate::replace_file(path, alone(&scheme).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(end: u8) -> Arc<Picture> {
        let bytes = [b"\x89PNG\r\n\x1a\n", &[end][..]].concat();
        Arc::new(Picture::from_bytes(bytes, None).unwrap())
    }

    /// A theme whose third background fills with `picture`.
    fn pictured(picture: Arc<Picture>) -> Theme {
        let mut theme = theme::preset(5).unwrap();
        let blip = r#"<a:blipFill><a:blip xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:embed="rId1"/><a:stretch/></a:blipFill></a:bgFillStyleLst>"#;
        let scheme = theme.effects.scheme.as_ref().unwrap();
        let scheme = scheme.replace("</a:bgFillStyleLst>", blip);
        theme.effects.scheme = Some(scheme.into());
        theme.effects.pictures = vec![("rId1".to_owned(), picture)];
        theme
    }

    fn package() -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let types = r#"<Types><Default Extension="xml" ContentType="application/xml"/></Types>"#;
        for (name, text) in [(CONTENT_TYPES, types), (THEME, OFFICE_2013_THEME)] {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn names(package: &[u8]) -> Vec<String> {
        entry_names(&mut ZipArchive::new(Cursor::new(package)).unwrap()).unwrap()
    }

    fn read_back(package: &[u8]) -> Theme {
        read(&Archive::from_bytes(package.to_vec()).unwrap(), THEME).unwrap()
    }

    #[test]
    fn the_pictures_of_a_theme_go_in_and_out_with_it() {
        let ion = pictured(picture(1));
        let with = apply(package(), &ion).unwrap();
        assert_eq!(read_back(&with), ion);
        assert!(names(&with).contains(&"xl/media/image1.png".to_owned()));
        // The theme it has already leaves the package as it is.
        assert_eq!(apply(with.clone(), &ion).unwrap(), with);
        // Another picture takes the place of the first.
        let other = pictured(picture(2));
        let changed = apply(with.clone(), &other).unwrap();
        assert_eq!(read_back(&changed), other);
        let media = names(&changed);
        assert_eq!(media.iter().filter(|n| n.contains("media")).count(), 1);
        // A theme without pictures leaves none behind.
        let plain = theme::preset(2).unwrap();
        let without = apply(with, &plain).unwrap();
        assert_eq!(read_back(&without), plain);
        assert_eq!(names(&without), [CONTENT_TYPES, THEME]);
    }

    #[test]
    fn a_theme_file_and_the_files_of_sets_give_back_what_was_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mine.thmx");
        let mut ion = pictured(picture(1));
        ion.name = "R&D \"blue\"".to_owned();
        write_theme(&ion, &path).unwrap();
        assert_eq!(read_theme(&path).unwrap(), ion);
        // A theme known by its names only is written whole.
        write_theme(&Theme::office_2013(), &path).unwrap();
        let whole = read_theme(&path).unwrap();
        assert!(whole.is_same(&Theme::office_2013()) && whole.rest.is_some());

        let path = dir.path().join("mine.xml");
        let colors = ThemeColors {
            name: "R&D".to_owned(),
            ..ion.colors
        };
        write_colors(&colors, &path).unwrap();
        assert_eq!(read_colors(&path).unwrap(), colors);
        assert!(read_fonts(&path).is_err() && read_theme(&path).is_err());
        let fonts = theme::own_fonts("R&D", "Georgia", "Verdana");
        write_fonts(&fonts, &path).unwrap();
        assert_eq!(read_fonts(&path).unwrap(), fonts);
        assert!(read_colors(&path).is_err());
    }
}

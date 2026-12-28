//! The VBA project of an .xls workbook: a storage of its compound file
//! that holds what is in the `xl/vbaProject.bin` of a package, itself a
//! compound file ([MS-OVBA] 2.2.1). It is carried from one to the other
//! byte by byte, neither read nor run.
//!
//! The signature of the project is over the project alone, so it holds
//! where the project goes unchanged. In a package it is a part, and in an
//! .xls one of the document's properties ([MS-OSHARED] 2.3.2) with the same
//! bytes after its length.

use std::io::{self, Cursor, Read, Seek, Write};

use cfb::CompoundFile;

use super::super::reader::Bytes;

/// The storage the project is in.
pub(super) const STORAGE: &str = "/_VBA_PROJECT_CUR";

/// The most storages and streams a project may have: some for each module
/// and form, of which Excel has at most a few thousand.
const MOST_ENTRIES: usize = 1 << 13;
/// How deep they may be in one another: a form's parts have storages of
/// their own.
const MOST_DEEP: usize = 16;

/// The project in `file` of `size` bytes, as the compound file it is in a
/// package; `None` for a storage that holds none.
pub(super) fn project<F: Read + Seek>(file: &mut CompoundFile<F>, size: usize) -> Option<Vec<u8>> {
    if !is_project(file, STORAGE) {
        return None;
    }
    let to = CompoundFile::create_with_version(cfb::Version::V3, Cursor::new(Vec::new()));
    let mut to = to.ok()?;
    let mut room = Room::new(size);
    copy(file, STORAGE, &mut to, "", &mut room, 0).ok()?;
    to.flush().ok()?;
    Some(to.into_inner().into_inner())
}

/// A compound file in memory.
pub(super) type InMemory = CompoundFile<Cursor<Vec<u8>>>;

/// The project that is a package's part, all of it; `None` for a part that
/// is none.
pub(super) fn of_part(part: &[u8]) -> Option<InMemory> {
    let mut from = CompoundFile::open(Cursor::new(part)).ok()?;
    if !is_project(&from, "") {
        return None;
    }
    let mut whole = CompoundFile::create(Cursor::new(Vec::new())).ok()?;
    copy(
        &mut from,
        "/",
        &mut whole,
        "",
        &mut Room::new(part.len()),
        0,
    )
    .ok()?;
    Some(whole)
}

/// Puts the `project` into the .xls `to`.
pub(super) fn put(project: &mut InMemory, to: &mut InMemory) -> io::Result<()> {
    to.create_storage(STORAGE)?;
    copy(project, "/", to, STORAGE, &mut Room::new(usize::MAX), 0)
}

/// Whether the .xls `bytes` hold a project.
pub(crate) fn has_project(bytes: &[u8]) -> bool {
    CompoundFile::open(Cursor::new(bytes)).is_ok_and(|file| is_project(&file, STORAGE))
}

/// Whether what every project has is there: its list of modules, and what
/// it says of itself.
fn is_project<F>(file: &CompoundFile<F>, storage: &str) -> bool {
    file.is_stream(format!("{storage}/VBA/dir")) && file.is_stream(format!("{storage}/PROJECT"))
}

/// What is left of what a project may be.
struct Room {
    entries: usize,
    bytes: u64,
}

impl Room {
    /// For a project in a file of `size` bytes, no more of which can be in
    /// its streams unless they share some.
    fn new(size: usize) -> Self {
        Self {
            entries: MOST_ENTRIES,
            bytes: size as u64,
        }
    }
}

/// Copies what is in the storage `from` to the storage `to`.
fn copy<A: Read + Seek, B: Read + Write + Seek>(
    source: &mut CompoundFile<A>,
    from: &str,
    target: &mut CompoundFile<B>,
    to: &str,
    room: &mut Room,
    depth: usize,
) -> io::Result<()> {
    let refused = || io::Error::other("no project of macros is like this");
    if depth > MOST_DEEP {
        return Err(refused());
    }
    // What the storage says of itself, the forms' designers among it.
    let own = source.entry(from)?;
    let named = if to.is_empty() { "/" } else { to };
    target.set_storage_clsid(named, *own.clsid())?;
    if to.is_empty() {
        // The root of a file has no times of its own.
    } else {
        target.set_created_time(to, own.created())?;
        target.set_modified_time(to, own.modified())?;
    }
    let entries: Vec<cfb::Entry> = source
        .read_storage(from)?
        .take(room.entries.saturating_add(1))
        .collect();
    room.entries = (room.entries)
        .checked_sub(entries.len())
        .ok_or_else(refused)?;
    for entry in entries {
        let name = entry.name();
        if name.contains(['/', '\\', ':', '!']) || matches!(name, "" | "." | "..") {
            return Err(refused());
        }
        let old = format!("{}/{name}", from.trim_end_matches('/'));
        let new = format!("{to}/{name}");
        if entry.is_storage() {
            target.create_storage(&new)?;
            copy(source, &old, target, &new, room, depth + 1)?;
            continue;
        }
        room.bytes = room.bytes.checked_sub(entry.len()).ok_or_else(refused)?;
        let mut data = Vec::new();
        source.open_stream(&old)?.read_to_end(&mut data)?;
        target.create_new_stream(&new)?.write_all(&data)?;
    }
    Ok(())
}

/// The bytes between the start of what an .xls has of a signature and where
/// a package's part starts: the length, and where the rest is.
const HEAD: usize = 8;

/// A package's signature part, of the property an .xls has it in.
pub(super) fn signature(property: &[u8]) -> Option<Vec<u8>> {
    let mut r = Bytes(property);
    let size = r.u32()? as usize;
    let mut r = Bytes(r.take(size)?);
    let size = r.u32()? as usize;
    if r.u32()? as usize != HEAD {
        return None;
    }
    let part = r.take(size)?;
    is_signature(part).then(|| part.to_vec())
}

/// The property an .xls has the signature `part` of a package in.
pub(super) fn signature_property(part: &[u8]) -> Option<Vec<u8>> {
    if !is_signature(part) {
        return None;
    }
    let size = u32::try_from(part.len().next_multiple_of(4)).ok()?;
    let mut out = size.checked_add(HEAD as u32)?.to_le_bytes().to_vec();
    out.extend(size.to_le_bytes());
    out.extend((HEAD as u32).to_le_bytes());
    out.extend(part);
    out.resize(4 + HEAD + size as usize, 0);
    Some(out)
}

/// Whether the signature and its certificates are where the part says.
fn is_signature(part: &[u8]) -> bool {
    let within = |r: &mut Bytes| {
        let (size, at) = (r.u32()? as usize, r.u32()? as usize);
        let start = at.checked_sub(HEAD)?;
        (size > 0 && part.get(start..start.checked_add(size)?).is_some()).then_some(())
    };
    let mut r = Bytes(part);
    within(&mut r).and_then(|()| within(&mut r)).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROJECT: &[u8] = include_bytes!("../../../examples/data/vbaProject.bin");

    fn blank() -> InMemory {
        CompoundFile::create_with_version(cfb::Version::V3, Cursor::new(Vec::new())).unwrap()
    }

    /// Every stream with its bytes.
    fn streams(file: &[u8], storage: &str) -> Vec<(String, Vec<u8>)> {
        let mut file = CompoundFile::open(Cursor::new(file)).unwrap();
        let entries: Vec<_> = file.walk_storage(storage).unwrap().collect();
        let mut out = Vec::new();
        for entry in entries.iter().filter(|e| e.is_stream()) {
            let mut data = Vec::new();
            let mut stream = file.open_stream(entry.path()).unwrap();
            stream.read_to_end(&mut data).unwrap();
            let path = entry.path().to_string_lossy().replace('\\', "/");
            let path = path.strip_prefix(storage).unwrap();
            out.push((path.trim_start_matches('/').to_owned(), data));
        }
        out
    }

    #[test]
    fn a_project_goes_there_and_back() {
        let mut file = blank();
        put(&mut of_part(PROJECT).unwrap(), &mut file).unwrap();
        file.flush().unwrap();
        let bytes = file.into_inner().into_inner();
        assert!(has_project(&bytes));
        let all = streams(PROJECT, "/");
        assert!(all.len() > 4);
        assert_eq!(streams(&bytes, STORAGE), all);
        let mut file = CompoundFile::open(Cursor::new(&bytes[..])).unwrap();
        let back = project(&mut file, bytes.len()).unwrap();
        assert_eq!(streams(&back, "/"), all);
        // It is the same however often it goes.
        let mut file = blank();
        put(&mut of_part(&back).unwrap(), &mut file).unwrap();
        file.flush().unwrap();
        assert_eq!(file.into_inner().into_inner(), bytes);
    }

    #[test]
    fn what_is_no_project_is_refused() {
        for bytes in [&b"macros"[..], &[], &blank().into_inner().into_inner()] {
            assert!(of_part(bytes).is_none());
        }
        // One of storages in storages is none, nor one of too many.
        let deep = |file: &mut InMemory| {
            file.create_storage_all("/A".repeat(MOST_DEEP + 2)).unwrap();
        };
        let many = |file: &mut InMemory| {
            for i in 0..=MOST_ENTRIES {
                file.create_stream(format!("/{i}")).unwrap();
            }
        };
        for more in [&deep as &dyn Fn(&mut _), &many] {
            let mut file = blank();
            file.create_storage("/VBA").unwrap();
            file.create_stream("/VBA/dir").unwrap();
            file.create_stream("/PROJECT").unwrap();
            more(&mut file);
            file.flush().unwrap();
            let bytes = file.into_inner().into_inner();
            assert!(is_project(
                &CompoundFile::open(Cursor::new(&bytes[..])).unwrap(),
                ""
            ));
            assert!(of_part(&bytes).is_none());
        }
    }

    /// Files damaged anywhere are read or refused.
    #[test]
    fn a_damaged_project_does_not_panic() {
        let mut file = blank();
        put(&mut of_part(PROJECT).unwrap(), &mut file).unwrap();
        file.flush().unwrap();
        let bytes = file.into_inner().into_inner();
        for at in (0..bytes.len()).step_by(37) {
            let mut bytes = bytes.clone();
            bytes[at] ^= 0xFF;
            if let Ok(mut file) = CompoundFile::open(Cursor::new(&bytes[..])) {
                let _ = project(&mut file, bytes.len());
            }
        }
        for end in (0..bytes.len()).step_by(499) {
            let _ = has_project(&bytes[..end]);
        }
    }

    #[test]
    fn a_signature_is_the_same_bytes_in_both() {
        // Two bytes signed, and one of certificates.
        let mut part = Vec::new();
        for value in [2_u32, 44, 1, 46, 0, 47, 0, 0, 49] {
            part.extend(value.to_le_bytes());
        }
        part.extend([1, 2, 3, 0, 0, 0, 0]);
        let property = signature_property(&part).unwrap();
        assert_eq!(property[..12], [52, 0, 0, 0, 44, 0, 0, 0, 8, 0, 0, 0]);
        let mut padded = part.clone();
        padded.push(0);
        assert_eq!(signature(&property).unwrap(), padded);
        assert_eq!(signature_property(&padded).unwrap(), property);
        for end in 0..property.len() {
            assert_eq!(signature(&property[..end]), None);
        }
        // Places outside of it.
        for (at, value) in [(0, 200), (4, 3), (4, 90), (8, 0), (12, u32::MAX)] {
            let mut part = part.clone();
            part[at..at + 4].copy_from_slice(&u32::to_le_bytes(value));
            assert_eq!(signature_property(&part), None, "{at} {value}");
        }
    }
}

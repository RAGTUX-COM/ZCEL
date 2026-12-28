//! An .xls workbook under a password ([MS-XLS] 2.2.10): the contents of
//! its records are encrypted with RC4, under a key for each kilobyte, and
//! their kinds and sizes are not. Excel's own password for a workbook
//! whose structure is protected, which it encrypts too, is tried first,
//! as Excel does.

use std::io::{Cursor, Read, Write};

use md5::Md5;
use rc4::{KeyInit, Rc4, StreamCipher};
use sha1::{Digest, Sha1};
use zeroize::Zeroizing;

use super::{Opened, Password, damaged, same, unsupported, with_password};
use crate::Error;

const STREAM: &str = "/Workbook";
/// Where the caches of PivotTables are.
const CACHES: &str = "/_SX_DB_CUR";
const FILE_PASS: u16 = 0x2F;
/// Bytes under one key.
const BLOCK: usize = 1024;

type Key = Zeroizing<Vec<u8>>;

/// How the file was encrypted, and what shows the password is right.
struct Rc4Info {
    /// The key comes from SHA-1, as CryptoAPI's do; else from MD5.
    newer: bool,
    /// Bytes of the key that count.
    size: usize,
    salt: [u8; 16],
    verifier: [u8; 16],
    hash: Vec<u8>,
}

/// The workbook in `bytes` with its records decrypted; `None` for one that
/// is not an .xls workbook, or not an encrypted one.
pub(super) fn open(bytes: &[u8], password: Option<&Password>) -> Result<Option<Opened>, Error> {
    let Ok(mut file) = cfb::CompoundFile::open(Cursor::new(bytes)) else {
        return Ok(None);
    };
    let mut stream = Vec::new();
    match file.open_stream(STREAM) {
        Ok(mut s) => s.read_to_end(&mut stream)?,
        Err(_) => return Ok(None),
    };
    drop(file);
    let Some(info) = file_pass(&stream) else {
        return Ok(None);
    };
    let info = Rc4Info::parse(info)?;
    let (root, encrypted) = with_password(password, |p| info.root(p).ok_or(Error::WrongPassword))?;
    info.decrypt(&root, &mut stream);
    let mut out = cfb::CompoundFile::open(Cursor::new(bytes.to_vec()))
        .and_then(|mut file| {
            file.open_stream(STREAM)?.write_all(&stream)?;
            // The caches of PivotTables are encrypted the same way.
            let caches: Vec<_> = match file.read_storage(CACHES) {
                Ok(entries) => entries.map(|entry| entry.path().to_owned()).collect(),
                Err(_) => Vec::new(),
            };
            for name in caches {
                let mut stream = Vec::new();
                file.open_stream(&name)?.read_to_end(&mut stream)?;
                info.decrypt(&root, &mut stream);
                file.open_stream(&name)?.write_all(&stream)?;
            }
            file.flush()?;
            Ok(file.into_inner())
        })
        .map_err(|_| damaged("its content cannot be read"))?;
    Ok(Some(Opened {
        bytes: std::mem::take(out.get_mut()),
        encrypted,
        // Nothing in the format shows it.
        changed: false,
    }))
}

/// The records of a stream: where each one's bytes are, and its kind.
fn records(stream: &[u8]) -> impl Iterator<Item = (u16, std::ops::Range<usize>)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let head = stream.get(at..at + 4)?;
        let kind = u16::from_le_bytes([head[0], head[1]]);
        let size = usize::from(u16::from_le_bytes([head[2], head[3]]));
        let start = at + 4;
        let end = (start + size).min(stream.len());
        at = end;
        Some((kind, start..end))
    })
}

/// The record that says how the workbook is encrypted, among its first.
fn file_pass(stream: &[u8]) -> Option<&[u8]> {
    records(stream)
        .take(8)
        .find(|(kind, _)| *kind == FILE_PASS)
        .map(|(_, range)| &stream[range])
}

impl Rc4Info {
    fn parse(data: &[u8]) -> Result<Self, Error> {
        let bad = || damaged("its encryption is not described");
        let word = |at: usize| -> Option<u16> {
            Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?))
        };
        let long = |at: usize| -> Option<usize> {
            let bytes = data.get(at..at + 4)?.try_into().ok()?;
            usize::try_from(u32::from_le_bytes(bytes)).ok()
        };
        let part = |at: usize| -> Option<[u8; 16]> { data.get(at..at + 16)?.try_into().ok() };
        if word(0) != Some(1) {
            return Err(unsupported("it is only obscured, as before Excel 97"));
        }
        let read = || -> Option<Result<Self, Error>> {
            let (major, minor) = (word(2)?, word(4)?);
            match (major, minor) {
                (1, 1) => Some(Ok(Self {
                    newer: false,
                    size: 16,
                    salt: part(6)?,
                    verifier: part(22)?,
                    hash: part(38)?.to_vec(),
                })),
                (2..=4, 2) => {
                    let head = 14;
                    let after = head + long(10)?.min(data.len());
                    let (cipher, bits) = (long(head + 8)?, long(head + 16)?);
                    if cipher != 0x6801 {
                        return Some(Err(unsupported("its cipher is not RC4")));
                    }
                    if bits != 0 && !((40..=128).contains(&bits) && bits % 8 == 0) {
                        return Some(Err(bad()));
                    }
                    let hash = data.get(after + 40..after + 60)?.to_vec();
                    Some(Ok(Self {
                        newer: true,
                        size: if bits == 0 { 5 } else { bits / 8 },
                        salt: part(after + 4)?,
                        verifier: part(after + 20)?,
                        hash,
                    }))
                }
                _ => Some(Err(unsupported(format!(
                    "its encryption is of version {major}.{minor}"
                )))),
            }
        };
        read().ok_or_else(bad)?
    }

    /// What every block's key is made from, if `password` is the right one.
    fn root(&self, password: &Password) -> Option<Zeroizing<Vec<u8>>> {
        let text = password.utf16();
        let root = Zeroizing::new(if self.newer {
            Sha1::new()
                .chain_update(self.salt)
                .chain_update(&*text)
                .finalize()
                .to_vec()
        } else {
            let first = Zeroizing::new(<[u8; 16]>::from(Md5::digest(&*text)));
            let mut hash = Md5::new();
            for _ in 0..16 {
                hash.update(&first[..5]);
                hash.update(self.salt);
            }
            hash.finalize()[..5].to_vec()
        });
        let mut said = Zeroizing::new([&self.verifier[..], &self.hash].concat());
        rc4(&self.key(&root, 0), &mut said);
        let (verifier, hash) = said.split_at(16);
        let right = if self.newer {
            same(&Sha1::digest(verifier), hash)
        } else {
            same(&Md5::digest(verifier), hash)
        };
        right.then_some(root)
    }

    fn key(&self, root: &[u8], block: u32) -> Key {
        let block = block.to_le_bytes();
        let mut key = Zeroizing::new(if self.newer {
            Sha1::digest([root, &block].concat()).to_vec()
        } else {
            Md5::digest([root, &block].concat()).to_vec()
        });
        key.truncate(self.size);
        // One of 40 bits is filled up with zeros, and no other is.
        if self.size == 5 {
            key.resize(16, 0);
        }
        key
    }

    /// Decrypts the records' contents, and makes the one that says they
    /// are encrypted one that says nothing.
    fn decrypt(&self, root: &[u8], stream: &mut [u8]) {
        let mut clear = stream.to_vec();
        for (block, bytes) in clear.chunks_mut(BLOCK).enumerate() {
            rc4(&self.key(root, block as u32), bytes);
        }
        let found: Vec<_> = records(stream).collect();
        for (kind, range) in found {
            let skip = match kind {
                // The start of a stream, and records about how the file is
                // shared, are never encrypted; nor is where a sheet is.
                0x0809 | FILE_PASS | 0x00E1 | 0x0138 | 0x0194..=0x0196 => range.len(),
                0x0085 => 4.min(range.len()),
                _ => 0,
            };
            if kind == FILE_PASS {
                stream[range.start - 4..range.start - 2].fill(0);
            }
            let range = range.start + skip..range.end;
            stream[range.clone()].copy_from_slice(&clear[range]);
        }
    }
}

/// Encrypts or decrypts `data` in place: RC4 does the same for both.
fn rc4(key: &[u8], data: &mut [u8]) {
    Rc4::new_from_slice(key)
        .expect("an RC4 key of 5 to 16 bytes")
        .apply_keystream(data);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The record Excel 365 wrote in a workbook with its structure
    /// protected and no password to open.
    const FROM_EXCEL: &str = "0100010001002b47ff33249a690f77a275fed45af1f823920855cc590d6a80901d2e7dddc2262dc3c7da1e9236a857f3938ff03e76d1";

    fn from_excel() -> Vec<u8> {
        (0..FROM_EXCEL.len() / 2)
            .map(|i| u8::from_str_radix(&FROM_EXCEL[2 * i..2 * i + 2], 16).unwrap())
            .collect()
    }

    fn password(text: &str) -> Password {
        Password::new(text.to_owned()).unwrap()
    }

    #[test]
    fn excels_own_password_opens_what_it_wrote() {
        let info = Rc4Info::parse(&from_excel()).unwrap();
        assert!(info.root(&password(super::super::EXCELS_OWN)).is_some());
        assert!(info.root(&password("zcel-test-1")).is_none());
    }

    #[test]
    fn a_record_cut_short_is_damage_and_an_unknown_kind_is_said() {
        let whole = from_excel();
        for len in 2..whole.len() {
            let found = Rc4Info::parse(&whole[..len]);
            assert!(matches!(found, Err(Error::Corrupt(_))), "{len}");
        }
        for bytes in [&[0, 0, 1, 2, 3, 4][..], &[1, 0, 9, 0, 9, 0]] {
            let found = Rc4Info::parse(bytes);
            assert!(matches!(found, Err(Error::UnsupportedEncryption(_))));
        }
    }

    /// [MS-OFFCRYPTO] 2.3.5.2: a key of 40 bits is used as 128 with zeros,
    /// and one of any other size as it is.
    #[test]
    fn only_a_key_of_forty_bits_is_filled_up() {
        let info = |size| Rc4Info {
            newer: true,
            size,
            salt: [7; 16],
            verifier: [0; 16],
            hash: Vec::new(),
        };
        let whole = Sha1::digest([&[1; 20][..], &[2, 0, 0, 0]].concat());
        assert_eq!(info(5).key(&[1; 20], 2)[..5], whole[..5]);
        assert_eq!(info(5).key(&[1; 20], 2)[5..], [0; 11]);
        for size in 6..=16 {
            assert_eq!(info(size).key(&[1; 20], 2)[..], whole[..size]);
        }
    }

    /// A stream encrypted by hand under each of the two schemes, as RC4
    /// run twice gives back what it was given.
    #[test]
    fn contents_are_decrypted_and_heads_are_not() {
        for (newer, size) in [(false, 16), (true, 5), (true, 7), (true, 16)] {
            let mut info = Rc4Info {
                newer,
                size,
                salt: [7; 16],
                verifier: [3; 16],
                hash: Vec::new(),
            };
            let secret = password("zcel-test-1");
            // Its key does not depend on the hash that shows it is right.
            info.hash = if newer {
                Sha1::digest([3; 16]).to_vec()
            } else {
                Md5::digest([3; 16]).to_vec()
            };
            let text = secret.utf16();
            let root = if newer {
                let salted = Sha1::new().chain_update([7; 16]).chain_update(&*text);
                salted.finalize().to_vec()
            } else {
                let first = Md5::digest(&*text);
                let mut all = Vec::new();
                for _ in 0..16 {
                    all.extend(&first[..5]);
                    all.extend([7; 16]);
                }
                Md5::digest(&all)[..5].to_vec()
            };
            let mut said = [&info.verifier[..], &info.hash].concat();
            rc4(&info.key(&root, 0), &mut said);
            info.verifier.copy_from_slice(&said[..16]);
            info.hash = said[16..].to_vec();
            assert_eq!(info.root(&secret).map(|r| r.to_vec()), Some(root.clone()));
            assert!(info.root(&password("zcel-test-2")).is_none());

            let mut plain = Vec::new();
            for (kind, size) in [(0x0809_u16, 16_u16), (0x2F, 54), (0x85, 9), (0xFC, 3000)] {
                plain.extend(kind.to_le_bytes());
                plain.extend(size.to_le_bytes());
                plain.extend((0..size).map(|i| (i % 251) as u8));
            }
            let mut stream = plain.clone();
            info.decrypt(&root, &mut stream);
            assert_eq!(stream[..20], plain[..20]);
            assert_ne!(stream[plain.len() - 100..], plain[plain.len() - 100..]);
            // Decrypted again, but for the record that said so.
            stream[20] = 0x2F;
            info.decrypt(&root, &mut stream);
            stream[20] = 0x2F;
            assert_eq!(stream, plain);
        }
    }
}

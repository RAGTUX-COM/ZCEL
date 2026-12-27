//! Workbooks under a password to open: a compound file ([MS-CFB]) whose
//! `EncryptedPackage` stream is the whole xlsx package, encrypted, and
//! whose `EncryptionInfo` says how ([MS-OFFCRYPTO]).
//!
//! Agile encryption, which Excel has written since 2010, is read and
//! written: the password and a salt are hashed as many times as the file
//! says to a key that opens the package's own key; the package is AES in
//! segments of 4,096 bytes, and a keyed hash (HMAC) over it shows a file
//! that was damaged or changed, which opens with a warning. Standard
//! encryption, Excel 2007's, is read; it has no such hash.
//!
//! The ciphers and hashes are RustCrypto's; what is here is the format
//! around them. Passwords and keys are wiped from memory when they are
//! dropped, and nothing here prints one.

use std::borrow::Cow;
use std::fmt;
use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use aes::cipher::block_padding::NoPadding;
use aes::cipher::{BlockCipherDecrypt, BlockModeDecrypt, BlockModeEncrypt, KeyInit, KeyIvInit};
use aes::{Aes128, Aes192, Aes256};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use hmac::{Hmac, Mac};
use quick_xml::events::Event;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::Error;

mod legacy;

/// Most characters a password may have (UTF-16 units, as Excel counts).
pub const MAX_PASSWORD: usize = 255;

/// A workbook's password to open it. Copies share the text, which is
/// wiped when the last is dropped; printing one shows no part of it.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(Arc<Zeroizing<String>>);

impl Password {
    /// The password `text`; `None` for an empty one, which is none.
    pub fn new(text: impl Into<Zeroizing<String>>) -> Option<Self> {
        let text = text.into();
        (!text.is_empty()).then(|| Self(Arc::new(text)))
    }

    /// The password's text, for the dialog that changes it.
    pub fn reveal(&self) -> &str {
        &self.0
    }

    /// The text as the key derivation takes it: UTF-16, low byte first.
    fn utf16(&self) -> Zeroizing<Vec<u8>> {
        let mut out = Zeroizing::new(Vec::with_capacity(self.0.len() * 2));
        for unit in self.0.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Password(..)")
    }
}

/// The signature that starts a compound file, the container of old .xls
/// workbooks and of encrypted ones.
pub(crate) const COMPOUND_FILE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// The password Excel itself encrypts a workbook with when it is to be
/// opened without one, as an .xls whose structure is protected. It tries
/// this one before it asks, and the workbook then counts as having none.
const EXCELS_OWN: &str = "VelvetSweatshop";

const PACKAGE: &str = "/EncryptedPackage";
const INFO: &str = "/EncryptionInfo";

/// The package is encrypted this many bytes at a time, each segment under
/// an IV of its own.
const SEGMENT: usize = 4096;

/// How often Excel 365 hashes the password, and the most times a file may
/// ask for (the format's own limit).
const SPIN_COUNT: u32 = 100_000;
const MAX_SPIN_COUNT: u32 = 10_000_000;

/// What each key or IV derived is for, as the format numbers them.
const FOR_VERIFIER_INPUT: [u8; 8] = [0xFE, 0xA7, 0xD2, 0x76, 0x3B, 0x4B, 0x9E, 0x79];
const FOR_VERIFIER_HASH: [u8; 8] = [0xD7, 0xAA, 0x0F, 0x6D, 0x30, 0x61, 0x34, 0x4E];
const FOR_KEY: [u8; 8] = [0x14, 0x6E, 0x0B, 0xE7, 0xAB, 0xAC, 0xD0, 0xD6];
const FOR_HMAC_KEY: [u8; 8] = [0x5F, 0xB2, 0xAD, 0x01, 0x0C, 0xB9, 0xE1, 0xF6];
const FOR_HMAC_VALUE: [u8; 8] = [0xA0, 0x67, 0x7F, 0x02, 0xB2, 0x2C, 0x84, 0x33];

fn damaged(what: &str) -> Error {
    Error::Corrupt(what.to_owned())
}

fn unsupported(what: impl Into<String>) -> Error {
    Error::UnsupportedEncryption(what.into())
}

/// A file's bytes as the reader of its format takes them.
pub(crate) struct Opened {
    pub bytes: Vec<u8>,
    /// They were encrypted under a password somebody chose.
    pub encrypted: bool,
    /// The keyed hash over the encrypted content is not the content's, or
    /// is not there: the file was damaged or changed since it was saved.
    pub changed: bool,
}

/// What `open` makes of `password`, or of Excel's own password when that is
/// none or not the right one, and whether it was the one given.
fn with_password<T>(
    password: Option<&Password>,
    open: impl Fn(&Password) -> Result<T, Error>,
) -> Result<(T, bool), Error> {
    let refused = match password.map(&open) {
        None => Error::Encrypted,
        Some(Err(Error::WrongPassword)) => Error::WrongPassword,
        Some(opened) => return opened.map(|o| (o, true)),
    };
    let own = Password(Arc::new(Zeroizing::new(EXCELS_OWN.to_owned())));
    match open(&own) {
        Err(Error::WrongPassword) => Err(refused),
        opened => opened.map(|o| (o, false)),
    }
}

/// Whether `a` and `b` are the same, without telling by the time taken
/// where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}

/// `bytes` as they are, unless they are an encrypted workbook: then the
/// package in it, opened with `password`. Fails with [`Error::Encrypted`]
/// when a password is needed and none is given.
pub(crate) fn open(bytes: Vec<u8>, password: Option<&Password>) -> Result<Opened, Error> {
    let plain = |bytes| Opened {
        bytes,
        encrypted: false,
        changed: false,
    };
    if !bytes.starts_with(&COMPOUND_FILE) {
        return Ok(plain(bytes));
    }
    // An old workbook is a compound file too, and its own reader says
    // what is wrong with one that cannot be read.
    let (package, info) = {
        let Ok(mut file) = cfb::CompoundFile::open(Cursor::new(bytes.as_slice())) else {
            return Ok(plain(bytes));
        };
        if !file.is_stream(PACKAGE) {
            drop(file);
            return Ok(match legacy::open(&bytes, password)? {
                Some(opened) => opened,
                None => plain(bytes),
            });
        }
        if !file.is_stream(INFO) {
            // Rights management keeps its licence elsewhere.
            return Err(unsupported("its rights are managed by a server"));
        }
        let mut read = |name: &str| -> Result<Vec<u8>, Error> {
            let mut out = Vec::new();
            file.open_stream(name)
                .and_then(|mut s| s.read_to_end(&mut out))
                .map_err(|_| damaged("its encrypted content cannot be read"))?;
            Ok(out)
        };
        (read(PACKAGE)?, read(INFO)?)
    };
    let Some((version, rest)) = info.split_first_chunk::<4>() else {
        return Err(damaged("its encryption is not described"));
    };
    let major = u16::from_le_bytes([version[0], version[1]]);
    let minor = u16::from_le_bytes([version[2], version[3]]);
    let ((bytes, changed), encrypted) = match (major, minor) {
        (4, 4) => {
            // Four bytes of flags, then the XML.
            let agile = Agile::parse(rest.get(4..).unwrap_or_default())?;
            let (key, given) = with_password(password, |p| agile.package_key(p))?;
            (agile.decrypt(package, &key)?, given)
        }
        (2..=4, 2) => {
            let standard = Standard::parse(rest)?;
            let (key, given) = with_password(password, |p| standard.package_key(p))?;
            // This kind has no hash over the content.
            ((standard.decrypt(package, &key)?, false), given)
        }
        _ => {
            return Err(unsupported(format!(
                "its encryption is of version {major}.{minor}"
            )));
        }
    };
    Ok(Opened {
        bytes,
        encrypted,
        changed,
    })
}

/// The package an encrypted workbook's `bytes` hold, or the bytes as they
/// are when they are not one's or `password` is not its password.
pub(crate) fn package_of<'a>(bytes: &'a [u8], password: Option<&Password>) -> Cow<'a, [u8]> {
    if !bytes.starts_with(&COMPOUND_FILE) {
        return Cow::Borrowed(bytes);
    }
    open(bytes.to_vec(), password).map_or(Cow::Borrowed(bytes), |o| Cow::Owned(o.bytes))
}

/// The bytes of the file at `path` when it is a compound file, as an
/// encrypted workbook is; `None` for any other, which is not read.
pub(crate) fn compound_file(path: &std::path::Path) -> Option<Vec<u8>> {
    let mut start = [0; COMPOUND_FILE.len()];
    let mut file = std::fs::File::open(path).ok()?;
    file.read_exact(&mut start).ok()?;
    (start == COMPOUND_FILE).then(|| std::fs::read(path).ok())?
}

/// The hashes a file can name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hash {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl Hash {
    fn named(name: &str) -> Result<Self, Error> {
        match name {
            "SHA1" | "SHA-1" => Ok(Self::Sha1),
            "SHA256" | "SHA-256" => Ok(Self::Sha256),
            "SHA384" | "SHA-384" => Ok(Self::Sha384),
            "SHA512" | "SHA-512" => Ok(Self::Sha512),
            _ => Err(unsupported(format!("it uses the hash {name}"))),
        }
    }

    fn size(self) -> usize {
        match self {
            Self::Sha1 => 20,
            Self::Sha256 => 32,
            Self::Sha384 => 48,
            Self::Sha512 => 64,
        }
    }

    /// The hash of `parts` one after another.
    fn of(self, parts: &[&[u8]]) -> Zeroizing<Vec<u8>> {
        fn run<D: Digest>(parts: &[&[u8]]) -> Zeroizing<Vec<u8>> {
            let mut hash = D::new();
            for part in parts {
                hash.update(part);
            }
            let mut out = Zeroizing::new(vec![0; <D as Digest>::output_size()]);
            let whole = out.as_mut_slice().try_into().expect("the hash's own size");
            hash.finalize_into(whole);
            out
        }
        match self {
            Self::Sha1 => run::<Sha1>(parts),
            Self::Sha256 => run::<Sha256>(parts),
            Self::Sha384 => run::<Sha384>(parts),
            Self::Sha512 => run::<Sha512>(parts),
        }
    }

    /// The password's hash: with `salt`, then `spins` times with the
    /// number of the turn before it.
    fn spun(self, salt: &[u8], password: &Password, spins: u32) -> Zeroizing<Vec<u8>> {
        fn run<D: Digest>(first: &[u8], spins: u32) -> Zeroizing<Vec<u8>> {
            let mut last = Zeroizing::new(first.to_vec());
            // Each turn is written over the last, so none is left behind.
            for turn in 0..spins {
                let hash = D::new()
                    .chain_update(turn.to_le_bytes())
                    .chain_update(last.as_slice());
                let whole = last.as_mut_slice().try_into().expect("the hash's own size");
                hash.finalize_into(whole);
            }
            last
        }
        let first = self.of(&[salt, &password.utf16()]);
        match self {
            Self::Sha1 => run::<Sha1>(&first, spins),
            Self::Sha256 => run::<Sha256>(&first, spins),
            Self::Sha384 => run::<Sha384>(&first, spins),
            Self::Sha512 => run::<Sha512>(&first, spins),
        }
    }

    /// The keyed hash of `data`.
    fn hmac(self, key: &[u8], data: &[u8]) -> Vec<u8> {
        macro_rules! run {
            ($d:ty) => {{
                // A key of any length is taken.
                let mut mac = <Hmac<$d> as KeyInit>::new_from_slice(key).expect("an HMAC key");
                mac.update(data);
                mac.finalize().into_bytes().to_vec()
            }};
        }
        match self {
            Self::Sha1 => run!(Sha1),
            Self::Sha256 => run!(Sha256),
            Self::Sha384 => run!(Sha384),
            Self::Sha512 => run!(Sha512),
        }
    }

    /// Whether `tag` is the keyed hash of `data`, compared without
    /// telling by the time taken where they differ.
    fn hmac_is(self, key: &[u8], data: &[u8], tag: &[u8]) -> bool {
        macro_rules! run {
            ($d:ty) => {{
                let mut mac = <Hmac<$d> as KeyInit>::new_from_slice(key).expect("an HMAC key");
                mac.update(data);
                mac.verify_slice(tag).is_ok()
            }};
        }
        match self {
            Self::Sha1 => run!(Sha1),
            Self::Sha256 => run!(Sha256),
            Self::Sha384 => run!(Sha384),
            Self::Sha512 => run!(Sha512),
        }
    }
}

/// `bytes` cut to `len`, or filled up to it with the byte the format
/// says.
fn sized(bytes: &[u8], len: usize) -> Zeroizing<Vec<u8>> {
    let mut out = Zeroizing::new(Vec::with_capacity(len));
    out.extend_from_slice(&bytes[..bytes.len().min(len)]);
    out.resize(len, 0x36);
    out
}

/// Decrypts whole blocks in place with AES in CBC mode.
fn cbc_decrypt(key: &[u8], iv: &[u8], data: &mut [u8]) -> Result<(), Error> {
    macro_rules! run {
        ($aes:ty) => {
            cbc::Decryptor::<$aes>::new_from_slices(key, iv)
                .ok()
                .and_then(|c| c.decrypt_padded::<NoPadding>(data).ok().map(|_| ()))
        };
    }
    match key.len() {
        16 => run!(Aes128),
        24 => run!(Aes192),
        32 => run!(Aes256),
        _ => None,
    }
    .ok_or_else(|| damaged("its encrypted content has a wrong length"))
}

/// Encrypts whole blocks in place with AES-256 in CBC mode.
fn cbc_encrypt(key: &[u8], iv: &[u8], data: &mut [u8]) {
    let len = data.len();
    cbc::Encryptor::<Aes256>::new_from_slices(key, iv)
        .expect("a key and an IV of AES-256's sizes")
        .encrypt_padded::<NoPadding>(data, len)
        .expect("whole blocks");
}

/// Splits off the length an `EncryptedPackage` starts with, checking the
/// stream holds that much.
fn declared_length(stream: &[u8]) -> Result<usize, Error> {
    let short = || damaged("its encrypted content is cut short");
    let (head, content) = stream.split_first_chunk::<8>().ok_or_else(short)?;
    usize::try_from(u64::from_le_bytes(*head))
        .ok()
        .filter(|n| *n <= content.len())
        .ok_or_else(short)
}

/// How a part of an agile file is encrypted: its `keyData` or the
/// password's `encryptedKey`.
#[derive(Debug, Clone, PartialEq)]
struct Params {
    salt: Vec<u8>,
    block: usize,
    key: usize,
    hash: Hash,
}

impl Params {
    fn parse(attrs: &Attributes) -> Result<Self, Error> {
        let cipher = attrs.text("cipherAlgorithm")?;
        if cipher != "AES" {
            return Err(unsupported(format!("it uses the cipher {cipher}")));
        }
        let chaining = attrs.text("cipherChaining")?;
        if chaining != "ChainingModeCBC" {
            return Err(unsupported(format!("it uses the cipher mode {chaining}")));
        }
        let hash = Hash::named(attrs.text("hashAlgorithm")?)?;
        let params = Self {
            salt: attrs.bytes("saltValue")?,
            block: attrs.number("blockSize")? as usize,
            key: attrs.number("keyBits")? as usize / 8,
            hash,
        };
        let sound = params.block == 16
            && matches!(params.key, 16 | 24 | 32)
            && attrs.number("hashSize")? as usize == hash.size()
            && (1..=65_536).contains(&params.salt.len());
        sound
            .then_some(params)
            .ok_or_else(|| damaged("its encryption is described wrongly"))
    }

    /// The IV for a use, or for a segment of the package.
    fn iv(&self, block_key: &[u8]) -> Zeroizing<Vec<u8>> {
        sized(&self.hash.of(&[&self.salt, block_key]), self.block)
    }
}

/// An agile `EncryptionInfo`.
struct Agile {
    package: Params,
    /// The key and the value of the hash over the content, encrypted.
    integrity: Option<(Vec<u8>, Vec<u8>)>,
    password: Params,
    spins: u32,
    verifier_input: Vec<u8>,
    verifier_hash: Vec<u8>,
    key: Vec<u8>,
}

/// The attributes of an element, as text.
struct Attributes(Vec<(String, String)>);

impl Attributes {
    fn text(&self, name: &str) -> Result<&str, Error> {
        self.0
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
            .ok_or_else(|| damaged("its encryption is not described in full"))
    }

    fn number(&self, name: &str) -> Result<u32, Error> {
        self.text(name)?
            .parse()
            .map_err(|_| damaged("its encryption is described wrongly"))
    }

    fn bytes(&self, name: &str) -> Result<Vec<u8>, Error> {
        BASE64
            .decode(self.text(name)?.trim())
            .map_err(|_| damaged("its encryption is described wrongly"))
    }
}

impl Agile {
    fn parse(xml: &[u8]) -> Result<Self, Error> {
        let wrong = || damaged("its encryption is described wrongly");
        let xml = std::str::from_utf8(xml).map_err(|_| wrong())?;
        let mut reader = quick_xml::Reader::from_str(xml);
        let (mut package, mut integrity, mut key) = (None, None, None);
        loop {
            let event = reader.read_event().map_err(|_| wrong())?;
            let e = match &event {
                Event::Eof => break,
                Event::Start(e) | Event::Empty(e) => e,
                _ => continue,
            };
            let slot = match e.local_name().as_ref() {
                "keyData" => &mut package,
                "dataIntegrity" => &mut integrity,
                // A certificate's key is a `encryptedKey` without a spin
                // count; the password's is the one with it.
                "encryptedKey" => &mut key,
                _ => continue,
            };
            let mut attrs = Vec::new();
            for a in e.attributes() {
                let a = a.map_err(|_| wrong())?;
                let name = a.key.local_name().as_ref().to_owned();
                let value = a.value.clone().into_owned();
                attrs.push((name, value));
            }
            let attrs = Attributes(attrs);
            if e.local_name().as_ref() == "encryptedKey" && attrs.text("spinCount").is_err() {
                continue;
            }
            slot.get_or_insert(attrs);
        }
        let package = package.ok_or_else(wrong)?;
        let key =
            key.ok_or_else(|| unsupported("it opens with a certificate and not a password"))?;
        // Excel writes the hash always, and opens a file without it.
        let integrity = integrity.and_then(|i| {
            let part = |name| i.bytes(name).ok();
            Some((part("encryptedHmacKey")?, part("encryptedHmacValue")?))
        });
        let spins = key.number("spinCount")?;
        if spins > MAX_SPIN_COUNT {
            return Err(wrong());
        }
        Ok(Self {
            package: Params::parse(&package)?,
            integrity,
            password: Params::parse(&key)?,
            spins,
            verifier_input: key.bytes("encryptedVerifierHashInput")?,
            verifier_hash: key.bytes("encryptedVerifierHashValue")?,
            key: key.bytes("encryptedKeyValue")?,
        })
    }

    /// The package's key, opened with `password`.
    fn package_key(&self, password: &Password) -> Result<Zeroizing<Vec<u8>>, Error> {
        let p = &self.password;
        let spun = p.hash.spun(&p.salt, password, self.spins);
        let iv = sized(&p.salt, p.block);
        let open = |data: &[u8], purpose: &[u8]| -> Result<Zeroizing<Vec<u8>>, Error> {
            let key = sized(&p.hash.of(&[&spun, purpose]), p.key);
            let mut data = Zeroizing::new(data.to_vec());
            cbc_decrypt(&key, &iv, &mut data)?;
            Ok(data)
        };
        let input = open(&self.verifier_input, &FOR_VERIFIER_INPUT)?;
        let hash = open(&self.verifier_hash, &FOR_VERIFIER_HASH)?;
        // The input is as long as the salt, in whole blocks.
        let input = input
            .get(..p.salt.len())
            .ok_or_else(|| damaged("its encryption is described wrongly"))?;
        let right = hash
            .get(..p.hash.size())
            .is_some_and(|hash| same(hash, &p.hash.of(&[input])));
        if !right {
            return Err(Error::WrongPassword);
        }
        let mut key = open(&self.key, &FOR_KEY)?;
        if key.len() < self.package.key {
            return Err(damaged("its encryption is described wrongly"));
        }
        key.truncate(self.package.key);
        Ok(key)
    }

    /// Whether the hash in the file is that of `stream`, the content as it
    /// is there, whose key is `key`.
    fn is_intact(&self, stream: &[u8], key: &[u8]) -> bool {
        let p = &self.package;
        let size = p.hash.size();
        let open = |data: &[u8], purpose: &[u8]| -> Option<Zeroizing<Vec<u8>>> {
            let mut data = Zeroizing::new(data.to_vec());
            cbc_decrypt(key, &p.iv(purpose), &mut data).ok()?;
            data.truncate(size);
            (data.len() == size).then_some(data)
        };
        self.integrity.as_ref().is_some_and(|(mac_key, tag)| {
            let mac_key = open(mac_key, &FOR_HMAC_KEY);
            let tag = open(tag, &FOR_HMAC_VALUE);
            mac_key
                .zip(tag)
                .is_some_and(|(mac_key, tag)| p.hash.hmac_is(&mac_key, stream, &tag))
        })
    }

    /// The package in `stream`, and whether it was changed since it was
    /// saved. Excel opens a changed one if there is still a workbook in it,
    /// and says nothing; refusing would keep people from what is left.
    fn decrypt(&self, stream: Vec<u8>, key: &[u8]) -> Result<(Vec<u8>, bool), Error> {
        let p = &self.package;
        let changed = !self.is_intact(&stream, key);
        let length = declared_length(&stream)?;
        let mut content = stream;
        content.drain(..8);
        // Whatever follows the last whole block is no part of it.
        content.truncate(content.len() / p.block * p.block);
        if content.len() < length {
            return Err(damaged("its encrypted content is cut short"));
        }
        for (i, segment) in content.chunks_mut(SEGMENT).enumerate() {
            cbc_decrypt(key, &p.iv(&(i as u32).to_le_bytes()), segment)?;
        }
        content.truncate(length);
        Ok((content, changed))
    }
}

/// A standard `EncryptionInfo`: AES in ECB mode, the key from SHA-1.
struct Standard {
    key: usize,
    salt: Vec<u8>,
    verifier: Vec<u8>,
    verifier_hash: Vec<u8>,
}

/// How often Excel 2007 hashes the password.
const STANDARD_SPINS: u32 = 50_000;

impl Standard {
    /// Reads what follows the version.
    fn parse(rest: &[u8]) -> Result<Self, Error> {
        let wrong = || damaged("its encryption is described wrongly");
        let number = |at: usize| -> Result<u32, Error> {
            let bytes = rest.get(at..at + 4).ok_or_else(wrong)?;
            Ok(u32::from_le_bytes(bytes.try_into().expect("four bytes")))
        };
        const CRYPTO_API: u32 = 0x04;
        const EXTERNAL: u32 = 0x10;
        const AES: u32 = 0x20;
        let flags = number(0)?;
        if flags & EXTERNAL != 0 || flags & CRYPTO_API == 0 || flags & AES == 0 {
            return Err(unsupported("it is not encrypted with AES"));
        }
        // The header: its size, then the flags again, a size, the
        // algorithms, the key's bits, and the provider's name.
        let header = number(4)? as usize;
        let key = match number(16)? {
            0x660E => 16,
            0x660F => 24,
            0x6610 => 32,
            other => return Err(unsupported(format!("it uses the cipher {other:#x}"))),
        };
        let hash = number(20)?;
        if !matches!(hash, 0 | 0x8004) {
            return Err(unsupported(format!("it uses the hash {hash:#x}")));
        }
        let bits = number(24)?;
        if bits != 0 && bits as usize != key * 8 {
            return Err(wrong());
        }
        // The verifier: the salt with its size before it, 16 bytes, and
        // their hash in 32 with its size before it.
        let verifier = header
            .checked_add(8)
            .and_then(|at| rest.get(at..))
            .filter(|v| v.len() >= 72 && v[..4] == [16, 0, 0, 0] && v[36..40] == [20, 0, 0, 0])
            .ok_or_else(wrong)?;
        Ok(Self {
            key,
            salt: verifier[4..20].to_vec(),
            verifier: verifier[20..36].to_vec(),
            verifier_hash: verifier[40..72].to_vec(),
        })
    }

    fn key(&self, password: &Password) -> Zeroizing<Vec<u8>> {
        let spun = Hash::Sha1.spun(&self.salt, password, STANDARD_SPINS);
        let last = Hash::Sha1.of(&[&spun, &0u32.to_le_bytes()]);
        let half = |fill: u8| {
            let mut block = Zeroizing::new([fill; 64]);
            for (b, h) in block.iter_mut().zip(last.iter()) {
                *b ^= h;
            }
            Hash::Sha1.of(&[block.as_slice()])
        };
        let mut key = half(0x36);
        key.extend_from_slice(&half(0x5C));
        key.truncate(self.key);
        key
    }

    /// The package's key, if `password` is the right one.
    fn package_key(&self, password: &Password) -> Result<Zeroizing<Vec<u8>>, Error> {
        let key = self.key(password);
        let mut input = Zeroizing::new(self.verifier.clone());
        let mut hash = Zeroizing::new(self.verifier_hash.clone());
        ecb_decrypt(&key, &mut input)?;
        ecb_decrypt(&key, &mut hash)?;
        if !same(&hash[..20], &Hash::Sha1.of(&[&input])) {
            return Err(Error::WrongPassword);
        }
        Ok(key)
    }

    fn decrypt(&self, stream: Vec<u8>, key: &[u8]) -> Result<Vec<u8>, Error> {
        let length = declared_length(&stream)?;
        let mut content = stream;
        content.drain(..8);
        content.truncate(content.len() / 16 * 16);
        if content.len() < length {
            return Err(damaged("its encrypted content is cut short"));
        }
        ecb_decrypt(key, &mut content)?;
        content.truncate(length);
        Ok(content)
    }
}

/// Decrypts whole blocks in place with AES, each by itself.
fn ecb_decrypt(key: &[u8], data: &mut [u8]) -> Result<(), Error> {
    macro_rules! run {
        ($aes:ty) => {
            <$aes>::new_from_slice(key).ok().map(|cipher| {
                for block in data.chunks_exact_mut(16) {
                    cipher.decrypt_block(block.try_into().expect("a whole block"));
                }
            })
        };
    }
    match key.len() {
        16 => run!(Aes128),
        24 => run!(Aes192),
        32 => run!(Aes256),
        _ => None,
    }
    .ok_or_else(|| damaged("its encryption is described wrongly"))
}

/// Fresh random bytes from the system.
fn random<const N: usize>() -> Result<Zeroizing<[u8; N]>, Error> {
    let mut out = Zeroizing::new([0; N]);
    getrandom::fill(out.as_mut_slice())
        .map_err(|e| Error::Io(std::io::Error::other(format!("no random numbers: {e}"))))?;
    Ok(out)
}

/// `package` encrypted under `password` as Excel 365 does it: agile, with
/// AES-256 and SHA-512, 100,000 turns, and every key and salt new.
pub(crate) fn encrypt(package: &[u8], password: &Password) -> Result<Vec<u8>, Error> {
    let hash = Hash::Sha512;
    let content = Params {
        salt: random::<16>()?.to_vec(),
        block: 16,
        key: 32,
        hash,
    };
    let key = random::<32>()?;
    // The package's length and its segments, the last filled up with
    // zeros to a whole block.
    let mut stream = Vec::with_capacity(8 + package.len().next_multiple_of(16));
    stream.extend_from_slice(&(package.len() as u64).to_le_bytes());
    stream.extend_from_slice(package);
    stream.resize(8 + package.len().next_multiple_of(16), 0);
    for (i, segment) in stream[8..].chunks_mut(SEGMENT).enumerate() {
        cbc_encrypt(
            key.as_slice(),
            &content.iv(&(i as u32).to_le_bytes()),
            segment,
        );
    }
    let mut hmac_key = random::<64>()?;
    let mut hmac_value = hash.hmac(hmac_key.as_slice(), &stream);
    cbc_encrypt(
        key.as_slice(),
        &content.iv(&FOR_HMAC_KEY),
        hmac_key.as_mut_slice(),
    );
    cbc_encrypt(
        key.as_slice(),
        &content.iv(&FOR_HMAC_VALUE),
        &mut hmac_value,
    );

    let salt = random::<16>()?;
    let spun = hash.spun(salt.as_slice(), password, SPIN_COUNT);
    let seal = |data: &[u8], purpose: &[u8]| {
        let mut data = data.to_vec();
        let key = sized(&hash.of(&[&spun, purpose]), 32);
        cbc_encrypt(&key, salt.as_slice(), &mut data);
        BASE64.encode(data)
    };
    let input = random::<16>()?;
    let info = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n\
         <encryption xmlns=\"http://schemas.microsoft.com/office/2006/encryption\" \
         xmlns:p=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\" \
         xmlns:c=\"http://schemas.microsoft.com/office/2006/keyEncryptor/certificate\">\
         <keyData {PARAMS} saltValue=\"{}\"/>\
         <dataIntegrity encryptedHmacKey=\"{}\" encryptedHmacValue=\"{}\"/>\
         <keyEncryptors><keyEncryptor \
         uri=\"http://schemas.microsoft.com/office/2006/keyEncryptor/password\">\
         <p:encryptedKey spinCount=\"{SPIN_COUNT}\" {PARAMS} saltValue=\"{}\" \
         encryptedVerifierHashInput=\"{}\" encryptedVerifierHashValue=\"{}\" \
         encryptedKeyValue=\"{}\"/></keyEncryptor></keyEncryptors></encryption>",
        BASE64.encode(&content.salt),
        BASE64.encode(hmac_key.as_slice()),
        BASE64.encode(&hmac_value),
        BASE64.encode(salt.as_slice()),
        seal(input.as_slice(), &FOR_VERIFIER_INPUT),
        seal(&hash.of(&[input.as_slice()]), &FOR_VERIFIER_HASH),
        seal(key.as_slice(), &FOR_KEY),
    );
    const PARAMS: &str = "saltSize=\"16\" blockSize=\"16\" keyBits=\"256\" hashSize=\"64\" \
                          cipherAlgorithm=\"AES\" cipherChaining=\"ChainingModeCBC\" \
                          hashAlgorithm=\"SHA512\"";
    // The version, 4.4, and the flag that says agile.
    let info = [&[4, 0, 4, 0, 0x40, 0, 0, 0], info.as_bytes()].concat();
    container(&stream, &info)
}

/// The compound file round an encrypted package: the two streams, and the
/// data spaces that say the one is encrypted by the other, as Excel
/// writes them.
fn container(package: &[u8], info: &[u8]) -> Result<Vec<u8>, Error> {
    /// Text with its length in bytes before it, filled up to four.
    fn text(s: &str) -> Vec<u8> {
        let units: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut out = (units.len() as u32).to_le_bytes().to_vec();
        out.extend(units);
        out.resize(out.len().next_multiple_of(4), 0);
        out
    }
    fn numbers(values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }
    let version = [text("Microsoft.Container.DataSpaces"), numbers(&[1, 1, 1])].concat();
    let entry = [
        numbers(&[1, 0]),
        text("EncryptedPackage"),
        text("StrongEncryptionDataSpace"),
    ]
    .concat();
    let map = [numbers(&[8, 1, entry.len() as u32 + 4]), entry].concat();
    let space = [numbers(&[8, 1]), text("StrongEncryptionTransform")].concat();
    let id = text("{FF9A3F03-56EF-4613-BDD5-5A41C1D07246}");
    let transform = [
        numbers(&[id.len() as u32 + 8, 1]),
        id,
        text("Microsoft.Container.EncryptionTransform"),
        numbers(&[1, 1, 1, 0, 0, 0, 4]),
    ]
    .concat();
    let mut file =
        cfb::CompoundFile::create_with_version(cfb::Version::V3, Cursor::new(Vec::new()))?;
    let spaces = "/\u{6}DataSpaces";
    let transforms = format!("{spaces}/TransformInfo/StrongEncryptionTransform");
    file.create_storage(spaces)?;
    file.create_storage(format!("{spaces}/DataSpaceInfo"))?;
    file.create_storage_all(&transforms)?;
    for (name, bytes) in [
        (PACKAGE.to_owned(), package),
        (format!("{spaces}/Version"), &version),
        (format!("{spaces}/DataSpaceMap"), &map),
        (
            format!("{spaces}/DataSpaceInfo/StrongEncryptionDataSpace"),
            &space,
        ),
        (format!("{transforms}/\u{6}Primary"), &transform),
        (INFO.to_owned(), info),
    ] {
        file.create_stream(name)?.write_all(bytes)?;
    }
    file.flush()?;
    Ok(file.into_inner().into_inner())
}

#[cfg(test)]
mod tests;

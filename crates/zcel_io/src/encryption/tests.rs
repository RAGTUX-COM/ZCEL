use std::path::{Path, PathBuf};

use aes::cipher::BlockCipherEncrypt;

use super::*;

fn fixture(name: &str) -> PathBuf {
    Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/encrypted"
    ))
    .join(name)
}

fn password(text: &str) -> Password {
    Password::new(text.to_owned()).unwrap()
}

/// A compound file as its streams, to change one and put it together
/// again.
fn streams(bytes: &[u8]) -> (Vec<u8>, String) {
    let mut file = cfb::CompoundFile::open(Cursor::new(bytes)).unwrap();
    let mut read = |name: &str| {
        let mut out = Vec::new();
        file.open_stream(name)
            .unwrap()
            .read_to_end(&mut out)
            .unwrap();
        out
    };
    let package = read(PACKAGE);
    let info = read(INFO);
    (package, String::from_utf8(info[8..].to_vec()).unwrap())
}

fn agile(package: &[u8], xml: &str) -> Vec<u8> {
    let info = [&[4, 0, 4, 0, 0x40, 0, 0, 0], xml.as_bytes()].concat();
    container(package, &info).unwrap()
}

#[test]
fn a_package_opens_with_its_password_and_no_other() {
    // About a segment's edge and a block's.
    for len in [0, 1, 15, 16, 17, 4095, 4096, 4097, 10_000] {
        let package: Vec<u8> = (0..len).map(|i| (i * 7 % 251) as u8).collect();
        let file = encrypt(&package, &password("zcel-test-1")).unwrap();
        let opened = open(file.clone(), Some(&password("zcel-test-1"))).unwrap();
        assert!(opened.encrypted);
        assert_eq!(opened.bytes, package, "{len}");
        for wrong in ["zcel-test-2", "ZCEL-TEST-1", "zcel-test-1 "] {
            assert!(matches!(
                open(file.clone(), Some(&password(wrong))),
                Err(Error::WrongPassword)
            ));
        }
        assert!(matches!(open(file, None), Err(Error::Encrypted)));
    }
}

#[test]
fn nothing_random_is_used_twice() {
    let attributes = |xml: &str| -> Vec<String> {
        ["saltValue", "Key", "Input", "Value", "HmacValue"]
            .iter()
            .flat_map(|name| {
                xml.split(&format!("{name}=\""))
                    .skip(1)
                    .map(|rest| rest.split('"').next().unwrap().to_owned())
                    .collect::<Vec<_>>()
            })
            .collect()
    };
    let make = || streams(&encrypt(b"the same package", &password("zcel-test-1")).unwrap());
    let ((a, a_info), (b, b_info)) = (make(), make());
    assert_ne!(a[8..], b[8..]);
    let (a, b) = (attributes(&a_info), attributes(&b_info));
    assert!(a.len() >= 7, "{a:?}");
    assert!(a.iter().all(|value| !b.contains(value)));
}

/// What zcel writes says of itself what Excel 365's file does, but for
/// the random values, and its other streams are the same bytes.
#[test]
fn the_file_is_laid_out_as_excels() {
    let excel = std::fs::read(fixture("ascii.xlsx")).unwrap();
    let ours = encrypt(b"PK", &password("zcel-test-1")).unwrap();
    let shape = |bytes: &[u8]| -> String {
        let (_, xml) = streams(bytes);
        // Every value but the settings: those with base64 in them.
        xml.split('"')
            .map(|piece| {
                let base64 = BASE64.decode(piece).is_ok_and(|b| b.len() >= 16);
                match base64 && piece.len() % 4 == 0 && piece.len() > 20 {
                    true => format!("[{}]", piece.len()),
                    false => piece.to_owned(),
                }
            })
            .collect::<Vec<_>>()
            .join("\"")
    };
    assert_eq!(shape(&ours), shape(&excel));
    let mut files =
        [&excel, &ours].map(|b| cfb::CompoundFile::open(Cursor::new(b.as_slice())).unwrap());
    let names = files.each_ref().map(|f| {
        let mut names: Vec<_> = f
            .walk()
            .map(|e| (e.path().to_owned(), e.is_stream()))
            .collect();
        names.sort();
        names
    });
    assert_eq!(names[0], names[1]);
    for (name, stream) in &names[0] {
        if !stream || name.ends_with("EncryptedPackage") || name.ends_with("EncryptionInfo") {
            continue;
        }
        let [excel, ours] = files.each_mut().map(|f| {
            let mut out = Vec::new();
            f.open_stream(name).unwrap().read_to_end(&mut out).unwrap();
            out
        });
        assert_eq!(ours, excel, "{}", name.display());
    }
}

#[test]
fn a_file_changed_after_it_was_saved_opens_and_is_known() {
    let key = password("zcel-test-1");
    let package: Vec<u8> = (0..9000).map(|i| (i % 250) as u8).collect();
    let (stream, xml) = streams(&encrypt(&package, &key).unwrap());
    let refused = |stream: &[u8], xml: &str| {
        let e = open(agile(stream, xml), Some(&key)).err().unwrap();
        assert!(matches!(e, Error::Corrupt(_)), "{e}");
    };
    let whole = open(agile(&stream, &xml), Some(&key)).unwrap();
    assert!(!whole.changed);
    assert_eq!(whole.bytes, package);
    let changed = |stream: &[u8], xml: &str| {
        let opened = open(agile(stream, xml), Some(&key)).unwrap();
        assert!(opened.changed && opened.encrypted);
        opened.bytes
    };
    // One bit in the content, which spoils its block and one bit of the
    // next; one in the length; a segment dropped, two swapped, bytes added.
    let mut bit = stream.clone();
    bit[5000] ^= 1;
    let left = changed(&bit, &xml);
    assert_eq!(left.len(), package.len());
    assert_eq!(left[..4976], package[..4976]);
    assert_eq!(left[5024..], package[5024..]);
    let mut length = stream.clone();
    length[0] -= 1;
    assert_eq!(changed(&length, &xml), package[..8999]);
    refused(&stream[..8 + 4096], &xml);
    let mut swapped = stream.clone();
    let (a, b) = swapped[8..].split_at_mut(4096);
    a.swap_with_slice(&mut b[..4096]);
    assert_ne!(changed(&swapped, &xml), package);
    assert_eq!(changed(&[&stream[..], &[0; 16]].concat(), &xml), package);
    // The hash changed, cut short, or taken away, as Excel opens too.
    let at = xml.find("encryptedHmacValue=\"").unwrap() + 25;
    let other = if xml.as_bytes()[at] == b'A' { "B" } else { "A" };
    let hash = format!("{}{other}{}", &xml[..at], &xml[at + 1..]);
    assert_eq!(changed(&stream, &hash), package);
    let short = xml.replace(
        "encryptedHmacValue=\"",
        "encryptedHmacValue=\"AAAA\" was=\"",
    );
    assert_eq!(changed(&stream, &short), package);
    let start = xml.find("<dataIntegrity").unwrap();
    let end = start + xml[start..].find("/>").unwrap() + 2;
    let without = format!("{}{}", &xml[..start], &xml[end..]);
    assert_eq!(changed(&stream, &without), package);
    // Values that are not what they should be.
    refused(
        &stream,
        &xml.replace("spinCount=\"100000\"", "spinCount=\"4000000000\""),
    );
    refused(
        &stream,
        &xml.replace("spinCount=\"100000\"", "spinCount=\"-1\""),
    );
    refused(
        &stream,
        &xml.replacen("keyBits=\"256\"", "keyBits=\"0\"", 1),
    );
    refused(
        &stream,
        &xml.replacen("blockSize=\"16\"", "blockSize=\"0\"", 1),
    );
    refused(&stream, &xml.replacen("saltValue=\"", "saltValue=\"!", 1));
    refused(&stream, &xml[..xml.len() / 2]);
    refused(&[], &xml);
    // The password is asked about before the damage: a wrong one is wrong.
    assert!(matches!(
        open(agile(&bit, &xml), Some(&password("zcel-test-2"))),
        Err(Error::WrongPassword)
    ));
}

/// Excel opens a workbook under its own password without asking, and saves
/// it again without one.
#[test]
fn a_workbook_under_excels_own_password_opens_without_one() {
    let own = password(EXCELS_OWN);
    for file in [
        encrypt(b"package", &own).unwrap(),
        encrypt_standard(b"package", &own, 16),
    ] {
        for given in [None, Some(password("zcel-test-1"))] {
            let opened = open(file.clone(), given.as_ref()).unwrap();
            assert_eq!(opened.bytes, b"package");
            assert!(!opened.encrypted);
        }
    }
}

#[test]
fn encryption_zcel_does_not_read_is_named() {
    let key = password("zcel-test-1");
    let (stream, xml) = streams(&encrypt(b"package", &key).unwrap());
    let named = |xml: &str, what: &str| match open(agile(&stream, xml), Some(&key)) {
        Err(Error::UnsupportedEncryption(e)) => assert!(e.contains(what), "{e}"),
        other => panic!("{:?}", other.err()),
    };
    named(&xml.replace("\"AES\"", "\"RC2\""), "RC2");
    named(&xml.replace("ChainingModeCBC", "ChainingModeCFB"), "CFB");
    named(&xml.replace("SHA512", "MD5"), "MD5");
    let start = xml.find("<keyEncryptor ").unwrap();
    let end = xml.find("</keyEncryptors>").unwrap();
    named(
        &format!("{}{}", &xml[..start], &xml[end..]),
        "a certificate",
    );
}

#[test]
fn a_password_is_never_printed() {
    let key = password("zcel-test-1");
    let options = crate::SaveOptions {
        password: Some(key.clone()),
        ..Default::default()
    };
    assert!(!format!("{key:?} {options:?}").contains("zcel-test"));
    assert!(Password::new(String::new()).is_none());
}

/// `package` in Standard encryption with a key of `bytes` bytes, as Excel
/// 2007 writes it with 16: only the tests write it.
fn encrypt_standard(package: &[u8], password: &Password, bytes: usize) -> Vec<u8> {
    let salt = [7u8; 16];
    let standard = Standard {
        key: bytes,
        salt: salt.to_vec(),
        verifier: Vec::new(),
        verifier_hash: Vec::new(),
    };
    let key = standard.key(password);
    let seal = |data: &[u8]| {
        let mut data = data.to_vec();
        data.resize(data.len().next_multiple_of(16), 0);
        for block in data.as_chunks_mut::<16>().0 {
            match bytes {
                16 => Aes128::new_from_slice(&key)
                    .unwrap()
                    .encrypt_block(block.into()),
                24 => Aes192::new_from_slice(&key)
                    .unwrap()
                    .encrypt_block(block.into()),
                _ => Aes256::new_from_slice(&key)
                    .unwrap()
                    .encrypt_block(block.into()),
            }
        }
        data
    };
    let numbers =
        |values: &[u32]| -> Vec<u8> { values.iter().flat_map(|v| v.to_le_bytes()).collect() };
    let provider: Vec<u8> = "Microsoft Enhanced RSA and AES Cryptographic Provider\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let algorithm = 0x660E + (bytes as u32 - 16) / 8;
    let header = [
        numbers(&[0x24, 0, algorithm, 0x8004, bytes as u32 * 8, 0x18, 0, 0]),
        provider,
    ]
    .concat();
    let verifier = [9u8; 16];
    let info = [
        vec![4, 0, 2, 0],
        numbers(&[0x24, header.len() as u32]),
        header,
        numbers(&[16]),
        salt.to_vec(),
        seal(&verifier),
        numbers(&[20]),
        seal(&Hash::Sha1.of(&[&verifier])),
    ]
    .concat();
    let stream = [&(package.len() as u64).to_le_bytes()[..], &seal(package)].concat();
    container(&stream, &info).unwrap()
}

#[test]
fn standard_encryption_opens_with_every_key_size() {
    let package: Vec<u8> = (0..5003).map(|i| (i % 249) as u8).collect();
    let key = password("zcel-test-1");
    for bytes in [16, 24, 32] {
        let file = encrypt_standard(&package, &key, bytes);
        assert_eq!(open(file.clone(), Some(&key)).unwrap().bytes, package);
        assert!(matches!(
            open(file.clone(), Some(&password("zcel-test-2"))),
            Err(Error::WrongPassword)
        ));
        assert!(matches!(open(file, None), Err(Error::Encrypted)));
    }
}

/// Excel's fixtures, which `fixtures_are_clean` cannot look into, name
/// nobody and no folder of a user's.
#[test]
fn the_encrypted_fixtures_are_clean() {
    let long = "zcel-".repeat(51);
    for (name, key) in [
        ("ascii.xlsx", "zcel-test-1"),
        ("one-character.xlsx", "z"),
        (
            "non-ascii.xlsx",
            "z\u{e7}el-\u{30c6}\u{30b9}\u{30c8}-\u{1f511}",
        ),
        ("longest.xlsx", &long),
        ("many-segments.xlsx", "zcel-test-1"),
        ("binary.xlsb", "zcel-test-1"),
    ] {
        let bytes = std::fs::read(fixture(name)).unwrap();
        let package = open(bytes, Some(&password(key))).unwrap().bytes;
        let mut zip = zip::ZipArchive::new(Cursor::new(package)).unwrap();
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).unwrap();
            let mut inside = Vec::new();
            entry.read_to_end(&mut inside).unwrap();
            // Text of one byte a character, and of two.
            let text = String::from_utf8_lossy(&inside).into_owned();
            let narrow = String::from_utf8_lossy(
                &inside
                    .iter()
                    .copied()
                    .filter(|b| *b != 0)
                    .collect::<Vec<_>>(),
            )
            .into_owned();
            for text in [text, narrow] {
                let lower = text.to_lowercase();
                assert!(
                    !lower.contains("\\users\\") && !lower.contains("/users/"),
                    "{name}: a folder in {:?}",
                    entry.name()
                );
                for tag in ["<dc:creator>", "<cp:lastModifiedBy>", "<Company>"] {
                    for (_, rest) in text
                        .match_indices(tag)
                        .map(|(at, t)| (at, &text[at + t.len()..]))
                    {
                        assert!(rest.starts_with('<'), "{name}: a name after {tag}");
                    }
                }
            }
        }
    }
}

/// Excel opens what [`encrypt_standard`] makes, so what reads it back here
/// reads Excel 2007's encryption, which Excel 365 no longer writes:
/// `make-encrypted.ps1 -Check` over these.
#[test]
#[ignore = "writes files under ZCEL_ORACLE_DIR"]
fn write_standard_files_for_excel() {
    let out = PathBuf::from(std::env::var("ZCEL_ORACLE_DIR").expect("ZCEL_ORACLE_DIR"));
    std::fs::create_dir_all(&out).unwrap();
    let source = std::fs::read(fixture("ascii.xlsx")).unwrap();
    let key = password("zcel-test-1");
    let package = open(source, Some(&key)).unwrap().bytes;
    let mut list = String::new();
    for bytes in [16, 24, 32] {
        let name = format!("standard-{}.xlsx", bytes * 8);
        std::fs::write(out.join(&name), encrypt_standard(&package, &key, bytes)).unwrap();
        list += &format!("{name}\tzcel-test-1\n");
    }
    // The hash over the content taken away, to see what Excel makes of it.
    let (stream, xml) = streams(&encrypt(&package, &key).unwrap());
    let start = xml.find("<dataIntegrity").unwrap();
    let end = start + xml[start..].find("/>").unwrap() + 2;
    let xml = format!("{}{}", &xml[..start], &xml[end..]);
    std::fs::write(out.join("no-hash.xlsx"), agile(&stream, &xml)).unwrap();
    list += "no-hash.xlsx\tzcel-test-1\n";
    std::fs::write(out.join("passwords-standard.txt"), list).unwrap();
}

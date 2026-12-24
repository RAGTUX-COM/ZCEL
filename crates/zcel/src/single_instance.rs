//! One zcel process per user session on Windows.
//!
//! Windows starts a new process for every file opened from Explorer. The
//! first zcel of a session creates a named pipe; a later launch finds it,
//! sends the files it was given (made absolute against its own working
//! directory) to that process and exits, and the first opens them as
//! files the platform hands over on macOS.
//!
//! The pipe is named after the user's SID (and whether the process is
//! elevated) and only that user may open it. A launch sends files only to
//! a pipe whose owning process runs as the same user, so a pipe another
//! user created first under the name gets nothing.
//!
//! The pipe is created with `FILE_FLAG_FIRST_PIPE_INSTANCE`, so exactly one
//! process owns the name; it belongs to the process and goes away with it,
//! so a crashed owner leaves nothing behind and the next launch takes the
//! name. The pipe exists before the window does: files sent while the
//! owner is still starting up queue and open as its launch files.
//!
//! `ZCEL_SINGLE_INSTANCE=0` starts a process of its own that neither sends
//! nor receives files, for tests and side-by-side builds.
// The Win32 named pipe calls have no safe wrapper in the standard library.
#![allow(unsafe_code)]

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE, LocalFree,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    CopySid, EqualSid, GetLengthSid, GetTokenInformation, PSECURITY_DESCRIPTOR, PSID,
    SECURITY_ATTRIBUTES, TOKEN_ELEVATION, TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TOKEN_USER,
    TokenElevation, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FlushFileBuffers, PIPE_ACCESS_DUPLEX,
};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
    GetNamedPipeServerSessionId, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE,
    PIPE_WAIT, WaitNamedPipeW,
};
use windows_sys::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

/// How long a launch waits for the running zcel to take its files before
/// opening them itself; tests may have a busy machine.
const HAND_OFF_TIMEOUT: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 10 });

/// The most UTF-16 units one hand-off may carry.
const MAX_MESSAGE: u32 = 1 << 20;

/// What this launch is.
pub enum Launch {
    /// The first zcel of the session. Each message is the files a later
    /// launch was given; an empty one is a launch with none.
    Owner(Receiver<Vec<PathBuf>>),
    /// The running zcel took the files; this process should exit.
    HandedOff,
    /// A process of its own: opted out, or the pipe could not be used.
    Standalone,
}

/// Becomes the session's zcel, or hands `files` to the one running.
pub fn claim(files: &[PathBuf]) -> Launch {
    if std::env::var_os("ZCEL_SINGLE_INSTANCE").is_some_and(|v| v == "0") {
        return Launch::Standalone;
    }
    let me = match Me::get() {
        Ok(me) => me,
        Err(e) => {
            eprintln!("zcel: cannot read this process's user: {e}");
            return Launch::Standalone;
        }
    };
    claim_name(&pipe_name(&me), &me, files)
}

/// This process's user and whether it runs elevated.
struct Me {
    user: UserSid,
    sid: String,
    elevated: bool,
}

impl Me {
    fn get() -> io::Result<Self> {
        let token = Token::of_process(None)?;
        let user = UserSid::of_token(&token)?;
        let sid = user.to_string_sid()?;
        let elevation = token.info(TokenElevation)?;
        // SAFETY: the buffer holds a TOKEN_ELEVATION and is aligned for it.
        let elevated =
            unsafe { (*elevation.as_ptr().cast::<TOKEN_ELEVATION>()).TokenIsElevated } != 0;
        Ok(Self {
            user,
            sid,
            elevated,
        })
    }
}

/// An open access token, closed on drop.
struct Token(HANDLE);

impl Token {
    /// The token of process `pid`, or of this process.
    fn of_process(pid: Option<u32>) -> io::Result<Self> {
        // SAFETY: plain calls; the current process's pseudo handle needs
        // no closing, an opened one is closed below.
        let process = match pid {
            None => unsafe { GetCurrentProcess() },
            Some(pid) => unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) },
        };
        if process.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut token: HANDLE = std::ptr::null_mut();
        // SAFETY: `process` is a valid process handle, `token` a valid out
        // pointer.
        let ok = unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } != 0;
        let err = io::Error::last_os_error();
        if pid.is_some() {
            // SAFETY: `process` was opened above and is not used again.
            unsafe { CloseHandle(process) };
        }
        if ok { Ok(Self(token)) } else { Err(err) }
    }

    /// The token's information of `class`, in a buffer aligned for any of
    /// the structures it may hold.
    fn info(&self, class: TOKEN_INFORMATION_CLASS) -> io::Result<Vec<u64>> {
        let mut len = 0;
        // SAFETY: asks only for the length; `len` is a valid out pointer.
        unsafe { GetTokenInformation(self.0, class, std::ptr::null_mut(), 0, &mut len) };
        if len == 0 {
            return Err(io::Error::last_os_error());
        }
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        // SAFETY: `buf` holds at least `len` bytes.
        let ok =
            unsafe { GetTokenInformation(self.0, class, buf.as_mut_ptr().cast(), len, &mut len) }
                != 0;
        if ok {
            Ok(buf)
        } else {
            Err(io::Error::last_os_error())
        }
    }
}

impl Drop for Token {
    fn drop(&mut self) {
        // SAFETY: the token was opened by `of_process` and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

/// A copy of a user's security identifier.
struct UserSid(Vec<u64>);

impl UserSid {
    /// The user process `pid` runs as.
    fn of_process(pid: u32) -> io::Result<Self> {
        Self::of_token(&Token::of_process(Some(pid))?)
    }

    fn of_token(token: &Token) -> io::Result<Self> {
        let info = token.info(TokenUser)?;
        // SAFETY: the buffer holds a TOKEN_USER, aligned for it, whose SID
        // points into the same buffer.
        let sid = unsafe { (*info.as_ptr().cast::<TOKEN_USER>()).User.Sid };
        Self::copy(sid)
    }

    /// Copies the SID `sid` points at, which must be valid.
    fn copy(sid: PSID) -> io::Result<Self> {
        // SAFETY: callers pass a valid SID.
        let len = unsafe { GetLengthSid(sid) };
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        // SAFETY: `buf` holds at least `len` bytes.
        if unsafe { CopySid(len, buf.as_mut_ptr().cast(), sid) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(buf))
    }

    fn as_psid(&self) -> PSID {
        // The functions it is passed to only read it.
        self.0.as_ptr().cast_mut().cast()
    }

    /// The SID in its `S-1-5-...` form.
    fn to_string_sid(&self) -> io::Result<String> {
        let mut text: *mut u16 = std::ptr::null_mut();
        // SAFETY: `self` holds a valid SID; `text` is a valid out pointer.
        if unsafe { ConvertSidToStringSidW(self.as_psid(), &mut text) } == 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: on success `text` is a NUL-terminated string the system
        // allocated, freed here once read.
        let s = unsafe {
            let len = (0..).take_while(|&i| *text.add(i) != 0).count();
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(text, len));
            LocalFree(text.cast());
            s
        };
        Ok(s)
    }

    /// The SID written as `S-1-5-...`; for the tests.
    #[cfg(test)]
    fn parse(text: &str) -> io::Result<Self> {
        use windows_sys::Win32::Security::Authorization::ConvertStringSidToSidW;
        let wtext = wide(text);
        let mut sid: PSID = std::ptr::null_mut();
        // SAFETY: `wtext` is NUL-terminated; `sid` is a valid out pointer.
        if unsafe { ConvertStringSidToSidW(wtext.as_ptr(), &mut sid) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let copy = Self::copy(sid);
        // SAFETY: the system allocated `sid`; it is not used again.
        unsafe { LocalFree(sid) };
        copy
    }
}

impl PartialEq for UserSid {
    fn eq(&self, other: &Self) -> bool {
        // SAFETY: both hold valid SIDs.
        unsafe { EqualSid(self.as_psid(), other.as_psid()) != 0 }
    }
}

fn claim_name(name: &str, me: &Me, files: &[PathBuf]) -> Launch {
    let files: Vec<PathBuf> = files
        .iter()
        .map(|f| std::path::absolute(f).unwrap_or_else(|_| f.clone()))
        .collect();
    // An owner that exits between our attempt to create the pipe and our
    // attempt to reach it hands the name to us: try again a few times.
    for _ in 0..5 {
        match serve(name, me) {
            Ok(rx) => return Launch::Owner(rx),
            // Another process holds the name.
            Err(e)
                if e.raw_os_error() == Some(ERROR_ACCESS_DENIED as i32)
                    || e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {}
            Err(e) => {
                eprintln!("zcel: cannot create the single-instance pipe: {e}");
                return Launch::Standalone;
            }
        }
        match hand_off(name, me, &files) {
            Ok(()) => return Launch::HandedOff,
            Err(HandOffError::Gone) => continue,
            Err(HandOffError::Failed(e)) => {
                eprintln!("zcel: cannot reach the running zcel: {e}");
                return Launch::Standalone;
            }
        }
    }
    Launch::Standalone
}

/// The pipe's name: one per user, Windows session and elevation, so an
/// elevated zcel and an ordinary one never hand files to each other.
fn pipe_name(me: &Me) -> String {
    let mut session = 0;
    // SAFETY: `session` is a valid place for the session id.
    unsafe { ProcessIdToSessionId(std::process::id(), &mut session) };
    let elevated = if me.elevated { "-elevated" } else { "" };
    format!(
        r"\\.\pipe\org.zcel.zcel-{session}-{}{elevated}",
        sanitise(&me.sid)
    )
}

/// `s` with anything but letters, digits, `-` and `_` as `_`.
fn sanitise(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Creates the pipe as its first instance and answers launches on a
/// thread of its own, passing their files to the receiver.
fn serve(name: &str, me: &Me) -> io::Result<Receiver<Vec<PathBuf>>> {
    let wname = wide(name);
    // Only this user may open the pipe: a protected DACL with one entry,
    // inheriting nothing.
    let sddl = wide(&format!("D:P(A;;GA;;;{})", me.sid));
    let mut descriptor: PSECURITY_DESCRIPTOR = std::ptr::null_mut();
    // SAFETY: `sddl` is NUL-terminated; `descriptor` is a valid out pointer.
    let made = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            std::ptr::null_mut(),
        )
    };
    if made == 0 {
        return Err(io::Error::last_os_error());
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    // SAFETY: `wname` is a NUL-terminated UTF-16 string and `attributes`
    // holds a valid descriptor, both outliving the call.
    let handle = unsafe {
        CreateNamedPipeW(
            wname.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            4096,
            64 * 1024,
            0,
            &attributes,
        )
    };
    let err = io::Error::last_os_error();
    // SAFETY: the system allocated `descriptor`; it is not used again.
    unsafe { LocalFree(descriptor) };
    if handle == INVALID_HANDLE_VALUE {
        return Err(err);
    }
    // SAFETY: `handle` is a pipe handle this process just opened and
    // nothing else owns.
    let pipe = unsafe { File::from_raw_handle(handle as RawHandle) };
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("single-instance".into())
        .spawn(move || listen(pipe, tx))?;
    Ok(rx)
}

fn listen(pipe: File, tx: Sender<Vec<PathBuf>>) {
    let handle = pipe.as_raw_handle();
    loop {
        // SAFETY: `handle` is the open pipe `pipe` owns; no OVERLAPPED,
        // as the pipe is synchronous.
        let connected = unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) } != 0
            || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
        if connected && let Ok(files) = read_message(&mut &pipe) {
            if tx.send(files).is_err() {
                // The app is going: closing the pipe frees the name.
                return;
            }
            let _ = (&pipe).write_all(&[1]);
            // SAFETY: as above. Waits until the launch has read the reply.
            unsafe { FlushFileBuffers(handle) };
        }
        // SAFETY: as above.
        unsafe { DisconnectNamedPipe(handle) };
    }
}

enum HandOffError {
    /// Nobody owns the pipe any more.
    Gone,
    Failed(io::Error),
}

/// Sends `files` to the process that owns the pipe and waits for it to
/// take them.
fn hand_off(name: &str, me: &Me, files: &[PathBuf]) -> Result<(), HandOffError> {
    let deadline = Instant::now() + HAND_OFF_TIMEOUT;
    let pipe = connect(name, deadline)?;
    let handle = pipe.as_raw_handle();
    // Only to a zcel this user runs in this Windows session: another user
    // could have created a pipe under the name first.
    let mut pid = 0;
    // SAFETY: valid out pointer; `handle` is the open pipe.
    if unsafe { GetNamedPipeServerProcessId(handle, &mut pid) } == 0 {
        return Err(HandOffError::Failed(io::Error::last_os_error()));
    }
    match UserSid::of_process(pid) {
        Ok(owner) if owner == me.user => {}
        Ok(_) => {
            return Err(HandOffError::Failed(io::Error::other(
                "the pipe belongs to another user",
            )));
        }
        Err(e) => return Err(HandOffError::Failed(e)),
    }
    let mut session = 0;
    let mut server_session = 0;
    // SAFETY: valid out pointers; `handle` is the open pipe.
    let same_session = unsafe {
        ProcessIdToSessionId(std::process::id(), &mut session) != 0
            && GetNamedPipeServerSessionId(handle, &mut server_session) != 0
    } && session == server_session;
    if !same_session {
        return Err(HandOffError::Failed(io::Error::other(
            "the pipe belongs to another session",
        )));
    }
    // This launch came from the user, so Windows lets it bring a window to
    // the front; let the running zcel do so instead.
    // SAFETY: plain call with a process id.
    unsafe { AllowSetForegroundWindow(pid) };
    let message = encode(files);
    // The reply is read on a thread so that a running zcel that never
    // answers leaves this launch to open its files itself.
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut pipe = pipe;
        let mut ack = [0u8; 1];
        let result = pipe
            .write_all(&message)
            .and_then(|()| pipe.read_exact(&mut ack));
        let _ = tx.send(result);
    });
    let wait = deadline.saturating_duration_since(Instant::now());
    match rx.recv_timeout(wait) {
        Ok(Ok(())) => Ok(()),
        // The owner went away before it answered.
        Ok(Err(_)) => Err(HandOffError::Gone),
        Err(_) => Err(HandOffError::Failed(io::Error::new(
            io::ErrorKind::TimedOut,
            "no answer",
        ))),
    }
}

/// Opens the client end of the pipe, waiting while another launch is
/// being answered.
fn connect(name: &str, deadline: Instant) -> Result<File, HandOffError> {
    let wname = wide(name);
    loop {
        match OpenOptions::new().read(true).write(true).open(name) {
            Ok(pipe) => return Ok(pipe),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(HandOffError::Gone),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(HandOffError::Failed(e));
                }
                let ms = u32::try_from(left.as_millis()).unwrap_or(u32::MAX).max(1);
                // SAFETY: `wname` is NUL-terminated and outlives the call.
                // Its result does not matter: the open above says why.
                unsafe { WaitNamedPipeW(wname.as_ptr(), ms) };
            }
            Err(e) => return Err(HandOffError::Failed(e)),
        }
    }
}

/// A count of UTF-16 units (little-endian `u32`), then each path in
/// UTF-16 followed by a 0.
fn encode(files: &[PathBuf]) -> Vec<u8> {
    let units: Vec<u16> = files
        .iter()
        .flat_map(|f| f.as_os_str().encode_wide().chain(Some(0)))
        .collect();
    let mut out = Vec::with_capacity(4 + units.len() * 2);
    out.extend_from_slice(&(units.len() as u32).to_le_bytes());
    for u in units {
        out.extend_from_slice(&u.to_le_bytes());
    }
    out
}

fn read_message(r: &mut impl Read) -> io::Result<Vec<PathBuf>> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len);
    if len > MAX_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message too long",
        ));
    }
    let mut bytes = vec![0u8; len as usize * 2];
    r.read_exact(&mut bytes)?;
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&b| u16::from_le_bytes(b))
        .collect();
    Ok(units
        .split(|&u| u == 0)
        .filter(|p| !p.is_empty())
        .map(|p| PathBuf::from(OsString::from_wide(p)))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip() {
        let files = vec![
            PathBuf::from(r"C:\Users\a b\Book 1.xlsx"),
            PathBuf::from(r"\\server\share\Résumé ✓.csv"),
        ];
        let bytes = encode(&files);
        assert_eq!(read_message(&mut bytes.as_slice()).unwrap(), files);
        assert!(
            read_message(&mut encode(&[]).as_slice())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn oversized_messages_are_refused() {
        let bytes = (MAX_MESSAGE + 1).to_le_bytes();
        assert!(read_message(&mut bytes.as_slice()).is_err());
    }

    #[test]
    fn names_hold_only_safe_characters() {
        assert_eq!(sanitise(r"DOM\a b.c"), "DOM_a_b_c");
        let me = Me::get().unwrap();
        assert!(me.sid.starts_with("S-1-"), "{}", me.sid);
        let name = pipe_name(&me);
        assert!(name.starts_with(r"\\.\pipe\org.zcel.zcel-"));
        assert!(!name[r"\\.\pipe\".len()..].contains('\\'));
    }

    #[test]
    fn sids_compare_by_user() {
        let me = Me::get().unwrap();
        // This process's user, read through its process id as a launch
        // reads the running zcel's.
        assert!(UserSid::of_process(std::process::id()).unwrap() == me.user);
        assert!(UserSid::parse(&me.sid).unwrap() == me.user);
        // LocalSystem and a made-up account are someone else.
        assert!(UserSid::parse("S-1-5-18").unwrap() != me.user);
        assert!(UserSid::parse("S-1-5-21-1-2-3-1001").unwrap() != me.user);
        assert!(UserSid::parse("not a sid").is_err());
    }

    #[test]
    fn a_second_launch_hands_its_files_to_the_first() {
        let name = format!(r"\\.\pipe\org.zcel.zcel-test-{}", std::process::id());
        let me = Me::get().unwrap();
        let Launch::Owner(rx) = claim_name(&name, &me, &[]) else {
            panic!("the first launch should own the pipe");
        };
        let relative = PathBuf::from("some book.xlsx");
        let absolute = std::path::absolute(&relative).unwrap();
        assert!(matches!(
            claim_name(&name, &me, std::slice::from_ref(&relative)),
            Launch::HandedOff
        ));
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(60)).unwrap(),
            vec![absolute]
        );
        // A launch with no files says so too, and several in a row are
        // each answered.
        for _ in 0..3 {
            assert!(matches!(claim_name(&name, &me, &[]), Launch::HandedOff));
            assert!(rx.recv_timeout(Duration::from_secs(60)).unwrap().is_empty());
        }
    }
}

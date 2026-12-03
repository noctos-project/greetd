//! What `login(1)` does on illumos and Solaris, and greetd has to do there
//! in its place when it works on the system console:
//!
//! - hand the console's devices (frame buffer, keyboard, mouse, sound, ...)
//!   to the user, as listed in `/etc/logindevperm`, and back to root;
//! - write the login record (`utmpx`, `wtmpx`) that `who(1)` and the
//!   console-user checks of the system read;
//! - give the session a `PATH`;
//!
//! and, because a graphical session can die without restoring them, put the
//! display and the keyboard back into the state a text program needs before
//! a greeter starts.
//!
//! None of it is fatal: a failure is reported and the login carries on.

use std::{ffi::CString, io::Write, os::unix::io::RawFd};

use libc::{c_char, c_int, gid_t, pid_t, uid_t};

use crate::terminal::Terminal;

/// The system console.
const CONSOLE: &str = "/dev/console";

// <sys/kd.h>: KDIOC is ('K' << 8); KDSETMODE is (KDIOC | 10).
const KDSETMODE: c_int = 0x4b0a;
const KD_TEXT: c_int = 0;
// <sys/kbio.h>: KIOC is ('k' << 8); on x86 KIOCTRANS is (KIOC | 30);
// KIOCSDIRECT is (KIOC | 10). <sys/kbd.h>: TR_ASCII is 1.
const KIOCTRANS: c_int = 0x6b1e;
const KIOCSDIRECT: c_int = 0x6b0a;
const TR_ASCII: c_int = 1;

/// The `ut_id` of greetd's record for the console; `ttymon` uses `co`
/// followed by two digits for its own.
const UT_ID: &[u8; 4] = b"gdco";
#[cfg(not(target_os = "linux"))]
const WTMPX_FILE: &str = "/var/adm/wtmpx";

#[cfg_attr(not(target_os = "linux"), link(name = "devinfo"))]
extern "C" {
    // libdevinfo(3LIB); errors go to syslog when no callback is given.
    fn di_devperm_login(
        ttyn: *const c_char,
        uid: uid_t,
        gid: gid_t,
        errmsg: Option<extern "C" fn(*mut c_char)>,
    ) -> c_int;
    fn di_devperm_logout(ttyn: *const c_char) -> c_int;
}

/// Whether greetd's standard input is the system console.
pub fn stdin_is_console() -> bool {
    matches!(Terminal::stdin().ttyname(), Ok(name) if name == CONSOLE)
}

fn with_device(path: &str, flags: c_int, what: &str, f: impl FnOnce(RawFd) -> c_int) {
    let cpath = CString::new(path).expect("device paths have no NUL");
    // SAFETY: a valid C string; the descriptor is closed below.
    let fd = unsafe { libc::open(cpath.as_ptr(), flags | libc::O_NOCTTY) };
    if fd < 0 {
        eprintln!(
            "console: unable to open {path}: {}",
            std::io::Error::last_os_error()
        );
        return;
    }
    if f(fd) != 0 {
        eprintln!(
            "console: unable to {what}: {}",
            std::io::Error::last_os_error()
        );
    }
    // SAFETY: fd was opened above.
    unsafe { libc::close(fd) };
}

/// Put the display into text mode and the keyboard into translated mode,
/// and clear the screen. A compositor that was killed leaves the display in
/// graphics mode and the keyboard untranslated; nothing else resets them.
pub fn console_reset() {
    with_device("/dev/fb", libc::O_RDWR, "set text mode", |fd| {
        // SAFETY: KDSETMODE takes its argument by value.
        unsafe { libc::ioctl(fd, KDSETMODE as _, KD_TEXT) }
    });
    with_device("/dev/kbd", libc::O_RDONLY, "reset the keyboard", |fd| {
        let mut translate: c_int = TR_ASCII;
        let mut direct: c_int = 0;
        // SAFETY: both requests take a pointer to an int.
        unsafe {
            let a = libc::ioctl(fd, KIOCTRANS as _, &mut translate as *mut c_int);
            let b = libc::ioctl(fd, KIOCSDIRECT as _, &mut direct as *mut c_int);
            if a != 0 {
                a
            } else {
                b
            }
        }
    });
    // Erase the display and home the cursor (ANSI; the console emulates it).
    let mut out = std::io::stdout();
    let _ = out.write_all(b"\x1b[2J\x1b[H");
    let _ = out.flush();
}

/// Give the console and the devices of `/etc/logindevperm` to a user.
pub fn devices_to(uid: uid_t, gid: gid_t) {
    let console = CString::new(CONSOLE).expect("no NUL");
    // SAFETY: a valid C string; no callback.
    if unsafe { di_devperm_login(console.as_ptr(), uid, gid, None) } != 0 {
        eprintln!("console: di_devperm_login failed for uid {uid} (see syslog)");
    }
}

/// Give the devices of `/etc/logindevperm` back to root.
pub fn devices_to_root() {
    let console = CString::new(CONSOLE).expect("no NUL");
    // SAFETY: a valid C string.
    if unsafe { di_devperm_logout(console.as_ptr()) } != 0 {
        eprintln!("console: di_devperm_logout failed");
    }
}

fn copy_field(dst: &mut [c_char], src: &[u8]) {
    for (d, s) in dst.iter_mut().zip(src.iter()) {
        *d = *s as c_char;
    }
}

fn record(kind: libc::c_short, user: &str, pid: pid_t) {
    // SAFETY: utmpx is plain data; all-zero is a valid value.
    let mut ut: libc::utmpx = unsafe { std::mem::zeroed() };
    copy_field(&mut ut.ut_user, user.as_bytes());
    copy_field(&mut ut.ut_id, UT_ID);
    copy_field(&mut ut.ut_line, b"console");
    ut.ut_pid = pid;
    ut.ut_type = kind;
    let mut now = libc::timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    // SAFETY: a valid timeval; no time zone.
    unsafe { libc::gettimeofday(&mut now, std::ptr::null_mut()) };
    ut.ut_tv.tv_sec = now.tv_sec as _;
    ut.ut_tv.tv_usec = now.tv_usec as _;

    // SAFETY: the utmpx functions keep their position in static storage;
    // the session worker has one thread.
    unsafe {
        libc::setutxent();
        if libc::pututxline(&ut).is_null() {
            eprintln!(
                "console: unable to write the login record: {}",
                std::io::Error::last_os_error()
            );
        }
        libc::endutxent();
    }
    #[cfg(not(target_os = "linux"))]
    {
        let wtmpx = CString::new(WTMPX_FILE).expect("no NUL");
        // SAFETY: valid pointers.
        unsafe { libc::updwtmpx(wtmpx.as_ptr(), &mut ut) };
    }
}

/// Record that a user's session started on the console, led by `pid`.
pub fn login_record(user: &str, pid: pid_t) {
    record(libc::USER_PROCESS, user, pid);
}

/// Record that the session led by `pid` ended.
pub fn logout_record(user: &str, pid: pid_t) {
    record(libc::DEAD_PROCESS, user, pid);
}

/// The `PATH` `login(1)` gives by default.
pub fn default_path(uid: uid_t) -> &'static str {
    if uid == 0 {
        "/usr/sbin:/usr/bin"
    } else {
        "/usr/bin"
    }
}

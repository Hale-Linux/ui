//! Checks a password with PAM, the way the login screen does.

use hale_ui::Secret;
use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::Path,
    ptr,
};
use zeroize::Zeroizing;

/// The name of the PAM service.
pub const SERVICE: &str = "hale-approve";

/// What came out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proof {
    /// It is the password of this account.
    Right,
    /// It is not.
    Wrong,
    /// It could not be found out.
    Broken(String),
}

const SUCCESS: c_int = 0;
const BUFFER: c_int = 5;
const DENIED: c_int = 6;
const WRONG: c_int = 7;
const TOO_MANY: c_int = 11;
const CONVERSATION: c_int = 19;
const SILENT: c_int = 0x8000;
const NO_EMPTY: c_int = 0x0001;
const ECHO_OFF: c_int = 1;
const ECHO_ON: c_int = 2;

#[repr(C)]
struct Message {
    style: c_int,
    text: *const c_char,
}

#[repr(C)]
struct Response {
    text: *mut c_char,
    code: c_int,
}

type Talk = extern "C" fn(c_int, *mut *const Message, *mut *mut Response, *mut c_void) -> c_int;

#[repr(C)]
struct Conversation {
    talk: Talk,
    data: *mut c_void,
}

enum Handle {}

#[link(name = "pam")]
unsafe extern "C" {
    fn pam_start(service: *const c_char, user: *const c_char, c: *const Conversation, h: *mut *mut Handle) -> c_int;
    fn pam_start_confdir(
        service: *const c_char,
        user: *const c_char,
        c: *const Conversation,
        dir: *const c_char,
        h: *mut *mut Handle,
    ) -> c_int;
    fn pam_authenticate(h: *mut Handle, flags: c_int) -> c_int;
    fn pam_acct_mgmt(h: *mut Handle, flags: c_int) -> c_int;
    fn pam_strerror(h: *mut Handle, code: c_int) -> *const c_char;
    fn pam_end(h: *mut Handle, status: c_int) -> c_int;
}

/// The one answer we can give.
struct Answer {
    password: Zeroizing<Vec<u8>>,
    given: bool,
}

extern "C" fn talk(count: c_int, asked: *mut *const Message, out: *mut *mut Response, data: *mut c_void) -> c_int {
    let count = match usize::try_from(count) {
        Ok(n @ 1..=32) if !asked.is_null() && !out.is_null() && !data.is_null() => n,
        _ => return CONVERSATION,
    };
    // SAFETY: `data` is the `Answer` that `check` keeps alive and touches nowhere else until PAM is done.
    let answer = unsafe { &mut *data.cast::<Answer>() };
    // SAFETY: plain allocation; PAM frees it with free(3).
    let replies = unsafe { libc::calloc(count, size_of::<Response>()) }.cast::<Response>();
    if replies.is_null() {
        return BUFFER;
    }
    let mut bad = false;
    for i in 0..count {
        // SAFETY: PAM on Linux passes an array of `count` pointers to messages.
        let style = unsafe { (**asked.add(i)).style };
        match style {
            // Only one question for something secret can be answered; a second one is about something else.
            ECHO_OFF if !answer.given => {
                answer.given = true;
                // SAFETY: the password ends with a zero byte; `replies` has room for `count` answers.
                unsafe { (*replies.add(i)).text = libc::strdup(answer.password.as_ptr().cast()) };
            }
            ECHO_OFF | ECHO_ON => bad = true,
            _ => {}
        }
    }
    if bad {
        for i in 0..count {
            // SAFETY: every text is null or came from strdup; wiped and freed exactly once.
            unsafe {
                let text = (*replies.add(i)).text;
                if !text.is_null() {
                    libc::explicit_bzero(text.cast(), libc::strlen(text));
                    libc::free(text.cast());
                }
            }
        }
        // SAFETY: came from calloc above.
        unsafe { libc::free(replies.cast()) };
        return CONVERSATION;
    }
    // SAFETY: checked above that `out` is a valid place for the pointer.
    unsafe { *out = replies };
    SUCCESS
}

/// Asks PAM whether `password` belongs to `user`. Takes as long as PAM wants, two seconds after a wrong
/// one, so it belongs on a thread of its own. `rules` is another place for the PAM file, for tests.
pub fn check(user: &str, password: &Secret, rules: Option<&Path>) -> Proof {
    if password.reveal().is_empty() || password.reveal().contains('\0') {
        return Proof::Wrong;
    }
    let mut text = Zeroizing::new(Vec::with_capacity(password.reveal().len() + 1));
    text.extend_from_slice(password.reveal().as_bytes());
    text.push(0);
    let mut answer = Answer { password: text, given: false };
    let (Ok(service), Ok(user)) = (CString::new(SERVICE), CString::new(user)) else {
        return Proof::Broken("the name of the account cannot be used".into());
    };
    let dir = rules.map(|p| CString::new(p.as_os_str().as_encoded_bytes()));
    let conversation = Conversation { talk, data: ptr::from_mut(&mut answer).cast() };
    let mut handle: *mut Handle = ptr::null_mut();
    // SAFETY: all strings end with a zero byte and, like the conversation, live until `pam_end`. Every
    // function gets the handle that `pam_start` made, and nothing uses it after `pam_end`.
    unsafe {
        let started = match &dir {
            None => pam_start(service.as_ptr(), user.as_ptr(), &conversation, &mut handle),
            Some(Ok(d)) => pam_start_confdir(service.as_ptr(), user.as_ptr(), &conversation, d.as_ptr(), &mut handle),
            Some(Err(_)) => return Proof::Broken("the folder with the rules cannot be used".into()),
        };
        if started != SUCCESS || handle.is_null() {
            return Proof::Broken(format!("PAM does not start: {started}"));
        }
        let mut code = pam_authenticate(handle, SILENT | NO_EMPTY);
        let known = code == SUCCESS;
        if known {
            code = pam_acct_mgmt(handle, SILENT | NO_EMPTY);
        }
        let proof = match code {
            SUCCESS => Proof::Right,
            DENIED | WRONG | TOO_MANY if !known => Proof::Wrong,
            _ => {
                let why = pam_strerror(handle, code);
                let why = if why.is_null() { "".into() } else { CStr::from_ptr(why).to_string_lossy() };
                Proof::Broken(format!("PAM says {code}: {why}"))
            }
        };
        pam_end(handle, code);
        proof
    }
}

/// The name of an account.
pub fn account(uid: u32) -> Option<String> {
    let mut buffer = vec![0u8; 16 << 10];
    // SAFETY: `entry` is plain data; getpwuid_r fills it with pointers into `buffer`, which stays alive
    // while the name is copied, and does not write beyond its length.
    unsafe {
        let mut entry: libc::passwd = std::mem::zeroed();
        let mut found = ptr::null_mut();
        let r = libc::getpwuid_r(uid, &mut entry, buffer.as_mut_ptr().cast(), buffer.len(), &mut found);
        if r != 0 || found.is_null() || entry.pw_name.is_null() {
            return None;
        }
        CStr::from_ptr(entry.pw_name).to_str().ok().map(str::to_owned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf, process::Command};

    fn secret(text: &str) -> Secret {
        Secret::new(text.to_owned())
    }

    /// A folder with rules that ask a small script whether the password is right.
    fn rules(name: &str, account: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hale-approve-pam-{}-{name}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let script = dir.join("ask");
        // Another process writes it. What this one has open for writing is open too in whatever another test starts at
        // that moment; the system refuses to run it then, and the right password counts as a wrong one.
        let put = r#"printf %s "$2" >"$1" && chmod 755 "$1""#;
        let text = "#!/bin/sh\nread -r p\n[ \"$PAM_USER/$p\" = \"nobody/ışık 1\" ]\n";
        assert!(Command::new("sh").args(["-c", put, "sh"]).arg(&script).arg(text).status().unwrap().success());
        let auth = format!("auth [success=1 default=ignore] pam_exec.so quiet expose_authtok {}\n", script.display());
        let rest = format!("auth requisite pam_deny.so\nauth required pam_permit.so\naccount required {account}.so\n");
        fs::write(dir.join(SERVICE), auth + &rest).unwrap();
        dir
    }

    #[test]
    fn only_the_right_password_is_right() {
        let dir = rules("right", "pam_permit");
        let ask = |p: &str| check("nobody", &secret(p), Some(&dir));
        assert_eq!(ask("ışık 1"), Proof::Right);
        assert_eq!(ask("ışık 2"), Proof::Wrong);
        assert_eq!(ask(""), Proof::Wrong);
        assert_eq!(ask("ışık 1\0x"), Proof::Wrong);
        assert_eq!(check("daemon", &secret("ışık 1"), Some(&dir)), Proof::Wrong);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_closed_account_is_not_enough() {
        let dir = rules("closed", "pam_deny");
        assert!(matches!(check("nobody", &secret("ışık 1"), Some(&dir)), Proof::Broken(_)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn without_rules_nothing_is_right() {
        let dir = std::env::temp_dir().join(format!("hale-approve-none-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        assert_ne!(check("nobody", &secret("x"), Some(&dir)), Proof::Right);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn accounts_have_names() {
        assert_eq!(account(0).as_deref(), Some("root"));
        assert_eq!(account(4_000_000_000), None);
    }
}

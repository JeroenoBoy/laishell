//! Minimal PAM password check for the lockscreen (links `libpam`).

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;
use std::ptr;

const PAM_SUCCESS: c_int = 0;
const PAM_BUF_ERR: c_int = 5;
const PAM_CONV_ERR: c_int = 19;
const PAM_PROMPT_ECHO_OFF: c_int = 1;
const PAM_PROMPT_ECHO_ON: c_int = 2;
#[repr(C)]
struct PamMessage {
    msg_style: c_int,
    msg: *const c_char,
}

#[repr(C)]
struct PamResponse {
    resp: *mut c_char,
    resp_retcode: c_int,
}

#[repr(C)]
struct PamConv {
    conv: extern "C" fn(c_int, *mut *const PamMessage, *mut *mut PamResponse, *mut c_void) -> c_int,
    appdata_ptr: *mut c_void,
}

#[link(name = "pam")]
extern "C" {
    fn pam_start(
        service: *const c_char,
        user: *const c_char,
        conv: *const PamConv,
        handle: *mut *mut c_void,
    ) -> c_int;
    fn pam_authenticate(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_acct_mgmt(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_setcred(handle: *mut c_void, flags: c_int) -> c_int;
    fn pam_end(handle: *mut c_void, status: c_int) -> c_int;
    fn pam_strerror(handle: *mut c_void, errnum: c_int) -> *const c_char;
}

extern "C" {
    fn calloc(n: usize, size: usize) -> *mut c_void;
    fn strdup(s: *const c_char) -> *mut c_char;
}

const PAM_REFRESH_CRED: c_int = 0x0010;

/// Answers every prompt with the password; info / error messages get empty replies.
extern "C" fn conversation(
    num_msg: c_int,
    msg: *mut *const PamMessage,
    resp: *mut *mut PamResponse,
    appdata: *mut c_void,
) -> c_int {
    if num_msg <= 0 || msg.is_null() || resp.is_null() {
        return PAM_CONV_ERR;
    }
    let password = appdata as *const c_char;
    unsafe {
        let replies =
            calloc(num_msg as usize, std::mem::size_of::<PamResponse>()) as *mut PamResponse;
        if replies.is_null() {
            return PAM_BUF_ERR;
        }
        for i in 0..num_msg as usize {
            // Linux-PAM passes an array of pointers.
            let m = *msg.add(i);
            if m.is_null() {
                continue;
            }
            let style = (*m).msg_style;
            if style == PAM_PROMPT_ECHO_OFF || style == PAM_PROMPT_ECHO_ON {
                (*replies.add(i)).resp = strdup(password);
            }
        }
        *resp = replies;
    }
    PAM_SUCCESS
}

/// Why a password check failed.
#[derive(Debug, Clone, PartialEq)]
pub enum PamError {
    /// The PAM stack itself is unusable: no such service, a module that isn't installed, a
    /// broken config. Another password won't help, so the lockscreen says so instead of
    /// calling a perfectly good password "wrong".
    Setup(String),
    /// PAM ran and rejected this password.
    Rejected(String),
}

impl std::fmt::Display for PamError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Setup(m) | Self::Rejected(m) => f.write_str(m),
        }
    }
}

/// PAM return codes that mean "the stack can't run", not "wrong password".
fn is_setup_failure(rc: c_int) -> bool {
    const PAM_SERVICE_ERR: c_int = 3;
    const PAM_SYSTEM_ERR: c_int = 4;
    const PAM_AUTHINFO_UNAVAIL: c_int = 9;
    const PAM_CONV_ERR: c_int = 19;
    const PAM_ABORT: c_int = 26;
    const PAM_MODULE_UNKNOWN: c_int = 28;
    matches!(
        rc,
        PAM_SERVICE_ERR
            | PAM_SYSTEM_ERR
            | PAM_AUTHINFO_UNAVAIL
            | PAM_CONV_ERR
            | PAM_ABORT
            | PAM_MODULE_UNKNOWN
    )
}

/// Somewhere for `pam_service` to point at. Returns the problem, if there is one, so the
/// lockscreen can warn before anything is typed. Kept short: it is drawn under the field.
pub fn service_problem(service: &str) -> Option<String> {
    let service = service.trim();
    if service.is_empty() {
        return Some("No PAM service set".to_string());
    }
    if service.contains('/') {
        return Some("pam_service needs a name".to_string());
    }
    if Path::new("/etc/pam.d").join(service).is_file() {
        return None;
    }
    Some(format!("No PAM service: {service}"))
}

/// Checks `password` for `user` with the PAM `service`. Blocking: call off the UI thread.
pub fn authenticate(service: &str, user: &str, password: &str) -> Result<(), PamError> {
    let service = CString::new(service)
        .map_err(|_| PamError::Setup("bad PAM service name (contains a NUL byte)".to_string()))?;
    let user = CString::new(user)
        .map_err(|_| PamError::Setup("bad user name (contains a NUL byte)".to_string()))?;
    let password = CString::new(password)
        .map_err(|_| PamError::Setup("password contains a NUL byte".to_string()))?;

    let conv = PamConv {
        conv: conversation,
        appdata_ptr: password.as_ptr() as *mut c_void,
    };
    let mut handle: *mut c_void = ptr::null_mut();

    unsafe {
        let rc = pam_start(service.as_ptr(), user.as_ptr(), &conv, &mut handle);
        if rc != PAM_SUCCESS || handle.is_null() {
            return Err(PamError::Setup(format!(
                "pam_start failed ({rc}) — is the PAM service installed?"
            )));
        }
        let mut rc = pam_authenticate(handle, 0);
        if rc == PAM_SUCCESS {
            rc = pam_acct_mgmt(handle, 0);
        }
        let result = if rc == PAM_SUCCESS {
            // Refresh credentials (e.g. Kerberos tickets); failure here doesn't block unlocking.
            let _ = pam_setcred(handle, PAM_REFRESH_CRED);
            Ok(())
        } else {
            let msg_ptr = pam_strerror(handle, rc);
            let msg = if msg_ptr.is_null() {
                format!("authentication failed ({rc})")
            } else {
                CStr::from_ptr(msg_ptr).to_string_lossy().into_owned()
            };
            Err(if is_setup_failure(rc) {
                PamError::Setup(format!("{msg} ({rc})"))
            } else {
                PamError::Rejected(msg)
            })
        };
        pam_end(handle, rc);
        let mut bytes = password.into_bytes_with_nul();
        bytes.fill(0);
        result
    }
}

/// Login name of the current user.
pub fn current_user() -> String {
    std::env::var("USER")
        .ok()
        .filter(|u| !u.is_empty())
        .or_else(|| {
            let uid = unsafe { getuid() };
            let pw = unsafe { getpwuid(uid) };
            if pw.is_null() {
                None
            } else {
                unsafe { CStr::from_ptr((*pw).pw_name) }
                    .to_str()
                    .ok()
                    .map(str::to_string)
            }
        })
        .unwrap_or_else(|| "user".to_string())
}

/// `struct passwd` from `<pwd.h>`.
#[repr(C)]
pub struct Passwd {
    pub pw_name: *const c_char,
    pub pw_passwd: *const c_char,
    pub pw_uid: u32,
    pub pw_gid: u32,
    pub pw_gecos: *const c_char,
    pub pw_dir: *const c_char,
    pub pw_shell: *const c_char,
}

extern "C" {
    fn getuid() -> u32;
    pub fn getpwuid(uid: u32) -> *const Passwd;
    pub fn getpwnam(name: *const c_char) -> *const Passwd;
}

pub fn current_uid() -> u32 {
    unsafe { getuid() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_service_names_that_cannot_work() {
        assert!(service_problem("").is_some());
        assert!(service_problem("  ").is_some());
        // A path is a common mix-up: only the file name belongs in `.pam_service`.
        assert!(service_problem("/etc/pam.d/login").is_some());
        assert!(service_problem("laishell-test-does-not-exist").is_some());
    }

    #[test]
    fn accepts_a_service_that_exists() {
        // `login` is in /etc/pam.d on every distribution that ships PAM.
        if Path::new("/etc/pam.d/login").is_file() {
            assert_eq!(service_problem("login"), None);
        }
    }

    #[test]
    fn separates_setup_failures_from_wrong_passwords() {
        // PAM_AUTH_ERR (6) is a wrong password; PAM_ABORT (26) is a broken stack.
        assert!(!is_setup_failure(6));
        assert!(is_setup_failure(26));
        assert!(is_setup_failure(4));
    }

    #[test]
    fn setup_errors_read_like_the_problem() {
        let e = PamError::Setup("no /etc/pam.d/laishell".into());
        assert_eq!(e.to_string(), "no /etc/pam.d/laishell");
    }
}

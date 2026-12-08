//! Minimal PAM password check for the lockscreen (links `libpam`).

use std::ffi::{c_char, c_int, c_void, CStr, CString};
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

/// Checks `password` for `user` with the PAM `service`. Blocking: call off the UI thread.
pub fn authenticate(service: &str, user: &str, password: &str) -> Result<(), String> {
    let service = CString::new(service).map_err(|_| "bad PAM service name".to_string())?;
    let user = CString::new(user).map_err(|_| "bad user name".to_string())?;
    let password = CString::new(password).map_err(|_| "password contains a NUL byte".to_string())?;

    let conv = PamConv {
        conv: conversation,
        appdata_ptr: password.as_ptr() as *mut c_void,
    };
    let mut handle: *mut c_void = ptr::null_mut();

    unsafe {
        let rc = pam_start(service.as_ptr(), user.as_ptr(), &conv, &mut handle);
        if rc != PAM_SUCCESS || handle.is_null() {
            return Err(format!("pam_start failed ({rc})"));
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
            let msg = pam_strerror(handle, rc);
            Err(if msg.is_null() {
                format!("authentication failed ({rc})")
            } else {
                CStr::from_ptr(msg).to_string_lossy().into_owned()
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

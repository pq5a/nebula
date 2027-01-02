//! Running as administrator, which Nebula only needs while setup installs it.

use std::{
    ffi::{c_void, OsString},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
};

use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    Security::{
        DuplicateTokenEx, EqualSid, GetTokenInformation, SecurityImpersonation, TokenElevationType,
        TokenElevationTypeFull, TokenPrimary, TokenUser, TOKEN_ADJUST_DEFAULT,
        TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY, TOKEN_USER,
    },
    System::Threading::{
        CreateProcessWithTokenW, GetCurrentProcess, OpenProcess, OpenProcessToken,
        CREATE_UNICODE_ENVIRONMENT, PROCESS_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
        STARTUPINFOW,
    },
    UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId},
};

use crate::shortcuts::wide;

/// A handle that is closed when dropped.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: only made from handles that were opened here, and closed once.
        unsafe { CloseHandle(self.0) };
    }
}

impl Owned {
    fn new(handle: HANDLE) -> Option<Self> {
        (!handle.is_null()).then_some(Self(handle))
    }
}

fn token_of(process: HANDLE, access: u32) -> Option<Owned> {
    let mut token = null_mut();
    // SAFETY: a bad process handle is refused, and `token` takes the result.
    let is_open = unsafe { OpenProcessToken(process, access, &mut token) } != 0;
    is_open.then(|| Owned::new(token)).flatten()
}

/// Whether this copy runs as administrator while the user's other programs do not.
pub fn is_elevated() -> bool {
    // SAFETY: this handle needs no closing.
    let Some(token) = token_of(unsafe { GetCurrentProcess() }, TOKEN_QUERY) else {
        return false;
    };
    let (mut kind, mut length) = (0i32, 0);
    // SAFETY: the buffer is one number, which is what this asks for.
    let is_read = unsafe {
        GetTokenInformation(
            token.0,
            TokenElevationType,
            (&raw mut kind).cast(),
            size_of::<i32>() as u32,
            &mut length,
        )
    } != 0;
    is_read && kind == TokenElevationTypeFull
}

/// The user a token is for. The identifier it points to is inside the returned buffer.
fn user_of(token: &Owned) -> Option<Vec<u64>> {
    let mut length = 0;
    // SAFETY: the first call only asks for the length, and the second gets a buffer that long.
    unsafe {
        GetTokenInformation(token.0, TokenUser, null_mut(), 0, &mut length);
        let mut data = vec![0u64; (length as usize).div_ceil(8)];
        let is_read = length as usize >= size_of::<TOKEN_USER>()
            && GetTokenInformation(
                token.0,
                TokenUser,
                data.as_mut_ptr().cast(),
                length,
                &mut length,
            ) != 0;
        is_read.then_some(data)
    }
}

fn is_same_user(a: &Owned, b: &Owned) -> bool {
    let (Some(a), Some(b)) = (user_of(a), user_of(b)) else {
        return false;
    };
    // SAFETY: both buffers start with a `TOKEN_USER` and outlive the call.
    unsafe {
        let sid = |data: &[u64]| (*data.as_ptr().cast::<TOKEN_USER>()).User.Sid;
        EqualSid(sid(&a), sid(&b)) != 0
    }
}

/// This program's variables and one more, as Windows wants them.
fn environment(variable: &str) -> Vec<u16> {
    let mut all: Vec<(OsString, OsString)> = std::env::vars_os()
        .filter(|(name, _)| !name.eq_ignore_ascii_case(variable))
        .collect();
    all.push((variable.into(), "1".into()));
    all.sort_by_key(|(name, _)| name.to_ascii_uppercase());
    let mut block = Vec::new();
    for (name, value) in all {
        block.extend(name.encode_wide());
        block.push(u16::from(b'='));
        block.extend(value.encode_wide());
        block.push(0);
    }
    block.push(0);
    block
}

/// Starts `exe` the way the user's desktop would, without this copy's administrator rights.
/// `false` if that is not possible, such as when the administrator is another user, whose
/// settings the new copy would not find.
pub fn start_without(exe: &Path, variable: &str) -> bool {
    let mut shell = 0;
    // SAFETY: a missing window gives no process, which is then refused.
    let process = unsafe {
        GetWindowThreadProcessId(GetShellWindow(), &mut shell);
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, shell)
    };
    let Some(process) = Owned::new(process) else {
        return false;
    };
    // SAFETY: this handle needs no closing.
    let mine = token_of(unsafe { GetCurrentProcess() }, TOKEN_QUERY);
    let (Some(token), Some(mine)) = (token_of(process.0, TOKEN_DUPLICATE | TOKEN_QUERY), mine)
    else {
        return false;
    };
    if !is_same_user(&token, &mine) {
        return false;
    }

    let access = TOKEN_QUERY
        | TOKEN_DUPLICATE
        | TOKEN_ASSIGN_PRIMARY
        | TOKEN_ADJUST_DEFAULT
        | TOKEN_ADJUST_SESSIONID;
    let mut copy = null_mut();
    // SAFETY: the token is open, and `copy` takes the result.
    let is_copied = unsafe {
        DuplicateTokenEx(
            token.0,
            access,
            null(),
            SecurityImpersonation,
            TokenPrimary,
            &mut copy,
        )
    } != 0;
    let Some(copy) = is_copied.then(|| Owned::new(copy)).flatten() else {
        return false;
    };

    let name = wide(exe);
    let mut command: Vec<u16> = [u16::from(b'"')]
        .into_iter()
        .chain(exe.as_os_str().encode_wide())
        .chain([u16::from(b'"'), 0])
        .collect();
    let folder = exe.parent().map(wide);
    let variables = environment(variable);
    // SAFETY: every text ends in a zero and outlives the call, the variables end in two, and the
    // two handles that come back are closed.
    unsafe {
        let mut start: STARTUPINFOW = std::mem::zeroed();
        start.cb = size_of::<STARTUPINFOW>() as u32;
        let mut made: PROCESS_INFORMATION = std::mem::zeroed();
        let is_started = CreateProcessWithTokenW(
            copy.0,
            0,
            name.as_ptr(),
            command.as_mut_ptr(),
            CREATE_UNICODE_ENVIRONMENT,
            variables.as_ptr().cast::<c_void>(),
            folder.as_ref().map_or(null(), |folder| folder.as_ptr()),
            &start,
            &mut made,
        ) != 0;
        if is_started {
            drop((Owned(made.hProcess), Owned(made.hThread)));
        }
        is_started
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_new_copy_gets_every_variable_and_the_reason() {
        let block = environment("NEBULA_TEST_REASON");
        assert!(block.ends_with(&[0, 0]));
        let text = String::from_utf16_lossy(&block);
        let all: Vec<&str> = text.trim_end_matches('\0').split('\0').collect();
        assert!(all.contains(&"NEBULA_TEST_REASON=1"));
        assert_eq!(all.len(), std::env::vars_os().count() + 1);
    }

    #[test]
    fn a_program_has_the_same_user_as_itself() {
        let mine = || token_of(unsafe { GetCurrentProcess() }, TOKEN_QUERY).unwrap();
        assert!(is_same_user(&mine(), &mine()));
    }
}

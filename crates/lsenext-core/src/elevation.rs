use crate::links::LinkKind;
#[cfg(windows)]
use std::ffi::OsStr;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const ERROR_CANCELLED: i32 = 1223;

pub fn elevate_drop(helper: &Path, kind: LinkKind, target: &Path) -> Result<(), std::io::Error> {
    run_elevated(helper, &[kind.drop_subcommand().into(), target.into()])
}

pub fn elevate_create(
    helper: &Path,
    kind: LinkKind,
    target: &Path,
    sources: &[PathBuf],
) -> Result<(), std::io::Error> {
    let mut args: Vec<OsString> = vec![
        "create-links".into(),
        kind.cli_name().into(),
        target.into(),
    ];
    args.extend(sources.iter().map(OsString::from));
    run_elevated(helper, &args)
}

/// Whether the user answered "No" to the administrator prompt.
pub fn is_elevation_declined(error: &std::io::Error) -> bool {
    error.raw_os_error() == Some(ERROR_CANCELLED)
}

/// Appends one argument, quoted so that `CommandLineToArgvW` and Rust's own
/// parser read it back unchanged. Backslashes are special only before a quote,
/// which includes the closing quote: `D:\` has to become `"D:\\"`.
#[cfg_attr(not(windows), allow(dead_code))]
fn push_quoted(command_line: &mut Vec<u16>, argument: impl Iterator<Item = u16>) {
    const QUOTE: u16 = b'"' as u16;
    const BACKSLASH: u16 = b'\\' as u16;
    if !command_line.is_empty() {
        command_line.push(b' ' as u16);
    }
    command_line.push(QUOTE);
    let mut backslashes = 0;
    for unit in argument {
        if unit == BACKSLASH {
            backslashes += 1;
        } else {
            if unit == QUOTE {
                command_line.extend(std::iter::repeat_n(BACKSLASH, backslashes + 1));
            }
            backslashes = 0;
        }
        command_line.push(unit);
    }
    command_line.extend(std::iter::repeat_n(BACKSLASH, backslashes));
    command_line.push(QUOTE);
}

#[cfg(windows)]
fn wide(text: &OsStr) -> impl Iterator<Item = u16> + '_ {
    std::os::windows::ffi::OsStrExt::encode_wide(text)
}

/// Starts `exe` with an administrator prompt. Returns once it has started; the
/// started process reports its own errors to the user.
#[cfg(windows)]
pub fn run_elevated(exe: &Path, args: &[OsString]) -> Result<(), std::io::Error> {
    use windows_sys::Win32::UI::Shell::{
        ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    /// Windows limits a command line to 32,767 units, including the program.
    const MAX_PARAMETERS: usize = 32_000;

    let verb: Vec<u16> = "runas\0".encode_utf16().collect();
    let file: Vec<u16> = wide(exe.as_os_str()).chain(Some(0)).collect();
    let mut parameters = Vec::new();
    for argument in args {
        push_quoted(&mut parameters, wide(argument));
    }
    if parameters.len() + file.len() > MAX_PARAMETERS {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "too many items for one administrator request; select fewer items or turn on Developer Mode",
        ));
    }
    parameters.push(0);

    // SAFETY: SHELLEXECUTEINFOW is plain data for which all zeroes is valid.
    let mut info: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    // NOASYNC: the helper may exit right after this call.
    info.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
    info.lpVerb = verb.as_ptr();
    info.lpFile = file.as_ptr();
    info.lpParameters = parameters.as_ptr();
    info.nShow = SW_SHOWNORMAL;

    // SAFETY: `cbSize` is set, and the three strings are NUL-terminated and
    // outlive the call.
    if unsafe { ShellExecuteExW(&mut info) } == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
pub fn run_elevated(_exe: &Path, _args: &[OsString]) -> Result<(), std::io::Error> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "ShellExecuteExW elevation is only supported on Windows",
    ))
}

/// Whether this process already has administrator rights. Asking for them again
/// cannot help then, and would start helpers without end.
#[cfg(windows)]
pub fn is_process_elevated() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no closing,
    // and `token` is a valid place for the result.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return false;
    }
    let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
    let mut returned = 0u32;
    // SAFETY: `token` was opened above, and the pointer and size describe
    // `elevation`. The token is closed exactly once.
    let ok = unsafe {
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        );
        CloseHandle(token);
        ok
    };
    ok != 0 && elevation.TokenIsElevated != 0
}

#[cfg(not(windows))]
pub fn is_process_elevated() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quoted(arguments: &[&str]) -> String {
        let mut line = Vec::new();
        for argument in arguments {
            push_quoted(&mut line, argument.encode_utf16());
        }
        String::from_utf16(&line).unwrap()
    }

    #[test]
    fn trailing_backslashes_do_not_escape_the_closing_quote() {
        assert_eq!(quoted(&[r"D:\", r"C:\a b"]), r#""D:\\" "C:\a b""#);
        assert_eq!(quoted(&[""]), r#""""#);
        assert_eq!(quoted(&[r#"a\"b"#]), r#""a\\\"b""#);
    }

    #[cfg(windows)]
    #[test]
    fn windows_parses_quoted_arguments_back() {
        use windows_sys::Win32::Foundation::LocalFree;
        use windows_sys::Win32::UI::Shell::CommandLineToArgvW;

        let arguments = ["exe", r"D:\", r"C:\two words\", "\u{8cc7}\u{6599}", r"\\srv\share\"];
        let mut line = Vec::new();
        for argument in arguments {
            push_quoted(&mut line, argument.encode_utf16());
        }
        line.push(0);
        let mut count = 0;
        // SAFETY: `line` is NUL-terminated. The result holds `count` pointers to
        // NUL-terminated strings and is freed once, after the last read.
        let parsed: Vec<String> = unsafe {
            let list = CommandLineToArgvW(line.as_ptr(), &mut count);
            assert!(!list.is_null());
            let parsed = (0..count as usize)
                .map(|index| {
                    let start = *list.add(index);
                    let length = (0..).take_while(|&i| *start.add(i) != 0).count();
                    String::from_utf16(std::slice::from_raw_parts(start, length)).unwrap()
                })
                .collect();
            LocalFree(list.cast());
            parsed
        };
        assert_eq!(parsed, arguments);
    }
}

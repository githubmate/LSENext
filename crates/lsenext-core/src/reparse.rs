//! Byte layout of link reparse data, kept free of Windows calls so that
//! it can be tested on any platform. Text is handled as UTF-16 units and never
//! converted, because Windows names may contain unpaired surrogates.
#![cfg_attr(not(windows), allow(dead_code))]

use std::io;

const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
const IO_REPARSE_TAG_SYMLINK: u32 = 0xA000_000C;
pub(crate) const MAXIMUM_REPARSE_DATA_BUFFER_SIZE: usize = 16 * 1024;
/// Tag, data length and reserved field.
const HEADER_SIZE: usize = 8;
/// Offsets and lengths of the two names.
const NAME_FIELDS_SIZE: usize = 8;

/// Builds the complete buffer for `FSCTL_SET_REPARSE_POINT`. Both names are
/// given without a terminating NUL.
pub(crate) fn mount_point_buffer(substitute: &[u16], print: &[u16]) -> io::Result<Vec<u8>> {
    if substitute.is_empty() || substitute.contains(&0) || print.contains(&0) {
        return Err(invalid("junction target is not a valid path"));
    }
    let substitute_bytes = substitute.len() * 2;
    let print_bytes = print.len() * 2;
    let data_size = NAME_FIELDS_SIZE + substitute_bytes + 2 + print_bytes + 2;
    if HEADER_SIZE + data_size > MAXIMUM_REPARSE_DATA_BUFFER_SIZE {
        return Err(invalid("junction target is too long"));
    }

    // The size check above keeps every value below within u16.
    let mut buffer = Vec::with_capacity(HEADER_SIZE + data_size);
    buffer.extend(IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    for field in [
        data_size,
        0,
        0,
        substitute_bytes,
        substitute_bytes + 2,
        print_bytes,
    ] {
        buffer.extend((field as u16).to_le_bytes());
    }
    for unit in substitute.iter().chain(&[0]).chain(print).chain(&[0]) {
        buffer.extend(unit.to_le_bytes());
    }
    Ok(buffer)
}

/// What a reparse point says it leads to, as stored on disk.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReparseTarget {
    Symbolic { target: Vec<u16>, relative: bool },
    Junction { target: Vec<u16> },
    VolumeMountPoint { volume: Vec<u16> },
}

/// Reads a reparse buffer. `None` means another kind of reparse point, such as
/// a cloud placeholder, or data that is not well formed.
pub(crate) fn parse(buffer: &[u8]) -> Option<ReparseTarget> {
    const SYMLINK_FLAG_RELATIVE: u8 = 1;
    let u16_at = |at: usize| Some(u16::from_le_bytes(buffer.get(at..at + 2)?.try_into().ok()?));

    let tag = u32::from_le_bytes(buffer.get(..4)?.try_into().ok()?);
    let flags_size = match tag {
        IO_REPARSE_TAG_SYMLINK => 4,
        IO_REPARSE_TAG_MOUNT_POINT => 0,
        _ => return None,
    };
    let names = HEADER_SIZE + NAME_FIELDS_SIZE;
    let start = names + flags_size + usize::from(u16_at(HEADER_SIZE)?);
    let length = usize::from(u16_at(HEADER_SIZE + 2)?);
    let substitute: Vec<u16> = buffer
        .get(start..start + length)?
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();

    let target = win32_target(&substitute);
    Some(if tag == IO_REPARSE_TAG_SYMLINK {
        ReparseTarget::Symbolic {
            target,
            relative: buffer.get(names)? & SYMLINK_FLAG_RELATIVE != 0,
        }
    } else if is_volume_root(&target) {
        ReparseTarget::VolumeMountPoint { volume: target }
    } else {
        ReparseTarget::Junction { target }
    })
}

/// Converts a stored NT path back to a Win32 path.
fn win32_target(native: &[u16]) -> Vec<u16> {
    if native.starts_with(&units(r"\??\Volume{")) {
        return replace_prefix(native, r"\??\", r"\\?\").unwrap_or_default();
    }
    replace_prefix(native, r"\??\UNC\", r"\\")
        .or_else(|| replace_prefix(native, r"\??\", ""))
        .unwrap_or_else(|| native.to_vec())
}

/// `\\?\Volume{guid}\` is a mounted volume. With anything after it, it is an
/// ordinary junction to a folder on that volume.
fn is_volume_root(target: &[u16]) -> bool {
    let end = target.iter().position(|&unit| unit == u16::from(b'}'));
    target.starts_with(&units(r"\\?\Volume{"))
        && end.is_some_and(|end| target[end + 1..].iter().all(|&unit| unit == u16::from(b'\\')))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn replace_prefix(path: &[u16], prefix: &str, replacement: &str) -> Option<Vec<u16>> {
    let rest = path.strip_prefix(units(prefix).as_slice())?;
    Some([units(replacement).as_slice(), rest].concat())
}

/// Converts a Win32 path to the NT form stored in a junction.
pub(crate) fn native_target(path: &[u16]) -> Vec<u16> {
    replace_prefix(path, r"\\?\UNC\", r"\??\UNC\")
        .or_else(|| replace_prefix(path, r"\\?\", r"\??\"))
        .or_else(|| replace_prefix(path, r"\\", r"\??\UNC\"))
        .unwrap_or_else(|| [units(r"\??\").as_slice(), path].concat())
}

pub(crate) fn is_network_target(native: &[u16]) -> bool {
    native.starts_with(&units(r"\??\UNC\"))
}

/// The form that is exempt from the 260 character limit. `path` is absolute.
pub(crate) fn to_verbatim(path: &[u16]) -> Vec<u16> {
    if path.starts_with(&units(r"\\?\")) {
        return path.to_vec();
    }
    replace_prefix(path, r"\\", r"\\?\UNC\")
        .unwrap_or_else(|| [units(r"\\?\").as_slice(), path].concat())
}

/// The form shown to people, without the `\\?\` prefix.
pub(crate) fn without_verbatim(path: &[u16]) -> Vec<u16> {
    replace_prefix(path, r"\\?\UNC\", r"\\")
        .or_else(|| replace_prefix(path, r"\\?\", ""))
        .unwrap_or_else(|| path.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(units: &[u16]) -> String {
        String::from_utf16(units).unwrap()
    }

    #[test]
    fn native_targets_use_the_nt_prefix() {
        for (input, expected) in [
            (r"C:\Target", r"\??\C:\Target"),
            (r"\\?\D:\Target", r"\??\D:\Target"),
            (r"\\?\UNC\server\share\Target", r"\??\UNC\server\share\Target"),
            (r"\\server\share\Target", r"\??\UNC\server\share\Target"),
        ] {
            assert_eq!(text(&native_target(&units(input))), expected);
        }
        assert!(is_network_target(&native_target(&units(r"\\server\share"))));
        assert!(!is_network_target(&native_target(&units(r"C:\UNC"))));
    }

    #[test]
    fn print_names_drop_the_verbatim_prefix() {
        assert_eq!(text(&without_verbatim(&units(r"\\?\C:\a"))), r"C:\a");
        assert_eq!(text(&without_verbatim(&units(r"\\?\UNC\s\a"))), r"\\s\a");
        assert_eq!(text(&without_verbatim(&units(r"C:\a"))), r"C:\a");
    }

    #[test]
    fn buffer_has_the_documented_layout() {
        let buffer = mount_point_buffer(&units("ab"), &units("c")).unwrap();
        let expected: Vec<u8> = [
            &[0x03, 0x00, 0x00, 0xA0][..], // tag
            &[18, 0, 0, 0],                // data length, reserved
            &[0, 0, 4, 0, 6, 0, 2, 0],     // substitute and print, offset and length
            &[b'a', 0, b'b', 0, 0, 0, b'c', 0, 0, 0],
        ]
        .concat();
        assert_eq!(buffer, expected);
    }

    #[test]
    fn oversized_and_invalid_targets_are_errors_not_panics() {
        for length in [8_200, 20_000, 40_000] {
            let long = vec![b'a' as u16; length];
            assert!(mount_point_buffer(&long, &long).is_err());
        }
        assert!(mount_point_buffer(&[], &[]).is_err());
        assert!(mount_point_buffer(&[1, 0, 2], &[]).is_err());
    }

    #[test]
    fn junctions_and_volume_mountpoints_are_told_apart() {
        let parsed = |target: &str| parse(&mount_point_buffer(&units(target), &[]).unwrap()).unwrap();
        assert_eq!(
            parsed(r"\??\C:\Data"),
            ReparseTarget::Junction { target: units(r"C:\Data") }
        );
        let volume = r"Volume{01234567-89ab-cdef-0123-456789abcdef}\";
        assert_eq!(
            parsed(&format!(r"\??\{volume}")),
            ReparseTarget::VolumeMountPoint { volume: units(&format!(r"\\?\{volume}")) }
        );
        assert_eq!(
            parsed(&format!(r"\??\{volume}Data")),
            ReparseTarget::Junction { target: units(&format!(r"\\?\{volume}Data")) }
        );
    }

    #[test]
    fn damaged_or_foreign_reparse_data_is_not_a_link() {
        let good = mount_point_buffer(&units(r"\??\C:\Data"), &[]).unwrap();
        for length in 0..good.len() - 4 {
            assert_eq!(parse(&good[..length]), None, "{length} bytes");
        }
        let mut cloud = good;
        cloud[..4].copy_from_slice(&0x9000_001Au32.to_le_bytes());
        assert_eq!(parse(&cloud), None);
    }

    #[test]
    fn verbatim_paths() {
        for (input, expected) in [
            (r"C:\a", r"\\?\C:\a"),
            (r"\\s\a", r"\\?\UNC\s\a"),
            (r"\\?\C:\a", r"\\?\C:\a"),
        ] {
            assert_eq!(text(&to_verbatim(&units(input))), expected);
        }
    }
}

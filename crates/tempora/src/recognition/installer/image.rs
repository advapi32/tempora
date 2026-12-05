//! Read only the PE headers and installer records. Payload size is independent of the
//! amount read. The process cache in WindowsObserver reuses the result for each PID.
use std::io::{self, Read, Seek, SeekFrom};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Format {
    Installer,
    /// NSIS also builds portable launchers. Installation needs corroboration.
    Nsis,
}

fn read_at<const N: usize>(file: &mut (impl Read + Seek), offset: u64) -> io::Result<[u8; N]> {
    file.seek(SeekFrom::Start(offset))?;
    let mut bytes = [0; N];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn inspect_pe(file: &mut (impl Read + Seek), len: u64) -> io::Result<Option<Format>> {
    let dos = read_at::<64>(file, 0)?;
    if &dos[..2] != b"MZ" {
        return Ok(None);
    }
    let pe = u64::from(word(&dos, 60));
    let coff = read_at::<24>(file, pe)?;
    let count = u16::from_le_bytes([coff[6], coff[7]]);
    if &coff[..4] != b"PE\0\0" || !(1..=96).contains(&count) {
        return Ok(None);
    }
    let optional_size = u16::from_le_bytes([coff[20], coff[21]]);
    let sections = pe + 24 + u64::from(optional_size);
    let mut overlay = sections + 40 * u64::from(count);
    file.seek(SeekFrom::Start(sections))?;
    let mut table = vec![0; usize::from(count) * 40];
    file.read_exact(&mut table)?;
    for section in table.as_chunks::<40>().0 {
        let size = u64::from(word(section, 16));
        let start = u64::from(word(section, 20));
        if size == 0 {
            continue;
        }
        if start + size > len {
            return Ok(None);
        }
        overlay = overlay.max(start + size);
        if &section[..8] == b".wixburn" && size >= 52 {
            let header = read_at::<52>(file, start)?;
            if word(&header, 0) == 0x00f14300
                && word(&header, 4) != 0
                && header[8..24].iter().any(|&b| b != 0)
            {
                return Ok(Some(Format::Installer));
            }
        }
    }
    let start = overlay.next_multiple_of(512);
    if start + 28 > len {
        return Ok(None);
    }
    let header = read_at::<28>(file, start)?;
    let flags = word(&header, 0);
    let data_len = u64::from(word(&header, 24));
    if flags & !15 == 0
        && &header[4..20] == b"\xef\xbe\xad\xdeNullsoftInst"
        && word(&header, 20) > 0
        && (28..=len - start).contains(&data_len)
    {
        return Ok(Some(if flags & 1 != 0 {
            Format::Installer
        } else {
            Format::Nsis
        }));
    }
    Ok(None)
}

#[cfg(windows)]
pub(super) fn inspect(path: &std::path::Path) -> Option<Format> {
    use std::fs::File;
    let metadata = crate::local_fs::metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    let mut file = File::open(path).ok()?;
    let format = inspect_pe(&mut file, metadata.len()).ok().flatten();
    format.or_else(|| inno_loader(path).then_some(Format::Installer))
}

#[cfg(windows)]
fn inno_loader(path: &std::path::Path) -> bool {
    use std::{os::windows::ffi::OsStrExt, ptr, slice};
    use windows_sys::Win32::{
        Foundation::FreeLibrary,
        System::LibraryLoader::{
            FindResourceW, LOAD_LIBRARY_AS_DATAFILE, LoadLibraryExW, LoadResource, LockResource,
            SizeofResource,
        },
    };
    let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: the checked absolute path is NUL-terminated. The datafile flag maps resources
    // without executing code or loading dependencies.
    let module =
        unsafe { LoadLibraryExW(wide.as_ptr(), ptr::null_mut(), LOAD_LIBRARY_AS_DATAFILE) };
    if module.is_null() {
        return false;
    }
    // SAFETY: both IDs are Win32 integer resource identifiers. The mapped module stays live
    // until the prefix comparison finishes. SizeofResource bounds the 12 bytes read.
    unsafe {
        let resource = FindResourceW(module, 11111_usize as *const u16, 10_usize as *const u16);
        let matches = !resource.is_null() && SizeofResource(module, resource) >= 16 && {
            let data = LockResource(LoadResource(module, resource)).cast::<u8>();
            !data.is_null() && slice::from_raw_parts(data, 12) == b"rDlPtS\xcd\xe6\xd7\x7b\x0b\x2a"
        };
        FreeLibrary(module);
        matches
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn pe(section_name: &[u8; 8]) -> Vec<u8> {
        let mut bytes = vec![0; 1536];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[60..64].copy_from_slice(&128u32.to_le_bytes());
        bytes[128..132].copy_from_slice(b"PE\0\0");
        bytes[134..136].copy_from_slice(&1u16.to_le_bytes());
        bytes[148..150].copy_from_slice(&224u16.to_le_bytes());
        bytes[376..384].copy_from_slice(section_name);
        bytes[392..396].copy_from_slice(&512u32.to_le_bytes());
        bytes[396..400].copy_from_slice(&512u32.to_le_bytes());
        bytes
    }

    fn format(bytes: &[u8]) -> Option<Format> {
        inspect_pe(&mut Cursor::new(bytes), bytes.len() as u64)
            .ok()
            .flatten()
    }

    #[test]
    fn burn_needs_its_header_and_bundle_id_inside_its_section() {
        let mut bytes = pe(b".wixburn");
        bytes[512..516].copy_from_slice(&0x00f14300u32.to_le_bytes());
        bytes[516] = 2;
        assert_eq!(format(&bytes), None);
        bytes[520] = 1;
        assert_eq!(format(&bytes), Some(Format::Installer));
        bytes[376] = b'_';
        assert_eq!(format(&bytes), None);
    }

    #[test]
    fn nsis_reads_only_a_valid_overlay_and_distinguishes_the_uninstaller() {
        let mut bytes = pe(b".text\0\0\0");
        bytes[1028..1044].copy_from_slice(b"\xef\xbe\xad\xdeNullsoftInst");
        bytes[1044] = 9;
        bytes[1048] = 32;
        assert_eq!(format(&bytes), Some(Format::Nsis));
        bytes[1024] = 1;
        assert_eq!(format(&bytes), Some(Format::Installer));
        assert_eq!(format(&bytes[..1052]), None);
        bytes[1024] = 128;
        assert_eq!(format(&bytes), None);
        bytes.copy_within(1024..1052, 512);
        bytes[1024..1052].fill(0);
        bytes[512] = 1;
        assert_eq!(format(&bytes), None);
    }
}

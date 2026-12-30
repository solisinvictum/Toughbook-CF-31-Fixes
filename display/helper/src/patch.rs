//! Lifts the lower limit of 1.0 for the scale in Qt's Wayland client library.
//!
//! `QWaylandWindow::updateScale()` contains `max(1.0, preferredScale)`:
//!
//! ```text
//! movsd  xmm0, [rip + 1.0]
//! comisd xmm1, xmm0
//! ja     use_xmm1          <- becomes an unconditional jump
//! ```

use object::read::elf::ElfFile64;
use object::{Object, ObjectSection, ObjectSymbol};

const FUNCTION: &str = "_ZN15QtWaylandClient14QWaylandWindow11updateScaleEv";
const LOAD: [u8; 4] = [0xf2, 0x0f, 0x10, 0x05];
const COMPARE: [u8; 4] = [0x66, 0x0f, 0x2f, 0xc8];
const JUMP_IF_ABOVE: u8 = 0x77;
const JUMP: u8 = 0xeb;
/// Load with its 4 byte offset, compare, jump with its 1 byte offset.
const LENGTH: usize = 14;

/// Returns the changed library, or why it does not look as expected.
pub fn patch(library: &[u8]) -> Result<Vec<u8>, String> {
    let elf: ElfFile64 = ElfFile64::parse(library).map_err(|e| format!("not a library: {e}"))?;
    let function = elf
        .dynamic_symbols()
        .find(|s| s.is_definition() && s.name() == Ok(FUNCTION))
        .ok_or("updateScale() not found")?;
    let section = function
        .section_index()
        .and_then(|i| elf.section_by_index(i).ok())
        .ok_or("updateScale() has no section")?;
    let (section_offset, _) = section.file_range().ok_or("section without content")?;
    let start = function
        .address()
        .checked_sub(section.address())
        .and_then(|o| usize::try_from(o + section_offset).ok())
        .ok_or("bad address")?;
    let code = usize::try_from(function.size())
        .ok()
        .and_then(|size| library.get(start..start.checked_add(size)?))
        .ok_or("updateScale() is outside of the file")?;

    let mut places = code
        .windows(LENGTH)
        .enumerate()
        .filter(|(_, w)| w[..4] == LOAD && w[8..12] == COMPARE && w[12] == JUMP_IF_ABOVE);
    let (Some((at, window)), None) = (places.next(), places.next()) else {
        return Err("the comparison in updateScale() looks different".into());
    };
    let offset = i32::from_le_bytes([window[4], window[5], window[6], window[7]]);
    let constant = (function.address() + at as u64 + 8).wrapping_add_signed(offset.into());
    if read_f64(&elf, constant) != Some(1.0) {
        return Err("updateScale() does not compare with 1.0".into());
    }
    let mut patched = library.to_vec();
    patched[start + at + 12] = JUMP;
    Ok(patched)
}

fn read_f64(elf: &ElfFile64, address: u64) -> Option<f64> {
    elf.sections().find_map(|s| {
        let bytes = s.data_range(address, 8).ok()??;
        Some(f64::from_le_bytes(bytes.try_into().ok()?))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_other_files() {
        assert!(patch(b"").is_err());
        assert!(patch(b"\x7fELF").is_err());
        // A real library without the function.
        let own = std::fs::read("/proc/self/exe").unwrap();
        assert_eq!(patch(&own).unwrap_err(), "updateScale() not found");
    }

    /// Runs against the installed Qt, or the file in `QT_WAYLAND_CLIENT`.
    #[test]
    fn changes_one_byte_of_the_real_library() {
        let path = std::env::var("QT_WAYLAND_CLIENT")
            .unwrap_or_else(|_| "/usr/lib/libQt6WaylandClient.so.6".into());
        let Ok(original) = std::fs::read(&path) else {
            eprintln!("skipped, {path} is missing");
            return;
        };
        let patched = patch(&original).unwrap();
        let changed: Vec<_> = original
            .iter()
            .zip(&patched)
            .filter(|(a, b)| a != b)
            .collect();
        assert_eq!(changed, [(&JUMP_IF_ABOVE, &JUMP)]);
        assert_eq!(original.len(), patched.len());
        assert!(patch(&patched).is_err(), "must not match twice");
    }
}

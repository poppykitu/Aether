#[cfg(target_os = "windows")]
use std::ffi::c_char;

/// Raw C representation of a physical DXGI monitor attached to the Windows desktop.
#[cfg(target_os = "windows")]
#[repr(C)]
#[derive(Clone, Copy)]
struct RawDxgiDisplayInfo {
    output_index: u32,
    width: u32,
    height: u32,
    is_primary: bool,
    name: [c_char; 64],
}

#[cfg(target_os = "windows")]
impl Default for RawDxgiDisplayInfo {
    fn default() -> Self {
        Self {
            output_index: 0,
            width: 0,
            height: 0,
            is_primary: false,
            name: [0; 64],
        }
    }
}

/// Safe Rust descriptor for an attached DXGI display output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DxgiDisplayInfo {
    pub output_index: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub is_primary: bool,
}

#[cfg(target_os = "windows")]
extern "C" {
    fn aether_capture_list_displays(out_items: *mut RawDxgiDisplayInfo, cap: u32) -> i32;
}

/// Enumerates attached physical DXGI monitors (`output_index = (adapter << 16) | output`).
pub fn list_dxgi_displays() -> Vec<DxgiDisplayInfo> {
    #[cfg(target_os = "windows")]
    {
        let mut raw = vec![RawDxgiDisplayInfo::default(); 16];
        let count = unsafe { aether_capture_list_displays(raw.as_mut_ptr(), raw.len() as u32) };
        if count <= 0 {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(count as usize);
        for (i, item) in raw.into_iter().take(count as usize).enumerate() {
            let bytes: Vec<u8> = item
                .name
                .iter()
                .take_while(|&&b| b != 0)
                .map(|&b| b as u8)
                .collect();
            let raw_name = String::from_utf8_lossy(&bytes).trim().to_string();
            let name = if raw_name.is_empty() {
                format!("Display {}", i + 1)
            } else {
                raw_name
            };
            out.push(DxgiDisplayInfo {
                output_index: item.output_index,
                name,
                width: item.width,
                height: item.height,
                is_primary: item.is_primary,
            });
        }
        out.sort_by_key(|d| (!d.is_primary, d.output_index));
        out
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

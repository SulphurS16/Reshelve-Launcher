//! The graphics cards, as far as Windows tells of them without opening a driver.

use windows::Win32::Graphics::Dxgi::{DXGI_ADAPTER_FLAG, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_GPU_PREFERENCE_MINIMUM_POWER, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, IDXGIFactory6};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{GUID, HRESULT, Interface, s, w};

use super::from_wide;
use crate::Card;

/// Takes what is only looked for later from Windows itself, and not from the program's own folder, where another
/// program's file may have the same name. Once these are here nobody looks for them elsewhere. (For what is needed from
/// the start the program says so itself, in the launcher's `build.rs`.)
pub fn take_from_system() {
    for library in [w!("d3d12.dll"), w!("d3dcompiler_47.dll"), w!("xinput1_4.dll")] {
        _ = unsafe { LoadLibraryExW(library, None, LOAD_LIBRARY_SEARCH_SYSTEM32) };
    }
}

/// Microsoft's number among the makers of graphics cards.
const MICROSOFT: u32 = 0x1414;

/// The graphics cards there are, the one that needs the least power first, and Windows' own drawing with the processor
/// at the end.
pub fn cards() -> Vec<Card> {
    let mut all = list().unwrap_or_default();
    all.sort_by_key(|c| c.software);
    all
}

fn list() -> Option<Vec<Card>> {
    type Make = unsafe extern "system" fn(*const GUID, *mut *mut core::ffi::c_void) -> HRESULT;
    let factory: IDXGIFactory1 = unsafe {
        let library = LoadLibraryExW(w!("dxgi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let make: Make = std::mem::transmute(GetProcAddress(library, s!("CreateDXGIFactory1"))?);
        let mut made = std::ptr::null_mut();
        make(&IDXGIFactory1::IID, &mut made).ok().ok()?;
        IDXGIFactory1::from_raw(made)
    };
    // Windows knows which one is the sparing one since 2018. Before that it is the one the screen is on.
    let sorted = factory.cast::<IDXGIFactory6>().ok();
    let one = |i: u32| -> Option<IDXGIAdapter1> {
        match &sorted {
            Some(f) => unsafe { f.EnumAdapterByGpuPreference(i, DXGI_GPU_PREFERENCE_MINIMUM_POWER) }.ok(),
            None => unsafe { factory.EnumAdapters1(i) }.ok(),
        }
    };
    let mut all: Vec<Card> = Vec::new();
    for adapter in (0..32).map_while(one) {
        let Ok(about) = (unsafe { adapter.GetDesc1() }) else { continue };
        let software = DXGI_ADAPTER_FLAG(about.Flags as i32).contains(DXGI_ADAPTER_FLAG_SOFTWARE);
        let luid = (i64::from(about.AdapterLuid.HighPart) << 32) | i64::from(about.AdapterLuid.LowPart);
        // Without a screen Windows shows its own drawing once more, as if it were a card.
        if about.VendorId == MICROSOFT && !software || all.iter().any(|c| c.luid == luid) {
            continue;
        }
        let version = unsafe { adapter.CheckInterfaceSupport(&IDXGIDevice::IID) }.unwrap_or_default() as u64;
        let driver = [48, 32, 16, 0].map(|by| (version >> by & 0xffff).to_string()).join(".");
        all.push(Card {
            name: from_wide(&about.Description).to_string_lossy().trim().to_owned(),
            id: format!("{:04x}:{:04x}/{driver}", about.VendorId, about.DeviceId),
            driver,
            luid,
            software,
        });
    }
    Some(all)
}

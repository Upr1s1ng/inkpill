pub mod accessibility;
pub mod d2d;
pub mod drop;
pub mod paste;
pub mod pixels;
pub mod window;
pub mod sounds;
pub mod pick_color;

/// A Windows function that older versions lack; `None` there. Linking to such a function directly
/// would stop Inkpill from starting at all (`assets/import_check.py` looks for that).
pub fn system_fn(
    dll: windows::core::PCWSTR,
    name: windows::core::PCSTR,
) -> Option<unsafe extern "system" fn() -> isize> {
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    };
    // Never unloaded: both callers use libraries that stay in the process anyway.
    unsafe { GetProcAddress(LoadLibraryExW(dll, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?, name) }
}

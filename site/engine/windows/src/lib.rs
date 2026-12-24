//! The three things from the real `windows` crate that the shared code needs in a browser.
#![allow(non_snake_case)]

pub mod Win32 {
    pub mod Foundation {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub struct SYSTEMTIME {
            pub wYear: u16,
            pub wMonth: u16,
            pub wDayOfWeek: u16,
            pub wDay: u16,
            pub wHour: u16,
            pub wMinute: u16,
            pub wSecond: u16,
            pub wMilliseconds: u16,
        }
    }
    pub mod System {
        pub mod SystemInformation {
            use super::super::Foundation::SYSTEMTIME;

            #[link(wasm_import_module = "canvas")]
            extern "C" {
                /// Writes eight numbers in the order of `SYSTEMTIME`.
                fn local_time(out: *mut u16);
            }

            /// # Safety
            /// Safe to call; `unsafe` only because the Windows function is.
            pub unsafe fn GetLocalTime() -> SYSTEMTIME {
                let mut t = [0u16; 8];
                local_time(t.as_mut_ptr());
                SYSTEMTIME { wYear: t[0], wMonth: t[1], wDayOfWeek: t[2], wDay: t[3], wHour: t[4], wMinute: t[5], wSecond: t[6], wMilliseconds: t[7] }
            }
        }
    }
    pub mod Graphics {
        pub mod Direct2D {
            pub mod Common {
                #[derive(Clone, Copy, Debug, Default, PartialEq)]
                pub struct D2D1_COLOR_F {
                    pub r: f32,
                    pub g: f32,
                    pub b: f32,
                    pub a: f32,
                }
            }
        }
    }
}

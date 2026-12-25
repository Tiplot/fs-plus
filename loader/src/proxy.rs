//! Fonctions de `msimg32.dll`, transmises au vrai composant de Windows.

use core::ffi::c_void;
use std::sync::OnceLock;
use windows::core::{PCSTR, PCWSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;

fn real(name: PCSTR) -> usize {
    static MODULE: OnceLock<isize> = OnceLock::new();
    let module = *MODULE.get_or_init(|| unsafe {
        let mut path = [0u16; 300];
        let n = GetSystemDirectoryW(Some(&mut path)) as usize;
        let mut full = path[..n.min(260)].to_vec();
        full.extend("\\msimg32.dll\0".encode_utf16());
        LoadLibraryW(PCWSTR(full.as_ptr())).map_or(0, |m| m.0 as isize)
    });
    if module == 0 {
        return 0;
    }
    let module = windows::Win32::Foundation::HMODULE(module as *mut _);
    unsafe { GetProcAddress(module, name).map_or(0, |f| f as usize) }
}

macro_rules! forward {
    ($name:ident($($arg:ident: $ty:ty),* $(,)?)) => {
        #[no_mangle]
        pub unsafe extern "system" fn $name($($arg: $ty),*) -> i32 {
     match real(PCSTR(concat!(stringify!($name), "\0").as_ptr())) {
  0 => 0,
         f => {
      let f: unsafe extern "system" fn($($ty),*) -> i32 = std::mem::transmute(f);
      f($($arg),*)
  }
     }
        }
    };
}

type Dc = *mut c_void;
forward!(
    AlphaBlend(
        d: Dc,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        s: Dc,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        blend: u32,
    )
);
forward!(
    TransparentBlt(
        d: Dc,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        s: Dc,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        color: u32,
    )
);
forward!(
    GradientFill(
        d: Dc,
        vertices: *mut c_void,
        count: u32,
        mesh: *mut c_void,
        meshes: u32,
        mode: u32,
    )
);

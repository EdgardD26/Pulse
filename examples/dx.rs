#![windows_subsystem = "windows"]
use std::{
    ffi::c_void,
    ptr::{null, null_mut},
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
type P = *mut c_void;
#[repr(C)]
struct Params {
    info: [u32; 12],
    hwnd: P,
    windowed: u32,
    swap: u32,
    flags: u32,
}
unsafe fn method(p: P, n: usize) -> P {
    *(*(p as *mut *mut P)).add(n)
}
fn main() {
    unsafe {
        let h = CreateWindowExW(
            0,
            windows_sys::core::w!("STATIC"),
            windows_sys::core::w!("Pulse 0.9 - Prueba de fotogramas"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            40,
            40,
            310,
            102,
            null_mut(),
            null_mut(),
            null_mut(),
            null(),
        );
        use windows_sys::Win32::System::LibraryLoader::*;
        let lib = LoadLibraryExW(
            windows_sys::core::w!("d3d11.dll"),
            null_mut(),
            LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        let create: unsafe extern "system" fn(
            P,
            u32,
            P,
            u32,
            P,
            u32,
            u32,
            *const Params,
            *mut P,
            *mut P,
            P,
            *mut P,
        ) -> i32 = std::mem::transmute(
            GetProcAddress(lib, b"D3D11CreateDeviceAndSwapChain\0".as_ptr()).unwrap(),
        );
        let mut swap = null_mut();
        let mut dev = null_mut();
        let mut ctx = null_mut();
        let pp = Params {
            info: [280, 50, 0, 1, 28, 0, 0, 1, 0, 32, 2, 0],
            hwnd: h,
            windowed: 1,
            swap: 3,
            flags: 0,
        };
        if create(
            null_mut(),
            1,
            null_mut(),
            0,
            null_mut(),
            0,
            7,
            &pp,
            &mut swap,
            &mut dev,
            null_mut(),
            &mut ctx,
        ) < 0
        {
            return;
        }
        let show: unsafe extern "system" fn(P, u32, u32) -> i32 =
            std::mem::transmute(method(swap, 8));
        let path = std::env::temp_dir().join(format!("pulse-lectura-{}.bin", std::process::id()));
        std::fs::write(&path, vec![1u8; 65536]).unwrap();
        let start = Instant::now();
        let mut next = 9;
        while start.elapsed().as_secs() < 68 && IsWindow(h) != 0 {
            let mut m = std::mem::zeroed();
            while PeekMessageW(&mut m, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            if start.elapsed().as_secs() >= next {
                let _ = std::fs::read(&path);
                sleep(Duration::from_millis(86));
                next += 12;
            }
            show(swap, 0, 0);
            sleep(Duration::from_millis(8))
        }
        let _ = std::fs::remove_file(path);
    }
}

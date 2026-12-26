//! Bandeau « L'IA contrôle ton PC » avec un bouton Arrêter, pendant que l'IA agit.
//! Petit calque au-dessus des fenêtres, sans voler le focus, invisible dans les captures
//! envoyées à l'IA. Un clic sur Arrêter coupe le contrôle du PC tout de suite.

use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};
use std::time::Duration;
use windows::core::{w, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, SetBkColor, SetTextColor, HDC};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

const WIDTH: i32 = 340;
const HEIGHT: i32 = 46;
const MARGIN: i32 = 14;
const BUTTON_ID: usize = 1;
/// Fond sombre et texte blanc.
const BACK: COLORREF = COLORREF(0x0022_2222);
const FRONT: COLORREF = COLORREF(0x00FF_FFFF);

/// Pinceau du fond, pour les enfants STATIC (couleur du bandeau).
static BRUSH: AtomicIsize = AtomicIsize::new(0);

pub fn start() {
    std::thread::spawn(|| {
        if let Err(e) = unsafe { run() } {
            crate::log::line(&format!("bandeau du contrôle indisponible : {e}"));
        }
    });
}

unsafe fn place(window: HWND) {
    let mut area = RECT::default();
    let _ = SystemParametersInfoW(
        SPI_GETWORKAREA,
        0,
        Some(&mut area as *mut _ as *mut core::ffi::c_void),
        SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
    );
    let x = area.left + (area.right - area.left - WIDTH).max(0) / 2;
    let y = area.top + MARGIN;
    let _ = SetWindowPos(
        window,
        Some(HWND_TOPMOST),
        x,
        y,
        WIDTH,
        HEIGHT,
        SWP_NOACTIVATE,
    );
}

unsafe extern "system" fn proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_CTLCOLORSTATIC => {
            let dc = HDC(wparam.0 as *mut core::ffi::c_void);
            let _ = SetTextColor(dc, FRONT);
            let _ = SetBkColor(dc, BACK);
            LRESULT(BRUSH.load(Relaxed))
        }
        WM_COMMAND => {
            if (wparam.0 & 0xFFFF) == BUTTON_ID {
                // Arrêt immédiat ; le bandeau se cache au tour suivant.
                super::stop("stopped");
                let _ = ShowWindow(window, SW_HIDE);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = ShowWindow(window, SW_HIDE);
            LRESULT(0)
        }
        _ => DefWindowProcW(window, message, wparam, lparam),
    }
}

unsafe fn run() -> Result<()> {
    let instance = GetModuleHandleW(None)?.into();
    let brush = CreateSolidBrush(BACK);
    BRUSH.store(brush.0 as isize, Relaxed);
    let class = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        hbrBackground: brush,
        lpszClassName: w!("FsPlusBanner"),
        ..Default::default()
    };
    let _ = RegisterClassW(&class);
    let window = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        w!("FsPlusBanner"),
        w!("FS Plus"),
        WS_POPUP,
        0,
        0,
        WIDTH,
        HEIGHT,
        None,
        None,
        Some(instance),
        None,
    )?;
    // Hors des captures envoyées à l'IA, comme l'anneau de la souris.
    let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);

    // SS_LEFT (0) | SS_CENTERIMAGE (0x200) : texte sur une ligne, centré en hauteur.
    let static_style = WS_CHILD | WS_VISIBLE | WINDOW_STYLE(0x0200);
    let _ = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("STATIC"),
        w!("L'IA contrôle ton PC"),
        static_style,
        14,
        0,
        WIDTH - 116,
        HEIGHT,
        Some(window),
        None,
        Some(instance),
        None,
    );
    let button_style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32);
    let _ = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        w!("BUTTON"),
        w!("Arrêter"),
        button_style,
        WIDTH - 96,
        8,
        84,
        HEIGHT - 16,
        Some(window),
        Some(HMENU(BUTTON_ID as *mut core::ffi::c_void)),
        Some(instance),
        None,
    );

    let mut shown = false;
    loop {
        let mut message = MSG::default();
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        let wanted = super::status() == "ready" && super::ring::active();
        if wanted != shown {
            if wanted {
                place(window);
                let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
                let _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
            } else {
                let _ = ShowWindow(window, SW_HIDE);
            }
            shown = wanted;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

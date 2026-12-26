//! Anneau bleu autour de la souris pendant que l'IA travaille, pour la suivre des yeux.
//! La souris saute d'un point à l'autre : l'anneau glisse jusqu'à elle, et pulse au clic.
//! Il laisse passer les clics et n'apparaît pas dans les captures envoyées à l'IA.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use windows::core::{w, Result};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;

const SIZE_PX: i32 = 160;
const FRAME: Duration = Duration::from_millis(16);
/// Affichage après le dernier geste, en millisecondes.
const LINGER: u64 = 20_000;
/// Blanc bleuté au centre du trait, bleu autour.
const BLUE: [f32; 3] = [40.0, 130.0, 255.0];

static CALLS: AtomicUsize = AtomicUsize::new(0);
/// Fin d'affichage après le dernier appel, en millisecondes depuis le lancement.
static UNTIL: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Échap pressé par l'IA elle-même : à ne pas prendre pour un arrêt.
static OWN_ESCAPE: AtomicU64 = AtomicU64::new(0);

pub fn own_escape() {
    OWN_ESCAPE.store(now() + 500, SeqCst);
}

/// Appel en cours. L'anneau reste ensuite un moment : l'IA réfléchit entre deux étapes.
pub struct Working;

impl Working {
    pub fn new() -> Self {
        CALLS.fetch_add(1, SeqCst);
        Self
    }
}

impl Drop for Working {
    fn drop(&mut self) {
        UNTIL.store(now() + LINGER, SeqCst);
        CALLS.fetch_sub(1, SeqCst);
    }
}

/// L'anneau est affiché : l'IA travaille ou vient de finir un geste.
pub fn active() -> bool {
    CALLS.load(SeqCst) > 0 || now() < UNTIL.load(SeqCst)
}

pub fn start() {
    now();
    std::thread::spawn(|| {
        if let Err(e) = unsafe { run() } {
            crate::log::line(&format!("anneau de la souris indisponible : {e}"));
        }
    });
}

unsafe fn run() -> Result<()> {
    // Positions en vrais pixels, sur ce fil seulement.
    SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let window = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        w!("STATIC"),
        w!("FS Plus"),
        WS_POPUP,
        0,
        0,
        SIZE_PX,
        SIZE_PX,
        None,
        None,
        None,
        None,
    )?;
    SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE)?;
    let context = CreateCompatibleDC(None);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: SIZE_PX,
            biHeight: -SIZE_PX,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    let bitmap = CreateDIBSection(Some(context), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
    SelectObject(context, bitmap.into());
    let pixels = std::slice::from_raw_parts_mut(bits as *mut u32, (SIZE_PX * SIZE_PX) as usize);

    let (mut shown, mut place, mut pulse) = (false, (0.0f32, 0.0f32), 1.0f32);
    let (mut held, mut escaped) = (false, 0);
    loop {
        let mut message = MSG::default();
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&message);
        }
        if (CALLS.load(SeqCst) == 0 && now() > UNTIL.load(SeqCst)) || super::allowed().is_err() {
            if shown {
                let _ = ShowWindow(window, SW_HIDE);
                shown = false;
            }
            std::thread::sleep(Duration::from_millis(60));
            continue;
        }
        // Arrêt d'urgence : Échap deux fois de suite pendant que l'IA travaille.
        let down = GetAsyncKeyState(VK_ESCAPE.0 as i32) < 0;
        if down && !held && now() > OWN_ESCAPE.load(SeqCst) {
            if escaped > 0 && now() - escaped < 800 {
                super::stop("stopped");
            }
            escaped = now();
        }
        held = down;
        let mut mouse = POINT::default();
        // Refusé pendant une demande d'administrateur ou l'écran verrouillé.
        if GetCursorPos(&mut mouse).is_err() {
            std::thread::sleep(FRAME * 10);
            continue;
        }
        let (x, y) = (mouse.x as f32, mouse.y as f32);
        let clicked = GetAsyncKeyState(VK_LBUTTON.0 as i32) != 0;
        if !shown {
            place = (x, y);
        } else if clicked {
            pulse = 0.0;
        }
        place.0 += (x - place.0) * 0.16;
        place.1 += (y - place.1) * 0.16;
        // Le clic se voit quand l'anneau est arrivé.
        if (x - place.0).hypot(y - place.1) < 6.0 {
            pulse = (pulse + 0.03).min(1.0);
        }
        draw(pixels, pulse);
        update(window, context, place)?;
        if !shown {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
            SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags)?;
            shown = true;
        }
        std::thread::sleep(FRAME);
    }
}

unsafe fn update(window: HWND, context: HDC, place: (f32, f32)) -> Result<()> {
    let half = SIZE_PX / 2;
    let corner = POINT {
        x: place.0.round() as i32 - half,
        y: place.1.round() as i32 - half,
    };
    let size = SIZE {
        cx: SIZE_PX,
        cy: SIZE_PX,
    };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
        ..Default::default()
    };
    UpdateLayeredWindow(
        window,
        None,
        Some(&corner),
        Some(&size),
        Some(context),
        Some(&POINT::default()),
        COLORREF(0),
        Some(&blend),
        ULW_ALPHA,
    )
}

/// Anneau fixe, et onde qui s'élargit et s'efface après un clic (`pulse` de 0 à 1).
fn draw(pixels: &mut [u32], pulse: f32) {
    let middle = SIZE_PX as f32 / 2.0 - 0.5;
    let line = |distance: f32, radius: f32, width: f32| {
        (width - (distance - radius).abs()).clamp(0.0, 1.0)
    };
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let (x, y) = (i as i32 % SIZE_PX, i as i32 / SIZE_PX);
        let distance = (x as f32 - middle).hypot(y as f32 - middle);
        let glow = (1.0 - (distance - 26.0).abs() / 12.0).max(0.0) * 0.35;
        let ring = line(distance, 26.0, 2.5);
        let wave = line(distance, 26.0 + 48.0 * pulse, 3.5) * (1.0 - pulse);
        let alpha = ring.max(glow).max(wave);
        // Couleur multipliée par l'opacité, comme Windows le demande.
        let [r, g, b] = BLUE.map(|c| (c * alpha) as u32);
        *pixel = ((alpha * 255.0) as u32) << 24 | r << 16 | g << 8 | b;
    }
}

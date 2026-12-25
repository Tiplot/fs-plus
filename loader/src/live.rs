//! Verre en direct : les fenêtres placées derrière l'application sont capturées,
//! assemblées puis réfractées par la carte graphique, sous l'interface transparente.
//! Rien n'est enregistré ni relu par le processeur. Rien n'est dessiné sans changement.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicIsize, Ordering},
    mpsc, Mutex, OnceLock,
};
use std::time::{Duration, Instant, SystemTime};

use windows::core::{s, Interface, Result, BOOL, PCWSTR};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Graphics::Capture::{
    Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession,
};
use windows::Graphics::DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat};
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{E_FAIL, GENERIC_READ, HMODULE, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{
    ID3DBlob, D3D_DRIVER_TYPE_HARDWARE, D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
};
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    IDXGIDevice, IDXGIDevice1, IDXGIFactory2, IDXGISwapChain1, DXGI_PRESENT, DXGI_SCALING_STRETCH,
    DXGI_SWAP_CHAIN_DESC1, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::System::WinRT::Direct3D11::{
    CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess,
};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::Shell::{DesktopWallpaper, IDesktopWallpaper};
use windows::Win32::UI::WindowsAndMessaging::*;

const MAX_LENSES: usize = 16;
/// Fenêtres capturées au plus, en partant de la plus proche.
const MAX_SOURCES: usize = 4;
const LIST_EVERY: Duration = Duration::from_millis(250);
const WALLPAPER_EVERY: Duration = Duration::from_secs(4);

#[derive(Clone, Default, PartialEq)]
struct Layout {
    dark: bool,
    fps: f32,
    ratio: f32,
    /// Mêmes champs que dans `live.hlsl`.
    look: [f32; 4],
    tone: [f32; 4],
    /// x, y, largeur, hauteur, rayon, en pixels de la fenêtre.
    lenses: Vec<[f32; 5]>,
}

static LAYOUT: Mutex<Option<Layout>> = Mutex::new(None);
static WAKE: OnceLock<mpsc::SyncSender<()>> = OnceLock::new();
static READY: OnceLock<bool> = OnceLock::new();
static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Réveille le rendu : la fenêtre a bougé, ou une image est arrivée.
pub fn wake() {
    if let Some(wake) = WAKE.get() {
        let _ = wake.try_send(());
    }
}

/// Démarre le rendu, une seule fois. `reply(false)` : la page garde le fond d'écran fixe.
pub fn start(hwnd: HWND, reply: impl FnOnce(bool) + Send + 'static) {
    let hwnd = hwnd.0 as isize;
    std::thread::spawn(move || {
        reply(*READY.get_or_init(|| {
            let (wake, woken) = mpsc::sync_channel(1);
            let _ = WAKE.set(wake);
            WINDOW.store(hwnd, Ordering::Relaxed);
            let (tell, told) = mpsc::channel();
            std::thread::spawn(move || run(woken, tell));
            told.recv_timeout(Duration::from_secs(5)).unwrap_or(false)
        }))
    });
}

/// Fond d'écran de Windows, sous forme d'adresse `data:`.
pub fn wallpaper() -> Option<String> {
    let bytes = std::fs::read(wallpaper_path()?).ok()?;
    let mime = if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else {
        "image/jpeg"
    };
    Some(format!("data:{mime};base64,{}", base64(&bytes)))
}

pub fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let at = |i: usize| *c.get(i).unwrap_or(&0) as u32;
        let n = at(0) << 16 | at(1) << 8 | at(2);
        for i in 0..4 {
            let letter = ABC[(n >> (18 - 6 * i)) as usize & 63] as char;
            out.push(if i <= c.len() { letter } else { '=' });
        }
    }
    out
}

/// Réglages et plaques : `1,sombre,ips,échelle,look×4,tone×4|x,y,l,h,rayon;...`, ou `0`.
pub fn layout(layout: &str) {
    let (head, list) = layout.split_once('|').unwrap_or(("0", ""));
    let head: Vec<f32> = head.split(',').filter_map(|n| n.parse().ok()).collect();
    let lenses = list
        .split(';')
        .filter_map(|lens| {
            let v: Vec<f32> = lens.split(',').filter_map(|n| n.parse().ok()).collect();
            <[f32; 5]>::try_from(v).ok()
        })
        .filter(|v| v.iter().all(|n| n.is_finite()) && v[2] > 1.0 && v[3] > 1.0)
        .take(MAX_LENSES)
        .collect();
    if let Ok(mut current) = LAYOUT.lock() {
        *current = match head[..] {
            [_, dark, fps, ratio, a, b, c, d, e, f, g, h] if head.iter().all(|n| n.is_finite()) => {
                Some(Layout {
                    dark: dark > 0.5,
                    fps: fps.clamp(1.0, 60.0),
                    ratio: ratio.clamp(0.25, 8.0),
                    look: [a, b, c, d],
                    tone: [e, f, g, h],
                    lenses,
                })
            }
            _ => None,
        };
    }
    wake();
}

fn run(woken: mpsc::Receiver<()>, tell: mpsc::Sender<bool>) {
    let hwnd = HWND(WINDOW.load(Ordering::Relaxed) as *mut _);
    let mut first = Some(tell);
    let mut failures = 0;
    // Une nouvelle tentative couvre un pilote graphique redémarré.
    while failures < 5 {
        let started = Instant::now();
        let result = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            Renderer::new(hwnd).and_then(|mut r| {
                crate::log::line("glass: live refraction ready");
                if let Some(tell) = first.take() {
                    let _ = tell.send(true);
                }
                r.run(&woken)
            })
        };
        match result {
            Ok(()) => return,
            Err(e) => crate::log::line(&format!("glass: live refraction stopped: {e}")),
        }
        if let Some(tell) = first.take() {
            let _ = tell.send(false);
            return;
        }
        failures = if started.elapsed() > Duration::from_secs(60) {
            1
        } else {
            failures + 1
        };
        std::thread::sleep(Duration::from_secs(1));
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Params {
    dst: [f32; 4],
    uvs: [f32; 4],
    target: [f32; 4],
    look: [f32; 4],
    tone: [f32; 4],
    more: [f32; 4],
    lens: [[f32; 4]; MAX_LENSES * 2],
}

/// Fenêtre capturée derrière la nôtre.
struct Source {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    frame: Option<(Direct3D11CaptureFrame, ID3D11ShaderResourceView, [f32; 2])>,
}

impl Drop for Source {
    fn drop(&mut self) {
        self.frame = None;
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

struct Buffers {
    size: (u32, u32),
    swap: IDXGISwapChain1,
    scene: ID3D11RenderTargetView,
    scene_view: ID3D11ShaderResourceView,
}

struct Renderer {
    hwnd: HWND,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    winrt: IDirect3DDevice,
    composition: IDCompositionDevice,
    _target: IDCompositionTarget,
    visual: IDCompositionVisual,
    vs: ID3D11VertexShader,
    copy: ID3D11PixelShader,
    glass: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
    params: ID3D11Buffer,
    buffers: Option<Buffers>,
    sources: HashMap<isize, Source>,
    refused: HashSet<isize>,
    order: Vec<isize>,
    walls: Vec<(RECT, Option<ID3D11ShaderResourceView>)>,
    walls_stamp: Option<SystemTime>,
    /// Intervalle entre deux images de ce qui bouge derrière.
    tick: Duration,
}

unsafe fn compile(entry: PCSTR, model: PCSTR) -> Result<Vec<u8>> {
    let code = include_str!("live.hlsl");
    let (mut blob, mut errors): (Option<ID3DBlob>, Option<ID3DBlob>) = (None, None);
    let result = D3DCompile(
        code.as_ptr() as *const _,
        code.len(),
        None,
        None,
        None,
        entry,
        model,
        0,
        0,
        &mut blob,
        Some(&mut errors),
    );
    let bytes = |b: &ID3DBlob| {
        std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec()
    };
    if let Some(errors) = &errors {
        crate::log::line(&format!(
            "glass: shader: {}",
            String::from_utf8_lossy(&bytes(errors))
        ));
    }
    result?;
    blob.as_ref().map(bytes).ok_or_else(|| E_FAIL.into())
}
use windows::core::PCSTR;

unsafe fn bounds(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    DwmGetWindowAttribute(
        hwnd,
        DWMWA_EXTENDED_FRAME_BOUNDS,
        &mut r as *mut _ as *mut _,
        16,
    )
    .ok()?;
    (r.right > r.left && r.bottom > r.top).then_some(r)
}

fn covers(a: &RECT, b: &RECT) -> bool {
    a.left <= b.left && a.top <= b.top && a.right >= b.right && a.bottom >= b.bottom
}

fn touches(a: &RECT, b: &RECT) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> BOOL {
    (*(list.0 as *mut Vec<HWND>)).push(hwnd);
    true.into()
}

/// Fenêtres visibles derrière la nôtre, de la plus proche à la plus lointaine.
/// `None` si une autre fenêtre nous cache entièrement.
unsafe fn behind(me: HWND, area: &RECT) -> Option<Vec<isize>> {
    let mut all: Vec<HWND> = Vec::with_capacity(256);
    let _ = EnumWindows(Some(collect), LPARAM(&mut all as *mut _ as isize));
    let (mut below, mut found) = (false, Vec::new());
    for hwnd in all {
        if hwnd == me {
            below = true;
            continue;
        }
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            continue;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4);
        let Some(r) = bounds(hwnd).filter(|r| cloaked == 0 && touches(r, area)) else {
            continue;
        };
        let style = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
        let solid = !style.contains(WS_EX_LAYERED) && covers(&r, area);
        if !below {
            if solid {
                return None;
            }
            continue;
        }
        let mut class = [0u16; 32];
        let n = GetClassNameW(hwnd, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        // Bureau : dessiné à partir du fond d'écran.
        if class == "Progman" || class == "WorkerW" {
            continue;
        }
        let mut hidden = 0;
        let _ = GetWindowDisplayAffinity(hwnd, &mut hidden);
        if style.contains(WS_EX_TRANSPARENT) || hidden != 0 {
            continue;
        }
        found.push(hwnd.0 as isize);
        if solid || found.len() == MAX_SOURCES {
            break;
        }
    }
    Some(found)
}

fn wallpaper_path() -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os("APPDATA")?);
    Some(folder.join(r"Microsoft\Windows\Themes\TranscodedWallpaper"))
}

fn wallpaper_stamp() -> Option<SystemTime> {
    std::fs::metadata(wallpaper_path()?).ok()?.modified().ok()
}

impl Renderer {
    unsafe fn new(hwnd: HWND) -> Result<Self> {
        let (mut device, mut context) = (None, None);
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let device: ID3D11Device = device.ok_or(E_FAIL)?;
        let context: ID3D11DeviceContext = context.ok_or(E_FAIL)?;
        // La capture partage ce périphérique depuis ses propres fils.
        let _ = context
            .cast::<ID3D11Multithread>()?
            .SetMultithreadProtected(true);
        let dxgi: IDXGIDevice = device.cast()?;
        let _ = device.cast::<IDXGIDevice1>()?.SetMaximumFrameLatency(1);
        let winrt = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;

        let composition: IDCompositionDevice = DCompositionCreateDevice(&dxgi)?;
        // `false` : derrière la page web, qui reste transparente.
        let target = composition.CreateTargetForHwnd(hwnd, false)?;
        let visual = composition.CreateVisual()?;
        target.SetRoot(&visual)?;

        let (mut vs, mut copy, mut glass) = (None, None, None);
        let code = compile(s!("vs"), s!("vs_5_0"))?;
        device.CreateVertexShader(&code, None, Some(&mut vs))?;
        let code = compile(s!("copy"), s!("ps_5_0"))?;
        device.CreatePixelShader(&code, None, Some(&mut copy))?;
        let code = compile(s!("glass"), s!("ps_5_0"))?;
        device.CreatePixelShader(&code, None, Some(&mut glass))?;

        let mut sampler = None;
        device.CreateSamplerState(
            &D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                MaxLOD: f32::MAX,
                ..Default::default()
            },
            Some(&mut sampler),
        )?;
        let mut desc = D3D11_BLEND_DESC::default();
        desc.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
            BlendEnable: true.into(),
            SrcBlend: D3D11_BLEND_ONE,
            DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOp: D3D11_BLEND_OP_ADD,
            SrcBlendAlpha: D3D11_BLEND_ONE,
            DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
            BlendOpAlpha: D3D11_BLEND_OP_ADD,
            RenderTargetWriteMask: 15,
        };
        let mut blend = None;
        device.CreateBlendState(&desc, Some(&mut blend))?;
        let mut params = None;
        device.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of::<Params>() as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            },
            None,
            Some(&mut params),
        )?;

        Ok(Self {
            hwnd,
            winrt,
            composition,
            _target: target,
            visual,
            vs: vs.ok_or(E_FAIL)?,
            copy: copy.ok_or(E_FAIL)?,
            glass: glass.ok_or(E_FAIL)?,
            sampler: sampler.ok_or(E_FAIL)?,
            blend: blend.ok_or(E_FAIL)?,
            params: params.ok_or(E_FAIL)?,
            buffers: None,
            sources: HashMap::new(),
            refused: HashSet::new(),
            order: Vec::new(),
            walls: Vec::new(),
            walls_stamp: None,
            tick: Duration::from_millis(33),
            device,
            context,
        })
    }

    unsafe fn run(&mut self, woken: &mpsc::Receiver<()>) -> Result<()> {
        let mut last: Option<(RECT, Layout, Vec<(isize, RECT)>)> = None;
        let mut listed: Option<Instant> = None;
        let mut walls: Option<Instant> = None;
        let mut visible = false;
        let mut drawn = Instant::now();
        let mut stats = (Instant::now(), 0u32);
        while IsWindow(Some(self.hwnd)).as_bool() {
            let pause = if visible { self.tick } else { LIST_EVERY };
            if let Err(mpsc::RecvTimeoutError::Disconnected) = woken.recv_timeout(pause) {
                return Ok(());
            }
            let Some(area) = self.area() else {
                // Réduite : plus aucune capture.
                self.sources.clear();
                (visible, listed, last) = (false, None, None);
                continue;
            };
            // Verre désactivé dans les réglages : plus de capture ni de dessin.
            let Some(layout) = LAYOUT.lock().ok().and_then(|l| l.clone()) else {
                self.rest();
                (visible, listed, last) = (false, None, None);
                continue;
            };
            let tick = Duration::from_secs_f32(1.0 / layout.fps);
            if tick != self.tick {
                self.tick = tick;
                self.sources.clear();
                listed = None;
            }
            let moved = last.as_ref().is_none_or(|l| l.0 != area);

            if walls.is_none_or(|t| t.elapsed() > WALLPAPER_EVERY) {
                walls = Some(Instant::now());
                if self.load_walls() {
                    last = None;
                }
            }
            if moved || listed.is_none_or(|t| t.elapsed() > LIST_EVERY) {
                listed = Some(Instant::now());
                match behind(self.hwnd, &area) {
                    Some(order) => {
                        visible = true;
                        self.follow(order);
                    }
                    None => {
                        self.sources.clear();
                        (visible, last) = (false, None);
                    }
                }
            }
            if !visible {
                continue;
            }

            let places: Vec<(isize, RECT)> = self
                .order
                .iter()
                .filter_map(|&h| Some((h, bounds(HWND(h as *mut _))?)))
                .collect();
            let state = (area, layout, places);
            let changed = last.as_ref() != Some(&state);
            // Les déplacements suivent l'écran, le reste est limité à 30 images par seconde.
            if !changed && drawn.elapsed() < self.tick {
                std::thread::sleep(self.tick.saturating_sub(drawn.elapsed()));
            }
            let fresh = self.receive();
            if changed || fresh {
                drawn = Instant::now();
                self.draw(&state.0, &state.1, &state.2)?;
                stats.1 += 1;
                last = Some(state);
            }
            if stats.0.elapsed() > Duration::from_secs(60) {
                crate::log::line(&format!(
                    "glass: {} images in 60 s, {} windows behind",
                    stats.1,
                    self.sources.len()
                ));
                stats = (Instant::now(), 0);
            }
        }
        Ok(())
    }

    /// Libère les captures et les surfaces de la carte graphique.
    unsafe fn rest(&mut self) {
        self.sources.clear();
        if self.buffers.take().is_some() {
            let _ = self.visual.SetContent(None);
            let _ = self.composition.Commit();
        }
    }

    /// Zone de la page à l'écran, ou `None` si la fenêtre n'est pas affichée.
    unsafe fn area(&self) -> Option<RECT> {
        if !IsWindowVisible(self.hwnd).as_bool() || IsIconic(self.hwnd).as_bool() {
            return None;
        }
        let (mut r, mut p) = (RECT::default(), POINT::default());
        GetClientRect(self.hwnd, &mut r).ok()?;
        ClientToScreen(self.hwnd, &mut p).ok().ok()?;
        (r.right > 0 && r.bottom > 0).then_some(RECT {
            left: p.x,
            top: p.y,
            right: p.x + r.right,
            bottom: p.y + r.bottom,
        })
    }

    unsafe fn follow(&mut self, order: Vec<isize>) {
        self.sources.retain(|h, _| order.contains(h));
        for &h in &order {
            if self.sources.contains_key(&h) || self.refused.contains(&h) {
                continue;
            }
            match self.capture(HWND(h as *mut _)) {
                Ok(source) => {
                    self.sources.insert(h, source);
                }
                Err(e) => {
                    crate::log::line(&format!("glass: window not captured: {e}"));
                    self.refused.insert(h);
                }
            }
        }
        self.order = order;
    }

    unsafe fn capture(&self, hwnd: HWND) -> Result<Source> {
        let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
        let item: GraphicsCaptureItem = interop.CreateForWindow(hwnd)?;
        let size = item.Size()?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &self.winrt,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size,
        )?;
        pool.FrameArrived(&TypedEventHandler::new(|_, _| {
            wake();
            Ok(())
        }))?;
        let session = pool.CreateCaptureSession(&item)?;
        let source = Source {
            pool,
            session,
            size,
            frame: None,
        };
        // Sans cela, Windows entourerait la fenêtre d'un cadre jaune : on préfère s'en passer.
        source.session.SetIsBorderRequired(false)?;
        source.session.SetIsCursorCaptureEnabled(false)?;
        let _ = source.session.SetMinUpdateInterval(TimeSpan {
            Duration: self.tick.as_nanos() as i64 / 100,
        });
        source.session.StartCapture()?;
        Ok(source)
    }

    /// Prend la dernière image de chaque fenêtre. `true` s'il y en a une nouvelle.
    unsafe fn receive(&mut self) -> bool {
        let mut fresh = false;
        for source in self.sources.values_mut() {
            let mut newest = None;
            while let Ok(frame) = source.pool.TryGetNextFrame() {
                newest = Some(frame);
            }
            let Some(frame) = newest else {
                continue;
            };
            let content = frame.ContentSize().unwrap_or(source.size);
            if content.Width > 0 && content.Height > 0 && content != source.size {
                source.size = content;
                let _ = source.pool.Recreate(
                    &self.winrt,
                    DirectXPixelFormat::B8G8R8A8UIntNormalized,
                    2,
                    content,
                );
            }
            let view = (|| -> Result<_> {
                let access: IDirect3DDxgiInterfaceAccess = frame.Surface()?.cast()?;
                let texture: ID3D11Texture2D = access.GetInterface()?;
                let mut desc = D3D11_TEXTURE2D_DESC::default();
                texture.GetDesc(&mut desc);
                let mut view = None;
                self.device
                    .CreateShaderResourceView(&texture, None, Some(&mut view))?;
                let uv = [
                    (content.Width as f32 / desc.Width as f32).min(1.0),
                    (content.Height as f32 / desc.Height as f32).min(1.0),
                ];
                Ok((view.ok_or(E_FAIL)?, uv))
            })();
            if let Ok((view, uv)) = view {
                source.frame = Some((frame, view, uv));
                fresh = true;
            }
        }
        fresh
    }

    /// Recharge le fond d'écran s'il a changé, écran par écran.
    unsafe fn load_walls(&mut self) -> bool {
        let list = || -> Result<Vec<(RECT, String)>> {
            let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
            let mut list = Vec::new();
            for i in 0..desktop.GetMonitorDevicePathCount()? {
                let id = desktop.GetMonitorDevicePathAt(i)?;
                let id = PCWSTR(id.0);
                // Un écran débranché reste listé, sans rectangle.
                if let Ok(rect) = desktop.GetMonitorRECT(id) {
                    let path = desktop.GetWallpaper(id).and_then(|p| Ok(p.to_string()?));
                    list.push((rect, path.unwrap_or_default()));
                }
            }
            Ok(list)
        };
        let Ok(list) = list() else {
            return false;
        };
        let stamp = wallpaper_stamp();
        let same = self.walls_stamp == stamp
            && self.walls.len() == list.len()
            && self.walls.iter().zip(&list).all(|(a, b)| a.0 == b.0);
        if same {
            return false;
        }
        self.walls_stamp = stamp;
        self.walls = list
            .into_iter()
            .map(|(rect, path)| (rect, self.image(&path, &rect).ok()))
            .collect();
        true
    }

    /// Décode une image, cadrée pour remplir l'écran comme le fait Windows par défaut.
    unsafe fn image(&self, path: &str, screen: &RECT) -> Result<ID3D11ShaderResourceView> {
        let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_ALL)?;
        let decoder = wic.CreateDecoderFromFilename(
            PCWSTR(wide.as_ptr()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let (mut iw, mut ih) = (0, 0);
        frame.GetSize(&mut iw, &mut ih)?;
        let (w, h) = (
            (screen.right - screen.left) as u32,
            (screen.bottom - screen.top) as u32,
        );
        let cover = (w as f64 / iw as f64).max(h as f64 / ih as f64);
        let sw = ((iw as f64 * cover).round() as u32).max(w);
        let sh = ((ih as f64 * cover).round() as u32).max(h);
        let scaler = wic.CreateBitmapScaler()?;
        scaler.Initialize(&frame, sw, sh, WICBitmapInterpolationModeFant)?;
        let format = wic.CreateFormatConverter()?;
        format.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let crop = WICRect {
            X: ((sw - w) / 2) as i32,
            Y: ((sh - h) / 2) as i32,
            Width: w as i32,
            Height: h as i32,
        };
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        format.CopyPixels(&crop, w * 4, &mut pixels)?;
        let mut texture = None;
        self.device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_IMMUTABLE,
                BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
                ..Default::default()
            },
            Some(&D3D11_SUBRESOURCE_DATA {
                pSysMem: pixels.as_ptr() as *const _,
                SysMemPitch: w * 4,
                ..Default::default()
            }),
            Some(&mut texture),
        )?;
        let mut view = None;
        self.device
            .CreateShaderResourceView(&texture.ok_or(E_FAIL)?, None, Some(&mut view))?;
        view.ok_or_else(|| E_FAIL.into())
    }

    /// Surfaces assez grandes pour la fenêtre. Elles ne font que grandir, ce qui
    /// évite de les recréer à chaque pas d'un redimensionnement.
    unsafe fn reserve(&mut self, w: u32, h: u32) -> Result<()> {
        let (ow, oh) = self.buffers.as_ref().map_or((0, 0), |b| b.size);
        if w <= ow && h <= oh {
            return Ok(());
        }
        let (w, h) = (
            w.next_multiple_of(256).max(ow),
            h.next_multiple_of(256).max(oh),
        );
        self.buffers = None;
        let factory: IDXGIFactory2 = self
            .device
            .cast::<IDXGIDevice>()?
            .GetAdapter()?
            .GetParent()?;
        let swap = factory.CreateSwapChainForComposition(
            &self.device,
            &DXGI_SWAP_CHAIN_DESC1 {
                Width: w,
                Height: h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            },
            None,
        )?;
        let mut texture = None;
        self.device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 5,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
                ..Default::default()
            },
            None,
            Some(&mut texture),
        )?;
        let texture = texture.ok_or(E_FAIL)?;
        let (mut scene, mut scene_view) = (None, None);
        self.device
            .CreateRenderTargetView(&texture, None, Some(&mut scene))?;
        self.device
            .CreateShaderResourceView(&texture, None, Some(&mut scene_view))?;
        self.visual.SetContent(&swap)?;
        self.buffers = Some(Buffers {
            size: (w, h),
            swap,
            scene: scene.ok_or(E_FAIL)?,
            scene_view: scene_view.ok_or(E_FAIL)?,
        });
        Ok(())
    }

    unsafe fn quad(&self, params: &Params, view: &ID3D11ShaderResourceView) {
        let c = &self.context;
        c.UpdateSubresource(&self.params, 0, None, params as *const _ as *const _, 0, 0);
        c.PSSetShaderResources(0, Some(&[Some(view.clone())]));
        c.Draw(4, 0);
    }

    unsafe fn draw(
        &mut self,
        area: &RECT,
        layout: &Layout,
        places: &[(isize, RECT)],
    ) -> Result<()> {
        self.reserve(
            (area.right - area.left) as u32,
            (area.bottom - area.top) as u32,
        )?;
        let created = self.buffers.as_ref().ok_or(E_FAIL)?;
        let (w, h) = (created.size.0 as f32, created.size.1 as f32);
        let c = &self.context;
        let mut params = Params {
            dst: [0.0, 0.0, w, h],
            uvs: [0.0, 0.0, 1.0, 1.0],
            target: [w, h, layout.lenses.len() as f32, layout.dark as u32 as f32],
            look: layout.look,
            tone: layout.tone,
            more: [layout.ratio, 0.0, 0.0, 0.0],
            lens: [[0.0; 4]; MAX_LENSES * 2],
        };
        for (i, l) in layout.lenses.iter().enumerate() {
            params.lens[2 * i] = [l[0], l[1], l[2], l[3]];
            params.lens[2 * i + 1][0] = l[4];
        }

        c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
        c.VSSetShader(&self.vs, None);
        c.VSSetConstantBuffers(0, Some(&[Some(self.params.clone())]));
        c.PSSetConstantBuffers(0, Some(&[Some(self.params.clone())]));
        c.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
        c.RSSetViewports(Some(&[D3D11_VIEWPORT {
            Width: w,
            Height: h,
            MaxDepth: 1.0,
            ..Default::default()
        }]));

        // 1. Ce qui est derrière la fenêtre, du plus loin au plus proche.
        c.PSSetShaderResources(0, Some(&[None]));
        c.OMSetRenderTargets(Some(&[Some(created.scene.clone())]), None);
        c.ClearRenderTargetView(&created.scene, &[0.08, 0.08, 0.09, 1.0]);
        c.OMSetBlendState(&self.blend, None, u32::MAX);
        c.PSSetShader(&self.copy, None);
        let place = |r: &RECT| {
            [
                (r.left - area.left) as f32,
                (r.top - area.top) as f32,
                (r.right - area.left) as f32,
                (r.bottom - area.top) as f32,
            ]
        };
        for (rect, view) in &self.walls {
            if let Some(view) = view {
                self.quad(
                    &Params {
                        dst: place(rect),
                        ..params
                    },
                    view,
                );
            }
        }
        for (h, rect) in places.iter().rev() {
            if let Some((_, view, uv)) = self.sources.get(h).and_then(|s| s.frame.as_ref()) {
                let uvs = [0.0, 0.0, uv[0], uv[1]];
                self.quad(
                    &Params {
                        dst: place(rect),
                        uvs,
                        ..params
                    },
                    view,
                );
            }
        }

        // 2. Réfraction et flou.
        let back: ID3D11Texture2D = created.swap.GetBuffer(0)?;
        let mut target = None;
        self.device
            .CreateRenderTargetView(&back, None, Some(&mut target))?;
        c.OMSetRenderTargets(Some(&[target]), None);
        c.GenerateMips(&created.scene_view);
        c.OMSetBlendState(None, None, u32::MAX);
        c.PSSetShader(&self.glass, None);
        self.quad(&params, &created.scene_view);
        c.PSSetShaderResources(0, Some(&[None]));
        created.swap.Present(1, DXGI_PRESENT(0)).ok()?;
        self.composition.Commit()
    }
}

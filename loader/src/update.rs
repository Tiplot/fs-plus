//! Mises à jour de l'addon, cherchées à chaque démarrage de l'application.
//!
//! Au démarrage, seule l'annonce `fs-plus.txt` est lue : version, empreinte, page des
//! changements, signature. Le fichier `msimg32.dll` n'est téléchargé et installé
//! qu'après l'accord de la personne, s'il correspond à l'empreinte affichée, et
//! jamais pour une version plus ancienne. Il sert au démarrage suivant.

use core::ffi::c_void;
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::{fs, path::PathBuf, sync::Mutex, time::Duration};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Adresse du dossier qui contient l'annonce. Vide : pas de mise à jour.
const URL: &str = include_str!("../update-url.txt");
/// Clé publique, seule capable de valider une version.
const KEY: &str = include_str!("../release.pub");
const FILE: &str = "msimg32.dll";
const MAX_SIZE: usize = 30 << 20;

type Outcome<T> = Result<T, String>;

/// Version proposée, telle que signée.
#[derive(Clone)]
struct Offer {
    version: String,
    hash: String,
    /// Page qui présente les changements et le code.
    page: String,
}

static OFFER: Mutex<Option<Offer>> = Mutex::new(None);
static STATUS: Mutex<&str> = Mutex::new("");
static BUSY: AtomicBool = AtomicBool::new(false);

fn url() -> String {
    #[cfg(feature = "side-by-side")]
    if let Ok(url) = std::env::var("FS_PLUS_UPDATE_URL") {
        return url;
    }
    URL.trim().trim_end_matches('/').to_owned()
}

fn data(name: &str) -> Option<PathBuf> {
    Some(crate::log::dir()?.join(name))
}

/// Recherche au démarrage, activée sauf choix contraire.
fn auto() -> bool {
    !data("no-update").is_some_and(|f| f.exists())
}

pub fn set_auto(on: bool) {
    if let Some(file) = data("no-update") {
        let _ = if on {
            fs::remove_file(file)
        } else {
            fs::write(file, "")
        };
    }
    crate::window::update_changed();
}

fn offer() -> Option<Offer> {
    OFFER.lock().ok()?.clone()
}

fn status() -> &'static str {
    STATUS.lock().map_or("", |s| *s)
}

/// `recherche|version|état|nouvelle version|empreinte`, pour la page.
pub fn describe() -> String {
    let (new, hash) = offer().map(|o| (o.version, o.hash)).unwrap_or_default();
    format!("{}|{VERSION}|{}|{new}|{hash}", auto() as u8, status())
}

fn set(status: &'static str) {
    if let Ok(mut current) = STATUS.lock() {
        *current = status;
    }
    crate::window::update_changed();
}

/// Au démarrage de l'application.
pub fn begin() {
    if let Some(old) = target().map(|f| f.with_extension("dll.old")) {
        let _ = fs::remove_file(old);
    }
    if auto() {
        check(Duration::from_secs(3), false);
    }
}

/// Travail en arrière-plan, un seul à la fois. `work` renvoie l'état final.
fn background(work: fn(bool) -> &'static str, delay: Duration, asked: bool) {
    if status() == "ready" || BUSY.swap(true, Relaxed) {
        return crate::window::update_changed();
    }
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        let end = std::panic::catch_unwind(|| work(asked)).unwrap_or("error");
        BUSY.store(false, Relaxed);
        set(end);
    });
}

/// Cherche une version, sans la télécharger. `asked` : demandé par la personne.
pub fn check(delay: Duration, asked: bool) {
    background(look, delay, asked);
}

/// Installe la version affichée. Appelé seulement après un accord explicite.
pub fn install() {
    if offer().is_some() {
        background(|_| fetch(), Duration::ZERO, true);
    }
}

fn look(asked: bool) -> &'static str {
    set("checking");
    let found = match search() {
        Ok(found) => found,
        Err(e) => {
            crate::log::line(&format!("mise à jour : {e}"));
            return "error";
        }
    };
    let Some(new) = found else {
        return if url().is_empty() { "unset" } else { "current" };
    };
    let skipped = data("skip-update").and_then(|f| fs::read_to_string(f).ok());
    if let Ok(mut offer) = OFFER.lock() {
        *offer = Some(new.clone());
    }
    if !asked && skipped.is_some_and(|v| v.trim() == new.version) {
        return "skipped";
    }
    // Addon mis de côté : la page ne peut rien afficher, Windows pose la question.
    if crate::guard::aside() && confirm(&new) {
        return fetch();
    }
    "available"
}

fn confirm(new: &Offer) -> bool {
    let text = format!(
        "L'addon FS Plus est désactivé, car il n'a pas pu s'afficher.\n\n\
         La version {} est disponible et peut le réparer.\n\
         Changements et code : {}\nEmpreinte SHA-256 : {}\n\nL'installer ?",
        new.version, new.page, new.hash
    );
    let style = MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2 | MB_SETFOREGROUND;
    unsafe { MessageBoxW(None, &HSTRING::from(text), w!("FS Plus"), style) == IDYES }
}

fn fetch() -> &'static str {
    set("installing");
    let result = offer()
        .ok_or_else(|| "aucune version proposée".to_owned())
        .and_then(|new| {
            let file = get(&file_url(&new.page), MAX_SIZE)?;
            // Exactement le fichier dont l'empreinte a été montrée.
            if hex(&Sha256::digest(&file)) != new.hash {
                return Err("fichier différent de celui qui a été signé".into());
            }
            replace(&file)?;
            Ok(new.version)
        });
    match result {
        Ok(version) => {
            crate::log::line(&format!("mise à jour {version} installée"));
            // La nouvelle version a droit à sa chance.
            crate::guard::ready();
            "ready"
        }
        Err(e) => {
            crate::log::line(&format!("mise à jour : {e}"));
            "failed"
        }
    }
}

/// Ne plus proposer cette version au démarrage.
pub fn skip() {
    if let (Some(file), Some(new)) = (data("skip-update"), offer()) {
        let _ = fs::write(file, new.version);
        set("skipped");
    }
}

/// Ouvre la page des changements dans le navigateur.
pub fn open_page() {
    if let Some(new) = offer().filter(|o| o.page.starts_with("https://")) {
        unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                &HSTRING::from(new.page),
                None,
                None,
                SW_SHOWNORMAL,
            );
        }
    }
}

fn search() -> Outcome<Option<Offer>> {
    let url = url();
    if url.is_empty() {
        return Ok(None);
    }
    let manifest = String::from_utf8(get(&format!("{url}/fs-plus.txt"), 4096)?)
        .map_err(|_| "annonce illisible")?;
    let offer = verify(&manifest)?;
    Ok((number(&offer.version) > number(VERSION)).then_some(offer))
}

/// Contrôle la signature de l'annonce : version, empreinte et page.
fn verify(manifest: &str) -> Outcome<Offer> {
    let mut lines = manifest.lines().map(str::trim);
    let mut next = || lines.next().ok_or("annonce incomplète");
    let (version, hash, page, signature) = (next()?, next()?, next()?, next()?);
    let key = <[u8; 32]>::try_from(unhex(KEY.trim())).map_err(|_| "clé publique absente")?;
    let key = VerifyingKey::from_bytes(&key).map_err(|_| "clé publique invalide")?;
    let signature = Signature::from_slice(&unhex(signature)).map_err(|_| "signature illisible")?;
    key.verify_strict(
        format!("fs-plus\n{version}\n{hash}\n{page}").as_bytes(),
        &signature,
    )
    .map_err(|_| "signature refusée")?;
    Ok(Offer {
        version: version.into(),
        hash: hash.into(),
        page: page.into(),
    })
}

/// Ordre des versions : `0.3.0-alpha.1`, puis `0.3.0-alpha.2`, puis `0.3.0`.
fn number(version: &str) -> [u32; 4] {
    let (main, pre) = match version.split_once('-') {
        Some((main, pre)) => (main, pre.rsplit('.').next().and_then(|n| n.parse().ok())),
        None => (version, Some(u32::MAX)),
    };
    let mut parts = main.split('.').map(|p| p.parse().unwrap_or(0));
    let mut next = || parts.next().unwrap_or(0);
    [next(), next(), next(), pre.unwrap_or(0)]
}

/// Avec GitHub, le fichier est joint à la version dont la page est signée.
/// Sinon, il est à côté de l'annonce.
fn file_url(page: &str) -> String {
    match page.split_once("/releases/tag/") {
        Some((repo, tag)) if repo.starts_with("https://github.com/") => {
            format!("{repo}/releases/download/{tag}/{FILE}")
        }
        _ => format!("{}/{FILE}", url()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_in_order() {
        let order = [
            "0.2.0",
            "0.3.0-alpha.1",
            "0.3.0-alpha.2",
            "0.3.0-alpha.10",
            "0.3.0",
            "0.3.1-alpha.1",
        ];
        assert!(order.windows(2).all(|v| number(v[0]) < number(v[1])));
    }

    #[test]
    fn file_beside_its_page() {
        assert_eq!(
            file_url("https://github.com/a/b/releases/tag/v1"),
            "https://github.com/a/b/releases/download/v1/msimg32.dll"
        );
        assert!(!file_url("https://example.org/releases/tag/v1").contains("example.org"));
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2)
        .filter_map(|i| u8::from_str_radix(text.get(2 * i..2 * i + 2)?, 16).ok())
        .collect()
}

fn target() -> Option<PathBuf> {
    let file = std::env::current_exe().ok()?.with_file_name(FILE);
    file.is_file().then_some(file)
}

/// Le fichier en cours d'utilisation peut être renommé : la nouvelle version prend sa place.
fn replace(bytes: &[u8]) -> Outcome<()> {
    let file = target().ok_or("addon introuvable")?;
    let (new, old) = (
        file.with_extension("dll.new"),
        file.with_extension("dll.old"),
    );
    let text = |e: std::io::Error| format!("écriture impossible ({e})");
    fs::write(&new, bytes).map_err(text)?;
    let _ = fs::remove_file(&old);
    fs::rename(&file, &old).map_err(text)?;
    fs::rename(&new, &file).map_err(|e| {
        let _ = fs::rename(&old, &file);
        text(e)
    })
}

struct Handle(*mut c_void);

impl Handle {
    fn new(handle: *mut c_void) -> Outcome<Self> {
        if handle.is_null() {
            return Err(windows::core::Error::from_thread().to_string());
        }
        Ok(Self(handle))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Téléchargement avec les services de Windows, donc avec le proxy et les certificats du PC.
fn get(url: &str, limit: usize) -> Outcome<Vec<u8>> {
    let (secure, rest) = match url.split_once("://") {
        Some(("https", rest)) => (true, rest),
        Some(("http", rest)) if cfg!(feature = "side-by-side") => (false, rest),
        _ => return Err("adresse refusée".into()),
    };
    let (host, path) = rest.split_once('/').ok_or("adresse incomplète")?;
    let (host, port) = match host.split_once(':') {
        Some((host, port)) => (host, port.parse().map_err(|_| "port invalide")?),
        None => (host, if secure { 443 } else { 80 }),
    };
    let text = |e: windows::core::Error| format!("réseau ({e})");
    let none = PCWSTR::null();
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("FS Plus"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            none,
            none,
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 30_000).map_err(text)?;
        let connection = Handle::new(WinHttpConnect(session.0, &HSTRING::from(host), port, 0))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            &HSTRING::from(format!("/{path}")),
            none,
            none,
            std::ptr::null(),
            if secure {
                WINHTTP_FLAG_SECURE
            } else {
                WINHTTP_OPEN_REQUEST_FLAGS(0)
            },
        ))?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(text)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(text)?;
        let (mut code, mut size) = (0u32, 4u32);
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            none,
            Some(&mut code as *mut _ as *mut _),
            &mut size,
            std::ptr::null_mut(),
        )
        .map_err(text)?;
        if code != 200 {
            return Err(format!("réponse {code} du serveur"));
        }
        let mut data = Vec::new();
        let mut buffer = vec![0u8; 64 << 10];
        loop {
            let mut read = 0;
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr() as *mut _,
                buffer.len() as u32,
                &mut read,
            )
            .map_err(text)?;
            if read == 0 {
                return Ok(data);
            }
            data.extend_from_slice(&buffer[..read as usize]);
            if data.len() > limit {
                return Err("fichier trop gros".into());
            }
        }
    }
}

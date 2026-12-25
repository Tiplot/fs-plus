//! Contrôle du PC par l'IA, désactivé par défaut.
//!
//! L'IA lance `fsplus ...` avec `run_command`, l'outil de l'application. La page transmet la
//! commande ici : souris, clavier, puis capture d'écran. Rien n'est ouvert sur le réseau.
//! Échap deux fois de suite arrête tout.

mod commands;
mod desk;
mod elements;
mod input;
mod ring;

use std::sync::{Mutex, Once};
use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

type Outcome<T> = Result<T, String>;

const STOPPED: &str = "PC control is off: the user stopped it or did not switch it on. \
    Do not retry. Tell them it is in Settings > Appearance > PC control (Contrôle du PC).";

/// `off`, `asking`, `ready` ou `stopped`.
static STATUS: Mutex<&str> = Mutex::new("off");
/// Réponses qui attendent le fil de la fenêtre, seul autorisé à parler à la page.
static ANSWERS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// État, pour la page.
pub fn status() -> &'static str {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner())
}

fn set(status: &'static str) {
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = status;
    crate::window::control_changed();
}

/// L'IA a le droit d'agir.
fn allowed() -> Outcome<()> {
    if status() == "ready" {
        Ok(())
    } else {
        Err(STOPPED.into())
    }
}

/// Fichier présent tant que l'interrupteur est allumé.
fn marker() -> Option<std::path::PathBuf> {
    Some(crate::log::dir()?.join("control-on"))
}

/// La page est prête : reprend si l'interrupteur était allumé.
pub fn begin() {
    if status() == "off" && marker().is_some_and(|f| f.exists()) {
        start();
    }
}

fn start() {
    static RING: Once = Once::new();
    RING.call_once(ring::start);
    crate::log::line("contrôle du PC prêt");
    set("ready");
}

/// Demandé depuis la page. L'accord est donné dans une fenêtre de Windows : un script de la page
/// ne peut pas répondre à la place de la personne.
pub fn ask(window: HWND) {
    if ["asking", "ready"].contains(&status()) {
        return crate::window::control_changed();
    }
    set("asking");
    let window = window.0 as isize;
    std::thread::spawn(move || {
        let text = w!("Autoriser les IA de France Student à contrôler ce PC ?\n\n\
      Quand tu le demandes dans une conversation, l'IA voit l'écran et utilise la souris \
      et le clavier, sans demander d'accord à chaque étape, même si l'application demande \
      d'habitude de valider chaque commande. Elle peut se tromper : garde \
      un œil sur l'écran et ferme ce qui est privé.\n\n\
      Les captures sont envoyées à France Student et au fournisseur du modèle. Elles sont \
      prévues pour s'effacer de tes fichiers après un jour.\n\n\
      Pour tout arrêter : touche Échap deux fois de suite, ou l'interrupteur.");
        let style = MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2 | MB_SETFOREGROUND;
        let owner = HWND(window as *mut _);
        let yes = unsafe { MessageBoxW(Some(owner), text, w!("FS Plus"), style) } == IDYES;
        if status() != "asking" {
            return;
        }
        if yes {
            if let Some(file) = marker() {
                let _ = std::fs::write(file, "");
            }
            start();
        } else {
            set("off");
        }
    });
}

/// Arrêt immédiat, y compris au milieu d'un geste.
pub fn stop(status: &'static str) {
    if let Some(file) = marker() {
        let _ = std::fs::remove_file(file);
    }
    set(status);
    crate::log::line("contrôle du PC arrêté");
}

/// Commande de la page : `numéro|fsplus ...`. Chaque commande reçoit une réponse.
pub fn run(message: &str) {
    let Some((id, command)) = message.split_once('|') else {
        return;
    };
    let Ok(id) = id.parse::<u32>() else {
        return;
    };
    let command = command.to_owned();
    std::thread::spawn(move || {
        let answer = std::panic::catch_unwind(|| {
            let _working = ring::Working::new();
            commands::run(&command)
        })
        .unwrap_or_else(|_| commands::Answer::failed("Internal error in this command."));
        let answer = serde_json::json!({
        "id": id,
        "ok": answer.ok,
        "text": answer.text,
               "image": answer.image.map(|i| crate::live::base64(&i)),
           });
        if let Ok(mut answers) = ANSWERS.lock() {
            answers.push(answer.to_string());
        }
        crate::window::pc_answered();
    });
}

/// Réponses à transmettre à la page.
pub fn answers() -> Vec<String> {
    ANSWERS
        .lock()
        .map(|mut a| std::mem::take(&mut *a))
        .unwrap_or_default()
}

//! Terminal du mode Work : une invite de commandes Windows, ouverte dans le dossier du projet.
//!
//! La personne y tape elle-même. L'IA garde son propre outil et n'écrit jamais ici.

use serde_json::json;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;

const NO_WINDOW: u32 = 0x0800_0000;

struct Shell {
    child: Child,
    input: ChildStdin,
}

static SHELL: Mutex<Option<Shell>> = Mutex::new(None);

type Outcome<T> = Result<T, String>;

fn failed(error: std::io::Error) -> String {
    error.to_string()
}

/// Ouvre l'invite, ou garde celle qui tourne déjà.
pub fn start(folder: &Path) -> Outcome<()> {
    let mut shell = SHELL.lock().map_err(|e| e.to_string())?;
    if let Some(open) = shell.as_mut() {
        if matches!(open.child.try_wait(), Ok(None)) {
            return Ok(());
        }
    }
    let mut child = Command::new("cmd.exe")
        .args(["/D", "/K", "chcp 65001>nul"])
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(NO_WINDOW)
        .spawn()
        .map_err(failed)?;
    let input = child.stdin.take().ok_or("Terminal sans entrée.")?;
    if let Some(output) = child.stdout.take() {
        std::thread::spawn(move || relay(output));
    }
    if let Some(errors) = child.stderr.take() {
        std::thread::spawn(move || relay(errors));
    }
    *shell = Some(Shell { child, input });
    Ok(())
}

pub fn write(text: &str) -> Outcome<()> {
    let mut shell = SHELL.lock().map_err(|e| e.to_string())?;
    let shell = shell.as_mut().ok_or("Le terminal est fermé.")?;
    shell.input.write_all(text.as_bytes()).map_err(failed)?;
    shell.input.flush().map_err(failed)
}

/// Ferme l'invite et les programmes qu'elle a lancés.
pub fn stop() {
    let open = SHELL.lock().ok().and_then(|mut s| s.take());
    if let Some(mut open) = open {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &open.child.id().to_string()])
            .creation_flags(NO_WINDOW)
            .output();
        let _ = open.child.wait();
    }
}

/// Numéro de l'invite : le bouton Stop de l'IA ne doit pas la fermer.
pub fn id() -> Option<u32> {
    SHELL.lock().ok()?.as_ref().map(|s| s.child.id())
}

fn relay(mut source: impl Read) {
    let mut buffer = [0; 8192];
    let mut rest = Vec::new();
    while let Ok(size @ 1..) = source.read(&mut buffer) {
        rest.extend_from_slice(&buffer[..size]);
        let text = decode(&mut rest);
        if !text.is_empty() {
            crate::work::push(json!({ "term": text }));
        }
    }
}

/// Un caractère accentué peut arriver en deux morceaux : le début attend la suite.
pub fn decode(bytes: &mut Vec<u8>) -> String {
    let keep = match std::str::from_utf8(bytes) {
        Err(e) if e.error_len().is_none() => bytes.len() - e.valid_up_to(),
        _ => 0,
    };
    let rest = bytes.split_off(bytes.len() - keep);
    let text = String::from_utf8_lossy(bytes).into_owned();
    *bytes = rest;
    text
}

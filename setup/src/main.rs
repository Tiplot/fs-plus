//! Installe FS Plus à côté de l'application officielle, ou le retire.
//!
//! Sans argument : fenêtres de dialogue. Pour les scripts :
//! `--install [dossier]` et `--remove [dossier]`, sans question.
#![windows_subsystem = "windows"]

mod shortcut;

use std::{
    fs, io,
    path::{Path, PathBuf},
};
use windows::core::HSTRING;
use windows::Win32::UI::WindowsAndMessaging::*;
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

const APP: &str = "FranceStudent IA";
/// Ancien nom de l'application, installée dans un autre dossier.
const OLD: &str = "FranceStudent GPT";
const EXE: &str = "francestudent-gpt.exe";
const FILE: &str = "msimg32.dll";
const MARK: &[u8] = b"FS-PLUS-ADDON";
const ADDON: &[u8] = include_bytes!("../../loader/target/release/msimg32.dll");

/// Dossier de l'application officielle, d'après la liste des programmes installés.
fn find() -> Option<PathBuf> {
    let list = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Uninstall")
        .ok();
    let listed = list.and_then(|list| {
        list.enum_keys().flatten().find_map(|name| {
            let key = list.open_subkey(name).ok()?;
            let title: String = key.get_value("DisplayName").ok()?;
            let folder: String = key.get_value("InstallLocation").ok()?;
            (title == APP).then(|| PathBuf::from(folder.trim_matches('"')))
        })
    });
    let usual = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(APP));
    [listed, usual]
        .into_iter()
        .flatten()
        .find(|d| d.join(EXE).is_file())
}

/// Programme de l'ancienne application, si elle est encore là.
fn old() -> Option<PathBuf> {
    let program = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join(OLD)
        .join(EXE);
    program.is_file().then_some(program)
}

/// Le menu Démarrer doit mener à l'application qui contient FS Plus.
fn shortcuts(dir: &Path) {
    let (program, folders) = (dir.join(EXE), shortcut::folders());
    if let Some(menu) = folders.first().filter(|m| m.is_dir()) {
        let file = menu.join(format!("{APP}.lnk"));
        if !file.exists() {
            let _ = shortcut::point(&file, &program);
        }
    }
    let Some(old) = old() else {
        return;
    };
    let wrong: Vec<PathBuf> = folders
        .iter()
        .map(|f| f.join(format!("{OLD}.lnk")))
        .filter(|f| shortcut::target(f).is_some_and(|t| t.as_os_str().eq_ignore_ascii_case(&old)))
        .collect();
    let text = "Tu as encore l'ancienne application, FranceStudent GPT, et son raccourci ouvre \
 une version sans FS Plus.\n\nFaire ouvrir FranceStudent IA par ce raccourci ?";
    if !wrong.is_empty() && ask(text, MB_YESNO | MB_ICONQUESTION) == IDYES {
        let failed = wrong.iter().any(|f| shortcut::point(f, &program).is_err());
        if failed {
            ask(
  "Le raccourci n'a pas pu être modifié. Ouvre FranceStudent IA depuis le menu Démarrer.",
         MB_ICONWARNING,
     );
        }
    }
}

fn is_ours(file: &Path) -> bool {
    fs::read(file).is_ok_and(|b| b.windows(MARK.len()).any(|w| w == MARK))
}

fn clear_guard() {
    if let Some(dir) = std::env::var_os("LOCALAPPDATA") {
        let _ = fs::remove_file(PathBuf::from(dir).join("FS Plus").join("starts"));
    }
}

/// Libère la place : un fichier en cours d'utilisation peut être renommé, pas supprimé.
fn put_aside(file: &Path) -> io::Result<()> {
    let old = file.with_extension("dll.old");
    let _ = fs::remove_file(&old);
    fs::rename(file, &old)?;
    let _ = fs::remove_file(&old);
    Ok(())
}

fn install(dir: &Path) -> io::Result<()> {
    if !dir.join(EXE).is_file() {
        return Err(io::Error::other("application introuvable dans ce dossier"));
    }
    let file = dir.join(FILE);
    if file.exists() {
        if !is_ours(&file) {
            return Err(io::Error::other(
                "un autre msimg32.dll est déjà présent, rien n'a été remplacé",
            ));
        }
        put_aside(&file)?;
    }
    fs::write(&file, ADDON)?;
    clear_guard();
    Ok(())
}

fn remove(dir: &Path) -> io::Result<()> {
    let file = dir.join(FILE);
    if file.exists() {
        if !is_ours(&file) {
            return Err(io::Error::other(
                "ce msimg32.dll n'est pas celui de FS Plus",
            ));
        }
        put_aside(&file)?;
    }
    clear_guard();
    Ok(())
}

fn ask(text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("FS Plus"), style) }
}

fn dialog() {
    let Some(dir) = find() else {
        let text = if old().is_some() {
            "Tu as l'ancienne application, FranceStudent GPT. FS Plus a besoin de la nouvelle, \
      FranceStudent IA.\n\nMets-la à jour : ouvre-la et accepte la mise à jour. Relance ensuite \
   ce programme."
        } else {
            "FranceStudent IA n'est pas installé sur ce PC. Installe-la d'abord, puis relance ce \
      programme."
        };
        ask(text, MB_ICONWARNING);
        return;
    };
    let installed = is_ours(&dir.join(FILE));
    let result = if installed {
        match ask(
            "FS Plus est déjà installé.\n\nOui : le mettre à jour\nNon : le désinstaller",
            MB_YESNOCANCEL | MB_ICONQUESTION,
        ) {
            IDYES => install(&dir).map(|_| {
                shortcuts(&dir);
                "FS Plus est à jour."
            }),
            IDNO => remove(&dir).map(|_| "FS Plus est désinstallé."),
            _ => return,
        }
    } else {
        let text = "Installer FS Plus dans FranceStudent IA ?\n\n\
      L'application officielle n'est pas modifiée. Relance ce programme pour le désinstaller.";
        if ask(text, MB_OKCANCEL | MB_ICONQUESTION) != IDOK {
            return;
        }
        install(&dir).map(|_| {
            shortcuts(&dir);
            "FS Plus est installé."
        })
    };
    match result {
        Ok(text) => ask(
            &format!("{text}\n\nFerme l'application, puis ouvre FranceStudent IA depuis le menu Démarrer."),
            MB_ICONINFORMATION,
        ),
        Err(e) => ask(&format!("Échec : {e}"), MB_ICONERROR),
    };
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let Some(command) = args.next() else {
        return dialog();
    };
    let dir = args.next().map(PathBuf::from).or_else(find);
    let done = match (command.to_str(), dir) {
        (Some("--install"), Some(dir)) => install(&dir),
        (Some("--remove"), Some(dir)) => remove(&dir),
        _ => Err(io::Error::other("arguments")),
    };
    std::process::exit(done.is_err() as i32);
}

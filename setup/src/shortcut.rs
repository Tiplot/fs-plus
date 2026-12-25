//! Raccourcis du menu Démarrer et du bureau.
//!
//! L'application s'appelait « FranceStudent GPT ». Sa mise à jour installe « FranceStudent IA »
//! dans un autre dossier, et l'ancien raccourci peut continuer d'ouvrir l'ancienne version.

use std::path::{Path, PathBuf};
use windows::core::{Interface, Result, HSTRING};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;

/// Dossiers où l'application pose ses raccourcis : menu Démarrer, puis bureau.
pub fn folders() -> Vec<PathBuf> {
    let menu = std::env::var_os("APPDATA")
        .map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Start Menu\Programs"));
    let desktop = unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) };
    let desktop = desktop.ok().and_then(|p| unsafe {
        let path = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0 as *const _));
        path
    });
    [menu, desktop].into_iter().flatten().collect()
}

unsafe fn load(file: Option<&Path>) -> Result<(IShellLinkW, IPersistFile)> {
    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
    let disk: IPersistFile = link.cast()?;
    if let Some(file) = file {
        disk.Load(&HSTRING::from(file), STGM_READ)?;
    }
    Ok((link, disk))
}

/// Programme ouvert par un raccourci.
pub fn target(file: &Path) -> Option<PathBuf> {
    let mut path = [0u16; 1024];
    unsafe {
        let (link, _) = load(Some(file)).ok()?;
        link.GetPath(&mut path, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32)
            .ok()?;
    }
    let end = path.iter().position(|c| *c == 0)?;
    (end > 0).then(|| PathBuf::from(String::from_utf16_lossy(&path[..end])))
}

/// Crée un raccourci, ou change le programme de celui qui existe.
pub fn point(file: &Path, program: &Path) -> Result<()> {
    unsafe {
        let (link, disk) = load(file.exists().then_some(file))?;
        let folder = program.parent().unwrap_or(program);
        link.SetPath(&HSTRING::from(program))?;
        link.SetWorkingDirectory(&HSTRING::from(folder))?;
        link.SetIconLocation(&HSTRING::from(program), 0)?;
        disk.Save(&HSTRING::from(file), true)?;
        // L'Explorateur affiche le changement tout de suite.
        let name = HSTRING::from(file);
        let name = Some(name.as_ptr() as *const _);
        SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, name, None);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_then_change() {
        let dir = std::env::temp_dir().join("fs-plus-shortcut-é");
        std::fs::create_dir_all(&dir).unwrap();
        let (file, old, new) = (dir.join("a.lnk"), dir.join("old.exe"), dir.join("new.exe"));
        let _ = std::fs::remove_file(&file);
        assert_eq!(target(&file), None);
        point(&file, &old).unwrap();
        assert_eq!(target(&file), Some(old));
        point(&file, &new).unwrap();
        assert_eq!(target(&file), Some(new));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

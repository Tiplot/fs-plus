//! Journal local : `%LOCALAPPDATA%\FS Plus\fs-plus.log`. Aucun contenu de la page n'y figure.

use std::{fs, io::Write, path::PathBuf};

pub fn dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("FS Plus");
    fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

pub fn line(text: &str) {
    let Some(path) = dir().map(|d| d.join("fs-plus.log")) else {
        return;
    };
    let big = fs::metadata(&path).is_ok_and(|m| m.len() > 200_000);
    let file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .append(!big)
        .truncate(big)
        .open(path);
    if let Ok(mut file) = file {
        let now = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let _ = writeln!(
            file,
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} {}",
            now.wYear,
            now.wMonth,
            now.wDay,
            now.wHour,
            now.wMinute,
            now.wSecond,
            text.replace(['\r', '\n'], " ")
        );
    }
}

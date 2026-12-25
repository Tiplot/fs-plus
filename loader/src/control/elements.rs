//! Boutons, champs et liens de la fenêtre active, tels que Windows les décrit aux lecteurs d'écran.
//! Leur position exacte évite à l'IA de viser à l'œil.

use super::desk::{self, View};
use windows::core::{Interface, Result};
use windows::Win32::Foundation::POINT;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

const MAX: usize = 150;
const KINDS: [(UIA_CONTROLTYPE_ID, &str); 14] = [
    (UIA_ButtonControlTypeId, "button"),
    (UIA_SplitButtonControlTypeId, "button"),
    (UIA_EditControlTypeId, "field"),
    (UIA_DocumentControlTypeId, "document"),
    (UIA_HyperlinkControlTypeId, "link"),
    (UIA_CheckBoxControlTypeId, "checkbox"),
    (UIA_RadioButtonControlTypeId, "radio"),
    (UIA_ComboBoxControlTypeId, "list"),
    (UIA_MenuItemControlTypeId, "menu"),
    (UIA_TabItemControlTypeId, "tab"),
    (UIA_ListItemControlTypeId, "item"),
    (UIA_TreeItemControlTypeId, "item"),
    (UIA_DataItemControlTypeId, "item"),
    (UIA_SliderControlTypeId, "slider"),
];

pub fn list(view: &View) -> std::result::Result<String, String> {
    let found = unsafe { read(view) }.map_err(|e| format!("This window cannot be read ({e})."))?;
    Ok(if found.is_empty() {
        "Nothing readable in this window: use the screenshot.".into()
    } else {
        found.join("\n")
    })
}

unsafe fn read(view: &View) -> Result<Vec<String>> {
    let window = GetForegroundWindow();
    let service: IUIAutomation = CoCreateInstance(&CUIAutomation8, None, CLSCTX_ALL)?;
    if let Ok(service) = service.cast::<IUIAutomation2>() {
        // Une application bloquée ne doit pas bloquer l'IA.
        let _ = service.SetTransactionTimeout(8_000);
    }
    let cache = service.CreateCacheRequest()?;
    for property in [
        UIA_NamePropertyId,
        UIA_ControlTypePropertyId,
        UIA_BoundingRectanglePropertyId,
        UIA_IsEnabledPropertyId,
    ] {
        cache.AddProperty(property)?;
    }
    let shown =
        service.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
    let all = service.ElementFromHandle(window)?.FindAllBuildCache(
        TreeScope_Descendants,
        &shown,
        &cache,
    )?;
    let mut lines = vec![format!("Window: {}", desk::title(window))];
    for i in 0..all.Length()? {
        // Un élément peut disparaître pendant la lecture.
        if let Ok(Some(line)) = describe(&all.GetElement(i)?, view) {
            lines.push(line);
        }
        if lines.len() > MAX {
            lines.push("… more elements not listed".into());
            break;
        }
    }
    if lines.len() == 1 {
        lines.clear();
    }
    Ok(lines)
}

/// `bouton "Nom" (x, y)`, ou rien si l'élément n'est pas utile.
unsafe fn describe(element: &IUIAutomationElement, view: &View) -> Result<Option<String>> {
    let kind = element.CachedControlType()?;
    let Some((_, kind)) = KINDS.iter().find(|(k, _)| *k == kind) else {
        return Ok(None);
    };
    let name = element.CachedName().map(|n| n.to_string());
    let name: String = name.unwrap_or_default().chars().take(80).collect();
    let r = element.CachedBoundingRectangle()?;
    if r.right <= r.left || (name.trim().is_empty() && *kind != "field") {
        return Ok(None);
    }
    let middle = POINT {
        x: (r.left + r.right) / 2,
        y: (r.top + r.bottom) / 2,
    };
    let off = if element.CachedIsEnabled()?.as_bool() {
        ""
    } else {
        " (disabled)"
    };
    Ok(view
        .inside(middle)
        .map(|(x, y)| format!("{kind} \"{}\" ({x}, {y}){off}", name.trim())))
}

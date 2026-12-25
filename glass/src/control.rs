//! Section « Contrôle du PC » des réglages.

use crate::{addon, chrome::listen, desktop, settings};
use std::cell::RefCell;
use wasm_bindgen::{prelude::*, JsCast};
use web_sys::{Document, Element, Event};

const ID: &str = "fs-control";

thread_local! {
    static STATUS: RefCell<String> = RefCell::new("off".into());
}

fn html(french: bool) -> String {
    let t = |fr: &'static str, en: &'static str| if french { fr } else { en };
    format!(
 "<div class=\"lg-head\"><div>\
         <p class=\"text-muted-foreground text-xs font-semibold tracking-wide uppercase\">{0}</p>\
         <p class=\"text-muted-foreground mt-2 text-sm\">{1}</p></div>\
  <button type=\"button\" role=\"switch\" class=\"lg-switch\" id=\"fs-control-on\" aria-label=\"{0}\"></button></div>\
  <div class=\"fs-line\"><span id=\"fs-control-status\" role=\"status\"></span></div>",
        t("Contrôle du PC", "PC control"),
        t(
     "L'IA voit l'écran et utilise la souris et le clavier quand tu le demandes, avec les modèles Claude et GPT. Il faut aussi, dans Paramètres > Ordinateur : activer les outils, choisir un dossier et ne pas désactiver les commandes. Chaque commande compte comme un message dans ta limite du jour. Une courte consigne est ajoutée à ton premier message. Échap deux fois de suite arrête tout.",
     "The AI sees the screen and uses the mouse and keyboard when you ask, with Claude and GPT models. In Settings > Computer, you also need to turn on the tools, choose a folder and keep commands enabled. Each command counts as a message in your daily limit. A short note is added to your first message. Press Esc twice to stop everything."
 ),
    )
}

fn sentence(french: bool) -> &'static str {
    let (fr, en) = STATUS.with(|s| match s.borrow().as_str() {
        "asking" => ("En attente de ton accord", "Waiting for your consent"),
        "ready" => (
            "Prêt : demande à l'IA de faire quelque chose sur ton PC",
            "Ready: ask the AI to do something on your PC",
        ),
        "stopped" => ("Arrêté avec la touche Échap", "Stopped with the Esc key"),
        _ => ("Désactivé", "Off"),
    });
    if french {
        fr
    } else {
        en
    }
}

/// Ajoute la section sous celle de l'addon, ou la retire avec elle.
pub fn mount(doc: &Document) -> Result<(), JsValue> {
    let above = doc.get_element_by_id(addon::ID);
    let current = doc.get_element_by_id(ID);
    match (above, current) {
        (Some(above), Some(current)) if above.parent_node() == current.parent_node() => {}
        (Some(above), current) => {
            if let Some(current) = current {
                current.remove();
            }
            let section = doc.create_element("section")?;
            section.set_id(ID);
            section.set_class_name("border-border border-b pb-4 sm:pb-5");
            section.set_inner_html(&html(settings::french(doc)));
            if let Some(parent) = above.parent_node() {
                parent.insert_before(&section, above.next_sibling().as_ref())?;
            }
            show(doc);
        }
        (None, Some(current)) => current.remove(),
        (None, None) => {}
    }
    Ok(())
}

fn on() -> bool {
    STATUS.with(|s| ["asking", "ready"].contains(&s.borrow().as_str()))
}

fn show(doc: &Document) {
    if let Some(switch) = doc.get_element_by_id("fs-control-on") {
        let _ = switch.set_attribute("aria-checked", if on() { "true" } else { "false" });
    }
    if let Some(line) = doc.get_element_by_id("fs-control-status") {
        line.set_text_content(Some(sentence(settings::french(doc))));
    }
}

pub fn start(doc: &Document) -> Result<(), JsValue> {
    let page = doc.clone();
    desktop::on_control(move |status| {
        STATUS.with(|s| *s.borrow_mut() = status.to_owned());
        show(&page);
    });
    listen(doc, "click", move |e: Event| {
        // Un vrai clic seulement. Le composant demande ensuite l'accord dans une fenêtre de Windows.
        let target = e.target().and_then(|t| t.dyn_into::<Element>().ok());
        if e.is_trusted() && target.is_some_and(|t| t.id() == "fs-control-on") {
            desktop::control(if on() { "off" } else { "on" });
        }
    })?;
    desktop::control("status");
    Ok(())
}

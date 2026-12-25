//! Annulation, dans un dossier temporaire. Un seul test : les variables d'environnement sont partagées.

use super::*;

#[test]
fn undo_is_safe() {
    let base = env::temp_dir().join(format!("fs-plus-work-{}", std::process::id()));
    let project = base.join("projet");
    let settings = base.join("org.francestudent.gpt");
    fs::create_dir_all(&project).unwrap();
    fs::create_dir_all(&settings).unwrap();
    fs::write(base.join("secret.txt"), "x").unwrap();
    let note = json!({ "workspace": project.to_string_lossy() });
    fs::write(settings.join("client-tools.json"), note.to_string()).unwrap();
    env::set_var("APPDATA", &base);
    env::set_var("LOCALAPPDATA", &base);
    let id = |v: &Value| v["snap"].as_str().unwrap().to_owned();
    let file = project.join("a.txt");

    // Un fichier modifié retrouve son contenu exact.
    fs::write(&file, "bonjour\r\n").unwrap();
    let first = before("a.txt").unwrap();
    assert_eq!(first["text"], "bonjour\r\n");
    fs::write(&file, "salut").unwrap();
    after(&id(&first)).unwrap();

    // Un changement fait ensuite n'est jamais effacé.
    fs::write(&file, "changement de la personne").unwrap();
    assert!(undo(&id(&first)).is_err());
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        "changement de la personne"
    );
    fs::write(&file, "salut").unwrap();
    undo(&id(&first)).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "bonjour\r\n");
    assert!(undo(&id(&first)).is_err());

    // Un fichier créé par l'IA est retiré.
    let new = before("sous/b.txt").unwrap();
    assert_eq!(new["existed"], false);
    fs::create_dir_all(project.join("sous")).unwrap();
    fs::write(project.join("sous/b.txt"), "b").unwrap();
    assert_eq!(files().unwrap(), json!(["a.txt", "sous/b.txt"]));
    after(&id(&new)).unwrap();
    undo(&id(&new)).unwrap();
    assert!(!project.join("sous/b.txt").exists());

    // Rien hors du dossier de travail.
    assert!(before("../secret.txt").is_err());
    assert!(before(&base.join("secret.txt").to_string_lossy()).is_err());
    assert!(undo("../../secret").is_err());

    fs::remove_dir_all(&base).unwrap();
}

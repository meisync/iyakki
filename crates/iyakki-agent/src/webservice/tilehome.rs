//! The `home` domain of a browser tile (F-SDK-64, F-SDK-107): what the UI SDK's files port asks of a tile host (`home.list {dir}`, `home.read {path}`,
//! `home.change {kind, ...}`), answered by the core's `Files` facet for the signed-in person. A change needs the person's answer, and the tile
//! (untrusted code) cannot give it: the host asks in the person's page (`TileAsks`, a card naming the change in words), and only when the person
//! said yes there does it make the core's own question and answer it in one step (`change` then `decide`); `decide` is not a call a tile may make.

use iyakki_core_api::files::{check_change, check_rel, FileChange, Files, MAX_READ};
use serde_json::{json, Value};

/// The most text one `home.read` returns to a tile.
pub const TILE_READ_MAX: usize = 256 * 1024;

/// F-SDK-9936: the most bytes of one picture the Chat may attach.
pub const PICTURE_MAX: usize = 2 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub enum Req {
    List(String),
    Read(String),
    /// F-SDK-9936: the text read in one of the person's own PNG files (the Chat attaches a picture as this text, never the picture).
    Picture(String),
    /// A change the person has to say yes to, in the page.
    Change(FileChange),
}

pub fn plan(method: &str, args_json: &str) -> Result<Req, String> {
    let args: Value = serde_json::from_str(if args_json.trim().is_empty() { "{}" } else { args_json }).map_err(|_| "the arguments are not JSON".to_string())?;
    if !args.is_object() {
        return Err("the arguments are a JSON object".into());
    }
    match method {
        "list" => {
            let dir = args["dir"].as_str().unwrap_or("");
            check_rel(dir)?;
            Ok(Req::List(dir.to_string()))
        }
        "read" => {
            let path = args["path"].as_str().unwrap_or("");
            if check_rel(path)?.is_empty() {
                return Err("name a file".into());
            }
            Ok(Req::Read(path.to_string()))
        }
        "picture_text" => {
            let path = args["path"].as_str().unwrap_or("");
            if check_rel(path)?.is_empty() || !path.to_ascii_lowercase().ends_with(".png") {
                return Err("name a PNG picture".into());
            }
            Ok(Req::Picture(path.to_string()))
        }
        "change" => {
            let text = |k: &str| args[k].as_str().unwrap_or("").to_string();
            let c = match args["kind"].as_str().unwrap_or("") {
                "make_dir" => FileChange::MakeDir { dir: text("dir"), name: text("name") },
                "rename" => FileChange::Rename { path: text("path"), new_name: text("new_name") },
                "trash" => FileChange::Trash { path: text("path") },
                "save" => FileChange::Save { path: text("path"), text: text("text") },
                // a picture or other bytes the tile made (DEV TOOLS' QR picture, F-SDK-2364): base64 in the call, the person's card names the size
                "save_bytes" => FileChange::SaveBytes { path: text("path"), bytes: iyakki_devtools_engine::b64::decode(&text("b64")).map_err(|_| "the bytes to save are not base64".to_string())? },
                _ => return Err("a change is make_dir, rename, trash, save or save_bytes".into()),
            };
            check_change(&c)?;
            Ok(Req::Change(c))
        }
        _ => Err("that is not a call this tile may make".into()),
    }
}

/// The words of the question a tile's change makes in the person's page (the core's own description: names and sizes, never the text saved).
pub fn change_words(c: &FileChange) -> String {
    format!("A tile asks to change your files: {}", iyakki_core_api::files::describe(c))
}

/// What is told to a tile whose change waits for the person's answer in the page; the tile asks the same again after they answer.
pub const ASKED_IN_PAGE: &str = "the person was asked in their page; try the same call again after they answer";

/// After the person's yes in the page: the core's own question for the change, answered yes in the same step. The answer is what happened.
pub fn run_change(files: &dyn Files, user: &str, c: &FileChange) -> Result<String, String> {
    let ask = files.change(user, c)?;
    let done = files.decide(user, &ask.call, true)?;
    Ok(json!({"done": done}).to_string())
}

/// F-SDK-9990: the tiles that read the person's HOME on purpose (the Chat attaches a picture of it, DEV TOOLS saves what it makes into it). Every other tile is an
/// SDK app and gets what the shell hands the same app: its own folder, and a folder of the home only after the person's yes (`Files::app_*`).
pub fn keeps_home(tile: &str) -> bool {
    matches!(tile, "chat" | "chat-sdk" | "devtools")
}

/// The app id a tile's icon carries (`edit-sdk` is the app `edit`).
pub fn app_of(tile: &str) -> &str {
    match tile {
        "edit-sdk" => "edit",
        t => t,
    }
}

/// F-SDK-9990: [`run`] for an app's ROOT: the listing and the text come from the core's `app_*` calls, which name the app, so the folder is its own (or what the
/// person allowed), and the refusals say which app was refused. A picture is the home's alone.
pub fn run_scoped(files: &dyn Files, user: &str, app: &str, req: &Req) -> Result<String, String> {
    match req {
        Req::List(dir) => {
            let l = files.app_list(user, app, dir)?;
            Ok(json!({"dir": l.dir, "truncated": l.truncated, "entries": l.entries.iter().map(|e| json!({"name": e.name, "is_dir": e.is_dir, "size": e.size})).collect::<Vec<_>>()}).to_string())
        }
        Req::Read(path) => {
            let t = files.app_read_text(user, app, path, TILE_READ_MAX.min(MAX_READ))?;
            Ok(json!({"text": t}).to_string())
        }
        Req::Picture(_) => Err("a picture is read from your home only by the Chat; this app keeps its pictures in its own folder".into()),
        Req::Change(_) => Err("a change waits for the person's answer in their page".into()),
    }
}

/// F-SDK-9990: after the person's yes in the page: the core's own question for a change in the app's root, answered yes in the same step.
pub fn run_scoped_change(files: &dyn Files, user: &str, app: &str, c: &FileChange) -> Result<String, String> {
    let ask = files.app_change(user, app, c)?;
    let done = files.app_decide(user, app, &ask.call, true)?;
    Ok(json!({"done": done}).to_string())
}

/// Run a planned request; the answer is the JSON the tile's port reads.
pub fn run(files: &dyn Files, user: &str, req: &Req) -> Result<String, String> {
    match req {
        Req::List(dir) => {
            let l = files.list(user, dir)?;
            Ok(json!({"dir": l.dir, "truncated": l.truncated, "entries": l.entries.iter().map(|e| json!({"name": e.name, "is_dir": e.is_dir, "size": e.size})).collect::<Vec<_>>()}).to_string())
        }
        Req::Read(path) => {
            let t = files.read_text(user, path, TILE_READ_MAX.min(MAX_READ))?;
            Ok(json!({"text": t}).to_string())
        }
        // the bytes come through the core's files facet (home rules, no links, nothing hidden, 2 MiB) and the in-house recogniser reads them; the host's audit
        // line names the call, never the path or the words read
        Req::Picture(path) => {
            let bytes = files.read_bytes(user, path, PICTURE_MAX)?;
            let (w, h, text) = iyakki_pdf::ocr::read_png_text(&bytes)?;
            Ok(json!({"width": w, "height": h, "text": text}).to_string())
        }
        // never run without the person's yes: the host asks first (`run_change` after the answer)
        Req::Change(_) => Err("a change waits for the person's answer in their page".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_core_api::{FileChange, NoFiles};

    #[test]
    fn only_list_and_read_are_calls_and_the_arguments_are_checked() {
        assert_eq!(plan("list", "").unwrap(), Req::List(String::new()));
        assert_eq!(plan("list", r#"{"dir":"Docs/x"}"#).unwrap(), Req::List("Docs/x".into()));
        assert_eq!(plan("read", r#"{"path":"a/b.txt"}"#).unwrap(), Req::Read("a/b.txt".into()));
        for bad in [("list", r#"{"dir":".."}"#), ("list", r#"{"dir":"/etc"}"#), ("read", "{}"), ("read", r#"{"path":"../x"}"#), ("read", "[1]"), ("read", "nope"), ("change", "{}"), ("change", r#"{"kind":"rm"}"#), ("change", r#"{"kind":"trash","path":"../x"}"#), ("change", r#"{"kind":"make_dir","dir":"","name":".hidden"}"#), ("decide", "{}"), ("write", "{}"), ("", "{}")] {
            assert!(plan(bad.0, bad.1).is_err(), "{bad:?}");
        }
    }

    /// F-SDK-9936: `picture_text {path}` is the narrow door for the Chat tile: the text read in one of the person's own PNG files, never the picture.
    #[test]
    fn a_picture_is_read_to_text_through_the_files_facet_and_a_bad_one_or_a_bad_name_is_a_sentence() {
        use crate::qaimage::Image;
        struct One(Vec<u8>);
        impl Files for One {
            fn read_bytes(&self, _u: &str, path: &str, max: usize) -> Result<Vec<u8>, String> {
                if path != "scan.png" && path != "junk.png" {
                    return Err("that is not there".into());
                }
                if self.0.len() > max {
                    return Err("that file is too big to hand over".into());
                }
                Ok(if path == "junk.png" { b"nope".to_vec() } else { self.0.clone() })
            }
        }
        let files = One(Image { w: 40, h: 30, rgba: vec![255u8; 40 * 30 * 4] }.to_png());
        assert_eq!(plan("picture_text", r#"{"path":"scan.png"}"#).unwrap(), Req::Picture("scan.png".into()));
        for bad in [("picture_text", "{}"), ("picture_text", r#"{"path":"../x.png"}"#), ("picture_text", r#"{"path":"/etc/a.png"}"#), ("picture_text", r#"{"path":"a.txt"}"#)] {
            assert!(plan(bad.0, bad.1).is_err(), "{bad:?}");
        }
        let v: Value = serde_json::from_str(&run(&files, "u", &Req::Picture("scan.png".into())).unwrap()).unwrap();
        assert_eq!((v["width"].clone(), v["height"].clone()), (json!(40), json!(30)));
        assert_eq!(v["text"], "", "a blank picture has no text; the app says so");
        let e = run(&files, "u", &Req::Picture("junk.png".into())).unwrap_err();
        assert!(e.starts_with("that is not a PNG picture"), "{e}");
        assert_eq!(run(&files, "u", &Req::Picture("other.png".into())).unwrap_err(), "that is not there");
    }

    #[test]
    fn a_change_is_planned_asked_in_words_without_the_text_and_never_run_by_run() {
        let c = plan("change", r#"{"kind":"save","path":"notes/a.txt","text":"secret words"}"#).unwrap();
        let Req::Change(fc) = &c else { panic!("a change") };
        assert_eq!(change_words(fc), "A tile asks to change your files: Save `notes/a.txt` (12 bytes), replacing it if it is there");
        assert!(!change_words(fc).contains("secret"));
        assert_eq!(plan("change", r#"{"kind":"make_dir","dir":"Docs","name":"new"}"#).unwrap(), Req::Change(FileChange::MakeDir { dir: "Docs".into(), name: "new".into() }));
        assert_eq!(plan("change", r#"{"kind":"rename","path":"a.txt","new_name":"b.txt"}"#).unwrap(), Req::Change(FileChange::Rename { path: "a.txt".into(), new_name: "b.txt".into() }));
        assert_eq!(plan("change", r#"{"kind":"trash","path":"a.txt"}"#).unwrap(), Req::Change(FileChange::Trash { path: "a.txt".into() }));
        assert!(run(&NoFiles, "u", &c).unwrap_err().contains("waits for the person"), "run never makes a change");
    }

    #[test]
    fn a_core_with_no_files_answers_with_its_sentence_and_the_facet_is_read_only_here() {
        let e = run(&NoFiles, "u", &Req::List(String::new())).unwrap_err();
        assert!(e.contains("no file browser"), "{e}");
        let _ = FileChange::Trash { path: "x".into() };
    }

    /// F-SDK-9990: a Files double that keeps one folder per app and records which call was made (the home calls answer nothing).
    struct Roots(std::sync::Mutex<Vec<String>>);
    impl Files for Roots {
        fn app_list(&self, _u: &str, app: &str, dir: &str) -> Result<iyakki_core_api::Listing, String> {
            self.0.lock().unwrap().push(format!("list {app} {dir}"));
            if dir.is_empty() { Ok(iyakki_core_api::Listing { dir: String::new(), entries: vec![], truncated: false }) } else { Err(format!("{app} may not open `{dir}`; ask for the folder first")) }
        }
        fn app_read_text(&self, _u: &str, app: &str, path: &str, _max: usize) -> Result<String, String> {
            self.0.lock().unwrap().push(format!("read {app} {path}"));
            Ok("own".into())
        }
        fn app_change(&self, _u: &str, app: &str, c: &FileChange) -> Result<iyakki_core_api::ChangeAsk, String> {
            self.0.lock().unwrap().push(format!("change {app} {}", iyakki_core_api::files::describe(c)));
            Ok(iyakki_core_api::ChangeAsk { call: "c1".into(), summary: "s".into() })
        }
        fn app_decide(&self, _u: &str, app: &str, call: &str, yes: bool) -> Result<String, String> {
            self.0.lock().unwrap().push(format!("decide {app} {call} {yes}"));
            Ok("saved".into())
        }
    }

    /// F-SDK-9990: an SDK app tile gets its own root through the app calls (never the home's), a refusal names the app, a change is made only through
    /// the app's question and the person's yes, and only the Chat and DEV TOOLS keep the home.
    #[test]
    fn a_tile_gets_its_app_root_and_not_the_home_and_only_two_tiles_keep_the_home() {
        let f = Roots(Default::default());
        assert!(keeps_home("chat-sdk") && keeps_home("devtools") && !keeps_home("lab") && !keeps_home("edit-sdk") && !keeps_home("remote"));
        assert_eq!(app_of("edit-sdk"), "edit");
        assert_eq!(app_of("lab"), "lab");
        let l: Value = serde_json::from_str(&run_scoped(&f, "u", "lab", &Req::List(String::new())).unwrap()).unwrap();
        assert_eq!(l["entries"], json!([]));
        let e = run_scoped(&f, "u", "lab", &Req::List("Documents".into())).unwrap_err();
        assert!(e.starts_with("lab may not open"), "{e}");
        assert_eq!(run_scoped(&f, "u", "lab", &Req::Read("a.txt".into())).unwrap(), r#"{"text":"own"}"#);
        let c = FileChange::Save { path: "a.txt".into(), text: "x".into() };
        assert!(run_scoped(&f, "u", "lab", &Req::Change(c.clone())).unwrap_err().contains("waits for the person"), "run never makes a change");
        assert_eq!(run_scoped_change(&f, "u", "lab", &c).unwrap(), r#"{"done":"saved"}"#);
        assert!(run_scoped(&f, "u", "lab", &Req::Picture("a.png".into())).unwrap_err().contains("only by the Chat"));
        let log = f.0.lock().unwrap().join("|");
        assert!(log.contains("change lab Save `a.txt`") && log.ends_with("decide lab c1 true"), "{log}");
        assert!(run_scoped(&NoFiles, "u", "lab", &Req::List(String::new())).unwrap_err().contains("no file browser"));
    }

    /// F-SDK-9990 against the REAL core's `Files` (`AgentCore` over real services and a real home folder in a short folder of the test's own, no double): a
    /// tile reaches its own app folder, never the home's, a change written through the tile's two calls lands in the file and not before the yes, and
    /// the home calls of an SDK app tile do not see the person's files.
    #[test]
    fn a_tile_over_the_real_core_writes_into_its_app_folder_and_never_sees_the_home() {
        let d = crate::testdir::short("iyakki-tilehome", "real");
        let svc = crate::services::Services::open(&d.join("svc"), std::sync::Arc::new(crate::testfix::Offline), std::sync::Arc::new(crate::testfix::Offline)).unwrap();
        let home = crate::scope::home_root_for_writes("amy", svc.dir());
        std::fs::create_dir_all(home.join("Documents")).unwrap();
        std::fs::write(home.join("todo.txt"), "buy bread").unwrap();
        let core = crate::corehandle::AgentCore::new(svc);
        let top: Value = serde_json::from_str(&run_scoped(&core, "amy", "lab", &Req::List(String::new())).unwrap()).unwrap();
        assert!(!top["entries"].to_string().contains("todo.txt"), "the home is not the tile's root: {top}");
        let e = run_scoped(&core, "amy", "lab", &Req::Read("Home/todo.txt".into())).unwrap_err();
        assert!(e.contains("lab"), "{e}");
        let c = FileChange::Save { path: "document/n.txt".into(), text: "own words".into() };
        assert!(run_scoped(&core, "amy", "lab", &Req::Change(c.clone())).unwrap_err().contains("waits for the person"));
        assert!(!home.join(".data/lab/document/n.txt").exists(), "nothing is written before the yes");
        assert!(run_scoped_change(&core, "amy", "lab", &c).unwrap().contains("done"));
        assert_eq!(std::fs::read_to_string(home.join(".data/lab/document/n.txt")).unwrap(), "own words");
        assert_eq!(run_scoped(&core, "amy", "lab", &Req::Read("document/n.txt".into())).unwrap(), r#"{"text":"own words"}"#);
        assert!(run_scoped(&core, "amy", "other", &Req::Read("document/n.txt".into())).is_err(), "another app's tile does not see it");
    }
}

//! HOST FILES on the UI SDK, the program's side: the Host files app's `HostFilesPort` over the core's served host-files facet
//! (`Core::host_files()`, F-SDK-1460) for the signed-in person. The app is the crate `iyakki-app-hostfiles`; the dialog it replaces
//! (`iyakki-tile-hostfiles`, still the one DATA, the chat and Settings open) stays until the two are the same
//! (docs/development/SDK-MIGRATION-HOSTFILES-NOTES.md). The port opens no file and runs no rule of the rules crate itself: the browser is rooted at the
//! host home by the core, hidden folders and links that lead out are never listed, a file is never replaced without asking, a share is read-only until
//! writing is turned on, and the core writes the audit lines.

use std::sync::Arc;

use iyakki_core_api::{Core, HfCopy, HfOnExists, HostFilesCore};
use iyakki_ui_sdk::hostfiles::{self as sdk, CopyDone, CopyState, Entry, HostFilesPort, Listing, Mount, OnExists, PlanInfo, Stats};

use super::AppCx;

/// The computer of the signed-in person.
pub struct CoreHostFilesPort {
    core: Arc<dyn Core>,
    user: String,
    /// The sentence of a refused start, told by the next poll.
    refused_start: Option<String>,
    /// F-SDK-2701: the folder of the person's own files the next import goes into, `(relative folder, words)`; none is Uploads.
    into: Option<(String, String)>,
}

impl CoreHostFilesPort {
    pub fn new(cx: &AppCx) -> CoreHostFilesPort {
        CoreHostFilesPort::over(cx.core.clone(), &cx.session.user)
    }

    /// Over a core handle and a person (the tests').
    pub fn over(core: Arc<dyn Core>, user: &str) -> CoreHostFilesPort {
        CoreHostFilesPort { core, user: user.to_string(), refused_start: None, into: None }
    }

    fn f(&self) -> &dyn HostFilesCore {
        self.core.host_files()
    }
}

fn conv_mount(m: iyakki_core_api::HfMount) -> Mount {
    Mount { name: m.name, path: m.path, write: m.write }
}

impl HostFilesPort for CoreHostFilesPort {
    fn availability(&mut self) -> Result<(), String> {
        self.f().availability(&self.user)
    }

    fn consented(&mut self) -> bool {
        self.f().consented(&self.user)
    }

    fn consent(&mut self) {
        let _ = self.f().consent(&self.user);
    }

    fn home(&mut self) -> Option<String> {
        self.f().home(&self.user)
    }

    fn dest_label(&mut self) -> String {
        match &self.into {
            Some((_, label)) => label.clone(),
            None => self.f().dest_label(&self.user),
        }
    }

    fn set_destination(&mut self, into: Option<(String, String)>) -> bool {
        self.into = into;
        true
    }

    fn mounts(&mut self) -> Vec<Mount> {
        self.f().mounts(&self.user).into_iter().map(conv_mount).collect()
    }

    fn listing(&mut self, dir: &str) -> Result<Listing, String> {
        let l = self.f().listing(&self.user, dir)?;
        let e = |v: Vec<iyakki_core_api::HfEntry>| v.into_iter().map(|e| Entry { name: e.name, path: e.path }).collect();
        Ok(Listing { at_home: l.at_home, dir: l.dir, shown: l.shown, parent: l.parent, writable: l.writable, quick: l.quick, dirs: e(l.dirs), files: e(l.files) })
    }

    fn is_dir(&mut self, path: &str) -> bool {
        self.f().is_dir(&self.user, path)
    }

    fn resolve(&mut self, path: &str) -> Option<String> {
        self.f().resolve(&self.user, path)
    }

    fn stats_start(&mut self, dir: &str) {
        let _ = self.f().stats_start(&self.user, dir);
    }

    fn stats_poll(&mut self) -> Option<Stats> {
        self.f().stats_poll(&self.user).map(|s| Stats { files: s.files, bytes: s.bytes, media: s.media, capped: s.capped })
    }

    fn remembered(&mut self, folder: &str) -> Option<sdk::Choice> {
        self.f().remembered(&self.user, folder).map(|link| if link { sdk::Choice::Link } else { sdk::Choice::Copy })
    }

    fn remember(&mut self, folder: &str, c: sdk::Choice) {
        let _ = self.f().remember(&self.user, folder, c == sdk::Choice::Link);
    }

    fn link(&mut self, folder: &str) -> Result<Mount, String> {
        self.f().link(&self.user, folder).map(conv_mount)
    }

    fn set_write(&mut self, name: &str, on: bool) -> Result<(), String> {
        self.f().set_write(&self.user, name, on)
    }

    fn unlink(&mut self, name: &str) -> Result<(), String> {
        self.f().unlink(&self.user, name)
    }

    fn plan(&mut self, paths: &[String]) -> PlanInfo {
        let into = self.into.as_ref().map_or(String::new(), |(f, _)| f.clone());
        let p = self.f().plan_into(&self.user, paths, &into);
        PlanInfo { files: p.files, bytes: p.bytes, conflicts: p.conflicts, refused: p.refused }
    }

    fn copy_start(&mut self, paths: &[String], on: OnExists, then_unlink: Option<String>) {
        let on = match on {
            OnExists::Fail => HfOnExists::Fail,
            OnExists::KeepBoth => HfOnExists::KeepBoth,
            OnExists::Replace => HfOnExists::Replace,
        };
        let into = self.into.as_ref().map_or(String::new(), |(f, _)| f.clone());
        if let Err(e) = self.f().copy_start_into(&self.user, paths, &into, on, then_unlink) {
            // never silent: the refusal is what the next poll says
            self.refused_start = Some(e);
        }
    }

    fn copy_poll(&mut self) -> CopyState {
        if let Some(e) = self.refused_start.take() {
            return CopyState::Done(Err(e));
        }
        match self.f().copy_poll(&self.user) {
            HfCopy::Idle => CopyState::Idle,
            HfCopy::Running { done, total } => CopyState::Running { done, total },
            HfCopy::Done(Ok((files, unlinked))) => CopyState::Done(Ok(CopyDone { files, unlinked })),
            HfCopy::Done(Err(e)) => CopyState::Done(Err(e)),
        }
    }

    fn export(&mut self, dir: &str, name: &str, src: &str) -> Result<String, String> {
        sdk::check_save_name(name)?;
        self.f().export(&self.user, dir, name, src)
    }

    fn stage_bytes(&mut self, name: &str, bytes: &[u8]) -> Result<String, String> {
        self.f().stage_bytes(&self.user, name, bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_app_hostfiles::HostFilesApp;
    use iyakki_core_fake::FakeCore;

    fn world() -> (Arc<FakeCore>, CoreHostFilesPort) {
        let core = Arc::new(FakeCore::new());
        let f = core.host_files_fake();
        f.set_up("/host", &["amy"]);
        f.put("/host/Documents/a.csv", b"id\n1\n");
        f.put("/host/.ssh/id_rsa", b"secret");
        for i in 0..8 {
            f.put(&format!("/host/Music/Album/t{i}.mp3"), &[1u8; 100]);
        }
        let c: Arc<dyn Core> = core.clone();
        (core, CoreHostFilesPort::over(c, "amy"))
    }

    #[test]
    fn the_port_asks_the_core_to_browse_inside_the_host_home_and_to_share_read_only() {
        let (core, mut p) = world();
        let l = p.listing("").unwrap();
        let names: Vec<&str> = l.dirs.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Documents", "Music"], "no .ssh: {names:?}");
        assert!(l.at_home && l.parent.is_none() && l.shown == "~");
        assert_eq!(p.listing("/etc").unwrap().dir, "/host", "a folder outside the home gives the home");
        let m = p.link("/host/Music/Album").unwrap();
        assert_eq!((m.name.as_str(), m.write), ("Album", false));
        assert!(p.link("/host").is_err(), "the home itself is not shared");
        p.set_write("Album", true).unwrap();
        assert!(p.mounts()[0].write);
        p.unlink("Album").unwrap();
        assert!(p.mounts().is_empty());
        assert_eq!(core.host_files_fake().log(), ["amy host.mount.add host:Album read-only", "amy host.mount.mode host:Album read-write", "amy host.mount.remove host:Album"]);
    }

    #[test]
    fn the_port_copies_through_the_core_and_says_a_refusal_in_words() {
        let (core, mut p) = world();
        p.copy_start(&["/host/Documents/a.csv".into()], OnExists::Fail, None);
        assert_eq!(p.copy_poll(), CopyState::Done(Ok(CopyDone { files: 1, unlinked: None })));
        assert_eq!(core.host_files_fake().imported("amy"), ["a.csv"]);
        p.copy_start(&["/etc/passwd".into()], OnExists::Fail, None);
        match p.copy_poll() {
            CopyState::Done(Err(e)) => assert!(e.contains("outside"), "{e}"),
            other => panic!("a refused copy must say so: {other:?}"),
        }
        assert!(p.export("/host/Documents", "../x", "/host/Documents/a.csv").unwrap_err().contains("plain file name"));
    }

    #[test]
    fn the_app_over_the_core_port_links_a_media_folder() {
        let (core, p) = world();
        core.host_files().consent("amy").unwrap();
        let mut app = HostFilesApp::import_paths(Box::new(p), vec!["/host/Music/Album".into()]);
        let t = std::time::Instant::now();
        while t.elapsed().as_secs() < 30 {
            app.beat();
            if !app.is_running() && !app.dialog_text().contains("counting") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(app.dialog_text().contains("8 files"), "{}", app.dialog_text());
        assert!(app.press_button("Link"));
        assert_eq!(app.screen_title(), "Shared read-only");
    }

    #[test]
    fn the_tile_tells_the_app_that_files_are_over_the_window_and_the_shell_draws_no_overlay_of_its_own_for_it() {
        use crate::apps::App;
        let mut t = crate::apps::sdk_apps::HostFilesTile::new();
        assert!(t.drag_hover(true), "the app draws its own drop overlay, so the shell draws none");
        assert!(t.drag_hover(false));
        // an app that draws no overlay of its own leaves it to the shell
        let mut scan = crate::apps::sdk_apps::NetScanTile::new();
        assert!(!scan.drag_hover(true));
    }
}

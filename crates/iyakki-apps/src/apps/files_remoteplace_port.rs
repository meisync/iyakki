//! F-SDK-5903: the saved servers of Remote files as places of the one Files app, the shell's side. WHAT: one `RemotePlace` (browse only) for each connection the person saved in Remote files, each over
//! its own `CoreRemoteFilesPort`, so the app never opens a socket, a key or a vault: the core's manager does, with the pinned identity and the vault. WHY: the person sees their servers beside
//! the drives and the computer's folders. HOW to remove: delete this file, its `mod` line and the `remote_places` line in `make_files`.

use iyakki_ui_sdk::places::PlaceConnector;
use iyakki_ui_sdk::remotefiles::RemoteFilesPort;
use iyakki_ui_sdk::remoteplace::RemotePlace;

use super::AppCx;

/// One place per saved connection, none when the core serves no remote files or nothing is saved.
pub(super) fn remote_places(cx: &AppCx) -> Vec<Box<dyn PlaceConnector>> {
    places_over(|| Box::new(super::remotefiles_sdk::CoreRemoteFilesPort::new(cx)))
}

fn places_over(make: impl Fn() -> Box<dyn RemoteFilesPort>) -> Vec<Box<dyn PlaceConnector>> {
    make().connections().into_iter().map(|c| Box::new(RemotePlace::new(make(), &c.name)) as Box<dyn PlaceConnector>).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::places::PlaceKind;
    use iyakki_ui_sdk::remotefiles::MemRemote;

    /// F-SDK-5903 (test first): a place for each saved connection, named by it; nothing saved or no manager, no place.
    #[test]
    fn each_saved_server_is_a_place_and_nothing_saved_or_no_manager_is_no_place() {
        let m = MemRemote::new().with_saved();
        let ps = places_over(|| Box::new(m.clone()));
        assert_eq!(ps.len(), 1);
        let p = ps[0].place();
        assert_eq!((p.kind, p.name.as_str(), p.id.as_str()), (PlaceKind::Remote, "nas", "remote:nas"));
        assert!(places_over(|| Box::new(MemRemote::new())).is_empty());
        assert!(places_over(|| Box::new(MemRemote::unavailable())).is_empty());
    }

    /// The real wiring: a program with no manager gives no place and Files opens as before.
    #[test]
    fn files_with_no_remote_manager_has_no_server_place() {
        let (cx, _core, user) = {
            let mut cx = crate::apps::tests::cx_with_admin_store("rp-none");
            let core = std::sync::Arc::new(iyakki_core_fake::FakeCore::new());
            cx.core = core.clone();
            let u = cx.session.user.clone();
            (cx, core, u)
        };
        let names = crate::apps::sdk_apps::make_files(&cx, &user).place_names();
        assert!(!names.iter().any(|n| n.starts_with("remote")), "{names:?}");
    }
}

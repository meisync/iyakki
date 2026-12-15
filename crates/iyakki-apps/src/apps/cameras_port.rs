//! The SDK's `CameraPort` over the core's camera facet (`cx.core.cameras()`), for one person and one app: what an SDK app gets so that it can
//! embed live camera pictures (`iyakki_ui_sdk::cameraview::CameraView`, F-SDK-163). The port only maps types; the core decides everything
//! (who sees which camera, the consent card, the indicator, the limits, the snapshot's folder, the audit lines), so a refusal arrives here
//! as a sentence and is handed to the app. One port holds at most one view; `open` replaces an earlier one (and closes it first).

use std::sync::Arc;

use iyakki_core_api::cameras as api;
use iyakki_core_api::Core;
use iyakki_ui_sdk::cameras as sdk;
use iyakki_ui_sdk::canvas::{Image, ImageFormat};

pub struct CoreCameraPort {
    core: Arc<dyn Core>,
    user: String,
    app: String,
    view: Option<String>,
}

/// R-2 (D-CAM-CONSENT-ALL-1212): a yes on the camera card (any of the four answers) and the taking back of a kept yes are the person's own press at the
/// screen; a press that a paired computer, a resume ticket or a fleet master sent is refused, unless the person turned "Trusted dev computer" on. Deny
/// is never gated. The same gate as the chat, agents and tile cards (`card_gate`), so there is one rule and no new bypass.
fn gate() -> sdk::CamResult<()> {
    match crate::card_gate::allow_refusal("camera") {
        Some(why) => Err(why.to_string()),
        None => Ok(()),
    }
}

impl CoreCameraPort {
    pub fn new(core: Arc<dyn Core>, user: &str, app: &str) -> CoreCameraPort {
        CoreCameraPort { core, user: user.into(), app: app.into(), view: None }
    }

    /// The app closed (the port is dropped with it): a yes kept "while this app is open" ends.
    pub fn app_closed(&self) {
        self.core.cameras().app_closed(&self.user, &self.app);
    }

    fn id(&self) -> sdk::CamResult<&str> {
        self.view.as_deref().ok_or_else(|| "No camera view is open.".to_string())
    }
}

fn status(s: api::CamStatus) -> sdk::CamStatus {
    match s {
        api::CamStatus::Connecting => sdk::CamStatus::Connecting,
        api::CamStatus::Live => sdk::CamStatus::Live,
        api::CamStatus::Lost => sdk::CamStatus::Lost,
        api::CamStatus::NeedsAddon => sdk::CamStatus::NeedsAddon,
        api::CamStatus::Busy => sdk::CamStatus::Busy,
        api::CamStatus::NeedsPassword => sdk::CamStatus::NeedsPassword,
        api::CamStatus::Dark => sdk::CamStatus::Dark,
    }
}

fn info(c: api::CameraInfo) -> sdk::CamInfo {
    sdk::CamInfo { id: c.id, name: c.name, status: status(c.status), detail: c.detail, ptz: c.ptz, recording: c.recording, motion_watch: c.motion_watch, size: c.size }
}

fn action(a: api::CamAction) -> sdk::CamAction {
    match a {
        api::CamAction::View => sdk::CamAction::View,
        api::CamAction::Snapshot => sdk::CamAction::Snapshot,
        api::CamAction::Ptz => sdk::CamAction::Ptz,
    }
}

fn mark(m: api::MotionMark) -> sdk::Mark {
    sdk::Mark { id: m.id, at_ms: m.at_ms, zone: m.zone, score: m.score, bbox: m.bbox, active: m.active }
}

fn event(e: api::CamEvent) -> sdk::CamEvent {
    use api::CamEvent as E;
    match e {
        E::Approval { call, action: a, camera, summary, detail, remember } => sdk::CamEvent::Approval { call, action: action(a), camera, summary, detail, remember },
        E::Decision { call, action: a, approved, by } => sdk::CamEvent::Decision { call, action: action(a), approved, by },
        E::Motion { camera, mark: m } => sdk::CamEvent::Motion { camera, mark: mark(m) },
        E::Snapshot { camera, file, folder } => sdk::CamEvent::Snapshot { camera, file, folder },
        E::Failed { camera, action: a, error } => sdk::CamEvent::Failed { camera, action: action(a), error },
        E::Status { camera, status: s, detail } => sdk::CamEvent::Status { camera, status: status(s), detail },
    }
}

/// A core that has no camera views says so in one sentence.
fn refused(e: String) -> String {
    if e.contains("no camera views") { sdk::UNAVAILABLE.to_string() } else { e }
}

impl sdk::CameraPort for CoreCameraPort {
    fn list(&mut self) -> sdk::CamResult<Vec<sdk::CamInfo>> {
        let l: Vec<sdk::CamInfo> = self.core.cameras().list(&self.user, &self.app).into_iter().map(info).collect();
        // the core's default has no cameras and no sentence: an empty list from a core that has none is the same to the person
        Ok(l)
    }

    fn open(&mut self, cameras: &[String], large: bool, label: &str) -> sdk::CamResult<Vec<sdk::CamInfo>> {
        if let Some(old) = self.view.take() {
            self.core.cameras().close(&self.user, &old);
        }
        let spec = api::ViewSpec { cameras: cameras.to_vec(), size: if large { api::FrameSize::Large } else { api::FrameSize::Small }, audio: false, label: label.into() };
        let v = self.core.cameras().open(&self.user, &self.app, &spec).map_err(refused)?;
        self.view = Some(v.id);
        Ok(v.cameras.into_iter().map(info).collect())
    }

    fn decide(&mut self, call: &str, approve: bool) -> sdk::CamResult<()> {
        if approve {
            gate()?;
        }
        let id = self.id()?.to_string();
        self.core.cameras().decide(&self.user, &id, call, approve).map_err(refused)
    }

    /// F-SDK-9980: the yes with "remember until I sign out"; the core keeps it (the port keeps nothing) and refuses any card but the Cameras app's view.
    fn decide_remember(&mut self, call: &str) -> sdk::CamResult<()> {
        gate()?;
        let id = self.id()?.to_string();
        self.core.cameras().decide_remember(&self.user, &id, call).map_err(refused)
    }

    /// D-CAM-CONSENT-CHOICES-1211: the yes for a scope; the core keeps it (the port keeps nothing) and refuses any card but a whole view's.
    fn decide_scope(&mut self, call: &str, scope: sdk::CamGrantScope) -> sdk::CamResult<()> {
        gate()?;
        let id = self.id()?.to_string();
        let scope = match scope {
            sdk::CamGrantScope::WhileOpen => api::GrantScope::WhileOpen,
            sdk::CamGrantScope::Session => api::GrantScope::Session,
            sdk::CamGrantScope::Always => api::GrantScope::Always,
            sdk::CamGrantScope::Once => api::GrantScope::Once,
        };
        self.core.cameras().decide_scope(&self.user, &id, call, scope).map_err(refused)
    }

    fn offers_choices(&mut self) -> bool {
        self.core.cameras().offers_choices()
    }

    fn grants(&mut self) -> sdk::CamResult<Vec<sdk::CamGrant>> {
        Ok(self
            .core
            .cameras()
            .camera_grants(&self.user)
            .into_iter()
            .map(|g| sdk::CamGrant {
                app: g.app,
                scope: match g.scope {
                    api::GrantScope::WhileOpen => sdk::CamGrantScope::WhileOpen,
                    api::GrantScope::Session => sdk::CamGrantScope::Session,
                    api::GrantScope::Always => sdk::CamGrantScope::Always,
                    api::GrantScope::Once => sdk::CamGrantScope::Once,
                },
                cameras: g.cameras,
                names: g.names,
            })
            .collect())
    }

    fn remove_grant(&mut self, app: &str) -> sdk::CamResult<()> {
        gate()?;
        self.core.cameras().remove_camera_grant(&self.user, app).map_err(refused)
    }

    /// Owner 2026-12-04: the saved choice is the person's own and the core's (the port keeps nothing); the core drops what is no longer visible.
    fn saved_view(&mut self) -> Vec<String> {
        self.core.cameras().saved_view(&self.user)
    }

    fn save_view(&mut self, ids: &[String]) -> sdk::CamResult<()> {
        self.core.cameras().save_view(&self.user, ids).map_err(refused)
    }

    fn state(&mut self) -> sdk::CamResult<sdk::ViewState> {
        let id = self.id()?.to_string();
        let s = self.core.cameras().state(&self.user, &id).map_err(refused)?;
        let phase = match s.phase {
            api::ViewPhase::AwaitingConsent { .. } => sdk::Phase::AwaitingConsent,
            api::ViewPhase::Open => sdk::Phase::Open,
            api::ViewPhase::Denied { reason } => sdk::Phase::Denied(reason),
            api::ViewPhase::Closed => sdk::Phase::Closed,
        };
        Ok(sdk::ViewState { phase, indicator: s.indicator, cameras: s.cameras.into_iter().map(info).collect() })
    }

    fn set_visible(&mut self, visible: bool) -> sdk::CamResult<()> {
        let id = self.id()?.to_string();
        self.core.cameras().set_visible(&self.user, &id, visible).map_err(refused)
    }

    fn frame(&mut self, camera: &str, after: u64, format: ImageFormat) -> sdk::CamResult<Option<Image>> {
        let id = self.id()?.to_string();
        let fmt = if format == ImageFormat::Jpeg { api::FrameFormat::Jpeg } else { api::FrameFormat::Rgba };
        Ok(self.core.cameras().frame(&self.user, &id, camera, after, fmt).map_err(refused)?.map(|f| Image { format: if f.format == api::FrameFormat::Jpeg { ImageFormat::Jpeg } else { ImageFormat::Rgba }, width: f.width, height: f.height, seq: f.seq, data: f.data }))
    }

    fn overlay(&mut self, camera: &str) -> sdk::CamResult<sdk::Overlay> {
        let id = self.id()?.to_string();
        let o = self.core.cameras().overlay(&self.user, &id, camera).map_err(refused)?;
        Ok(sdk::Overlay { zones: o.zones.into_iter().map(|z| sdk::Shape { name: z.name, include: z.include, mask: z.mask, points: z.points }).collect(), marks: o.marks.into_iter().map(mark).collect() })
    }

    fn snapshot(&mut self, camera: &str) -> sdk::CamResult<String> {
        let id = self.id()?.to_string();
        self.core.cameras().snapshot(&self.user, &id, camera).map_err(refused)
    }

    fn ptz(&mut self, camera: &str, cmd: sdk::Ptz) -> sdk::CamResult<Option<String>> {
        let id = self.id()?.to_string();
        let c = match cmd {
            sdk::Ptz::Move { pan, tilt, zoom } => api::PtzCommand::Move { pan, tilt, zoom },
            sdk::Ptz::Absolute { pan, tilt, zoom } => api::PtzCommand::Absolute { pan, tilt, zoom },
            sdk::Ptz::Stop => api::PtzCommand::Stop,
        };
        self.core.cameras().ptz(&self.user, &id, camera, c).map_err(refused)
    }

    fn events(&mut self) -> Vec<sdk::CamEvent> {
        match &self.view {
            Some(id) => self.core.cameras().events(&self.user, id).into_iter().map(event).collect(),
            None => Vec::new(),
        }
    }

    fn close(&mut self) {
        if let Some(id) = self.view.take() {
            self.core.cameras().close(&self.user, &id);
        }
    }
}

impl Drop for CoreCameraPort {
    fn drop(&mut self) {
        sdk::CameraPort::close(self);
        self.app_closed();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_core_fake::{FakeCam, FakeCore};
    use iyakki_ui_sdk::cameras::{CamAction, CamEvent, CameraPort, Phase};

    fn core() -> Arc<FakeCore> {
        let c = Arc::new(FakeCore::new());
        c.cameras_fake().add(FakeCam::new("front", "Front door", "amy").allowing(&["bob"]).with_ptz());
        c.cameras_fake().add(FakeCam::new("yard", "Yard", "amy"));
        c.cameras_fake().push_solid("front", 4, 2, [10, 20, 30]);
        c
    }

    #[test]
    fn the_port_maps_the_core_view_from_the_list_to_the_card_the_frames_and_the_close() {
        let c = core();
        let mut p = CoreCameraPort::new(c.clone(), "amy", "sample");
        assert_eq!(p.list().unwrap().len(), 2);
        let mut bob = CoreCameraPort::new(c.clone(), "bob", "sample");
        assert_eq!(bob.list().unwrap().iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["Front door"]);
        assert!(bob.open(&["yard".into()], false, "").unwrap_err().contains("not on its list"), "the core's words reach the app");
        let cams = p.open(&["front".into()], true, "Panel").unwrap();
        assert_eq!(cams[0].name, "Front door");
        assert!(cams[0].ptz);
        let ev = p.events();
        let CamEvent::Approval { call, action, summary, .. } = &ev[0] else { panic!("{ev:?}") };
        assert_eq!(*action, CamAction::View);
        assert!(summary.contains("sample (Panel) wants to show 1 camera: Front door"));
        assert_eq!(p.state().unwrap().phase, Phase::AwaitingConsent);
        assert!(p.frame("front", 0, ImageFormat::Rgba).unwrap().is_none());
        assert_eq!(c.cameras_fake().pulled("front"), 0);
        p.decide(call, true).unwrap();
        assert!(p.state().unwrap().indicator);
        let f = p.frame("front", 0, ImageFormat::Rgba).unwrap().unwrap();
        assert_eq!((f.width, f.height, f.data.len()), (4, 2, 32));
        assert_eq!(p.frame("front", 0, ImageFormat::Jpeg).unwrap().unwrap().format, ImageFormat::Jpeg);
        p.set_visible(false).unwrap();
        assert!(!p.state().unwrap().indicator);
        let call = p.snapshot("front").unwrap();
        p.decide(&call, true).unwrap();
        assert_eq!(c.cameras_fake().snapshots(), vec![("amy".to_string(), "front".to_string())]);
        assert!(p.events().iter().any(|e| matches!(e, CamEvent::Snapshot { folder, .. } if folder == "Pictures")));
        p.close();
        assert!(p.state().is_err());
        assert!(c.cameras_fake().audit().contains(&"cameras.close sample".to_string()));
        // opening again replaces an earlier view, and a dropped port closes its view
        p.open(&["front".into()], false, "").unwrap();
        p.open(&["front".into()], false, "").unwrap();
        drop(p);
        assert!(c.cameras_fake().indicator_names().is_empty());
    }

    /// F-SDK-9980 (written first): the card of the Cameras app offers the second choice, the core remembers, the next open is Open at once with no
    /// card, a snapshot still asks, another app never gets it, and the port needs no agent code (everything goes over the core's camera facet).
    #[test]
    fn a_remembered_yes_of_the_cameras_app_opens_the_next_view_at_once_and_covers_nothing_else() {
        let c = core();
        let mut p = CoreCameraPort::new(c.clone(), "amy", "cameras");
        p.open(&["front".into()], false, "").unwrap();
        let ev = p.events();
        let CamEvent::Approval { call, remember, .. } = &ev[0] else { panic!("{ev:?}") };
        assert!(*remember, "the card offers the second choice");
        p.decide_remember(call).unwrap();
        assert_eq!(p.state().unwrap().phase, Phase::Open);
        // the next open: Open at once, no card
        p.open(&["front".into()], false, "").unwrap();
        assert_eq!(p.state().unwrap().phase, Phase::Open);
        assert!(p.events().iter().all(|e| !matches!(e, CamEvent::Approval { .. })), "no card");
        assert!(c.cameras_fake().audit().contains(&"cameras.open cameras: Front door (remembered yes)".to_string()), "{:?}", c.cameras_fake().audit());
        // a snapshot still asks, with no second choice
        let snap = p.snapshot("front").unwrap();
        let ev = p.events();
        assert!(ev.iter().any(|e| matches!(e, CamEvent::Approval { call, remember: false, action: CamAction::Snapshot, .. } if *call == snap)), "{ev:?}");
        // another app asks (the yes of one app never covers another), and offers the same choices
        let mut other = CoreCameraPort::new(c.clone(), "amy", "sample");
        other.open(&["front".into()], false, "").unwrap();
        assert_eq!(other.state().unwrap().phase, Phase::AwaitingConsent);
        let ev = other.events();
        let CamEvent::Approval { remember, .. } = &ev[0] else { panic!("{ev:?}") };
        assert!(*remember);
        // a saving card is not covered by the choices and the call is refused, the card left waiting
        let snap = p.snapshot("front").unwrap();
        assert!(p.decide_scope(&snap, sdk::CamGrantScope::Always).is_err());
    }

    /// D-CAM-CONSENT-CHOICES-1211 (written first): every app's card is answered with a scope through the core; the Always yes is listed for the person
    /// only, removed through the port, and the core's audit names each step.
    #[test]
    fn the_scope_answers_go_through_the_core_for_any_app_and_the_always_yes_is_listed_and_removed() {
        use iyakki_core_api::Cameras as _;
        let c = core();
        let mut p = CoreCameraPort::new(c.clone(), "amy", "stereo");
        p.open(&["front".into()], false, "").unwrap();
        let call = p.events().iter().find_map(|e| if let CamEvent::Approval { call, remember: true, .. } = e { Some(call.clone()) } else { None }).expect("a card with choices");
        p.decide_scope(&call, sdk::CamGrantScope::Always).unwrap();
        assert_eq!(p.state().unwrap().phase, Phase::Open);
        let g = p.grants().unwrap();
        assert_eq!(g.len(), 1, "{g:?}");
        assert_eq!((g[0].app.as_str(), g[0].scope, g[0].names.clone()), ("stereo", sdk::CamGrantScope::Always, vec!["Front door".to_string()]));
        assert!(CoreCameraPort::new(c.clone(), "bob", "stereo").grants().unwrap().is_empty(), "another person has none");
        // the next open: no card
        p.open(&["front".into()], false, "").unwrap();
        assert_eq!(p.state().unwrap().phase, Phase::Open);
        p.remove_grant("stereo").unwrap();
        assert!(p.grants().unwrap().is_empty());
        p.open(&["front".into()], false, "").unwrap();
        assert_eq!(p.state().unwrap().phase, Phase::AwaitingConsent, "asks again after the removal");
        let a = c.cameras_fake().audit();
        assert!(a.contains(&"cameras.grant stereo always: Front door".to_string()) && a.contains(&"cameras.grant stereo removed".to_string()), "{a:?}");
        // the app closing ends a while-open yes through the port
        let call = p.events().iter().find_map(|e| if let CamEvent::Approval { call, remember: true, .. } = e { Some(call.clone()) } else { None }).unwrap();
        p.decide_scope(&call, sdk::CamGrantScope::WhileOpen).unwrap();
        p.app_closed();
        p.open(&["front".into()], false, "").unwrap();
        assert_eq!(p.state().unwrap().phase, Phase::AwaitingConsent, "the app closed");
        let _ = c.cameras().open_views("amy");
    }

    /// D-CAM-CONSENT-ALL-1212 (written first): the Camera app and a second app are the same shared behaviour over the same core: each keeps its OWN grant
    /// (one app's always never opens another's view), "just this once" keeps nothing, and a revoked grant asks again.
    #[test]
    fn the_camera_app_and_a_second_app_share_the_behaviour_and_keep_their_grants_apart() {
        use iyakki_ui_sdk::cameras::CamGrantScope as S;
        let c = core();
        let answer = |app: &str, scope: S| {
            let mut p = CoreCameraPort::new(c.clone(), "amy", app);
            assert!(p.offers_choices(), "{app}: the same four answers");
            p.open(&["front".into()], false, "").unwrap();
            let call = match &p.events()[0] {
                CamEvent::Approval { call, remember, .. } => {
                    assert!(*remember, "{app}: the card offers the answers");
                    call.clone()
                }
                e => panic!("{e:?}"),
            };
            p.decide_scope(&call, scope).unwrap();
            assert_eq!(p.state().unwrap().phase, Phase::Open, "{app} {scope:?}");
        };
        let asks = |app: &str| {
            let mut p = CoreCameraPort::new(c.clone(), "amy", app);
            p.open(&["front".into()], false, "").unwrap();
            p.state().unwrap().phase == Phase::AwaitingConsent
        };
        answer("cameras", S::Always);
        answer("stereo", S::Once);
        assert!(!asks("cameras"), "the Camera app's always yes");
        assert!(asks("stereo"), "just this once keeps nothing, and another app's yes is not stereo's");
        answer("stereo", S::Always);
        assert!(!asks("stereo") && !asks("cameras"));
        let mut st = CoreCameraPort::new(c.clone(), "amy", "stereo");
        st.remove_grant("stereo").unwrap();
        assert!(asks("stereo"), "a revoked grant asks again");
        assert!(!asks("cameras"), "the other app is untouched");
    }

    /// D-CAM-CONSENT-ALL-1212 (written first): a yes sent by a paired computer (`dev click`, a resume ticket, a master's input) is refused on the camera card
    /// like on every other card (R-2); the switch "Trusted dev computer" lets it through; a deny is accepted from anywhere. Nothing is kept by a refused yes.
    #[test]
    fn a_paired_computers_yes_on_the_camera_card_is_refused_for_every_scope_unless_the_dev_switch_is_on() {
        use crate::card_gate::{take_refusals, with_os_trust, NEEDS_SCREEN};
        use iyakki_core_api::broker::synthetic_input;
        use iyakki_ui_sdk::cameras::CamGrantScope as S;
        let c = core();
        let mut p = CoreCameraPort::new(c.clone(), "amy", "stereo");
        p.open(&["front".into()], false, "").unwrap();
        let call = match &p.events()[0] {
            CamEvent::Approval { call, .. } => call.clone(),
            e => panic!("{e:?}"),
        };
        for scope in [S::Once, S::WhileOpen, S::Session, S::Always] {
            assert_eq!(synthetic_input(|| p.decide_scope(&call, scope)).unwrap_err(), NEEDS_SCREEN, "{scope:?}");
        }
        assert_eq!(synthetic_input(|| p.decide(&call, true)).unwrap_err(), NEEDS_SCREEN);
        assert_eq!(synthetic_input(|| p.decide_remember(&call)).unwrap_err(), NEEDS_SCREEN);
        assert_eq!(p.state().unwrap().phase, Phase::AwaitingConsent, "nothing was allowed");
        assert!(p.grants().unwrap().is_empty(), "nothing was kept");
        assert_eq!(take_refusals().len(), 6);
        synthetic_input(|| p.decide(&call, false)).unwrap();
        assert!(matches!(p.state().unwrap().phase, Phase::Denied(_)), "a deny is accepted from anywhere");
        // the switch is on: the press goes through
        let mut q = CoreCameraPort::new(c.clone(), "amy", "stereo");
        q.open(&["front".into()], false, "").unwrap();
        let call = match &q.events()[0] {
            CamEvent::Approval { call, .. } => call.clone(),
            e => panic!("{e:?}"),
        };
        synthetic_input(|| with_os_trust(true, || q.decide_scope(&call, S::Session))).unwrap();
        assert_eq!(q.state().unwrap().phase, Phase::Open);
        // the paired computer cannot take a kept yes back either
        assert_eq!(synthetic_input(|| q.remove_grant("stereo")).unwrap_err(), NEEDS_SCREEN);
    }

    /// Owner 2026-12-04 (written first): the saved choice goes through the facet for the port's own person only, and the whole view over the real
    /// port opens the saved cameras at once, with the card still asking.
    #[test]
    fn the_saved_choice_goes_through_the_core_and_the_view_over_this_port_opens_it_at_once_with_the_card_still_asking() {
        use iyakki_core_api::Cameras as _;
        use iyakki_ui_sdk::cameraview::{CameraView, Stage, ViewConfig};
        let c = core();
        let mut p = CoreCameraPort::new(c.clone(), "amy", "cameras");
        assert!(p.saved_view().is_empty());
        p.save_view(&["yard".into(), "front".into()]).unwrap();
        assert_eq!(p.saved_view(), vec!["yard", "front"]);
        let mut bob = CoreCameraPort::new(c.clone(), "bob", "cameras");
        assert!(bob.saved_view().is_empty(), "the choice is the person's own");
        assert!(bob.save_view(&["yard".into()]).unwrap_err().contains("not on its list"), "the core's words reach the app");
        // the view: the first tick opens the saved cameras (two cameras, so this is not the one-camera rule), the card waits for the person
        let mut v = CameraView::new(Box::new(CoreCameraPort::new(c.clone(), "amy", "cameras")), ViewConfig::default(), 300);
        v.tick(0);
        assert_eq!(v.stage(), &Stage::Consent);
        assert_eq!(v.shown().iter().map(|i| i.name.clone()).collect::<Vec<_>>(), vec!["Yard", "Front door"]);
        assert_eq!(c.cameras_fake().pulled("front"), 0, "nothing is pulled before Allow");
        // a person with nothing saved: two cameras give the list; ticking one and pressing Show keeps the choice in the core
        p.save_view(&[]).unwrap();
        let mut w = CameraView::new(Box::new(CoreCameraPort::new(c.clone(), "amy", "cameras")), ViewConfig::default(), 400);
        w.tick(0);
        assert_eq!(w.stage(), &Stage::Picking);
        assert!(w.action(400 + 21) && w.action(400));
        assert_eq!(c.cameras_fake().saved_view("amy").len(), 1, "kept by Show");
    }

    #[test]
    fn a_core_with_no_camera_views_is_one_sentence() {
        // a core that serves everything but cameras: the facet's default answers
        struct Bare(FakeCore);
        impl iyakki_core_api::Core for Bare {
            fn mixer(&self) -> &dyn iyakki_core_api::Mixer {
                self.0.mixer()
            }
            fn app_status(&self) -> &dyn iyakki_core_api::AppStatuses {
                self.0.app_status()
            }
        }
        let mut p = CoreCameraPort::new(Arc::new(Bare(FakeCore::new())), "amy", "sample");
        assert!(p.list().unwrap().is_empty());
        assert_eq!(p.open(&["x".into()], false, "").unwrap_err(), sdk::UNAVAILABLE);
    }
}

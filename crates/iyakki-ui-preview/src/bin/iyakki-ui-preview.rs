//! `iyakki-ui-preview [--port N] [--size WxH] [--app sample|usage|calendar|firewall|radio|runs|runlog|chat|widgets|doctor]`: serve the SAMPLE app (or the app named by `--app`) to a browser on 127.0.0.1.
//! `--app cameras` serves CAMERAS over in-memory cameras (a moving picture each, a camera that needs its password) and an in-memory management port (add, edit, remove, recordings, motion); nothing leaves the page.
//! `--app hostfiles` serves HOST FILES over a made-up computer (a home folder with documents, music and a hidden folder); a copy lands in memory.
//! `--app remote` serves REMOTE FILES over a made-up server (a saved connection, a folder tree, a pinned identity) and a made-up home folder; nothing leaves the page.
//! `--app scan` serves NET SCAN over a made-up network (a scan that finds a handful of machines with their services, the device watch); nothing is scanned.
//! `--app board` serves BOARD over a made-up project of nine rows.
//! `--app git` serves GIT over three made-up repositories (one with changes, a log of sixty commits and two diffs).
//! `--app dash` serves DASH over in-memory boards (every kind of panel, three sources).
//! `--app flows` serves FLOWS over an in-memory account (two flows with drafts and versions, three runs, a webhook, two templates): the list, the editor with its graph, a run's graph and timing, the history.
//! `--app k8s` serves K8S over an in-memory cluster (two clusters, five kinds, a handful of objects).
//! `--app inbox` serves INBOX over an in-memory inbox (four notes, three tasks, two tool calls that wait for an answer).
//! `--app rag` serves RAG over an in-memory knowledge base (two documents, canned hits and answers; a run of the research loop with its evidence).
//! `--app mesh` serves MESH over an in-memory Consul cluster (two services, two nodes, a few keys; the connection can be changed).
//! `--app tales` serves TALES (write and listen) over an in-memory library of two stories and a pretend model that writes a short story; a PDF is only counted.
//! `--app voice` serves VOICE (read aloud) over in-memory voices (one needs a yes first); no sound is made, the Read button counts its asks.
//! `--app lab` serves LAB over in-memory models (two picture models, two vision models, a camera); pictures are small flat bands, nothing is sent anywhere.
//! `--app store` serves STORE (Discover) over an in-memory catalog (seven items in two stores).
//! `--app learn` serves LEARN over an in-memory store (two plans, two quizzes; a PDF is only counted).
//! `--app system` serves SYSTEM over an in-memory administrator's machine (a busy processor, twelve processes, two agent runs, three programs of the person's own).
//! `--app checkup` serves CHECK-UP over an in-memory machine (one touch screen, a microphone and a camera that answer when asked; the network step fails with a fix).
//! `--app devtools` serves DEV TOOLS over an in-memory machine (a readable file, clipboard text, a saved picture kept in memory).
//! `--app doctor` serves DOCTOR over an in-memory machine with five findings (two problems, two warnings, a note); fixes ask the shell, a saved bundle is kept in memory.
//! `--app usage` serves USAGE over the in-memory usage port with 45 days of demo calls and an administrator, so every control can be tried.
//! `--app firewall` serves FIREWALL over an in-memory port with a firewall that is off and has things to say (the Open the rules button counts its asks).
//! `--app calendar` serves the Calendar app over an in-memory calendar with the wall clock and a few made-up entries.
//! `--app runs` serves the Runs app over an in-memory account: three runs, the first goes on and waits for a question (Approve, Deny and Stop count their asks).
//! `--app runlog` serves the full Runs screen over an in-memory account: three runs (one a task's, one with a broken record), two jobs with a log; delete asks first, Stop and Dismiss count their asks.
//! `--app widgets` serves the component test bench over an in-memory report port: every widget and embedded view with sample data, a checklist per component, Report issue (saved in memory), Reports and Summary.
//! `--app radio` serves the Radio app over an in-memory player (four languages of six stations, three stations of your own): no sound is made.
//! `--app chat` serves the Chat app over an in-memory desk: a scripted assistant (the second message asks for a tool and shows the approval card), three earlier conversations, a copy slot.

use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

use iyakki_app_sample::SampleApp;
use iyakki_app_usage::UsageApp;
use iyakki_ui_sdk::usage::{demo_calls, MemUsage};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::wire::Session;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let val = |k: &str| args.iter().position(|a| a == k).and_then(|i| args.get(i + 1)).cloned();
    let port: u16 = val("--port").and_then(|p| p.parse().ok()).unwrap_or(0);
    let (w, h) = val("--size").and_then(|s| s.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))).unwrap_or((800u32, 480u32));
    let app = val("--app").unwrap_or_else(|| iyakki_app_sample::ID.to_string());
    if app != iyakki_app_sample::ID && app != iyakki_app_usage::ID && app != iyakki_app_calendar::ID && app != iyakki_app_firewall::ID && app != iyakki_app_radio::ID && app != iyakki_app_runs::ID && app != iyakki_app_runlog::ID && app != iyakki_app_chat::ID && app != iyakki_app_widgets::ID && app != iyakki_app_doctor::ID && app != iyakki_app_devtools::ID && app != iyakki_app_checkup::ID && app != iyakki_app_system::ID && app != iyakki_app_learn::ID && app != iyakki_app_voice::ID && app != iyakki_app_mesh::ID && app != iyakki_app_rag::ID && app != iyakki_app_inbox::ID && app != iyakki_app_tales::ID && app != iyakki_app_k8s::ID && app != iyakki_app_lab::ID && app != iyakki_app_store::ID && app != iyakki_app_git::ID && app != iyakki_app_board::ID && app != iyakki_app_dash::ID && app != iyakki_app_cameras::ID && app != iyakki_app_hostfiles::ID && app != iyakki_app_remotefiles::ID && app != iyakki_app_scan::ID && app != iyakki_app_flows::ID {
        eprintln!("only the apps `{}`, `{}`, `{}`, `{}`, `{}`, `{}`, `{}`, `{}`, `{}` and `{}` are built into the preview", iyakki_app_sample::ID, iyakki_app_usage::ID, iyakki_app_calendar::ID, iyakki_app_firewall::ID, iyakki_app_radio::ID, iyakki_app_runs::ID, iyakki_app_runlog::ID, iyakki_app_chat::ID, iyakki_app_widgets::ID, iyakki_app_doctor::ID);
        std::process::exit(2);
    }
    let listener = match TcpListener::bind(("127.0.0.1", port)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("cannot listen: {e}");
            std::process::exit(1);
        }
    };
    println!("http://127.0.0.1:{}/", listener.local_addr().map(|a| a.port()).unwrap_or(0));
    let stop = Arc::new(AtomicBool::new(false));
    let served = if app == iyakki_app_usage::ID {
        let port = MemUsage::new("root", true, demo_calls("root"));
        let host = Host::new(UsageApp::new(Box::new(port)), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_usage::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_firewall::ID {
        use iyakki_ui_sdk::firewall::{FwFacts, FwOutgoing, FwStatus, MemFirewall};
        let port = MemFirewall::new(FwFacts {
            status: FwStatus::Off,
            open_rules: 2,
            outgoing: Some(FwOutgoing { block_by_default: true, rules: 3, forwards: 1, port_forwards: 2 }),
            last_error: Some("table busy".into()),
            warnings: vec!["Port 22 is open to every network.".into()],
            blocked_recent: 7,
        });
        let host = Host::new(iyakki_app_firewall::FirewallApp::new(Box::new(port)), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_firewall::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_calendar::ID {
        let host = Host::new(iyakki_app_calendar::CalendarApp::new(Box::new(LiveCalendar::seeded())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_calendar::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_runs::ID {
        let host = Host::new(iyakki_app_runs::RunsApp::new(Box::new(iyakki_ui_sdk::runs::MemRuns::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_runs::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_radio::ID {
        let host = Host::new(iyakki_app_radio::RadioApp::new(Box::new(iyakki_ui_sdk::radio::MemRadio::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_radio::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_flows::ID {
        let host = Host::new(iyakki_app_flows::FlowsApp::new(Box::new(iyakki_ui_sdk::flows::MemFlows::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_flows::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_doctor::ID {
        let host = Host::new(iyakki_app_doctor::DoctorApp::new(Box::new(iyakki_ui_sdk::doctor::MemDoctor::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_doctor::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_tales::ID {
        let host = Host::new(iyakki_app_tales::TalesApp::new(Box::new(iyakki_ui_sdk::tales::MemTales::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_tales::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_voice::ID {
        let host = Host::new(iyakki_app_voice::VoiceApp::new(Box::new(iyakki_ui_sdk::voice::MemVoice::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_voice::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_lab::ID {
        let host = Host::new(iyakki_app_lab::LabApp::new(Box::new(iyakki_ui_sdk::lab::MemLab::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_lab::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_store::ID {
        let host = Host::new(iyakki_app_store::StoreApp::new(Box::new(iyakki_ui_sdk::store::MemStore::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_store::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_learn::ID {
        let host = Host::new(iyakki_app_learn::LearnApp::new(Box::new(iyakki_ui_sdk::learn::MemLearn::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_learn::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_system::ID {
        let host = Host::new(iyakki_app_system::SystemApp::new(Box::new(iyakki_ui_sdk::system::MemSystem::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_system::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_mesh::ID {
        let host = Host::new(iyakki_app_mesh::MeshApp::new(Box::new(iyakki_ui_sdk::mesh::MemMesh::new("http://consul.local:8500"))), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_mesh::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_rag::ID {
        let host = Host::new(iyakki_app_rag::RagApp::new(Box::new(iyakki_ui_sdk::rag::MemRag::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_rag::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_git::ID {
        let host = Host::new(iyakki_app_git::GitApp::new(Box::new(iyakki_ui_sdk::git::MemGit::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_git::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_dash::ID {
        let host = Host::new(iyakki_app_dash::DashApp::new(Box::new(iyakki_ui_sdk::dash::MemDash::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_dash::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_board::ID {
        let host = Host::new(iyakki_app_board::BoardApp::new(Box::new(iyakki_ui_sdk::board::MemBoard::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_board::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_k8s::ID {
        let host = Host::new(iyakki_app_k8s::K8sApp::new(Box::new(iyakki_ui_sdk::k8s::MemK8s::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_k8s::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_inbox::ID {
        let host = Host::new(iyakki_app_inbox::InboxApp::new(Box::new(iyakki_ui_sdk::inbox::MemInbox::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_inbox::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_cameras::ID {
        use iyakki_ui_sdk::cameras::{CamInfo, CamStatus, MemCameras};
        let mem = MemCameras::new(iyakki_app_cameras::ID);
        for (i, (id, name)) in [("front", "Front door"), ("yard", "Yard"), ("hall", "Hall")].iter().enumerate() {
            let mut c = CamInfo::new(id, name);
            c.ptz = i == 0;
            mem.add(c);
            mem.push_solid(id, 32, 24, [20 + 50 * i as u8, 90, 140]);
        }
        mem.set_status("hall", CamStatus::NeedsPassword, "The camera asks for its password: open Manage cameras and edit it.");
        let cams = MovingCameras { mem: mem.clone(), n: 0 };
        let app = iyakki_app_cameras::CamerasApp::new(Box::new(cams)).with_admin(Box::new(iyakki_ui_sdk::camadmin::MemCamAdmin::demo()));
        let host = Host::new(app, Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_cameras::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_hostfiles::ID {
        let host = Host::new(iyakki_app_hostfiles::HostFilesApp::new(Box::new(iyakki_ui_sdk::hostfiles::MemHostFiles::example())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_hostfiles::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_remotefiles::ID {
        let host = Host::new(iyakki_app_remotefiles::RemoteFilesApp::new(Box::new(iyakki_ui_sdk::remotefiles::MemRemote::new().with_saved())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_remotefiles::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_scan::ID {
        let host = Host::new(iyakki_app_scan::ScanApp::new(Box::new(iyakki_ui_sdk::scan::MemScan::example())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_scan::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_checkup::ID {
        let host = Host::new(iyakki_app_checkup::CheckupApp::new(Box::new(iyakki_ui_sdk::checkup::MemCheckup::preview())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_checkup::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_devtools::ID {
        let host = Host::new(iyakki_app_devtools::DevToolsApp::new(Box::new(iyakki_ui_sdk::devtools::MemDevTools::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_devtools::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_widgets::ID {
        let host = Host::new(iyakki_app_widgets::WidgetsApp::new(Box::new(iyakki_app_widgets::MemReports::for_preview())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_widgets::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_runlog::ID {
        let host = Host::new(iyakki_app_runlog::RunLogApp::new(Box::new(iyakki_ui_sdk::runlog::MemRunLog::demo())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_runlog::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else if app == iyakki_app_chat::ID {
        use iyakki_ui_sdk::assistant::Turn;
        let desk = iyakki_ui_sdk::chatdesk::MemChatDesk::new();
        desk.offer(&[iyakki_ui_sdk::chatdesk::SWITCH_DOCUMENTS, iyakki_ui_sdk::chatdesk::SWITCH_READ_ALOUD]);
        desk.set_voice(Some(iyakki_ui_sdk::voice::MemVoice::demo()));
        desk.set_now(1_800_000_000);
        desk.script(vec![Turn::say("# The time\nIt is **noon**. The assistant here is a script:\n- nothing is sent anywhere\n- the voice is made up too"), Turn::call("I will take the files away from the message.", "chat_attach_clear", "{}"), Turn::say("Done: no files go with the next message.")]);
        desk.add_run_at("r1", "completed", "What is the weather in Chennai", 1_800_000_000 - 600, 2, &["you: What is the weather in Chennai", "Sunny, 31 degrees."]);
        desk.add_run("r2", "failed", "Summarise the tax forms", &["you: Summarise the tax forms", "failed: no model is set up"]);
        desk.add_run("r3", "completed", "Plan the week", &["you: Plan the week", "Monday: rest."]);
        let host = Host::new(iyakki_app_chat::ChatApp::new(Box::new(desk)), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_chat::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    } else {
        let host = Host::new(SampleApp::new(), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[iyakki_app_sample::ID])), Box::new(MemWallpaper::default()));
        iyakki_ui_preview::serve(listener, Session::new(host), stop)
    };
    if let Err(e) = served {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

/// The in-memory cameras with a picture that changes every time one is asked for (so the preview shows a live view): a flat colour that drifts.
struct MovingCameras {
    mem: iyakki_ui_sdk::cameras::MemCameras,
    n: u8,
}

impl iyakki_ui_sdk::cameras::CameraPort for MovingCameras {
    fn list(&mut self) -> iyakki_ui_sdk::cameras::CamResult<Vec<iyakki_ui_sdk::cameras::CamInfo>> {
        self.mem.list()
    }
    fn open(&mut self, cameras: &[String], large: bool, label: &str) -> iyakki_ui_sdk::cameras::CamResult<Vec<iyakki_ui_sdk::cameras::CamInfo>> {
        self.mem.open(cameras, large, label)
    }
    fn decide(&mut self, call: &str, approve: bool) -> iyakki_ui_sdk::cameras::CamResult<()> {
        self.mem.decide(call, approve)
    }
    fn state(&mut self) -> iyakki_ui_sdk::cameras::CamResult<iyakki_ui_sdk::cameras::ViewState> {
        self.mem.state()
    }
    fn set_visible(&mut self, visible: bool) -> iyakki_ui_sdk::cameras::CamResult<()> {
        self.mem.set_visible(visible)
    }
    fn frame(&mut self, camera: &str, after: u64, format: iyakki_ui_sdk::canvas::ImageFormat) -> iyakki_ui_sdk::cameras::CamResult<Option<iyakki_ui_sdk::canvas::Image>> {
        self.n = self.n.wrapping_add(4);
        let shade = self.n;
        self.mem.push_solid(camera, 32, 24, [shade, 120, 255 - shade]);
        self.mem.frame(camera, after, format)
    }
    fn overlay(&mut self, camera: &str) -> iyakki_ui_sdk::cameras::CamResult<iyakki_ui_sdk::cameras::Overlay> {
        self.mem.overlay(camera)
    }
    fn snapshot(&mut self, camera: &str) -> iyakki_ui_sdk::cameras::CamResult<String> {
        self.mem.snapshot(camera)
    }
    fn ptz(&mut self, camera: &str, cmd: iyakki_ui_sdk::cameras::Ptz) -> iyakki_ui_sdk::cameras::CamResult<Option<String>> {
        self.mem.ptz(camera, cmd)
    }
    fn events(&mut self) -> Vec<iyakki_ui_sdk::cameras::CamEvent> {
        self.mem.events()
    }
    fn close(&mut self) {
        self.mem.close()
    }
}

/// The in-memory calendar with the machine's wall clock (the port itself reads no clock: this developer tool does).
struct LiveCalendar(iyakki_app_calendar::port::MemCalendar);

impl LiveCalendar {
    fn seeded() -> LiveCalendar {
        use iyakki_app_calendar::port::Repeat;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let mut c = iyakki_app_calendar::port::MemCalendar::at(now);
        let day = now.div_euclid(86_400) * 86_400;
        c.put_event("Standup", day + 9 * 3600 + 1800, 15, false, Repeat::Daily, "", "user", Some(5));
        c.put_event("Dentist", day + 16 * 3600, 45, false, Repeat::None, "bring the form", "assistant", Some(30));
        c.put_event("Plan the release", day + 2 * 86_400 + 11 * 3600, 90, false, Repeat::None, "", "assistant", None);
        c.put_event("Mum's birthday", day + 5 * 86_400, 0, true, Repeat::Yearly, "", "user", None);
        c.put_alarm("Wake up", 6, 30, 0b0111110, "user");
        c.put_alarm("Take medicine", 20, 0, 0x7f, "assistant");
        LiveCalendar(c)
    }
}

impl iyakki_app_calendar::port::CalendarPort for LiveCalendar {
    fn now_unix(&self) -> i64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
    }
    fn local(&self, unix: i64) -> iyakki_app_calendar::port::Local {
        self.0.local(unix)
    }
    fn local_to_unix(&self, y: i64, m: u32, d: u32, hh: u32, mm: u32, ss: u32) -> i64 {
        self.0.local_to_unix(y, m, d, hh, mm, ss)
    }
    fn events_in(&self, from: i64, to: i64) -> Vec<iyakki_app_calendar::port::Occurrence> {
        self.0.events_in(from, to)
    }
    fn alarms_in(&self, from: i64, to: i64) -> Vec<iyakki_app_calendar::port::AlarmOccurrence> {
        self.0.alarms_in(from, to)
    }
    fn add_event(&mut self, title: &str, start: i64, minutes: u32, all_day: bool, repeat: iyakki_app_calendar::port::Repeat, notes: &str, remind: Option<u32>) -> Result<iyakki_app_calendar::port::Added, String> {
        self.0.add_event(title, start, minutes, all_day, repeat, notes, remind)
    }
    fn remove_event(&mut self, id: &str) -> Result<(), String> {
        self.0.remove_event(id)
    }
    fn alarms(&self) -> Vec<iyakki_app_calendar::port::Alarm> {
        self.0.alarms()
    }
    fn add_alarm(&mut self, label: &str, hour: u32, minute: u32, days: u8) -> Result<iyakki_app_calendar::port::Alarm, String> {
        self.0.add_alarm(label, hour, minute, days)
    }
    fn remove_alarm(&mut self, id: &str) -> Result<(), String> {
        self.0.remove_alarm(id)
    }
    fn set_alarm_enabled(&mut self, id: &str, on: bool) -> Result<(), String> {
        self.0.set_alarm_enabled(id, on)
    }
    fn next_alarm(&self) -> Option<iyakki_app_calendar::port::AlarmOccurrence> {
        let mut m = iyakki_app_calendar::port::MemCalendar::at(self.now_unix());
        m.alarm_list = self.0.alarm_list.clone();
        m.next_alarm()
    }
    fn audit(&mut self, action: &str, subject: &str) {
        self.0.audit(action, subject)
    }
}

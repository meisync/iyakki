//! The program's half of the browser sessions of the pixel-stream mode (F-SDK-1421, docs/development/REMOTE-CLIENT-MODES-PLAN.md section 4):
//! the core queues "open a screen for this account" and the program draws it into a memory buffer, one shell per browser tab, with no framebuffer.
//!
//! * `poll` (the core's `WebSessions` object, a short call every 25 to 250 ms) brings the commands; every call is also "the program is here".
//! * `Open`: the program asks the core to `redeem` the core-minted token first (single use, for exactly this session and account); only then a
//!   shell is made for the account, signed in with the password the core passed (none for a device-key sign-in: the vault stays locked), on a
//!   connection of its own so the core's "who signed in on this connection" is the tab's person.
//! * the picture is written into the per-session file the core named (`iyakki_websession::frame`) and announced with a frame-ready message.
//! * what the browser sent (`RawInput`) is mapped here (`iyakki_shell::webinput`): the core never needs to understand a key.
//! * a session ends when the person signs out, the core closes it, or the shell crashes; the reason goes to the core as `Finished`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iyakki_shared::hostvoice::{FromClient, Front, HostVoice};
use iyakki_shell::gfx::Gfx;
use iyakki_shell::shell::Shell;
use iyakki_shell::ui::{Event, Pointer};
use iyakki_ui_rpc::RemoteWebSessions;
use crate::webmedia::SessionMedia;
use iyakki_webview::proto::{cursor, Rect};
use iyakki_websession::frame::{changed_rect, FrameWriter};
use iyakki_websession::wire::hex;
use iyakki_websession::{AppReply, AppReq, FrameReady, Op, Report};

/// How often the program asks the core for work while sessions are open, and while none is.
const BUSY_POLL: Duration = Duration::from_millis(25);
const IDLE_POLL: Duration = Duration::from_millis(200);
/// The most a copied picture may weigh on its way to the page (the page's own limit).
const MAX_RICH_IMAGE: usize = 4 * 1024 * 1024;

/// The proto cursor id of a pointer shape.
pub fn cursor_id(p: Pointer) -> u8 {
    match p {
        Pointer::Default => cursor::DEFAULT,
        Pointer::Hand => cursor::POINTER,
        Pointer::Text => cursor::TEXT,
        Pointer::Wait => cursor::WAIT,
        Pointer::Crosshair => cursor::CROSSHAIR,
        Pointer::Move => cursor::MOVE,
        Pointer::NotAllowed => cursor::NOT_ALLOWED,
        Pointer::ResizeH => cursor::RESIZE_EW,
        Pointer::ResizeV => cursor::RESIZE_NS,
        Pointer::Grab => cursor::GRAB,
        Pointer::Help => cursor::HELP,
        Pointer::Hidden => cursor::NONE,
    }
}

/// Start the worker that serves the core's browser sessions over the socket at `path`. Returns the thread; it ends when `stop` is set. A core that
/// serves none (built without the browser front end) is said once and the worker ends: nothing is polled in vain.
pub fn spawn(path: PathBuf, stop: &'static AtomicBool) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new().name("iyakki-web-sessions".into()).spawn(move || run(&path, stop))
}

fn run(path: &Path, stop: &'static AtomicBool) {
    // a connection of its own: the main one is the screen's, and a call waits for its turn on a connection
    let rpc = match crate::remote_services(path) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("iyakki-ui: browser sessions are off: {e}");
            return;
        }
    };
    let Some(ws) = RemoteWebSessions::connect(&rpc) else {
        eprintln!("iyakki-ui: the core serves no browser sessions (the browser front end is off or not built in); not asking for any");
        return;
    };
    let dir = match ws.frame_dir() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("iyakki-ui: browser sessions are off: {e}");
            return;
        }
    };
    // session id to its channel and the flag its thread sets when it ends
    let mut live: HashMap<String, (Sender<Op>, Arc<AtomicBool>)> = HashMap::new();
    // F-FLEET-32: the session that mirrors this program's OWN screen for a paired computer (no shell of its own: the tap of the display loop)
    let mut mirror: Option<String> = None;
    let mut misses = 0u32;
    while !stop.load(Ordering::SeqCst) {
        let cmds = match ws.poll() {
            Ok(c) => {
                misses = 0;
                c
            }
            Err(e) => {
                misses += 1;
                if misses == 1 || misses % 100 == 0 {
                    eprintln!("iyakki-ui: the core does not answer the browser sessions' poll ({e}); trying again");
                }
                std::thread::sleep(IDLE_POLL);
                continue;
            }
        };
        live.retain(|_, (_, over)| !over.load(Ordering::SeqCst));
        for c in cmds {
            // the mirror of the own screen: its commands go to the tap, never to a tab's shell
            if matches!(c.op, Op::Mirror { .. }) || mirror.as_deref() == Some(c.session.as_str()) {
                mirror_command(&ws, &dir, &mut mirror, c);
                continue;
            }
            match c.op {
                Op::Open { account, token, password, w, h } => {
                    // the core minted this token for this session and account; a program that is told otherwise opens nothing
                    if let Err(e) = ws.redeem(&c.session, &account, &token) {
                        eprintln!("iyakki-ui: the core did not vouch for a browser session ({e}); not opened");
                        continue;
                    }
                    let (tx, rx) = channel();
                    let over = Arc::new(AtomicBool::new(false));
                    let (ws2, dir2, path2, stop2, over2) = (ws.clone(), dir.clone(), path.to_path_buf(), stop, over.clone());
                    let session = c.session.clone();
                    let acct = account.clone();
                    let spawned = std::thread::Builder::new().name("iyakki-web-shell".into()).stack_size(32 * 1024 * 1024).spawn(move || {
                        session_thread(&ws2, &dir2, &path2, &session, &acct, password, (w, h), rx, stop2);
                        over2.store(true, Ordering::SeqCst);
                    });
                    match spawned {
                        Ok(_) => {
                            live.insert(c.session, (tx, over));
                        }
                        Err(e) => {
                            let _ = ws.report(&c.session, &account, &Report::Finished(format!("the screen program could not start a thread: {e}")));
                        }
                    }
                }
                Op::Close => {
                    if let Some((tx, _)) = live.remove(&c.session) {
                        let _ = tx.send(Op::Close);
                    }
                }
                op => match live.get(&c.session) {
                    Some((tx, _)) => {
                        if tx.send(op).is_err() {
                            live.remove(&c.session);
                        }
                    }
                    None => eprintln!("iyakki-ui: a command for a browser session this program does not hold ({}); ignored", &c.session[..c.session.len().min(8)]),
                },
            }
        }
        std::thread::sleep(if live.is_empty() && !iyakki_shell::screentap::live() { IDLE_POLL } else { BUSY_POLL });
    }
    // the program stops: the picture file of the mirror goes with it
    if mirror.is_some() {
        iyakki_shell::screentap::detach();
    }
}

/// One command of the mirror session (F-FLEET-32). `Mirror`: the core vouches for the token first (single use, the mirror's own account name, which
/// no person has), then the tap of the display loop starts writing this program's own screen into the session's file. `MirrorRate`: somebody
/// looks, so many pictures a second for the tap's lease. `Input`: the master's key or click, queued for the display loop's next beat (dropped when
/// nobody looks). `Close`: the tap ends and its file is removed. Anything else is not for a mirror and is ignored with a line.
fn mirror_command(ws: &RemoteWebSessions, dir: &Path, mirror: &mut Option<String>, c: iyakki_websession::Cmd) {
    use iyakki_websession::MIRROR_ACCOUNT;
    match c.op {
        Op::Mirror { token } => {
            if let Err(e) = ws.redeem(&c.session, MIRROR_ACCOUNT, &token) {
                eprintln!("iyakki-ui: the core did not vouch for the mirror of this screen ({e}); not started");
                return;
            }
            match iyakki_shell::screentap::attach(dir, &c.session) {
                Ok(()) => *mirror = Some(c.session),
                Err(e) => {
                    let _ = ws.report(&c.session, MIRROR_ACCOUNT, &Report::Finished(format!("the picture file could not be made: {e}")));
                }
            }
        }
        Op::MirrorRate(fps) => iyakki_shell::screentap::set_rate(fps),
        Op::Input(raw) => {
            // dropped when nobody looks; what was typed is never logged
            let _ = iyakki_shell::screentap::push_input(&raw);
        }
        Op::Close => {
            iyakki_shell::screentap::detach();
            *mirror = None;
        }
        other => eprintln!("iyakki-ui: a command that is not for the mirror of this screen ({other:?}); ignored"),
    }
}

/// One tab's shell on its own thread until the person signs out, the core closes the session or the shell crashes.
#[allow(clippy::too_many_arguments)]
fn session_thread(ws: &RemoteWebSessions, dir: &Path, socket: &Path, session: &str, account: &str, password: Option<String>, size: (u32, u32), rx: Receiver<Op>, stop: &'static AtomicBool) {
    let report = |r: Report| {
        if let Err(e) = ws.report(session, account, &r) {
            // the core refused or is gone: the tab's session is over for the core; nothing more to say
            eprintln!("iyakki-ui: a report for a browser session was refused: {e}");
        }
    };
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| draw_session(dir, socket, session, account, password, size, rx, stop, &report)));
    let why = match run {
        Ok(why) => why,
        Err(_) => {
            eprintln!("iyakki-ui: a browser tab's shell crashed; its session ends");
            "the screen of this window crashed".to_string()
        }
    };
    report(Report::Finished(why));
}

#[allow(clippy::too_many_arguments)]
fn draw_session(dir: &Path, socket: &Path, session: &str, account: &str, password: Option<String>, size: (u32, u32), rx: Receiver<Op>, stop: &'static AtomicBool, report: &dyn Fn(Report)) -> String {
    // the tab's own connection and handles (F-SDK-1443): this thread draws for the tab's account, so its apps ask the core over that connection
    let tab = match crate::socket_shell::session_tab(socket, account) {
        Ok(t) => t,
        Err(e) => return format!("the screen program could not reach the core for this window: {e:?}"),
    };
    let in_tab = iyakki_apps::tab::enter_tab(tab.handles);
    let why = draw_tab(tab.env, dir, session, account, password, size, rx, stop, report);
    drop(in_tab);
    // the handles stay (small); the socket does not
    tab.rpc.close();
    why
}

#[allow(clippy::too_many_arguments)]
fn draw_tab(env: iyakki_shell::shell::ShellEnv, dir: &Path, session: &str, account: &str, password: Option<String>, size: (u32, u32), rx: Receiver<Op>, stop: &'static AtomicBool, report: &dyn Fn(Report)) -> String {
    // the account as the core knows it (never a role the core sent in the command)
    let acct = {
        let mut store = env.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        store.refresh();
        store.get(account).map(|u| iyakki_accounts::Session { user: u.name.clone(), role: u.role, policy: u.policy() })
    };
    let Some(acct) = acct else { return "this account is not known to the core".into() };
    let mut writer = match FrameWriter::create(dir, session) {
        Ok(w) => w,
        Err(e) => return format!("the picture file could not be made: {e}"),
    };
    let mut shell = Shell::new(env);
    shell.set_remote(true); // a browser session never gets the login screen's power button
    // a session with no password is a person the core vouches for (a connector or a web session of a person a live restart handed over): ask the core to put THAT
    // person back first (F-SDK-9100: developer machines only, no password, a vault the core kept open stays open); when it does not, sign in as before
    let resumed = password.is_none() && shell.resume_as(account).is_ok();
    if !resumed {
        shell.sign_in_checked(acct, &password.unwrap_or_default());
    }
    let voice = HostVoice::current();
    let clamp = |v: u32, lo: u32, hi: u32| v.clamp(lo, hi);
    let mut gfx = Gfx::new(clamp(size.0, 640, 3840), clamp(size.1, 400, 2160));
    let mut last: Vec<u8> = Vec::new();
    let (mut need_full, mut dirty, mut viewing) = (true, true, false);
    let mut limited = false;
    let (mut stream, mut armed) = (false, false);
    let (mut last_tick, mut last_render) = (Instant::now(), Instant::now());
    let mut last_cursor = cursor::DEFAULT;
    // the page's own devices (F-SDK-1441): the core's message in, what the tiles ask of the page out
    let mut media = SessionMedia::new(account);
    let why = 'session: loop {
        if stop.load(Ordering::SeqCst) {
            break 'session "the screen program is stopping".to_string();
        }
        let wait = Duration::from_millis(33).saturating_sub(last_tick.elapsed()).max(Duration::from_millis(1));
        let mut next = match rx.recv_timeout(wait) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break 'session "the program stopped serving this window".to_string(),
        };
        while let Some(op) = next {
            match op {
                Op::Close => break 'session "closed by the core".to_string(),
                Op::NoApprovals => limited = true,
                Op::Input(raw) => {
                    if let Some(e) = iyakki_shell::webinput::to_event(&raw) {
                        // D-CONN-2: a session a resume ticket opened is input from another computer: it never answers a hard ask or an approval card
                        if limited {
                            shell.handle_limited(&e);
                        } else {
                            shell.handle(&e);
                        }
                        dirty |= shell.take_stale();
                    }
                }
                Op::Size(w, h) => {
                    let (w, h) = (clamp(w, 640, 3840), clamp(h, 400, 2160));
                    if (w, h) != (gfx.width(), gfx.height()) {
                        gfx.resize(w, h);
                        last.clear();
                    }
                    need_full = true;
                    dirty = true;
                }
                Op::Shift(on) => iyakki_shell::ui::set_shift_held(on),
                Op::Full => {
                    need_full = true;
                    dirty = true;
                }
                Op::Stream(on) => {
                    stream = on;
                    armed = false;
                    dirty = true;
                    need_full = true;
                }
                Op::Arm => armed = stream,
                Op::Viewing(v) => {
                    // the page is the person's speaker only while it is connected: it announces what it can do on connecting
                    if v {
                        voice.connect(Front::Browser);
                    } else {
                        voice.disconnect();
                    }
                    viewing = v;
                    armed &= v;
                    need_full |= v;
                    dirty |= v;
                }
                Op::Speech(text) => {
                    if let Some(e) = FromClient::decode(&text) {
                        voice.event(e);
                    }
                }
                Op::App { id, req } => {
                    if let Some(reply) = serve_app(&mut shell, req) {
                        report(Report::Reply { id, reply });
                    }
                }
                Op::Media(d) => {
                    // a message that does not check is said loudly and dropped whole; the session goes on
                    if let Err(e) = media.on_delta(d) {
                        eprintln!("iyakki-ui: the page's devices sent something that was refused ({e}); not applied");
                    }
                }
                // the core only sends `Open` through the worker, never into a running session; the mirror's commands never reach a tab
                Op::Open { .. } | Op::Mirror { .. } | Op::MirrorRate(_) => {}
            }
            next = rx.try_recv().ok();
        }
        if last_tick.elapsed() >= Duration::from_millis(33) {
            last_tick = Instant::now();
            shell.handle(&Event::Tick);
            dirty |= shell.take_stale();
        }
        for ask in media.take_asks() {
            report(Report::Media(ask));
        }
        let spoken: Vec<String> = voice.take_outgoing().iter().map(|m| m.encode()).collect();
        if !spoken.is_empty() {
            report(Report::Speech(spoken));
        }
        if shell.session().is_none() {
            break 'session "signed out".to_string();
        }
        if !viewing {
            continue;
        }
        let c = cursor_id(shell.pointer());
        if c != last_cursor {
            report(Report::Cursor(c));
            last_cursor = c;
        }
        if shell.take_host_paste_request() {
            report(Report::ClipRequest);
        }
        let mut rich_sent = false;
        if let Some((w, h, rgba)) = iyakki_shell::ui::clipboard::take_host_image() {
            if rgba.len() <= MAX_RICH_IMAGE {
                report(Report::RichCopy { kind: "image".into(), w, h, hex: hex(&rgba) });
            }
        }
        if let Some(html) = iyakki_shell::ui::clipboard::take_host_html() {
            if html.len() <= MAX_RICH_IMAGE {
                report(Report::RichCopy { kind: "html".into(), w: 0, h: 0, hex: hex(html.as_bytes()) });
                rich_sent = true;
            }
        }
        if let Some(t) = shell.take_host_copy().filter(|_| !rich_sent) {
            report(Report::Copy(t));
        }
        let due = if stream { armed && (dirty || last_render.elapsed() >= Duration::from_millis(500)) } else { dirty || last_render.elapsed() >= Duration::from_millis(150) };
        if due {
            dirty = false;
            last_render = Instant::now();
            shell.render(&mut gfx);
            let (w, h) = (gfx.width() as usize, gfx.height() as usize);
            let rect = if stream || need_full { Some((0, 0, w, h)) } else { changed_rect(&last, gfx.rgba(), w, h) };
            if let Some((x, y, rw, rh)) = rect {
                match writer.write(gfx.width(), gfx.height(), gfx.rgba()) {
                    Ok(seq) => {
                        need_full = false;
                        if !stream {
                            last = gfx.rgba().to_vec();
                        } else {
                            armed = false;
                        }
                        report(Report::Frame(FrameReady::new(seq, gfx.width(), gfx.height(), &[Rect::new(x as u32, y as u32, rw as u32, rh as u32)])));
                    }
                    Err(e) => break 'session format!("the picture file could not be written: {e}"),
                }
            }
        }
    };
    drop(shell);
    drop(media);
    voice.disconnect();
    why
}

/// One display-list or file request of the core's screen, answered by this tab's shell (`None`: nothing to answer, a close).
fn serve_app(shell: &mut Shell, req: AppReq) -> Option<AppReply> {
    let refused = |code: &str, message: String| AppReply::Refused { code: code.into(), message };
    Some(match req {
        AppReq::Open { app, w, h } => match shell.list_app_open(&app, w, h) {
            Ok(frame) => AppReply::Text(frame),
            Err(e) => refused(e.code, e.message),
        },
        AppReq::Input { lines } => match shell.list_app_input(&lines) {
            Ok((frame, left)) => AppReply::Input { frame, left },
            Err(e) => refused(e.code, e.message),
        },
        AppReq::Close => {
            shell.list_app_close();
            return None;
        }
        AppReq::List { dir } => match shell.client_files_list(&dir) {
            Ok(l) => AppReply::Listing(l),
            Err(e) => refused("failed", e),
        },
        AppReq::Read { path } => match shell.client_files_read(&path) {
            Ok(b) => AppReply::Bytes { hex: hex(&b) },
            Err(e) => refused("failed", e),
        },
        AppReq::Save { path, hex: h } => match iyakki_websession::wire::unhex(&h) {
            Some(bytes) => match shell.client_files_save(&path, bytes) {
                Ok(s) => AppReply::Saved(s),
                Err(e) => refused("failed", e),
            },
            None => refused("bad_request", "the file bytes were not hex".into()),
        },
        AppReq::Port { device, scopes, line } => match shell.client_port_call(&device, &scopes, &line) {
            Ok(answer) => AppReply::Text(answer),
            Err(e) => refused("failed", e),
        },
    })
}

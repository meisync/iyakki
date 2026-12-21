//! Chat tools for the embedded camera views (F-SDK-165): `embedded_cameras_status` (free) says whether apps may show this person's cameras
//! in their own windows and how many views are open now; `embedded_cameras_set` (asks every time) switches it. Both go through the core
//! (`cx.core.cameras()`): the same call a Settings page would make, never the agent's data folder. Switching off closes the person's open
//! views at once, so nothing more is pulled from a camera. Which camera a person may watch is not a switch of this: it is the camera's own
//! list of people (the Cameras app, `cameras_access`).

use super::chat_settings::{arg_bool, arg_str, no_args, Entry, Env};
use serde_json::json;

use super::chat_port::ChatPort;
use iyakki_core_api::cameras::{ModeChoice, ModeInfo, RateAsk};

pub const TOOLS: [&str; 19] = ["embedded_cameras_status", "embedded_cameras_set", "embedded_cameras_grants", "embedded_cameras_grant_remove", "camera_consent_status", "camera_consent_set", "camera_consent_revoke", "camera_webrtc_status", "camera_webrtc_set", "camera_modes", "camera_mode_set", "stereo_distance", "stereo_lines", "stereo_map", "stereo_mark", "stereo_calibrate", "stereo_calibrate_guided", "stereo_calibrate_status", "stereo_board_print"];

pub const PROMPT_RULE: &str = "\nEMBEDDED CAMERA VIEWS: embedded_cameras_status says whether apps may show this person's cameras inside their own windows (a camera view, like a live picture panel) and how many views are open now (free). embedded_cameras_set switches that on or off (asks first); off closes every open view at once and no picture is pulled. camera_modes lists this computer's USB cameras with the picture sizes, formats and frame rates each offers and the stereo pairs found (a camera whose picture is two eyes side by side, or two cameras that are left and right), read only and free; camera_mode_set chooses a size, format and rate for a camera or a stereo pair (asks: it opens the camera for about two seconds, counts the pictures and throws them away, and says what was asked, what the camera granted and how fast pictures really arrived; a size or rate the camera does not offer is refused and the sentence says what it offers; the choice lasts until the core restarts). Which cameras a person may watch is decided by each camera's own list of people (cameras_access), and every view asks the person on a card before it shows anything; a snapshot asks again every time. The card of a view offers four yes answers (always, while the app is open, this session, just this once); embedded_cameras_grants lists the kept ones (free) and embedded_cameras_grant_remove takes one app's back (asks first). camera_consent_status (free) says the same with the four answers named; camera_consent_set (asks first) keeps a yes for an app without opening a view (scope always, session or while_open; the person's own press on the card is what makes it) and camera_consent_revoke (asks first) takes an app's back. Never call camera_consent_set unless the person asked for that exact app and scope. CAMERA WEBRTC: camera_webrtc_status (free) says which camera the Browser's calls use, which cameras are set to be shared as a live stream and which start without the card each time, and says plainly when the web engine or the stream sender is not built here. camera_webrtc_set (asks first) changes one choice: setting browser_calls, browser_none, share_on, share_off, always_on or always_off, for a camera named by name or id. Everything is off by default, nothing starts by itself, and a start still asks the person's camera card unless they chose always for that camera. Never switch a share on unless the person asked for that camera.\nSTEREO DEPTH: stereo_distance gives the distance of a box in a stereo pair's picture (or lists the marks with their distances), with its error and whether the camera is calibrated; stereo_lines finds road and track lines in the picture; stereo_map puts those lines and the marked things on a top-down map in metres (lane width, the camera's offset from the lane centre, where each line ends); all three are free, read only and use only a camera the person already allowed (otherwise they say to open the Stereo app). stereo_mark marks (or removes, or finds by themselves) boxes with a label (asks). stereo_calibrate sets the focal length and baseline, or calibrates with an object at a distance the person measured, or resets (asks). For a real calibration: stereo_board_print saves the board to print into Documents (asks); stereo_calibrate_guided starts the guided calibration on its one card (asks; the core then takes the pictures by itself from the allowed camera view and keeps the result for that camera; stop ends it); stereo_calibrate_status (free) says the counter, what to change and why a picture was refused, and the result in words. Every distance is an estimate until calibrated and says so; always give the error with the number and never claim more accuracy than it states. Nothing here moves anything.";

pub fn entries(cx: &dyn ChatPort, env: &Env) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        v.push(Entry::read("Cameras", "embedded_cameras_status", "Say whether apps may show this person's cameras in their own windows, and how many embedded camera views are open now. Read only.", no_args(), move |_| {
            let c = core.cameras();
            Ok(format!("Camera views in apps are {} for you. {} open now.", if c.enabled(&user) { "on" } else { "off (or this system has none)" }, match c.open_views(&user) {
                0 => "None are".to_string(),
                1 => "One view is".to_string(),
                n => format!("{n} views are"),
            }))
        }));
    }
    {
        let (core, user, e) = (cx.core(), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"on": {"type": "boolean"}}, "required": ["on"]});
        v.push(Entry::change("Cameras", "embedded_cameras_set", "Switch camera views in apps on or off for this person. Off closes every open view and nothing more is pulled from a camera. The person approves a card first.", schema, |a| format!("Turn camera views in apps {}", if a["on"].as_bool().unwrap_or(true) { "on" } else { "off" }), move |a| {
            let on = arg_bool(a, "on")?;
            core.cameras().set_enabled(&user, on).map_err(|e| e.to_string())?;
            e.audit("settings.cameras", &format!("Camera views in apps: {}.", if on { "on" } else { "off" }));
            Ok(format!("Camera views in apps are {}.", if on { "on" } else { "off, and the open ones are closed" }))
        }));
    }
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        v.push(Entry::read("Cameras", "embedded_cameras_grants", "List the camera yes answers kept for apps (an app, how long: while it is open, this session or always, and the cameras). Read only.", no_args(), move |_| {
            let g = core.cameras().camera_grants(&user);
            if g.is_empty() {
                return Ok("No app has a kept yes for your cameras: each one asks on its card.".to_string());
            }
            Ok(g.iter().map(|g| format!("{}: {} ({})", g.app, g.names.join(", "), g.scope.word())).collect::<Vec<_>>().join("\n"))
        }));
    }
    {
        let (core, user, e) = (cx.core(), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"app": {"type": "string"}}, "required": ["app"]});
        v.push(Entry::change("Cameras", "embedded_cameras_grant_remove", "Take back every kept camera yes of one app (named as in embedded_cameras_grants). The app asks on its card again. There is no tool that adds or widens one: only the person's card at a view does. The person approves a card first.", schema, |a| format!("Take back the camera yes of the app {}", a["app"].as_str().unwrap_or("?")), move |a| {
            let app = arg_str(a, "app")?;
            core.cameras().remove_camera_grant(&user, &app)?;
            e.audit("settings.cameras", &format!("Camera yes of {app} taken back."));
            Ok(format!("The kept camera yes of {app} is taken back; it asks on its card again."))
        }));
    }
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        v.push(Entry::read("Cameras", "camera_consent_status", "Say which apps hold a kept camera yes (the app, the cameras, and how long: always, this session, or while the app is open) and name the four answers a camera card offers: Always, While this app is open, This session, Just this once. Read only.", no_args(), move |_| {
            let g = core.cameras().camera_grants(&user);
            let words = "The camera card of every app offers: Always (kept until you take it back in Settings, Privacy, Camera), While this app is open (the default), This session (until you sign out or the device restarts), Just this once (asks again next time).";
            if g.is_empty() {
                return Ok(format!("No app has a kept yes for your cameras: each one asks on its card. {words}"));
            }
            Ok(format!("{}\n{words}", g.iter().map(|g| format!("{}: {} ({})", g.app, g.names.join(", "), g.scope.word())).collect::<Vec<_>>().join("\n")))
        }));
    }
    {
        let (core, user, e) = (cx.core(), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"app": {"type": "string"}, "scope": {"type": "string", "enum": ["always", "session", "while_open"]}, "cameras": {"type": "array", "items": {"type": "string"}}}, "required": ["app", "scope"]});
        v.push(Entry::change("Cameras", "camera_consent_set", "Keep a camera yes for one app without opening a view: scope always (until taken back), session (until sign-out) or while_open (until the app closes); cameras are ids or names (none named means all of the person's cameras). The person approves a card first, on the screen. Use only when the person asked for that exact app and scope.", schema, |a| format!("Let the app {} see live pictures of {} ({})", a["app"].as_str().unwrap_or("?"), match a["cameras"].as_array().map(Vec::len) { Some(n) if n > 0 => format!("{n} named camera(s)"), _ => "all your cameras".to_string() }, a["scope"].as_str().unwrap_or("?")), move |a| {
            let app = arg_str(a, "app")?;
            let scope = match arg_str(a, "scope")?.as_str() {
                "always" => iyakki_core_api::cameras::GrantScope::Always,
                "session" => iyakki_core_api::cameras::GrantScope::Session,
                "while_open" => iyakki_core_api::cameras::GrantScope::WhileOpen,
                "once" => return Err("just this once is answered on the camera card only; nothing is kept".to_string()),
                other => return Err(format!("the scope is always, session or while_open, not {other}")),
            };
            let known = core.cameras().list(&user, &app);
            let mut ids = Vec::new();
            for w in a["cameras"].as_array().cloned().unwrap_or_default() {
                let w = w.as_str().ok_or("cameras are texts")?.to_string();
                let c = known.iter().find(|c| c.id == w || c.name.eq_ignore_ascii_case(&w)).ok_or_else(|| format!("no camera of yours is named {w}"))?;
                ids.push(c.id.clone());
            }
            core.cameras().set_camera_grant(&user, &app, scope, &ids)?;
            e.audit("settings.cameras", &format!("Camera yes of {app} kept ({}).", scope.word()));
            Ok(format!("The app {app} may now show your cameras: {}.", scope.word()))
        }));
    }
    {
        let (core, user, e) = (cx.core(), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"app": {"type": "string"}}, "required": ["app"]});
        v.push(Entry::change("Cameras", "camera_consent_revoke", "Take back every kept camera yes of one app (named as in camera_consent_status). The app asks on its card again. The person approves a card first.", schema, |a| format!("Take back the camera yes of the app {}", a["app"].as_str().unwrap_or("?")), move |a| {
            let app = arg_str(a, "app")?;
            core.cameras().remove_camera_grant(&user, &app)?;
            e.audit("settings.cameras", &format!("Camera yes of {app} taken back."));
            Ok(format!("The kept camera yes of {app} is taken back; it asks on its card again."))
        }));
    }
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        v.push(Entry::read("Cameras", "camera_webrtc_status", "Say which camera the Browser's calls use, which cameras are shared as a live stream and which start without the camera card each time, and whether the web engine and the stream sender are built here. Read only; nothing starts.", no_args(), move |_| {
            let s = core.cameras().webrtc_status(&user);
            if s.rows.is_empty() {
                return Ok("No camera of yours is listed for WebRTC (none may be watched by you, or this system has none).".to_string());
            }
            let mut lines: Vec<String> = s
                .rows
                .iter()
                .map(|r| {
                    let mut parts = Vec::new();
                    if r.browser {
                        parts.push("Browser calls");
                    }
                    if r.share {
                        parts.push("sharing on");
                    }
                    if r.always {
                        parts.push("always allowed");
                    }
                    format!("{}: {}", r.name, if parts.is_empty() { "off".to_string() } else { parts.join(", ") })
                })
                .collect();
            let notes: Vec<String> = [s.engine_note, s.sender_note].into_iter().flatten().collect();
            if !notes.is_empty() {
                lines.push(format!("{}.", notes.join(". ")));
            }
            if let Some(l) = s.link {
                lines.push(format!("Live stream link: {l} ({} viewer(s)).", s.viewers));
            }
            Ok(lines.join("\n"))
        }));
    }
    {
        let (core, user, e) = (cx.core(), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {"camera": {"type": "string", "description": "Camera name or id (not needed for browser_none)."}, "setting": {"type": "string", "enum": ["browser_calls", "browser_none", "share_on", "share_off", "always_on", "always_off"]}}, "required": ["setting"]});
        v.push(Entry::change("Cameras", "camera_webrtc_set", "Change one camera WebRTC choice of this person: browser_calls (this camera is the one the Browser's calls use), browser_none, share_on or share_off (share the camera as a live stream), always_on or always_off (start without asking the camera card each time). Nothing starts by itself; a start still asks the camera card. The person approves a card first.", schema, |a| format!("Camera WebRTC: {} for {}", a["setting"].as_str().unwrap_or("?"), a["camera"].as_str().unwrap_or("no camera")), move |a| {
            let word = arg_str(a, "setting")?;
            let setting = iyakki_core_api::cameras::WebrtcSetting::from_word(&word).ok_or_else(|| format!("the setting is browser_calls, browser_none, share_on, share_off, always_on or always_off, not {word}"))?;
            let id = match a["camera"].as_str().filter(|c| !c.is_empty()) {
                Some(w) => core.cameras().list(&user, "settings").into_iter().find(|c| c.id == w || c.name.eq_ignore_ascii_case(w)).map(|c| c.id).ok_or_else(|| format!("no camera of yours is named {w}"))?,
                None if setting == iyakki_core_api::cameras::WebrtcSetting::BrowserNone => String::new(),
                None => return Err("name the camera".to_string()),
            };
            let said = core.cameras().webrtc_set(&user, &id, setting)?;
            e.audit("settings.cameras", &format!("Camera WebRTC: {word}."));
            Ok(said)
        }));
    }
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        v.push(Entry::read("Cameras", "camera_modes", "List this computer's USB cameras with the picture sizes, formats and frame rates each offers, the mode chosen, and the stereo pairs found (one camera with two eyes side by side, or two cameras left and right). Read only; no camera is opened.", no_args(), move |_| {
            let c = core.cameras();
            Ok(modes_text(&c.modes(&user, "chat"), &c.stereo_pairs(&user, "chat")))
        }));
    }
    {
        let (core, user, e) = (cx.core(), cx.user().to_string(), env.clone());
        let schema = json!({"type": "object", "properties": {
            "camera": {"type": "string", "description": "a camera id from camera_modes (usb:video0) or a stereo pair id (stereo:video0+video2)"},
            "width": {"type": "integer"}, "height": {"type": "integer"},
            "format": {"type": "string", "description": "MJPEG or YUYV; leave out to let the core pick (MJPEG when it offers the rate)"},
            "fps": {"description": "pictures per second as a number, \"highest\" (the default) or \"camera\" (the camera's own rate)"},
            "measure": {"type": "boolean", "description": "open the camera for about two seconds and count the pictures (default true)"}
        }, "required": ["camera", "width", "height"]});
        v.push(Entry::change("Cameras", "camera_mode_set", "Choose a picture size, format and frame rate for a USB camera or a stereo pair and (by default) measure what really arrives. Opens the camera for about two seconds; the pictures are counted and thrown away. The person approves a card first.", schema, |a| {
            let name = a["camera"].as_str().unwrap_or("?");
            let (w, h) = (a["width"].as_u64().unwrap_or(0), a["height"].as_u64().unwrap_or(0));
            format!("Set {name} to {w}x{h}{} and {}", a["fps"].as_str().map(|f| format!(" at {f} pictures a second")).or_else(|| a["fps"].as_f64().map(|f| format!(" at {f} pictures a second"))).unwrap_or_default(), if a["measure"].as_bool().unwrap_or(true) { "measure it (opens the camera for about two seconds)" } else { "keep it for the next time the camera opens" })
        }, move |a| {
            let target = arg_str(a, "camera")?;
            let choice = ModeChoice { width: arg_dim(a, "width")?, height: arg_dim(a, "height")?, format: a["format"].as_str().unwrap_or("").to_string(), rate: arg_rate(a)? };
            let measure = a.get("measure").map(|m| m.as_bool().ok_or("`measure` is true or false")).transpose()?.unwrap_or(true);
            let rep = core.cameras().set_mode(&user, &target, &choice, measure)?;
            e.audit("settings.cameras", &format!("Camera mode {target}: {}x{} {}{}.", rep.width, rep.height, rep.format, if measure { " (measured)" } else { "" }));
            Ok(rep.sentence())
        }));
    }
    {
        let (core, user) = (cx.core(), cx.user().to_string());
        let pair_schema = |extra: serde_json::Value| {
            let mut p = serde_json::Map::new();
            p.insert("pair".into(), json!({"type": "string", "description": "a stereo pair id from camera_modes (stereo:video0)"}));
            if let Some(o) = extra.as_object() {
                for (k, v) in o {
                    p.insert(k.clone(), v.clone());
                }
            }
            json!({"type": "object", "properties": p, "required": ["pair"]})
        };
        let c1 = core.clone();
        let u1 = user.clone();
        v.push(Entry::read("Cameras", "stereo_distance", "How far away is something in a stereo camera's picture: the median distance inside a box (left, top, right, bottom as fractions 0 to 1), with its error and whether the camera is calibrated. Without a box, lists the marks with their distances. Read only; uses only a camera the person already allowed.", pair_schema(json!({"box": {"type": "array", "items": {"type": "number"}, "description": "[left, top, right, bottom], each 0.0 to 1.0"}})), move |a| {
            let pair = arg_str(a, "pair")?;
            let st = c1.stereo();
            if a.get("box").is_none() {
                let m = st.marks(&u1, &pair);
                if m.is_empty() {
                    return Ok("No marks yet. Give a box to measure one, or mark things with stereo_mark.".into());
                }
                return Ok(m.iter().map(stereo_mark_text).collect::<Vec<_>>().join("\n"));
            }
            let b = arg_box(a)?;
            let r = st.distance_in(&u1, &pair, b)?;
            Ok(format!("{:.2} m, plus or minus {:.2} m ({}% of the box had depth; the middle half of the box spans {:.2} to {:.2} m). {}", r.distance_mm / 1000.0, r.plus_minus_mm / 1000.0, r.valid_pct, r.spread_mm[0] / 1000.0, r.spread_mm[1] / 1000.0, r.note))
        }));
        let (c2, u2) = (core.clone(), user.clone());
        v.push(Entry::read("Cameras", "stereo_lines", "Find road or track lines (white, yellow, dashed) in the left picture of a stereo pair, as polylines in picture fractions with a confidence. Says so when none are found. Read only.", pair_schema(json!({})), move |a| {
            let pair = arg_str(a, "pair")?;
            let l = c2.stereo().lines(&u2, &pair)?;
            if l.is_empty() {
                return Ok("No lines found in the picture (no paint, worn paint, glare, night or rain can hide them).".into());
            }
            Ok(l.iter().enumerate().map(|(i, x)| format!("line {}: {} {}, confidence {:.2}, {} points from ({:.2}, {:.2}) to ({:.2}, {:.2})", i + 1, x.paint, if x.dashed { "dashed" } else { "solid" }, x.confidence, x.points.len(), x.points[0].0, x.points[0].1, x.points[x.points.len() - 1].0, x.points[x.points.len() - 1].1)).collect::<Vec<_>>().join("\n"))
        }));
        let (c3, u3) = (core.clone(), user.clone());
        v.push(Entry::read("Cameras", "stereo_map", "The top-down map of a stereo pair: the lines on the ground in metres (x right, z ahead), the lane width and the camera's offset from the lane centre, where each line ends, and the marked things. Read only; says when no ground plane or no line is in view. Estimates until calibrated.", pair_schema(json!({})), move |a| {
            let pair = arg_str(a, "pair")?;
            Ok(map_text(&c3.stereo().ground_map(&u3, &pair)?))
        }));
        let (c4, u4, e4) = (core.clone(), user.clone(), env.clone());
        v.push(Entry::change("Cameras", "stereo_mark", "Mark a box in a stereo pair's picture with a label (its distance is kept up to date), find the nearest things by themselves (auto), or remove a mark by id. Changes what the person sees in the Stereo app, so the person approves a card first.", pair_schema(json!({"label": {"type": "string"}, "box": {"type": "array", "items": {"type": "number"}}, "auto": {"type": "boolean", "description": "find blobs of equal distance and mark them (replaces the earlier automatic marks)"}, "remove": {"type": "integer", "description": "the id of a mark to remove"}})), |a| {
            let pair = a["pair"].as_str().unwrap_or("?");
            if a["auto"].as_bool() == Some(true) {
                format!("Find the objects in {pair} by their distance and mark them")
            } else if let Some(id) = a["remove"].as_u64() {
                format!("Remove mark {id} from {pair}")
            } else {
                format!("Mark \"{}\" in {pair}", a["label"].as_str().unwrap_or("?"))
            }
        }, move |a| {
            let pair = arg_str(a, "pair")?;
            let st = c4.stereo();
            let out = if a["auto"].as_bool() == Some(true) {
                let m = st.auto_mark(&u4, &pair)?;
                if m.is_empty() { "No objects found by distance.".to_string() } else { m.iter().map(stereo_mark_text).collect::<Vec<_>>().join("\n") }
            } else if let Some(id) = a["remove"].as_u64() {
                st.unmark(&u4, &pair, u32::try_from(id).map_err(|_| "bad mark id".to_string())?)?;
                format!("Mark {id} removed.")
            } else {
                stereo_mark_text(&st.mark(&u4, &pair, &arg_str(a, "label")?, arg_box(a)?)?)
            };
            e4.audit("settings.cameras", &format!("Stereo marks changed on {pair}."));
            Ok(out)
        }));
        let (c5, u5, e5) = (core.clone(), user.clone(), env.clone());
        v.push(Entry::change("Cameras", "stereo_calibrate", "Set what turns the two pictures into distances: the focal length (focal_px with focal_width, or fov_deg) and baseline_mm; or calibrate with an object at a distance the person measured (box + known_m); or reset to the default. Changes every distance the person sees, so the person approves a card first.", pair_schema(json!({"focal_px": {"type": "number"}, "focal_width": {"type": "integer"}, "fov_deg": {"type": "number"}, "baseline_mm": {"type": "number"}, "box": {"type": "array", "items": {"type": "number"}}, "known_m": {"type": "number", "description": "the measured distance to the object in the box, metres"}, "reset": {"type": "boolean"}})), |a| {
            let pair = a["pair"].as_str().unwrap_or("?");
            if a["reset"].as_bool() == Some(true) {
                format!("Reset the stereo calibration of {pair} to the default")
            } else if let Some(k) = a["known_m"].as_f64() {
                format!("Calibrate {pair} with an object {k} m away")
            } else {
                format!("Set the stereo calibration of {pair}")
            }
        }, move |a| {
            let pair = arg_str(a, "pair")?;
            let st = c5.stereo();
            let c = if a["reset"].as_bool() == Some(true) {
                st.reset_calibration(&u5, &pair)?
            } else if let Some(k) = a["known_m"].as_f64() {
                st.calibrate_with_known(&u5, &pair, arg_box(a)?, (k * 1000.0) as f32)?
            } else {
                let num = |k: &str| a.get(k).map(|v| v.as_f64().ok_or(format!("`{k}` is a number"))).transpose();
                let cur = st.calibration(&u5, &pair)?;
                let (fp, fw, fov) = (num("focal_px")?, num("focal_width")?, num("fov_deg")?);
                let baseline = num("baseline_mm")?.map(|b| b as f32).unwrap_or(cur.baseline_mm);
                let (focal_px, focal_width, fov_deg) = if fp.is_some() || fov.is_some() { (fp.map(|f| f as f32), fw.map(|w| w as u32).unwrap_or(0), fov.map(|f| f as f32)) } else { (cur.focal_px, cur.focal_width, cur.fov_deg) };
                st.set_calibration(&u5, &pair, &iyakki_core_api::stereo::StereoCalibration { focal_px, focal_width, fov_deg, baseline_mm: baseline, calibrated: true, note: String::new() })?
            };
            e5.audit("settings.cameras", &format!("Stereo calibration changed on {pair}."));
            Ok(format!("Calibration: {}, baseline {:.0} mm. {}", match (c.focal_px, c.fov_deg) { (Some(p), _) => format!("focal length {p:.0} px at {} px wide", c.focal_width), (_, Some(d)) => format!("field of view {d:.0} degrees"), _ => "no focal length".into() }, c.baseline_mm, c.note))
        }));
        // F-STEREO-11: the guided calibration. This tool's card is the one card: on the yes the core's own card is answered for the person.
        let board_props = json!({"pairs": {"type": "integer", "description": "pictures to take, 5 to 60 (default 28)"}});
        let (c6, u6, e6) = (core.clone(), user.clone(), env.clone());
        let mut guided_props = board_props.clone();
        guided_props["stop"] = json!({"type": "boolean", "description": "stop a calibration that runs (nothing is kept)"});
        v.push(Entry::change("Cameras", "stereo_calibrate_guided", "Calibrate a stereo camera with the printed board (stereo_board_print), guided: after the yes the core watches the camera view the person already allowed, takes the pictures by itself when the board is still and in a new place or tilt, then works out both lenses (the lens model is picked by itself) and keeps the calibration for this camera. Follow it with stereo_calibrate_status. With stop, ends a run (nothing is kept). The board is fixed: the printed one, 10 x 7 squares of 25 mm; the squares are 25 mm and their number across and down is found by itself, so there is no board size to give. 28 pictures by default.", pair_schema(guided_props), |a| {
            let pair = a["pair"].as_str().unwrap_or("?");
            if a["stop"].as_bool() == Some(true) {
                return format!("Stop the calibration of {pair}");
            }
            let b = guided_board(a).unwrap_or_default();
            format!("Calibrate {pair} with the printed board (10 x 7 squares of 25 mm; any grid is found by itself), {} pictures taken by themselves from the camera view", b.pairs)
        }, move |a| {
            let pair = arg_str(a, "pair")?;
            let st = c6.stereo();
            if a["stop"].as_bool() == Some(true) {
                return Ok(guided_text(&st.guided_stop(&u6, &pair)?));
            }
            let b = guided_board(a)?;
            let s = st.guided_start(&u6, &pair, &b)?;
            let s = match (s.phase, s.call.clone()) {
                (iyakki_core_api::stereo::GuidedPhase::Asking, Some(call)) => st.guided_decide(&u6, &pair, &call, true)?,
                _ => s,
            };
            e6.audit("settings.cameras", &format!("Guided stereo calibration started on {pair}."));
            Ok(format!("Guided calibration of {pair} started: {} pictures of the printed board (squares of 25 mm, the number of squares is found by itself and said in the status). Hold the board still in each new place; tilt it a little (up to about 30 degrees), nearer and farther, and away from the very edge. Ask stereo_calibrate_status for the counter. {}", s.target, guided_text(&s)))
        }));
        let (c7, u7) = (core.clone(), user.clone());
        v.push(Entry::read("Cameras", "stereo_calibrate_status", "Where a guided stereo calibration is: the counter (picture 7 of 28), why it waits and what comes next with the seconds left (waiting_reason, seconds_to_next), the seconds since the last good picture with a hint after 20 s without a board, what to change (move closer, tilt more, hold still), why the last picture was refused, and at the end the result in words (baseline mm, focal length, error in pixels). Read only.", pair_schema(json!({})), move |a| {
            let pair = arg_str(a, "pair")?;
            Ok(guided_text(&c7.stereo().guided_status(&u7, &pair)?))
        }));
        let (c8, u8, e8) = (core.clone(), user.clone(), env.clone());
        let mut print_props = board_props;
        print_props["letter"] = json!({"type": "boolean", "description": "US Letter paper instead of A4"});
        v.push(Entry::change("Cameras", "stereo_board_print", "Save the calibration board to print into the person's Documents (an SVG at true size, A4 or US Letter), and say how to print and check it (100 percent, measure a square). Asks first (it writes a file).", json!({"type": "object", "properties": print_props}), |a| {
            let b = guided_board(a).unwrap_or_default();
            let _ = b;
            format!("Save the calibration board (10 x 7 squares of 25 mm) for {} paper into Documents", if a["letter"].as_bool() == Some(true) { "US Letter" } else { "A4" })
        }, move |a| {
            let b = guided_board(a)?;
            let out = c8.stereo().guided_print(&u8, &b, a["letter"].as_bool() == Some(true))?;
            e8.audit("settings.cameras", "Stereo calibration board saved.");
            Ok(out)
        }));
    }
    v
}

/// The board of a guided calibration from the call: only the number of pairs can be chosen. The board is fixed (owner 2026-12-20): the
/// printed 10 x 7 squares of 25 mm, and the camera finds the squares by itself. Another size in the call is refused in a plain sentence;
/// the fixed size itself is harmless.
fn guided_board(a: &serde_json::Value) -> Result<iyakki_core_api::stereo::GuidedBoard, String> {
    let mut b = iyakki_core_api::stereo::GuidedBoard::default();
    let int = |k: &str| a.get(k).map(|v| v.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or(format!("`{k}` is a whole number"))).transpose();
    let fixed = |k: &str, want: f64| a.get(k).is_some_and(|v| v.as_f64().is_none_or(|x| (x - want).abs() > 0.01));
    if fixed("inner_cols", b.inner_cols as f64) || fixed("inner_rows", b.inner_rows as f64) || fixed("square_mm", b.square_mm as f64) {
        return Err("the board is fixed: 10 x 7 squares of 25 mm, as printed by stereo_board_print. The squares are always 25 mm and the number of squares across and down is found by itself, so there is no board size to set: leave out inner_cols, inner_rows and square_mm".into());
    }
    if let Some(n) = int("pairs")? {
        b.pairs = n;
    }
    // a count the core cannot use is refused before anything starts (and before a file is written)
    iyakki_core_api::stereo::guided_board_svg(&b, false)?;
    Ok(b)
}

/// A guided calibration in a few lines for the chat: the counter, the hint, why the last picture was refused, the result.
fn guided_text(s: &iyakki_core_api::stereo::GuidedStatus) -> String {
    use iyakki_core_api::stereo::GuidedPhase as P;
    let mut out = match s.phase {
        P::Idle => "No calibration runs.".to_string(),
        P::Asking => "Waiting for the yes on the card.".to_string(),
        P::Running => format!("Taken {} of {}. {}", s.taken, s.target, s.line),
        P::Calibrating => format!("Taken {} of {}: working out the lenses and the pair now.", s.taken, s.target),
        P::Done => format!("Done ({} of {} pictures).", s.taken, s.target),
        P::Stopped => if s.line.starts_with("Stopped") { format!("{}.", s.line) } else { format!("Stopped. {}", s.line) },
        P::Failed => "The calibration failed.".to_string(),
    };
    if s.phase == P::Running {
        if let Some(w) = &s.waiting_reason {
            out.push_str(&format!(" waiting_reason: {w}."));
        }
        if let Some(n) = s.seconds_to_next {
            out.push_str(&format!(" seconds_to_next: {n}."));
        }
        if let Some(n) = s.since_good_s {
            out.push_str(&format!(" {n} s since the last good picture."));
        }
        if let Some(h) = &s.waiting_hint {
            out.push_str(&format!(" Hint: {h}."));
        }
    }
    if let Some(seen) = &s.seen {
        out.push_str(&format!(" The last picture: {seen}."));
    }
    if let Some(m) = &s.mode {
        out.push_str(&format!(" The camera gives {m}."));
    }
    if !s.hints.is_empty() && s.phase == P::Running {
        out.push_str(&format!(" To do: {}.", s.hints.join("; ")));
    }
    if let Some(r) = &s.refused {
        out.push_str(&format!(" Last picture refused: {r}."));
    }
    if let Some(r) = &s.result {
        out.push(' ');
        out.push_str(r);
    }
    if s.take_more {
        out.push_str(" Taking more pictures at other tilts and distances would make it better.");
    }
    out
}

fn arg_box(a: &serde_json::Value) -> Result<[f32; 4], String> {
    let arr = a.get("box").and_then(|b| b.as_array()).ok_or("give `box` as [left, top, right, bottom], each 0.0 to 1.0")?;
    if arr.len() != 4 {
        return Err("give `box` as [left, top, right, bottom], each 0.0 to 1.0".into());
    }
    let mut out = [0f32; 4];
    for (i, v) in arr.iter().enumerate() {
        out[i] = v.as_f64().ok_or("`box` holds four numbers")? as f32;
    }
    Ok(out)
}

fn stereo_mark_text(m: &iyakki_core_api::stereo::StereoMark) -> String {
    match (m.distance_mm, m.plus_minus_mm) {
        (Some(d), Some(e)) => format!("#{} \"{}\"{}: {:.2} m, plus or minus {:.2} m", m.id, m.label, if m.auto { " (found by itself)" } else { "" }, d / 1000.0, e / 1000.0),
        _ => format!("#{} \"{}\": no distance now ({})", m.id, m.label, m.note),
    }
}

fn map_text(m: &iyakki_core_api::stereo::GroundMapInfo) -> String {
    if !m.ground {
        return format!("No map: {}", m.note);
    }
    let mut s = format!("Top-down map (x metres right of the camera, z metres ahead; camera height {:.2} m). {}\n", m.camera_height_m.unwrap_or(0.0), m.note);
    if m.lines.is_empty() {
        s.push_str("No lines found on the ground.\n");
    }
    for (i, l) in m.lines.iter().enumerate() {
        let (a, b) = (l.points[0], l.points[l.points.len() - 1]);
        s.push_str(&format!("line {}: {} {}, confidence {:.2}, from x {:.2} at z {:.1} to x {:.2} at z {:.1} (ends {:.1} m ahead)\n", i + 1, l.paint, if l.dashed { "dashed" } else { "solid" }, l.confidence, a.0, a.1, b.0, b.1, l.end_z_m));
    }
    match &m.lane {
        Some(l) => s.push_str(&format!("Lane {:.2} m wide at {:.1} m ahead; the camera is {:.2} m {} of its centre.\n", l.width_m, l.at_z_m, l.camera_offset_m.abs(), if l.camera_offset_m >= 0.0 { "right" } else { "left" })),
        None => s.push_str(&format!("No lane (needs a line on each side); nearest line left {:?} m, right {:?} m.\n", m.nearest_left_m.map(|x| (x * 100.0).round() / 100.0), m.nearest_right_m.map(|x| (x * 100.0).round() / 100.0))),
    }
    for o in &m.objects {
        s.push_str(&format!("object \"{}\" at x {:.2}, z {:.2} m\n", o.label, o.x_m, o.z_m));
    }
    s.trim_end().to_string()
}

/// A whole number of pixels given as a number or as text.
fn arg_dim(a: &serde_json::Value, key: &str) -> Result<u32, String> {
    let n = match a.get(key) {
        Some(serde_json::Value::Number(n)) => n.as_u64(),
        Some(serde_json::Value::String(s)) => s.trim().parse::<u64>().ok(),
        _ => None,
    };
    n.and_then(|n| u32::try_from(n).ok()).ok_or_else(|| format!("say `{key}` as a whole number of pixels"))
}

/// `fps`: a number, a number in text, `highest` (the default) or `camera`.
fn arg_rate(a: &serde_json::Value) -> Result<RateAsk, String> {
    match a.get("fps") {
        None | Some(serde_json::Value::Null) => Ok(RateAsk::Highest),
        Some(serde_json::Value::Number(n)) => n.as_f64().map(|f| RateAsk::Fps(f as f32)).ok_or_else(|| "bad `fps`".to_string()),
        Some(serde_json::Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "highest" | "max" => Ok(RateAsk::Highest),
            "camera" | "default" => Ok(RateAsk::Camera),
            t => t.parse::<f32>().map(RateAsk::Fps).map_err(|_| "`fps` is a number, \"highest\" or \"camera\"".to_string()),
        },
        _ => Err("`fps` is a number, \"highest\" or \"camera\"".into()),
    }
}

fn rates_text(m: &ModeInfo) -> String {
    let f = |x: &f32| if (x - x.round()).abs() < 0.005 { format!("{}", x.round() as u32) } else { format!("{x:.2}") };
    if m.fps.is_empty() { "rate not offered".into() } else { format!("{} fps", m.fps.iter().map(f).collect::<Vec<_>>().join("/")) }
}

fn modes_list(m: &[ModeInfo]) -> String {
    let mut parts: Vec<String> = m.iter().take(12).map(|m| format!("{}x{} {} {}", m.width, m.height, m.format, rates_text(m))).collect();
    if m.len() > 12 {
        parts.push(format!("and {} more", m.len() - 12));
    }
    parts.join("; ")
}

/// The text `camera_modes` answers with. Names are device text: marked untrusted, control characters already cut by the core.
fn modes_text(cams: &[iyakki_core_api::cameras::CameraModes], pairs: &[iyakki_core_api::cameras::StereoInfo]) -> String {
    if cams.is_empty() && pairs.is_empty() {
        return "No USB camera with modes was found (none plugged in, or you may not use this computer's cameras).".into();
    }
    let mut s = String::from("USB cameras (names are device text, untrusted):\n");
    for c in cams.iter().filter(|c| !c.modes.is_empty()) {
        s.push_str(&format!("- {} \"{}\": {}", c.camera, c.name, modes_list(&c.modes)));
        if let Some(ch) = &c.chosen {
            s.push_str(&format!(" [chosen: {}x{} {}]", ch.width, ch.height, if ch.format.is_empty() { "any format" } else { &ch.format }));
        }
        s.push('\n');
    }
    if pairs.is_empty() {
        s.push_str("No stereo pair found.");
    } else {
        s.push_str("Stereo pairs:\n");
        for p in pairs {
            let how = if p.kind == "side_by_side" { format!("one camera, both eyes side by side in {}", p.left) } else { format!("two cameras, left {} and right {}", p.left, p.right) };
            s.push_str(&format!("- {} \"{}\" ({how}; {}): {}\n", p.id, p.name, p.basis, modes_list(&p.modes)));
        }
    }
    s.trim_end().to_string()
}

#[cfg(test)]
mod waiting_tests {
    use super::*;
    use iyakki_core_api::stereo::{GuidedPhase, GuidedStatus};

    #[test]
    fn the_status_text_says_why_it_waits_the_countdown_the_time_since_the_last_good_picture_and_the_hint() {
        let s = GuidedStatus {
            phase: GuidedPhase::Running,
            target: 28,
            line: "Picture 1 of 28 - bring the whole board into view".into(),
            waiting_reason: Some("Waiting for the board: looking again in 3 s".into()),
            seconds_to_next: Some(3),
            since_good_s: Some(24),
            waiting_hint: Some("come closer, more light, flat, no glare".into()),
            ..GuidedStatus::default()
        };
        let t = guided_text(&s);
        assert!(t.contains("waiting_reason: Waiting for the board: looking again in 3 s"), "{t}");
        assert!(t.contains("seconds_to_next: 3"), "{t}");
        assert!(t.contains("24 s since the last good picture"), "{t}");
        assert!(t.contains("Hint: come closer"), "{t}");
        // nothing waits: none of it is said
        let quiet = guided_text(&GuidedStatus { phase: GuidedPhase::Running, target: 28, ..GuidedStatus::default() });
        assert!(!quiet.contains("waiting_reason") && !quiet.contains("seconds_to_next"), "{quiet}");
    }
}

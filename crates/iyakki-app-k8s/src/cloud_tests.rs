//! Launch cloud mode in K8S on the SDK (F-SDK-2100, lane A5, 2026-12-02): a card with the tenant, the image, the vault and the registry to push to; Preview shows what would be
//! applied and what blocks it; Launch asks the person once more and runs on a thread; how it goes is said on the page. Only administrators, only behind the cluster's Allow
//! changes switch, nothing is sent to the cluster before the last yes. The routes page of the old tile is not here. To remove: delete this file, its `mod` line and the code
//! marked F-SDK-2100 in lib.rs and chat_tools.rs.

use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::*;

fn host(mem: &MemK8s) -> Host<K8sApp> {
    Host::new(K8sApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(1280, 900), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn key(h: &mut Host<K8sApp>, c: char) {
    h.event(&UiEvent::Key(UiKey::Char(c)));
}

fn press(h: &mut Host<K8sApp>, k: UiKey) {
    h.event(&UiEvent::Key(k));
}

fn typed(h: &mut Host<K8sApp>, s: &str) {
    h.event(&UiEvent::Text(s.into()));
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn tap(h: &mut Host<K8sApp>, name: &str) {
    let l = h.record();
    let (x, y) = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", l.a11y().into_iter().map(|n| n.name).collect::<Vec<_>>()));
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn launched(mem: &MemK8s) -> Vec<String> {
    mem.asked().into_iter().filter(|a| a.starts_with("cloud launch")).collect()
}

/// The form open with a tenant typed (changes allowed on the chosen cluster).
fn form_with(mem: &MemK8s, tenant: &str) -> Host<K8sApp> {
    let mut h = host(mem);
    key(&mut h, 'a');
    key(&mut h, 'L');
    typed(&mut h, tenant);
    h
}

#[test]
fn launch_cloud_mode_asks_for_the_tenant_shows_the_preview_and_launches_only_after_the_last_yes() {
    let mem = MemK8s::demo();
    let mut h = form_with(&mem, "acme");
    let l = h.record();
    assert!(has_text(&l, "Launch cloud mode"), "{:?}", l.texts());
    assert!(has_text(&l, "registry.example.org/iyakki:cloud"), "the image field starts from the port's default: {:?}", l.texts());
    tap(&mut h, "Preview");
    let l = h.record();
    assert!(has_text(&l, "Tenant acme on") && has_text(&l, "Apply: namespace"), "the card says exactly what would be applied: {:?}", l.texts());
    assert!(launched(&mem).is_empty(), "nothing is sent before the last yes");
    tap(&mut h, "Launch");
    assert_eq!(launched(&mem), ["cloud launch acme"]);
    // the port answered at once: the page says how it went
    assert!(h.app.status().map(|s| s.0.as_str()).is_some_and(|t| t.contains("acme") && t.to_lowercase().contains("launched")), "{:?}", h.app.status().map(|s| s.0.as_str()));
}

#[test]
fn a_launch_that_takes_a_while_says_so_and_the_result_when_it_comes() {
    let mem = MemK8s::demo();
    mem.set_run_slow(2);
    let mut h = form_with(&mem, "acme");
    tap(&mut h, "Preview");
    tap(&mut h, "Launch");
    assert!(h.app.status().map(|s| s.0.as_str()).is_some_and(|t| t.contains("Launching")), "{:?}", h.app.status().map(|s| s.0.as_str()));
    h.event(&UiEvent::Tick);
    h.event(&UiEvent::Tick);
    h.event(&UiEvent::Tick);
    assert!(h.app.status().map(|s| s.0.as_str()).is_some_and(|t| t.to_lowercase().contains("launched")), "{:?}", h.app.status().map(|s| s.0.as_str()));
}

#[test]
fn a_launch_that_fails_says_why() {
    let mem = MemK8s::demo();
    mem.fail_next("the cluster refused the volume claim");
    let mut h = form_with(&mem, "acme");
    tap(&mut h, "Preview");
    tap(&mut h, "Launch");
    assert!(h.app.status().map(|s| s.0.as_str()).is_some_and(|t| t.contains("refused the volume claim")), "{:?}", h.app.status().map(|s| s.0.as_str()));
}

#[test]
fn what_blocks_the_launch_stays_on_the_form_in_words_and_nothing_is_launched() {
    let mem = MemK8s::demo();
    // a bad tenant name
    let mut h = form_with(&mem, "Bad Name!");
    tap(&mut h, "Preview");
    let l = h.record();
    assert!(has_text(&l, "lower case letters"), "{:?}", l.texts());
    assert!(!has_text(&l, "Apply: namespace"), "no preview of a launch that cannot go");
    // changes are not allowed on the cluster: the form says to turn them on
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    key(&mut h, 'L');
    typed(&mut h, "acme");
    tap(&mut h, "Preview");
    assert!(has_text(&h.record(), "Allow changes"), "{:?}", h.record().texts());
    assert!(launched(&mem).is_empty());
}

#[test]
fn only_an_administrator_can_open_the_form_and_a_port_without_cloud_mode_says_so() {
    let mem = MemK8s::demo();
    mem.set_admin(false);
    let mut h = host(&mem);
    key(&mut h, 'L');
    assert!(h.app.status().map(|s| s.0.as_str()).is_some_and(|t| t.contains("administrator")), "{:?}", h.app.status().map(|s| s.0.as_str()));
    assert!(!has_text(&h.record(), "Launch cloud mode?") && !has_text(&h.record(), "Tenant"));
}

#[test]
fn esc_closes_the_form_and_the_preview_without_launching() {
    let mem = MemK8s::demo();
    let mut h = form_with(&mem, "acme");
    tap(&mut h, "Preview");
    press(&mut h, UiKey::Esc);
    assert!(!has_text(&h.record(), "Apply: namespace"));
    assert!(launched(&mem).is_empty());
}

#[test]
fn the_chat_tools_preview_for_free_and_launch_after_the_persons_yes_through_the_same_checks() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    let specs = h.app.tool_specs();
    assert!(specs.iter().any(|t| t.name == "k8s_cloud_preview" && !t.ask) && specs.iter().any(|t| t.name == "k8s_cloud_launch" && t.ask));
    let p = h.app.run_tool("k8s_cloud_preview", r#"{"tenant":"acme"}"#).unwrap();
    assert!(p.contains("Tenant acme") && p.contains("Allow changes"), "the preview says what blocks it: {p}");
    assert!(h.app.run_tool("k8s_cloud_launch", r#"{"tenant":"acme"}"#).is_err(), "blocked: changes are not allowed");
    assert!(launched(&mem).is_empty());
    key(&mut h, 'a');
    let r = h.app.run_tool("k8s_cloud_launch", r#"{"tenant":"acme","vault":"remote","vault_url":"https://vault.example.org","push_to":"registry.example.org:5000/iyakki:acme"}"#).unwrap();
    assert!(r.contains("acme"), "{r}");
    assert_eq!(launched(&mem), ["cloud launch acme"]);
    assert!(h.app.run_tool("k8s_cloud_launch", r#"{"tenant":"acme","vault":"remote","vault_url":"http://insecure"}"#).is_err(), "a remote vault is https");
}

// ---- the routes of the launch (the Routes page of the older card): one line each in the form

/// The form with a tenant typed and the routes field filled (the focus walks to it with Tab).
fn form_with_routes(mem: &MemK8s, routes: &str) -> Host<K8sApp> {
    let mut h = form_with(mem, "acme");
    for _ in 0..5 {
        press(&mut h, UiKey::Tab);
    }
    typed(&mut h, routes);
    h
}

#[test]
fn routes_typed_one_to_a_line_are_shown_in_the_preview_and_go_with_the_launch() {
    let mem = MemK8s::demo();
    let mut h = form_with_routes(&mem, "app.example.org iyakki 8080\nsecure.example.org iyakki 8443 https app-cert");
    tap(&mut h, "Preview");
    let l = h.record();
    // (the card wraps a long line, so a phrase is looked for in the joined text)
    let all = l.texts().join(" ");
    assert!(all.contains("Route app.example.org to iyakki:8080 over http"), "{:?}", l.texts());
    assert!(all.contains("Route secure.example.org to iyakki:8443 over https with the certificate app-cert (a Secret)"), "{:?}", l.texts());
    tap(&mut h, "Launch");
    assert_eq!(launched(&mem), ["cloud launch acme routes=2"]);
}

#[test]
fn a_route_line_that_cannot_work_is_refused_in_words_on_the_form_and_nothing_is_previewed() {
    let mem = MemK8s::demo();
    for (line, why) in [
        ("app.example.org iyakki", "host, service and port"),
        ("app.example.org iyakki many", "port is a number"),
        ("secure.example.org iyakki 8443 https", "needs a certificate"),
        ("secure.example.org iyakki 8443 https -----BEGIN-CERTIFICATE-----", "by name"),
        ("not a host iyakki 80", "such as app.example.org"),
    ] {
        let mut h = form_with_routes(&mem, line);
        tap(&mut h, "Preview");
        let l = h.record();
        assert!(has_text(&l, why), "{line:?} should say `{why}`: {:?}", l.texts());
        assert!(!has_text(&l, "Apply: namespace"), "nothing is previewed for {line:?}");
    }
    assert!(launched(&mem).is_empty());
}

#[test]
fn a_launch_takes_twelve_routes_at_most_and_an_https_certificate_can_be_a_vault_entry() {
    let mem = MemK8s::demo();
    let many: String = (0..13).map(|i| format!("h{i}.example.org iyakki 80\n")).collect();
    let mut h = form_with_routes(&mem, &many);
    tap(&mut h, "Preview");
    assert!(has_text(&h.record(), "12 routes"), "{:?}", h.record().texts());
    let mem = MemK8s::demo();
    let mut h = form_with_routes(&mem, "secure.example.org iyakki 8443 https app-cert vault");
    tap(&mut h, "Preview");
    assert!(h.record().texts().join(" ").contains("(a vault entry)"), "{:?}", h.record().texts());
}

#[test]
fn the_launch_tool_takes_the_routes_as_lines_too() {
    let mem = MemK8s::demo();
    let mut h = host(&mem);
    key(&mut h, 'a');
    let p = h.app.run_tool("k8s_cloud_preview", r#"{"tenant":"acme","routes":"app.example.org iyakki 8080"}"#).unwrap();
    assert!(p.contains("Route app.example.org to iyakki:8080"), "{p}");
    assert!(h.app.run_tool("k8s_cloud_launch", r#"{"tenant":"acme","routes":"app.example.org iyakki"}"#).is_err(), "a bad line is refused");
    h.app.run_tool("k8s_cloud_launch", r#"{"tenant":"acme","routes":"app.example.org iyakki 8080"}"#).unwrap();
    assert_eq!(launched(&mem), ["cloud launch acme routes=1"]);
}

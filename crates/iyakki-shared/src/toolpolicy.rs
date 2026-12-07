//! The tool policy: which calls ask even in Auto mode (F-SPLIT-03, moved out of iyakki-agent so the `Tools` trait and the session grants can leave the agent).

use serde_json::Value;

/// Why a call keeps asking even in Auto mode (`None`: Auto may run it). This is the one place that list lives. Policy
/// refusals (devcluster guard, manifest linter, production read-only, file scope, credguard) are not prompts and apply
/// in every mode; browser consent tiers and the vault form are their own prompts and are not `Risk::Ask`.
pub fn hard_ask(name: &str, args: &Value) -> Option<&'static str> {
    let text = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or("").to_lowercase();
    let argv: Vec<String> = args.get("args").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_lowercase).collect()).unwrap_or_default();
    // reading the browser's graphics mode is free (the `browser_` prefix below is for site interaction)
    if name == "browser_graphics_get" {
        return None;
    }
    match name {
        "vault_request" | "screen_capture" => return Some("secrets and the screen are never released automatically"),
        // F-SDK-9950c: the Google Drive registration dialog and its removal put a secret form or a delete question on the person's screen; Auto mode never approves them
        "google_drive_registration_request" | "google_drive_registration_remove" => return Some("the Google Drive registration values are secrets the person types or removes on their own screen, so these always ask and Auto mode never approves them"),
        // F-SDK-9950g: the same for the Google service account keys: the key form, the switch and the delete question are the person's own
        "google_service_account_add" | "google_service_account_switch" | "google_service_account_remove" => return Some("a Google service account key is a secret the person types, switches or deletes on their own screen, so these always ask and Auto mode never approves them"),
        "camera_photo" | "camera_record_start" | "camera_passport" => return Some("the camera is private: it always asks (Allow for 5 minutes at most)"),
        "camera_recording_set" if text("mode") != "off" && text("mode") != "" => return Some("turning a camera's recording on always asks, with what is stored, where and for how long on the card"),
        "camera_export" => return Some("exporting recorded pictures (the copies are not encrypted) always asks"),
        "camera_motion_set" if text("mode") != "off" && text("mode") != "" => return Some("turning on motion watching of a camera always asks, with what is analysed, what is stored and that a red sign shows"),
        "disks_unlock" | "disks_lock" => return Some("unlocking and locking encrypted drives always asks; the password is typed on the screen, never given to the assistant"),
        "ssh_tunnel_add" | "ssh_tunnel_edit" | "ssh_tunnel_enable" | "ssh_tunnel_disable" | "ssh_tunnel_delete" => return Some("changing SSH tunnels (who can reach what through this device) always asks"),
        "ssh_login" => return Some("opening a login to another computer always asks, with the connection on the card; the person types in the session, the assistant cannot"),
        "domain_route_add" | "domain_route_remove" | "domains_listener_set" => return Some("changing domain names, the listener and its firewall opening decides who can reach services on this device, so it always asks"),
        "updates_settings_set" => return Some("how often this computer contacts update servers is a privacy choice, so changing it always asks"),
        "updates_bundle_open" => return Some("opening a system update file unpacks software that is meant to be installed on this computer, so it always asks"),
        "updates_bundle_fetch" => return Some("downloading a system update contacts the address given and unpacks software that is meant to be installed on this computer, so it always asks"),
        "updates_check_now" => return Some("looking for updates contacts other computers (the store sources and the system update list), so it always asks"),
        "k8s_apply_yaml" => return Some("applying a manifest changes a cluster, so it always asks, with every object on the card"),
        "k8s_change" => return Some("restarting, scaling, deleting or cordoning in a cluster changes it, so it always asks, with what will happen and on which cluster on the card"),
        "share_folder" | "share_create" | "share_start" | "share_stop" | "share_delete" | "share_publish" | "share_package_drop" => return Some("sharing a folder makes files reachable from the network, so changing shares always asks, with who can open it on the card"),
        "browser_graphics_set" => return Some("changing how the browser draws can freeze the computer when it starts, so it always asks"),
        "dictation_wording_set" => return Some("switching on correcting your dictated words with the assistant can send what you say to the chat model, so it always asks"),
        "router_set" | "router_run" | "router_strategy_set" | "router_strategy_add" | "router_strategy_remove" => return Some("the router decides which model sees your work and how much it may spend, so changing it, starting a run, its strategy or a strategy script always asks, and Auto mode never approves it"),
        "machine_show" | "machine_host" => return Some("showing another computer on this one drives it with this keyboard and mouse, and letting a computer see and drive this screen decides who can watch and type on it, so both always ask, with the computer's name and fingerprint on the card, and Auto mode never approves them"),
        "fleet_pair" | "fleet_leave" | "fleet_assign" | "fleet_receive" | "fleet_work" | "work_assign" | "work_cancel" | "work_card" | "work_role" | "work_suggest" | "work_policy" | "work_plan_accept" => return Some("pairing computers, leaving a group, sending work to another computer and accepting work from one decide who can reach this computer and what runs on it, so they always ask, and Auto mode never approves them"),
        "work_namespace" if text("action") == "make" => return Some("making the namespace that fleet jobs run in sets limits and a service account in this computer's cluster, so it always asks, and Auto mode never approves it"),
        "work_limits" if text("action") == "set" => return Some("the limits of fleet work (the fleet's cost cap, quiet hours) decide how much money and how many hours work may use, so changing them always asks, and Auto mode never approves it"),
        // the kill switch ON is never refused to a person (it only stops work); switching it OFF starts work again
        "work_kill" if args.get("on").and_then(Value::as_bool) == Some(false) => return Some("switching the fleet work kill switch off hands out work again, so it always asks, and Auto mode never approves it"),
        "remote_mode_set" if text("scope") == "machine" => return Some("the machine's default remote client mode decides how every browser that has no choice of its own sees this computer, so it always asks, on a card of its own, and a session grant never covers it"),
        "remote_frame_download" => return Some("saving a file from the web into your Downloads folder always asks, and a session grant never covers it"),
        "remote_frame_allow_host" => return Some("letting frames fetch a private or local host opens this computer's own network to a browser anywhere, so it always asks, and a session grant never covers it"),
        "app_money_limit_set" => return Some("changing how much money an app may spend decides what can be paid for without you, so it always asks, and a spoken yes never approves it"),
        // switching these ON widens who can reach this computer or what a program may do with the account; text found in a page, a file or a
        // message must never be able to do that in Auto mode (switching them off stays easy)
        "devmode_api_scope_set" | "core_contract_switch" | "core_contract_scope_set" | "relay_switch" | "webpush_public_name" | "relay_approve_computer" | "ui_socket_set" | "media_server_set" | "connect_client_enable" | "firewall_vpn_local_set" if args.get("on").and_then(Value::as_bool) != Some(false) => return Some("granting a program's access, opening the media server, letting a client connect and counting a VPN as the local network widen who can reach this computer, so they always ask"),
        // F-IDE-39: widening what Hands-off answers (the workspace's secrets and namespace) is the person's choice; switching on always asks
        "handsoff_set" if args.get("on").and_then(Value::as_bool) != Some(false) => return Some("what Hands-off may answer without a card (the workspace's secrets and its namespace) is the person's security choice, so switching it on or changing it always asks on the device, and Auto mode never approves it"),
        "trusted_computer" | "patch_grant" if args.get("on").and_then(Value::as_bool) != Some(false) => return Some("letting a paired computer act on this device without asking (every approval answered yes by itself, or patching without asking) is the person's security choice, so switching it on always asks on the device, and Auto mode never approves it"),
        "linuxapp_image" | "image_build" | "image_builder_set" | "linuxapp_pod_start" | "linuxapp_pod_stop" => return Some("building an image, or starting a pod, from files the assistant has not seen runs their commands on this computer, so it always asks, with what goes in on the card"),
        "linux_sandbox_create" | "linux_sandbox_delete" => return Some("making a sandbox downloads from the internet and deleting one removes its files for good, so both always ask"),
        "linux_network_set" => return Some("changing how a Linux sandbox reaches the network always asks, with the new rules on the card"),
        "linux_devices_set" => return Some("giving a Linux sandbox the sound card or the graphics card's render nodes lets its programs use that hardware, so it always asks, with the choice on the card"),
        "secureboot_enroll" => return Some("this writes Secure Boot keys into the firmware, which decide what the computer may start, and it cannot be undone from the running system, so it always asks, with the firmware state on the card, and Auto mode never approves it"),
        "install_bios" => return Some("installing with legacy BIOS boot writes the disk's first sector and a partition table entry next to another system, so it always asks, with the plan on the card, and Auto mode never approves it"),
        "install_shrink" => return Some("shrinking a partition of another system changes its file system and its partition table and a fault or a power cut can damage it, so it always asks, with the plan on the card, and Auto mode never approves it"),
        "install_to_disk" => return Some("installing IYAKKI on a disk erases everything on that disk, so it always asks, with the plan on the card, then the drive's name and size typed again, and Auto mode never approves it"),
        "build_volume_make" => return Some("making the build volume writes a large file under the data folder, mounts a file system and changes where the dev cluster keeps its storage, so it always asks, with the size on the card"),
        "build_volume_grow" => return Some("making the build volume larger extends a large image file under the data folder and grows a mounted file system, so it always asks, with the new size on the card"),
        "startup_disk_register" | "startup_disk_set" => return Some("this writes the firmware's boot variables (IYAKKI's own entry, the boot order or the one-time next start), which decide what the computer starts, so it always asks"),
        "kube_dev_scope" if args.get("on").and_then(Value::as_bool) != Some(false) => return Some("letting a paired computer change things on this device's cluster is the person's security choice, so it always asks, and a spoken yes never approves it"),
        "layer_rollback" => return Some("taking a layer of the system back to an earlier record removes the patch that brought the newer program, so it always asks, with the layer, the version and the commit on the card, and a spoken yes never approves it"),
        "kube_dev_decide" => return Some("answering a request of a paired computer (make its cluster namespace, reveal a Secret, delete a namespace) is the person's choice, so it always asks, and a spoken yes never approves it"),
        "k8s_run" => return Some("a command that changes the cluster of this device (and shows what a developer namespace holds) is the person's choice, so it asks every time with the command on the card, and a spoken yes never approves it"),
        "kube_share_start" => return Some("opening a folder of a developer volume to other computers is the person's choice, so it asks every time with the folder on the card, and a spoken yes never approves it"),
        "pod_tls_create" | "pod_tls_rotate" => return Some("the certificates between the domain listener and a pod decide who may talk to that pod, so creating and rotating them always asks"),
        "cloud_mode_set" if text("mode") != "off" => return Some("cloud mode decides how sign-in and the domain listener behave, so turning it on or to automatic always asks"),
        "backup_restore" | "backup_create" => return Some("restoring replaces your data from a file (it can carry skills and settings), and an unencrypted backup copies everything out in plain text, so both always ask, with the file and the areas on the card"),
        "voice_session_settings_set" => return Some("letting a spoken yes approve actions changes who can make this computer act (a TV or a passer-by could say it), so it always asks, and a spoken yes never approves it"),
        "voice_cloud_stream_set" if args.get("on").and_then(Value::as_bool) != Some(false) => return Some("sending your microphone sound to a cloud machine lets your voice leave this device, so it always asks, and a spoken yes never approves it"),
        "voice_assistant_set" => return Some("turning My IYAKKI on or changing its microphone settings decides when this computer listens, so it always asks, and a spoken yes never approves it"),
        "this_computer_set_sharing" | "this_computer_copy_from" | "this_computer_reset" => return Some("changing which settings belong to this computer, copying another computer's settings here, or resetting them always asks"),
        "lemonade_compute_set" => return Some("moving Lemonade between the GPU and the CPU restarts it, so it always asks"),
        "hardware_firmware_install" => return Some("installing hardware firmware needs the person's own acceptance of the vendors' licences, so it always asks, with the files and licences on the card"),
        "hardware_drivers_install" => return Some("installing optional kernel drivers downloads code the kernel will load, so it always asks, with the list and the download address on the card"),
        "assistant_memory_forget" => return Some("forgetting what the assistant remembers of earlier work cannot be undone, so it always asks, with what goes on the card"),
        "history_forget" => return Some("forgetting what the assistant remembers of earlier work cannot be undone, so it always asks, with what goes on the card"),
        "keyless_enable" | "keyless_choose" => return Some("agreeing to send what you write to a free service without an account (and choosing its model) decides which company sees your work, so it always asks, with the card on screen, and Auto mode never approves it"),
        "quick_uninstall" => return Some("removing a Quick install item (it can delete data) always asks, with what goes and what stays on the card"),
        "gemini_set" | "gemini_consent_revoke" => return Some("Google Gemini sends audio and text to Google when it is used, so changing it and taking the consent back always ask, with what is sent on the card; the assistant can never give the consent"),
        "gemini_voice_set" => return Some("the Gemini voice assistant (EXPERIMENTAL) sends the open microphone to Google during a session, so turning it on and changing its key and limits always ask, and a spoken yes never approves it; the assistant can never give the consent or type the key"),
        "model_options_set" | "provider_models_fetch" | "models_check" => return Some("changing a model's request options, contacting a provider with the person's key and spending the person's rate limit on test requests always ask"),
        "object_storage_install" | "object_storage_remove" => return Some("installing or removing object storage (it pulls an image, and removing can delete data) always asks"),
        "rag_graph_entities_set" | "rag_graph_entities_build" => return Some("sending your documents' text to a model to find names is a choice about your data, so the setting and every run always ask, with the model and how much text goes on the card"),
        "deploy_team_host" => return Some("publishing a team's model host as a cluster Service follows the team's deploy rules and always asks, with the Service on the card"),
        "ollama_install" => return Some("installing Ollama in the cluster, or moving the host Ollama into it (it pulls an image and copies models), always asks"),
        "rag_refresh_schedule" => return Some("reading your kept web pages again by itself uses the web while nobody is looking, so choosing it always asks, with the collection and the interval on the card"),
        "rag_rerank_set" => return Some("choosing how found passages are ordered always asks"),
        "rag_sources_add_folder" => return Some("adding a folder to the documents reads many files into the index, so it always asks, with the folder and the file count on the card"),
        "message_e2ee_set" | "message_verify" | "message_keys_export" | "message_keys_import" => return Some("trusting another device of an encrypted account, or moving the keys that read your encrypted messages, always asks; the passphrase is typed on the screen, never given to the assistant"),
        "desktop_widgets_set" if args.get("stock_bar").and_then(Value::as_bool) == Some(true) || args.get("symbols").is_some() => return Some("the stock bar sends the watch list's symbols to Finnhub with the person's own key, so turning it on or changing the list always asks"),
        "alexa_set" if args.get("enabled").and_then(Value::as_bool) != Some(false) => return Some("making Amazon's voice assistant available decides whether your voice may leave this computer, so switching it on always asks"),
        "camera_listen" if args.get("action").and_then(Value::as_str) != Some("stop") => return Some("playing a camera's microphone aloud always asks"),
        "message_send" => return Some("sending a message to another person or service always asks, with the text on the card"),
        "message_mirror_set" => return Some("copying messages from your rooms into the INBOX changes what this computer keeps about you, so it always asks"),
        "shared_vault_provider_set" => return Some("choosing which cryptography keeps the shared vault always asks"),
        "git_clone_repo" | "ide_workspace_add" => return Some("cloning a repository and adding an AI IDE workspace always ask"),
        "git_stage" | "git_unstage" | "git_commit" => return Some("staging, unstaging and committing changes of a repository always ask, with the files and the message on the card"),
        "git_push_work" => return Some("pushing leaves this computer, so it always asks, with the host, the branch, the number of commits and the key on the card"),
        "bluetooth_forget" => return Some("forgetting a Bluetooth device removes its keys, so it must be paired again: it always asks"),
        "bluetooth_pair" | "bluetooth_pair_answer" => return Some("pairing a Bluetooth device needs the person at the device, so it always asks"),
        "vpn_add" | "vpn_enable" | "vpn_disable" | "vpn_delete" => return Some("changing VPN profiles (which traffic leaves this device, and where) always asks"),
        "store_install" => return Some("installing anything from the store always asks"),
        "store_add_licence" => return Some("adding a licence unlocks a paid app on this device, so it always asks"),
        "store_source_add" | "store_source_set" | "store_trust_key" => return Some("adding, switching and removing catalogs and trusting a publisher key decide where software comes from and who is believed, so they always ask"),
        "store_update" | "store_remove" | "store_rollback" | "store_data_restore" | "store_data_migrate" | "app_remove" | "app_data_delete" | "app_data_limit" | "app_data_migrate" => return Some("updating, removing, rolling back, putting back, moving and deleting the data of installed apps always asks"),
        // F-SDK-2469: setting up or upgrading the cluster downloads and installs a system service; never covered by a session grant
        "install_cli_from_file" => return Some("installing a program from a file you name is accepting its licence, so it always asks, with the file, its SHA-256 and the licence on the card"),
        "cluster_setup" | "cluster_upgrade" => return Some("setting up or upgrading the container cluster installs a system service from the internet, so it always asks, with the plan on the card"),
        "tile_install_dev" => return Some("adding an unsigned app to the launcher always asks"),
        "app_bump_version" => return Some("changing a version number and the change log always asks"),
        "store_publish" => return Some("publishing to a store shares your work with everyone who uses it, so it always asks"),
        "platform_deploy" | "platform_upgrade" | "platform_remove" => return Some("deploying, upgrading and removing platform services in a cluster always asks"),
        "browser_package_install" | "browser_package_remove" => return Some("installing or removing the full web engine changes the system and always asks, with its size and permissions on the card"),
        "browser_proxy_set" => return Some("sending the browser's pages through a proxy lets that proxy see which sites you visit, so it always asks"),
        "driver_install" => return Some("changing drivers and firmware changes the whole machine, so it always asks"),
        "k8s_delete" | "k8s_teardown" | "k8s_registry_cleanup" | "calendar_delete" | "alarm_delete" | "study_plan_delete" | "study_plan_calendar_remove" | "quiz_delete" | "remove_cli" | "cluster_stop" => return Some("destructive actions always ask"),
        "flow_publish" | "flow_rollback" | "flow_apply_to_runs" => return Some("publishing a flow, rolling it back and changing running tasks always ask"),
        "radio_trust_certificate" => return Some("trusting a server certificate always asks, with the host and fingerprint on the card"),
        "media_playlist_delete" => return Some("deleting a playlist always asks"),
        "radio_remove" | "radio_forget_certificate" => return Some("removing a station or forgetting a trusted certificate changes the person's own list, so it always asks"),
        "flow_delete" | "flow_drop_version" => return Some("deleting a flow or dropping a version always asks"),
        "webhook_public" => return Some("letting a webhook take requests from outside the local network always asks"),
        "webhook_enable" => return Some("switching a webhook on opens a way for programs on the network to start a flow, so it always asks"),
        "flow_prune_history" => return Some("removing old runs from the history always asks, with the list shown first"),
        "flow_set_heal_policy" if text("mode") != "off" => return Some("giving the agent more say over fixes always asks"),
        "http_request" if text("method") == "delete" => return Some("destructive actions always ask"),
        "job_start" => {
            // the same rules as run_command, applied to every command of the line
            return match args.get("command").and_then(Value::as_str) {
                Some(line) => hard_ask_line(line),
                None => hard_ask_argv(&args.get("argv").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect::<Vec<_>>()).unwrap_or_default()),
            };
        }
        _ => {}
    }
    if name.starts_with("mcp__") || name.starts_with("utcp__") || name.starts_with("pkg_") {
        return Some("outside tools always ask");
    }
    if name.contains("vault") || name.contains("credential") || name.contains("secret") || name.starts_with("browser_") {
        return Some("credentials and site interaction always ask");
    }
    if name == "run_command" {
        let prog = text("program");
        let prog = prog.rsplit('/').next().unwrap_or("");
        if matches!(prog, "ssh" | "scp" | "sftp") {
            return Some("connecting to another machine always asks");
        }
        let verbs = ["delete", "rm", "rmi", "prune", "kill", "uninstall", "destroy", "purge", "drain"];
        let destructive = matches!(prog, "rm" | "rmdir" | "shred" | "dd" | "mkfs" | "chmod" | "chown" | "mv" | "sudo" | "su") || argv.iter().any(|a| verbs.contains(&a.as_str()) || a == "--all" || a == "--force" || a == "-rf" || a == "-fr");
        if destructive {
            return Some("destructive commands always ask");
        }
        if argv.iter().any(|a| a.starts_with('/') || a.starts_with('~') || a.split('/').any(|p| p == "..") || a.contains("=/") || a.contains("=~")) {
            return Some("anything outside the workspace always asks");
        }
    }
    None
}

/// Why starting this shell line always asks, even in Auto: the same list `run_command` keeps (destructive programs and verbs,
/// anything outside the workspace), applied to every command of the line. The line is cut at `;`, `&`, `|`, newlines and brackets that are
/// NOT in quotes (text in quotes is data: an awk program with a regex and pipes is one argument), at a `$(` or a backtick even inside double
/// quotes (they run), and what a shell is told to run (`sh -c "..."`, `eval`) is checked as a line of its own.
pub fn hard_ask_line(line: &str) -> Option<&'static str> {
    hard_ask_line_at(line, 0)
}

fn hard_ask_line_at(line: &str, depth: u8) -> Option<&'static str> {
    if depth > 4 {
        return Some("a command inside a command inside a command always asks");
    }
    for part in split_line(line) {
        let words = split_command(&part);
        let mut it = words.iter().skip_while(|w| w.contains('=') && !w.starts_with('/') && !w.starts_with('-'));
        let Some(prog) = it.next() else { continue };
        let args: Vec<String> = it.cloned().collect();
        if let Some(why) = hard_ask("run_command", &serde_json::json!({"program": prog, "args": args})) {
            return Some(why);
        }
        let base = prog.rsplit('/').next().unwrap_or(prog);
        if matches!(base, "sh" | "bash" | "zsh" | "dash" | "ksh") {
            if let Some(i) = args.iter().position(|a| a.starts_with('-') && !a.starts_with("--") && a.contains('c')) {
                if let Some(payload) = args.get(i + 1) {
                    if let Some(why) = hard_ask_line_at(payload, depth + 1) {
                        return Some(why);
                    }
                }
            }
        } else if base == "eval" {
            if let Some(why) = hard_ask_line_at(&args.join(" "), depth + 1) {
                return Some(why);
            }
        }
    }
    None
}

/// The commands of a shell line: cut at the separators outside quotes, and at `$(` and a backtick wherever they are but inside single quotes.
fn split_line(line: &str) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let (mut parts, mut cur, mut q) = (Vec::new(), String::new(), None::<char>);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match q {
            Some('\'') => {
                cur.push(c);
                if c == '\'' {
                    q = None;
                }
            }
            Some(_) => {
                if c == '"' {
                    q = None;
                    cur.push(c);
                } else if c == '`' || (c == '$' && next == Some('(')) {
                    // it runs: cut here and treat the rest as unquoted (more is checked, never less)
                    parts.push(std::mem::take(&mut cur));
                    q = None;
                    if c == '$' {
                        i += 1;
                    }
                } else {
                    cur.push(c);
                }
            }
            None => match c {
                '\'' | '"' => {
                    q = Some(c);
                    cur.push(c);
                }
                ';' | '&' | '|' | '\n' | '(' | ')' | '`' => parts.push(std::mem::take(&mut cur)),
                '$' if next == Some('(') => {
                    parts.push(std::mem::take(&mut cur));
                    i += 1;
                }
                _ => cur.push(c),
            },
        }
        i += 1;
    }
    parts.push(cur);
    parts
}

/// What a workspace has set aside for Hands-off (the fully automatic approval mode): the names of the secrets the agent of this workspace
/// may use without a card. Kept with the workspace, chosen by the person beforehand; an empty list answers none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HandsOffScope {
    pub secrets: Vec<String>,
    /// The workspace's own namespace (F-IDE-39), the only one in which teardown and delete are answered; empty: none is, the cards ask.
    pub namespace: String,
}

/// Hands-off answers a card that Auto would still ask only for: teardown and delete in the workspace's own namespace (the k8s tools are confined
/// there by the tool itself and refuse protected namespaces), a secret the workspace preselected, and the file verbs (`rm`, `rmdir`, `mv`,
/// `chmod`) on paths inside the workspace. Everything else, including every other secret, anything outside the workspace, `sudo`, `ssh`,
/// a shell told to run something and publishing, keeps asking.
pub fn hands_off_answers(name: &str, args: &Value, scope: &HandsOffScope) -> bool {
    if matches!(name, "k8s_teardown" | "k8s_delete") {
        // F-IDE-39: only in the namespace the workspace set aside (no namespace set aside: no answer). A namespace the card names (`confirm` of a
        // teardown, `namespace` of a delete) must be exactly that one; the tool itself also refuses protected namespaces. To remove: drop this check.
        if scope.namespace.is_empty() {
            return false;
        }
        let named = ["confirm", "namespace"].iter().filter_map(|k| args.get(*k).and_then(Value::as_str)).collect::<Vec<_>>();
        return named.iter().all(|n| *n == scope.namespace);
    }
    if name.contains("vault") || name.contains("credential") || name.contains("secret") {
        let named = ["name", "secret", "key"].iter().find_map(|k| args.get(*k).and_then(Value::as_str)).unwrap_or("");
        return !named.is_empty() && scope.secrets.iter().any(|s| s == named);
    }
    match name {
        "job_start" => match args.get("command").and_then(Value::as_str) {
            Some(line) => hands_off_line_ok(line),
            None => false,
        },
        "run_command" => {
            let prog = args.get("program").and_then(Value::as_str).unwrap_or("");
            let rest: Vec<String> = args.get("args").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
            hands_off_part_ok(prog, &rest)
        }
        _ => false,
    }
}

fn hands_off_line_ok(line: &str) -> bool {
    for part in split_line(line) {
        let words = split_command(&part);
        let mut it = words.iter().skip_while(|w| w.contains('=') && !w.starts_with('/') && !w.starts_with('-'));
        let Some(prog) = it.next() else { continue };
        let args: Vec<String> = it.cloned().collect();
        if !hands_off_part_ok(prog, &args) {
            return false;
        }
    }
    true
}

/// One command: fine when it does not ask at all, or when it is a file verb on contained paths.
fn hands_off_part_ok(prog: &str, args: &[String]) -> bool {
    let base = prog.rsplit('/').next().unwrap_or(prog);
    if matches!(base, "sh" | "bash" | "zsh" | "dash" | "ksh" | "eval") {
        return false;
    }
    if hard_ask("run_command", &serde_json::json!({"program": prog, "args": args})).is_none() {
        return true;
    }
    if !matches!(base, "rm" | "rmdir" | "mv" | "chmod") {
        return false;
    }
    let mut skip_mode = base == "chmod";
    for a in args {
        if a.starts_with("--") {
            return false;
        }
        if a.starts_with('-') {
            continue;
        }
        if skip_mode {
            skip_mode = false;
            continue;
        }
        let bad = a.is_empty() || a.starts_with('/') || a.starts_with('~') || a.contains("..") || a.contains('$') || a.contains('=') || matches!(a.as_str(), "." | "*" | "./" | "./*") || a.starts_with(".git") || a.contains("/.git");
        if bad {
            return false;
        }
    }
    true
}

/// The same check for a program with arguments.
pub fn hard_ask_argv(argv: &[String]) -> Option<&'static str> {
    let prog = argv.first()?;
    hard_ask("run_command", &serde_json::json!({"program": prog, "args": argv.iter().skip(1).collect::<Vec<_>>()}))
}

fn split_command(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut q, mut any) = (Vec::new(), String::new(), None::<char>, false);
    for c in s.chars() {
        match (q, c) {
            (Some(x), c) if c == x => q = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                q = Some(c);
                any = true;
            }
            (None, c) if c.is_whitespace() => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            (None, c) => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[cfg(test)]
mod line_tests {
    use super::hard_ask_line;

    #[test]
    fn quoted_text_is_data_so_an_awk_program_with_a_regex_and_pipes_does_not_ask() {
        // found on the Lenovo 2026-12-02: the line was cut at the `|` and `(` inside the quotes and a piece that began with `/` looked like a program
        // outside the workspace, so a read-only awk over FEATURES.md asked a card even in Auto
        assert!(hard_ask_line(r#"awk -F'|' '$2 ~ /F-SDK-/ && ($3 ~ /BOARD|PDF|TALES/) { split($7,a,"/"); print $2 }' FEATURES.md"#).is_none());
        assert!(hard_ask_line("grep -n 'fn a(b) | c; d' crates/x/src/lib.rs").is_none());
        // the read-only lines the Lenovo's agent asked a card for (2026-12-02)
        assert_eq!(hard_ask_line("git diff FEATURES.md | head -80; echo ====; git diff --stat; echo ====; which cargo rcargo"), None);
        assert_eq!(hard_ask_line("wc -l crates/iyakki-app-board/src/*.rs"), None);
        assert!(hard_ask_line(r#"echo "a; b | c (d)" && wc -l FEATURES.md"#).is_none());
    }

    #[test]
    fn what_a_shell_or_a_substitution_would_run_still_asks_even_inside_quotes() {
        assert!(hard_ask_line(r#"bash -c "rm -rf build""#).is_some());
        assert!(hard_ask_line("sh -c 'cat /etc/passwd'").is_some(), "outside the workspace");
        assert!(hard_ask_line(r#"echo "$(rm x)""#).is_some());
        assert!(hard_ask_line("echo \"`rm x`\"").is_some());
        assert!(hard_ask_line("make; rm -rf build").is_some());
        assert!(hard_ask_line("echo hi && sudo apt install x").is_some());
        assert!(hard_ask_line("cat /etc/passwd").is_some());
        assert!(hard_ask_line("A=1 rm file").is_some());
    }
}

#[cfg(test)]
mod hands_off_tests {
    use super::{hands_off_answers, HandsOffScope};
    use serde_json::json;

    fn scope() -> HandsOffScope {
        HandsOffScope { secrets: vec!["store-token-src2".into(), "gitea-deploy-key".into()], namespace: "shop-dev".into() }
    }

    #[test]
    fn teardown_and_delete_answer_only_in_the_namespace_the_workspace_set_aside() {
        // F-IDE-39: the scope names the namespace; a card for another namespace, or a workspace with none set aside, keeps asking
        assert!(hands_off_answers("k8s_teardown", &json!({"confirm": "shop-dev"}), &scope()));
        assert!(hands_off_answers("k8s_delete", &json!({"kind": "pods", "name": "x", "namespace": "shop-dev"}), &scope()));
        assert!(!hands_off_answers("k8s_teardown", &json!({"confirm": "other-dev"}), &scope()), "another namespace asks");
        assert!(!hands_off_answers("k8s_delete", &json!({"kind": "pods", "namespace": "kube-system"}), &scope()), "a protected namespace asks");
        assert!(!hands_off_answers("k8s_teardown", &json!({"confirm": "shop-dev"}), &HandsOffScope { namespace: String::new(), ..scope() }), "no namespace set aside, no answer");
    }

    #[test]
    fn changing_hands_off_itself_is_never_answered_and_always_asks_when_it_switches_on() {
        for on in [true, false] {
            assert!(!hands_off_answers("handsoff_set", &json!({"on": on, "secrets": ["gitea-deploy-key"]}), &scope()), "an agent never widens its own scope");
        }
        assert!(crate::toolpolicy::hard_ask("handsoff_set", &json!({"on": true})).is_some(), "Auto never approves switching it on");
        assert!(crate::toolpolicy::hard_ask("handsoff_set", &json!({"on": false})).is_none(), "switching off stays easy");
    }

    #[test]
    fn teardown_and_delete_of_the_workspace_namespace_are_answered() {
        // the k8s tools are confined to the workspace's own namespace by the tool, so Hands-off may answer them
        assert!(hands_off_answers("k8s_teardown", &json!({}), &scope()));
        assert!(hands_off_answers("k8s_delete", &json!({"kind": "pods", "name": "x"}), &scope()));
        // the registry clean-up and everything else off the list keep asking
        assert!(!hands_off_answers("k8s_registry_cleanup", &json!({}), &scope()));
        assert!(!hands_off_answers("driver_install", &json!({}), &scope()));
        assert!(!hands_off_answers("flow_delete", &json!({"id": "f1"}), &scope()));
    }

    #[test]
    fn only_the_secrets_the_workspace_preselected_are_answered() {
        assert!(hands_off_answers("vault_use", &json!({"name": "gitea-deploy-key"}), &scope()));
        assert!(hands_off_answers("credential_use", &json!({"secret": "store-token-src2"}), &scope()));
        assert!(!hands_off_answers("vault_use", &json!({"name": "bank-password"}), &scope()), "a secret nobody preselected still asks");
        assert!(!hands_off_answers("vault_use", &json!({}), &scope()), "no name, no answer");
        assert!(!hands_off_answers("vault_use", &json!({"name": "gitea-deploy-key"}), &HandsOffScope::default()), "a workspace with no list answers none");
    }

    #[test]
    fn deleting_inside_the_workspace_is_answered_and_outside_it_is_not() {
        for cmd in ["rm -rf target/tmp", "rm build/old.o", "mv a.txt b.txt", "chmod +x scripts/run.sh"] {
            assert!(hands_off_answers("job_start", &json!({"command": cmd}), &scope()), "{cmd}");
        }
        for cmd in ["rm -rf /", "rm -rf ~", "rm ../other", "rm -rf .", "rm -rf *", "rm -rf .git", "rm /etc/hosts", "sudo rm x", "rm a; rm /tmp/x", "bash -c 'rm -rf /'", "ssh host rm x", "cat /etc/passwd"] {
            assert!(!hands_off_answers("job_start", &json!({"command": cmd}), &scope()), "{cmd}");
        }
    }
}

# Vault tokens: the assistant uses a secret without ever holding it (plan)

Status: DESIGN ONLY (2026-12-11). Nothing in this document is built. Owner request (2026-12-11): "I like to give all including vault in
Hands-off. The model cannot access directly; it can inject a special template token using the vault name, on the API header or body; the
tool will replace it with the actual value. In testing, automation, monitoring, I need to fill keys from the vault for checking."
Decision record: `D-VAULT-TOKENS-1211` in `docs/development/ALPHA-8-DECISIONS.md`. Rows: `F-VAULT-12` to `F-VAULT-18` (all planned, 0/0).

## 0. What exists today (not repeated here)

* `F-VAULT-05`: the `vault_request` tool. The person types a secret into a masked form; the assistant only learns the name
  (`crates/iyakki-shared/src/secretreq.rs`, `crates/iyakki-agent/src/agent.rs` `vault_request`). A chat input guard (`iyakki-credguard`)
  catches a credential typed into the chat. `hard_ask` lists `vault_request` as never released automatically
  (`crates/iyakki-shared/src/toolpolicy.rs` line 17).
* The vault: `LocalVault` (`crates/iyakki-shared/src/vault.rs`: `get`, `set`, `unlock`, `lock`, `set_enabled`), the provider-backed
  `Secrets::resolve(reference, user_vault)` (the one place a reference such as `vault:team/web/aws-key` becomes a value), entry names
  accepted by `valid_entry_name` (folders with `/` allowed). `F-VAULT-04`: a key file unlocks the SYSTEM vault unattended; a person's own
  vault opens only with their password.
* `D-HANDSOFF-2` (ALPHA-8-DECISIONS.md line ~676): per-workspace Hands-off boxes behind an Allow card that names the grants;
  `handsoff_boxes_set` is a hard ask; `HandsOffScope { secrets, namespace }` and `HandsOffBoxes` in `toolpolicy.rs`;
  `strategy::never_preapprovable` is the list nothing may pre-approve; `strategy::answers` ties them together.
* The assistant's HTTP/API tool: `http_request` (`crates/iyakki-agent/src/agent.rs`: definition near line 598 with `risk: Risk::Ask,
  untrusted: true`; description text near line 706; execution near line 1489). It takes `url`, `method`, `headers`, `body`, checks
  `p.allows_host(host)`, calls `self.upstream.request(...)` and returns `HTTP <status>` plus the first 64 KiB of the body run through
  `iyakki_proxy::sanitize`. The upstream transport never follows a redirect (`max_redirects(0)` in `crates/iyakki-proxy/src/lib.rs`), so a
  3xx comes back as a result and the model must ask again. `web_fetch`/`fetch_url` (`webtools.rs`) are GET readers with no headers or
  credentials and stay token-free. The tool log (`crates/iyakki-agent/src/toollog.rs`) records the address, never header values.
* The proxy path for sandboxed runs: `Delivery::ProxyInject { host }` (`crates/iyakki-agent/src/sandbox/spec.rs`) is refused today by
  `NoInjector` ("injecting a secret at the proxy is not wired yet: deliver it as a file", `sandbox/exec.rs` line 52); `iyakki-proxy`
  `HostPolicy.inject_headers` adds headers per host from an environment variable.
* Flows already take `{{secret.NAME}}` in header, credential and environment fields only, removed from every log and output
  (`F-FLOW-03`, `crates/iyakki-flow/src/expr.rs` `eval_part`).

The new thing is the missing middle: a way for the MODEL to name a secret in an API call, with the CORE putting the value in, and a binding
of each secret to the hosts it may go to.

## 1. Token syntax and where it is accepted

* Syntax: `{{vault:NAME}}`, where NAME is a vault entry name (`valid_entry_name`; folders such as `cloud/github/token` work). One optional
  filter: `{{vault:NAME|b64}}` (standard base64 of the value, for `Authorization: Basic ...`). No whitespace inside, so a parser, a defuser and
  a scrubber all agree on the exact text. Anything that does not match exactly is plain text and is sent as written.
* The model is told in the tool description: "to use a stored secret write `{{vault:NAME}}` where the value goes; you never see the value;
  names you may use are listed by `vault_tokens`". It never asks the person for the value.
* Flows keep `{{secret.NAME}}` (F-FLOW-03). Both spellings go to the SAME resolver and the SAME binding check (section 5); the flow spelling is
  not removed.
* Accepted in (first slice): the `http_request` tool only. Inside it: header VALUES, the URL query, the URL path (only for a bound host), and
  the body. Never in: the scheme, host, port or user-info of the URL (`iyakki_sec::url_host` already refuses `@` in the authority), header
  NAMES, the method.
* Later rows: browser form-fill (`browser_type`, row g) and the CLI tool's environment (`run_command` env, row g, through the proxy
  injection so the process never holds the value). Everything else (`write_file`, chat text, `web_fetch`, MCP/UTCP tools, an external agent's
  own shell) never substitutes: the token stays plain text there and the tool says so.
* Encoding of the inserted value follows the place: header value raw (a value with CR, LF or another control character is refused, which
  closes header injection); URL query and path percent-encoded; body by the request's `Content-Type`: JSON string escaping for
  `application/json`, URL-encoding for `application/x-www-form-urlencoded`, raw otherwise. A test with a value holding `"`, `\`, `&`, `=`,
  `+`, a space and a newline covers each place.
* Size and count caps: at most 8 distinct tokens in one call, value length at most 8 KiB, name at most 160 characters.

## 2. Where substitution happens (the core, at the call, never logged)

* One new shared module `crates/iyakki-shared/src/vaulttoken.rs` (rule: one shared kernel-access module, no per-tile copies). It holds the
  parser, the substituter, the scrubber, the defuser and a `TokenVault` trait (`names`, `bound_hosts`, `value`) so everything is tested over
  a fake vault first. The real implementation sits in `crates/iyakki-agent` and reads through `Secrets::resolve`.
* The call path: model writes the call, the approval or policy layer decides (the card shows tokens, section 4), and only then the
  `http_request` arm in `agent.rs` (near line 1489) runs: parse tokens, check each against the binding (section 3), resolve values into a
  `Zeroizing<String>` kept in the call's stack frame, build the request, send, scrub the result, drop the values. The substituted request
  never leaves that function. The UI process, the model, the transcript, the tool-call record, `ToolLog`, the approval card, the audit line and
  every `Debug` or error text only ever see the token form: the request type passed down gets a hand-written `Debug` that prints token names,
  and transport errors that quote the URL or a header are built from the token form.
* What the model, the transcript and the record hold is exactly what the model wrote (`{{vault:NAME}}`). `describe` and `preview` (near
  agent.rs lines 706 and 730) already print the address, header NAMES and body size; they print the unsubstituted text and never the value.
* Scrubbing the result (before the model, the log or the person's chat sees it): the response status line, every header the tool ever
  returns, the body (scrubbed BEFORE the 64 KiB cut, so a value split by the cut cannot slip through), and every error text. Forms of the
  value that are replaced by `{{vault:NAME}}`: plain; percent-encoded (upper and lower hex, `+` for space); base64 (standard and URL-safe,
  padded and unpadded, all three byte alignments because a value inside a longer string encodes differently); JSON-escaped; HTML-escaped; hex.
  Order matters: first DEFUSE every `{{vault:` that arrived from outside (below), then scrub, so the only live-looking tokens in a result are
  the ones the core wrote.
* Echoes: an API that echoes the request (a debug endpoint, an error that quotes the header) is covered by the scrub. A server that returns
  the value in a form the scrubber does not know (rot13, split in halves, a hash) is NOT covered; the binding (section 3) is the primary
  control and the scrub is the second layer. This is stated plainly in the card text of "any host" and in the plan's residual risks.
* Redirects: the upstream already returns a 3xx without following it and the tool returns status and body only. This stays a pinned rule: the
  transport used for token calls must have `max_redirects(0)` (test in section 7), and if a later change returns headers (`Location`), they
  are scrubbed and the `Location` is shown as text; the model may issue a NEW call to the new address, which is checked against the binding
  again. A redirect to a different host therefore never carries the secret.
* Error messages: a refusal names the entry and the host in words and never a value; a transport error ("connection refused to
  https://host/path?key={{vault:x}}") is built from the token form of the URL.
* Tokens that arrive from outside (prompt-injection guard). Only a string the MODEL wrote in the arguments of its own tool call is a
  request. Text from a page, a file, a search result, an MCP/UTCP reply, a retrieved document or an `http_request` response is DEFUSED at
  ingest: `{{vault:` becomes `{ {vault:` (a zero-width-free visible break) so it cannot be copied back as a live token (the same idea as the RAG
  defusing of `F-RAG-11`). If, in spite of that, a call carries a token whose exact text also occurs in an untrusted result of the same
  chat, the call is refused with "this secret token came from a web page or tool result, not from you" and no card is offered for it. A page
  that contains a token is never substituted by anything, because substitution only runs over the model's call arguments.

## 3. Exfiltration safeguard: a secret goes only where the person bound it

* Each entry has a binding (owner's choice 2026-12-11: "vault can be restricted to sites and domains, host IP or range"): one or more
  RULES, each of one of four kinds, each optionally with a port or port list and a scheme:
  1. a domain `example.com`: matches that name AND its subdomains (`api.example.com`); the exact-host form `=api.example.com` matches only that
     host; a plain host name is the same as the exact form when the person picks "this host only" on the card;
  2. a single host name (exact);
  3. a single IP address, v4 or v6;
  4. a CIDR range, v4 or v6 (`10.0.0.0/24`, `fd00::/8`).
  Scheme: https by default. Plain http is allowed only for an IP or range rule that the person marks as a LAB NETWORK, behind a hard card that
  says "the value will cross the network unencrypted"; a domain rule is https only, always. Port: default 443 (80 for a lab http rule); a rule
  may list ports (`8443,9443`); any other port does not match.
  Stored beside the entry's existing `enabled` flag so it moves with the vault, sealed with it (row b checks the vault file format for room;
  if there is none, a sealed side file under the same key slots). Per person; the common (system) vault has its own.
* Normalising before any comparison: the host comes from `iyakki_sec::url_host` (which already refuses `@` in the authority, so
  `https://good.com@evil.com/` has no host and is refused rather than read as `good.com`; the new test pins this and also the forms
  `https://evil.com\@good.com`, `https://good.com:443@evil.com` and `https://good.com%40evil.com`); lower-case; one trailing dot removed
  (`example.com.` is `example.com`); IDN converted to punycode and compared in that form; IP literals parsed by the standard parser, so
  `0x7f.1`, `2130706433`, `[::ffff:127.0.0.1]` are read as what they are, never as names; a zone id (`fe80::1%eth0`) is refused.
* How a target is matched (in the core, at the call, in this order):
  1. Name rules: the URL host (a name) must match a domain or host rule, with scheme and port. The connection is then made to THAT name and the
     connected IP is checked as in step 3; the request is sent on that connection only (the connection is pinned to the resolved address, so a
     second DNS answer cannot swap the target between check and send; the existing pinned-address transport `send_pinned` in `iyakki-proxy` is
     the model).
  2. IP rules: the URL host is an IP literal; it must be inside a single-IP or CIDR rule, scheme and port matching. A name never matches an
     IP or range rule by being resolved into it: to use a secret with a name that points into a private range, the person binds the name AND
     the range.
  3. After name resolution, the connected IP is compared again: if a domain or host rule matched but the address is loopback, private
     (10/8, 172.16/12, 192.168/16, fc00::/7), link-local (169.254/16, fe80::/10), unspecified, multicast or an IPv4-mapped form of any of these,
     the request is refused UNLESS the person also holds an IP or range rule that contains that address (DNS rebinding: `good.example.com`
     answering 127.0.0.1 or 169.254.169.254 gets nothing). An IP or range rule is compared with the connected IP, not with the text.
  4. The `p.allows_host(host)` account rule still passes (the binding can only NARROW, never widen, what the account may reach).
  A token in the path, the query, a header or the body all follow the same match; there is no separate rule for the path.
* Redirects: none is followed with the secret. The token transport never follows a redirect (`max_redirects(0)`); the 3xx comes back as a
  result and a new call to the new address is matched afresh. A redirect target that is ANOTHER bound target (a second rule of the same entry,
  or an entry bound to both) is still not followed with the value from the first call: the model issues a new call, which is checked on its own.
* Wildcard limits: no bare `*`, no `*` in the middle, no `*.com` or other public-suffix domain rule (the card refuses a domain that is a public
  suffix), no `0.0.0.0/0` or `::/0`, no CIDR shorter than /8 (v4) or /16 (v6) unless the 'any host' choice below is used; a range wider than
  /16 (v4) shows a plain warning on the card with the number of addresses. A rule that would match every host is the 'any host' option and only
  that.
* The person-readable list, Settings, Vault page: per entry one line per rule in plain words ("api.github.com and its subdomains, https",
  "only 10.0.0.5, port 8443, https", "the range 10.0.0.0/24, lab network, plain http (not encrypted)"), with Remove and `Bind another`; the
  card text uses the same wording. Chat tool `vault_tokens` returns these lines.
* An unbound host with a token: nothing is sent and nothing is substituted. The model gets a plain-words result ("the secret `github-token`
  is not allowed to go to api.example.com; the person has been asked") and the person gets a card: "The assistant wants to send
  `github-token` to api.example.com. Allow this host for this secret?" with `Allow this host` and `No`. It is a hard ask (the person at the
  screen); Hands-off and Auto never answer it (`never_preapprovable` gets the tool `vault_bind` and the bind card). A prompt-injected model
  can at most put up a card naming the host in plain words; at most 3 such cards per chat.
* Option `any host` per entry: its own card (red text: "this secret can then be sent to any website the assistant can reach, and a page
  that tricks the assistant could send it away"), hard ask, never pre-approvable, never implied by Hands-off 'all entries' (section 4), shown
  on the Settings page as a warning chip. Even then https only and the scrub still apply.
* The binding may be offered early: `vault_request` gets an optional `host` argument that the form shows next to the masked field ("use with
  api.github.com"), confirmed by the person's own button press, so most entries are bound in the same step that stores them.
* Chat tools (everything reachable by chat): `vault_tokens` (safe: lists only entries that are token-ready, name plus bound hosts plus whether
  the vault is locked; never a value; an entry with no binding and not ticked is not listed so the model learns no more names than needed),
  `vault_bind` (hard ask: add a host; the card is the answer), `vault_unbind` (ask: removing narrows), `vault_uses` (safe: the audit list of
  section 6 for one entry). There is no tool that returns a value, and none will be added.

## 4. Hands-off and the other modes

* Today's box 'named secrets' (`HandsOffScope.secrets: Vec<String>`) becomes 'secrets': `HandsOffSecrets { names: Vec<String>, all: bool }`.
  The person ticks named entries; 'all entries' is one explicit separate tick (the owner asked for it) and means "every entry, including
  ones added later, for bound hosts only". Ticking sits behind the Allow card that names exactly what is granted (`handsoff_boxes_set`
  is already a hard ask); the card for 'all' says in words that every secret in the vault, present and future, may be put into requests to
  the hosts each one is bound to, and that nothing else changes (no reading, no new hosts).
* With Hands-off on: an `http_request` whose tokens are all ticked (or 'all') and whose hosts are all bound needs no card for the secret
  part. A call with tokens is a hard ask by rule (new line in `hard_ask`: "uses a stored secret") so Auto and Manual keep asking, and
  Hands-off answers it only through `hands_off_answers` with the check above; the tool's own binding check still runs, so a policy mistake
  cannot send a secret to an unbound host.
* Manual and Auto modes: an unticked entry asks once per chat: the card names the entry and the host ("send `github-token` to
  api.github.com"), answered with the existing per-chat grant (`crates/iyakki-shared/src/grants.rs`, `scope_of`/`describe` get a case that
  reads `vault:NAME to HOST`), so the same pair is not asked twice in that chat. A different host or entry asks again.
* Still never pre-approvable by any box, mode or grant (each goes into `never_preapprovable` or stays there): reading a value back or showing it,
  exporting the vault, vault unlock or master change, creating or changing an entry (`vault_request`), changing a binding (`vault_bind`,
  'any host'), deleting an entry, anything that returns a value to the model, the owner-level trust switches already listed.
* Vault locked: the call is refused BEFORE anything is sent, in words: "The vault is locked. Unlock it at the screen, then ask me again."
  Hands-off cannot unlock it (vault unlock stays on the never list); the chat shows the same line as a normal result, no retry loop, no
  partial request. A person's own vault locks when they sign out; the system vault may be open through its key file (`F-VAULT-04`).
* Bug found while reading (KI-9103): `toolpolicy::hands_off_answers` (line ~350) answers ANY tool whose name contains `vault`, `credential`
  or `secret` when a `name`, `secret` or `key` argument equals a ticked name, and `strategy::answers` only consults `never_preapprovable`, which
  does not list `vault_request`. So with an entry ticked, a `vault_request` for that same name (a request to type a new value over it) is
  answered by Hands-off. The person still types the value, so no secret leaks, but it contradicts D-HANDSOFF-2 ("creating or changing entries"
  never pre-approved). The new design removes the broad name match: Hands-off answers `http_request` calls with tokens, and nothing else
  through the secrets box.

## 5. Testing, automation, monitoring

* Saved requests (a flow's http node, a monitor, a test run) use the same tokens: `{{vault:NAME}}` in the saved definition, or the existing
  `{{secret.NAME}}`; the stored definition holds only the token. The flow engine's resolver (`iyakki-flow` `SecretFn`, supplied by the host)
  is routed through the shared module so the binding check and the scrub are the same code (row f). Today the flow secret is limited to header,
  credential and environment fields; the first change adds URL query and body only where an http node is bound to its host, after reading
  the node code in that row.
* At 03:00 with the vault locked: the run does not start the call, ends with the status `blocked` and the reason "needs the vault entry NAME,
  the vault is locked" on the flow's run row and on the monitor's line, raises one notification (not one per retry), and counts as a failure
  for the monitor (a monitor must never report green without checking). Nothing is silently skipped. The flow's missed-run rule (`F-FLOW-08`)
  can run it again when the vault is next unlocked, as a person's choice per flow. For unattended jobs the owner may keep the entry in the
  SYSTEM vault (`F-VAULT-04` key file); that is the supported unattended route and is said so on the flow's page.
* A flow run is not a chat: Hands-off ticks do not apply; a saved flow carries its own pre-approval, given when the person saves or
  publishes it (the existing publish card lists the entries and hosts the flow uses, so publishing is the person's yes for those pairs).
* Test machines and CI-style checks use a fake vault (the trait in section 2) so no test touches a real secret.

## 6. Audit

* One audit line per substitution: time, user, entry name, host, tool, chat or flow id, result (`sent`, `refused: unbound host`,
  `refused: vault locked`, `refused: token from a page`, HTTP status), never a value, never the path or query (the host only). It goes to the
  tamper-evident account audit log (not the 3-day `ToolLog`, which keeps its own address-only line with the tokens in it).
* Settings, Vault page: per entry a "Where this secret was used" list (last 100: time, host, tool, chat or flow, result) and the binding
  (hosts, any-host chip), with `Bind a host`, `Remove`. The list reads the audit by entry name; a fake audit backs the first version. The chat
  tool `vault_uses` returns the same list.
* Counting: a per-chat and per-day count per entry is shown on the page; a sudden burst (more than 30 uses in a minute) raises a notification.

## 7. Tests (written first, red, then green; all over the fake vault and a fake upstream)

Parser and scrubber (row a, module `vaulttoken`):
* `a_token_names_an_entry_and_only_exact_text_is_a_token`
* `the_value_goes_into_a_header_a_query_a_path_and_a_json_body_with_the_right_encoding`
* `a_value_with_a_newline_in_a_header_is_refused`
* `the_scrub_replaces_the_plain_url_encoded_base64_and_json_escaped_value_and_nothing_else`
* `the_scrub_catches_base64_at_every_alignment_and_a_value_cut_by_the_size_limit`
* `defusing_breaks_a_token_that_came_from_a_page_and_keeps_the_ones_the_core_wrote`
* `a_token_that_also_occurs_in_an_untrusted_result_is_not_substituted`

Binding and card (row b):
* `a_token_to_an_unbound_host_is_refused_in_words_and_nothing_is_sent`
* `a_token_to_an_unbound_host_puts_up_a_bind_card_and_hands_off_never_answers_it`
* `the_userinfo_trick_good_com_at_evil_com_is_refused_and_never_read_as_good_com`
* `a_domain_rule_matches_subdomains_and_the_exact_form_matches_only_that_host`
* `trailing_dots_case_and_punycode_are_normalised_before_matching`
* `a_domain_that_resolves_to_127_0_0_1_or_169_254_169_254_is_refused_unless_a_range_is_also_bound` (DNS rebinding)
* `ip_literal_tricks_hex_decimal_and_mapped_forms_are_read_as_ip_addresses`
* `cidr_edge_addresses_first_last_one_before_and_one_after_for_v4_and_v6`
* `ipv6_single_address_and_range_rules_match_and_a_zone_id_is_refused`
* `a_port_mismatch_does_not_match_and_a_port_list_matches_each_listed_port`
* `plain_http_is_refused_for_a_domain_and_needs_the_lab_network_hard_card_for_an_ip_or_range`
* `a_bare_star_a_public_suffix_and_a_zero_range_are_refused_as_rules`
* `a_redirect_to_another_bound_host_is_not_followed_and_drops_the_secret`
* `the_vault_page_lists_each_rule_in_plain_words`
* `any_host_needs_its_own_card_and_is_not_implied_by_all_entries`

HTTP tool (row c):
* `the_value_never_appears_in_the_transcript_the_tool_call_record_the_tool_log_the_audit_line_or_the_card`
* `the_value_never_appears_in_any_captured_log_error_or_result_plain_url_encoded_base64_or_json_escaped` (a capturing logger around the whole call, a fake server that echoes the request every way)
* `a_redirect_to_another_host_is_not_followed_and_the_secret_is_not_sent_there`
* `the_token_transport_never_follows_a_redirect` (pins `max_redirects(0)`)
* `a_page_that_contains_a_token_is_not_substituted_and_a_call_copying_it_is_refused`
* `a_locked_vault_refuses_before_sending_and_says_so`
* `the_tool_never_returns_a_value_to_the_model_by_any_route`

Hands-off (row d):
* `hands_off_answers_a_ticked_entry_on_a_bound_host_and_asks_for_an_unticked_one`
* `all_entries_covers_added_entries_but_only_for_bound_hosts`
* `hands_off_never_answers_vault_request_unlock_export_bind_or_delete` (the KI-9103 case)
* `manual_and_auto_ask_once_per_chat_for_an_entry_and_host_pair`

Audit and page (row e): `one_audit_line_per_substitution_with_no_value`, `the_vault_page_lists_where_a_secret_was_used`.
Automation (row f): `a_saved_request_with_a_token_runs_with_the_value_and_logs_only_the_token`, `a_locked_vault_at_run_time_blocks_the_run_loudly_and_a_monitor_counts_it_as_failed`.

## 8. Rollout (rows, all planned 0/0 today)

| Row | Piece | Chat tool |
| --- | --- | --- |
| F-VAULT-12 (a) | token parser, substituter, scrubber, defuser in `iyakki-shared::vaulttoken` over a fake vault | none: library code; `vault_tokens` arrives with (b) |
| F-VAULT-13 (b) | host binding store, bind and any-host cards, `vault_request` host argument | `vault_tokens`, `vault_bind`, `vault_unbind` |
| F-VAULT-14 (c) | `http_request` takes tokens (header, query, path, body), scrub of the result, locked-vault refusal, redirect pin | the existing `http_request`; a short note in its description |
| F-VAULT-15 (d) | Hands-off 'secrets' box with named entries and 'all entries'; Manual/Auto per-chat grant; KI-9103 fix | `handsoff_boxes_set` (existing, extended) |
| F-VAULT-16 (e) | audit line per substitution and the Settings, Vault page 'where used' | `vault_uses` |
| F-VAULT-17 (f) | flows, monitors and tests use tokens; blocked-run status when the vault is locked | the existing flow tools (`flow_run_status` shows the reason) |
| F-VAULT-18 (g) | browser form-fill token (origin-bound, never echoed) and CLI environment through the proxy `Injector` | `browser_type` and `run_command` (existing); reason for no new tool: same tools, same cards |

Order: a, then b and c together (c is useless unbound), then d, then e, then f, then g. Build only after the 02:00 gate and the freeze rules
allow it. Slice 1 (a to c) is what the owner can try first: bind one entry, call one API.

## 9. Residual risks (said plainly)

A bound host the person trusted can still misuse a secret it receives (that is what binding means). A malicious page can still talk the model
into calling a BOUND host with a bound secret in a way that does something the person did not want (for example a write call); the hard ask for
destructive methods and the usual approval cards stay. The scrub is a second layer and does not know every transformation of a value. External
agents' own shells (Claude Code and the like) are outside this mechanism; they get no tokens. Secrets in a URL path or query can land in the
remote server's logs, so the tool description tells the model to prefer a header.

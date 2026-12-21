# Sign in with Google for the Gemini card (plan)

Status: PLAN only, no code (2026-12-16). Rows F-GSI-01..08, known issue KI-24800.
Today the Settings, Models card "Google Gemini (experimental, optional)" (`iyakki-app-settings-models`, provider code, `docs/GEMINI-PROVIDER.md`) takes only an API key. The owner wants a "Sign in with Google" button like the Claude Code and GitHub Copilot cards.

Sources read (official Google pages only): "OAuth 2.0 for TV and Limited-Input Device Applications" and "OAuth 2.0 for iOS and Desktop Apps" (developers.google.com/identity/protocols/oauth2), "Authentication with OAuth quickstart" for the Gemini API (aistudio.google.com/docs/oauth). Points marked VERIFY could not be confirmed from an official page in this pass and must be checked by the owner or the first implementer before the row is started.

## What Google supports

1. **Device authorization flow ("TVs and limited input devices").** Endpoints `https://oauth2.googleapis.com/device/code` and `/token`; the screen shows a short code and the address `google.com/device`; the person finishes on any other device; we poll. This is the pleasant fit for the "device-code card". BUT Google lists the only scopes allowed in this flow: `openid`, `email`, `profile`, `drive.appdata`, `drive.file`, `youtube`, `youtube.readonly`. **No Generative Language scope is allowed**, so a device-flow token cannot call `generativelanguage.googleapis.com`. The device flow is therefore NOT usable for Gemini. (It could only show the account email; that is not worth a flow.)
2. **Loopback flow for desktop apps (OAuth client type "Desktop app").** The app opens the system or embedded browser at Google's consent page and listens on `http://127.0.0.1:<random port>`; PKCE (S256) is mandatory in practice; `state` against forgery; custom schemes and copy-paste (OOB) are gone. Any scope may be requested. Desktop clients are public clients: the downloaded client JSON contains a "secret" that Google itself says is not confidential; PKCE is the safeguard. Refresh tokens are always issued to installed apps.
3. **Scopes accepted by the Gemini API with OAuth** (Gemini API OAuth quickstart): `https://www.googleapis.com/auth/generative-language.retriever` and `https://www.googleapis.com/auth/cloud-platform`. Other scopes such as `generative-language.tuning` are not named there (VERIFY before use). The quickstart sends `Authorization: Bearer <token>` plus `x-goog-user-project: <project id>`; the Generative Language API must be enabled in that project. Google calls the quickstart "simplified, for testing"; production needs its own review.
4. **Consent screen and verification.** External user type; while "Testing" only listed test users (up to 100) can sign in and Google shows an "unverified app" warning. VERIFY: refresh tokens of apps in Testing status expire after 7 days. Public use of sensitive scopes needs Google's app verification (privacy policy URL, domain, demo video, possibly a security assessment for restricted scopes; `cloud-platform` is the broad one and is the harder to justify; prefer `generative-language.retriever` only if it is enough for `generateContent` and audio calls, which must be tested with a real account by the owner: VERIFY).
5. **Quota and cost follow the project, not the person.** With `x-goog-user-project`, calls are counted against the Cloud project named, and the caller needs permission on it (serviceusage.services.use). So with ONE shared IYAKKI client and project, every user would need access to, or be billed against, our project; that is not acceptable and not what "sign in with my account" suggests. The free-tier numbers of the API-key route (AI Studio keys sit in an auto-created project) are not the same thing as the numbers under OAuth; the per-person quota under OAuth depends on which project is named. VERIFY with a real account; do not promise numbers on the card.
6. **Gemini CLI "Login with Google"** uses Google's own embedded client and the Code Assist backend (not the public Generative Language API), for Code Assist for individuals / AI Pro / Ultra. Google's FAQ (as found by search, not read in full) says Gemini CLI and Code Assist extensions stop serving the individual, AI Pro and AI Ultra tiers from 2026-06-18, with Standard or Enterprise editions or an API key as the way forward; free individual use was never for Workspace accounts or minors. We must not copy that route: the client ID is Google's, its terms bind that product, and it is closed to third parties.
7. **Refresh and revocation.** Refresh with `grant_type=refresh_token` at `/token` (client secret optional for Desktop). Access tokens live about an hour. Google caps refresh tokens per client and person (old ones stop working), so store one and reuse it. Revocation: POST `https://oauth2.googleapis.com/revoke?token=...`; revoking removes the grant for the whole project's clients, and takes effect after a delay. A person can also revoke at myaccount.google.com, so the next refresh may answer `invalid_grant`: that is a normal "signed out" state, not an error loop.

## Options

| Option | Works for Gemini API | Needs from owner | Verdict |
|---|---|---|---|
| A. Device-code card | No (scope not allowed) | - | Rejected |
| B. Loopback flow, one IYAKKI-registered Desktop client, our project | Yes | Cloud project, consent screen, verification for public use; quota/billing of every user lands on our project | Only for a small tester group, never as the default |
| C. Loopback flow, the person (or admin) enters their OWN client ID (and project id) once; IYAKKI does the sign-in | Yes | Nothing for the project owner; each person makes a project (same steps as the quickstart) | Safe, honest, but heavy for ordinary people |
| D. Portal-hosted web client with a server-side callback (our relay/portal page) | Yes | Web client, server secret, verification, a server we run | Rejected for now: puts a secret and a hop in the middle; against the in-house and local-first rules |
| E. Keep the API key only, make the key easier (button opens aistudio.google.com/apikey, paste) | Yes | Nothing | Always stays as the default path |

## Recommended path

Phase 1: option C plus the card layout of option B, in this order. (1) The Gemini card gets "Sign in with Google" next to the key field; it needs a client ID. The client ID is read from a setting `gemini.oauth_client_id` (an admin or the person pastes it; the project id too, since the quota header needs it) or from a release-built default if the owner registers one. (2) With no client ID the button is disabled with the reason "No Google client registered; see the guide" and the key field stays the way in. (3) The flow is loopback + PKCE in the core, opened in the person's browser (the embedded Browser tile or the default one). (4) After the owner's own tests with a test-user account show that the retriever scope is enough, decide whether to apply for verification so a built-in client can ship (option B for everyone). Until then the feature stays EXPERIMENTAL and off by default, like the rest of the Gemini card.

The key route is never removed. Sign-in and key are two sources of the same credential; one is chosen on the card (`auth: key | google`).

## What the owner must do outside the repo

1. Create (or pick) a Google Cloud project; enable "Generative Language API".
2. Google Auth platform: configure the consent screen, user type External, app name "IYAKKI", support email, logo; add test users (the owner and testers).
3. Create an OAuth client of type "Desktop app"; keep the client ID in the release settings (never the JSON file in the repo; the "secret" in it is public by Google's rules but still not committed, we do not need it with PKCE; if token exchange insists on it, VERIFY and keep it in the build host's private settings).
4. Decide the scopes to put on the consent screen: `generative-language.retriever` first; `cloud-platform` only if the first is not enough (needs the stronger review).
5. Try one `generateContent` and one audio request by hand with a test user's token (curl with `Authorization: Bearer` and `x-goog-user-project`) and write down the result and the rate limits seen; this settles the VERIFY items above.
6. For public use: privacy policy page, domain, verification submission, and a decision who pays for the shared project's quota (or choose option C for good).
7. Words for the consent card (legal-neutral): the owner approves the text that says what Google receives (same list as GEMINI-PROVIDER.md) and that the Google account's own terms and the free/paid terms apply.

## Security design

* **Tokens only in the system vault** (`F-VAULT-20` rule): refresh token and access token are vault items named `gemini.oauth.refresh` and `gemini.oauth.access`. Never in `gemini.json`, settings, environment, logs, audit lines, error texts or chat tool results; the existing redaction learns both token shapes and the authorization `code`.
* **Consent card names Google.** "Sign in with Google: IYAKKI will open Google's sign-in page. After you agree, this computer keeps a token in the vault and sends your messages and recordings to Google when Gemini is chosen." No is preselected. The existing "Send audio and text to Google?" consent stays a second, separate yes; sign-in does not imply it.
* **Loopback hygiene.** Bind 127.0.0.1 on a random port, accept ONE request on the exact path, check `state` (constant-time), shut the listener after the first answer or after 5 minutes, answer a plain "You can close this tab" page with no tokens in it, never log the query string. PKCE verifier from the system RNG, kept in memory only.
* **Device-code card, if ever used.** For a head-less computer (no browser on the machine) the loopback flow cannot finish; the card then says so and offers the key route. (The device code card with code and address shown on the screen is NOT possible for Gemini scopes; the card text must not pretend otherwise.) If Google later allows a Generative Language scope in the device flow, the same card gets the code and the address `google.com/device` large on screen: that is the only change.
* **Refresh in the core.** The core refreshes about 2 minutes before expiry and on a 401, once, under a lock so two callers never refresh together; the shell and apps never see a token (everything-through-the-core rule). `invalid_grant` -> state `signed out (Google ended the session)`, token items deleted, a toast, no retry loop.
* **Sign-out** deletes both vault items, then calls `/revoke` best effort (offline: the local delete still happens and the card says "removed here; revoke at myaccount.google.com/permissions if Google could not be reached"). Revoke warns that Google ends the grant for the project's other clients too.
* **Account name.** Only when the `email`/`profile` scope was granted do we show the account email (read from the ID token claims, not an extra call); otherwise "Signed in with Google" without a name. We ask `openid email` only if the owner approves; the minimum is the one Gemini scope.
* **Audit lines** (names only): `gemini.signin.start`, `.ok` (scope names, no account address), `.denied`, `.refresh_failed`, `.signout` (with `revoked=true|false`). No tokens, codes, or addresses of the loopback.
* **Policy gate.** An admin policy key `gemini.signin` (allow / deny; default deny until the owner enables) and the existing "cloud providers off" policy block the button and the tools. A person under a managed account cannot be forced to sign in.
* **Settings and tools.** Starting sign-in and signing out ask for approval; the assistant can read the state (signed in or not, scope names, expiry time) but can never start the consent or give the yes (same rule as `gemini_consent`).

## UI

Settings, Models, Gemini card (an SDK panel in `iyakki-app-settings-models`): below the key field a button row `Sign in with Google` / `Sign out`, and a line `Signed in as <email>` or `Signed in with Google` or `Not signed in`. While waiting: a small card "Finish in your browser. Waiting for Google..." with Cancel and the 5-minute countdown. If both a key and a sign-in exist, a two-choice row `Use: key | Google account`. Errors in plain words (denied, unverified app and not a test user, expired, offline, no browser).

## Chat tools (with approvals)

| Tool | Asks | Does |
|---|---|---|
| `gemini_signin_status` | no | state, auth source, scope names, expiry; no tokens |
| `gemini_signin_start` | yes (card names Google) | opens the browser flow; the person finishes at Google |
| `gemini_signout` | yes | delete + revoke |
| `gemini_auth_use` | yes | switch `key` / `google` |

No tool can supply a client ID secret, a token, or the consent yes.

## Test plan (no real Google call in unit tests)

* A fake OAuth server in the test crate (loopback HTTP) implementing `/o/oauth2/v2/auth` (redirects to the listener with code and state), `/token` (code with verifier check, refresh, `invalid_grant`, `slow_down`), `/revoke`, and a fake Generative Language endpoint that requires `Authorization: Bearer` and `x-goog-user-project`.
* Tests first (TDD rule): PKCE challenge matches the RFC 7636 vector; wrong `state` is refused; listener closes after one request and after the timeout; a second request to the port gets nothing; tokens land in the vault fake and nowhere else (scan settings, logs, audit and tool results for the token strings); refresh happens before expiry, once under concurrent calls; 401 triggers one refresh then one retry; `invalid_grant` clears the state; sign-out revokes and clears, and clears even when revoke fails; denied scope; missing client ID disables the button; policy deny blocks button and tools; a recorded request has the bearer header and never the key header; the chat tools ask and the assistant cannot give consent.
* Panel tests with the in-memory port fake; shell adapter test with the fake server; app-check passes.
* One manual device check by the owner with a test-user account (the real Google calls live only there), recorded in the row's Manual column; never automated and never in the gate.

## Rows

F-GSI-01 token store and refresh in the core; F-GSI-02 loopback flow with PKCE; F-GSI-03 Gemini provider uses bearer + project header; F-GSI-04 card and button; F-GSI-05 chat tools; F-GSI-06 policy gate and audit lines; F-GSI-07 fake OAuth server and tests; F-GSI-08 owner registration guide and verification decision (docs). All planned, 0/0.

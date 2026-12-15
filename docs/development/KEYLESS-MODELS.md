# Keyless "try it" model services (lane K, alpha.14)

Owner request 2026-12-03: let a new person try the assistant at once, with no key, over two free OpenAI-compatible services:
the Kilo AI Gateway (free models) and OVHcloud AI Endpoints (anonymous tier). Everything below the Sources heading was
read from the providers' own pages on **2026-12-03**; nothing is from memory.

## Sources (verified 2026-12-03)

### Kilo AI Gateway

| What | Verified text / result | Page |
|---|---|---|
| Base URL | `https://ai-gateway.kilo.ai/api/v1` (the docs' example client and the `chat/completions` curl use it) | https://kilo.ai/docs/gateway/authentication , https://kilo.ai/docs/gateway/models-and-providers |
| Anonymous use | "The gateway allows unauthenticated access for free models only." Free models are those whose id ends in `:free`; anonymous callers are identified by IP address. | https://kilo.ai/docs/gateway/authentication |
| Limit | Anonymous requests are "subject to rate limiting (200 requests per hour per IP)". | https://kilo.ai/docs/gateway/authentication |
| Models list | `GET https://ai-gateway.kilo.ai/api/v1/models`, "No authentication is required." | https://kilo.ai/docs/gateway/models-and-providers |
| Live check | A plain `GET /models` with no header answered 200 with 465 models, 9 of them with ids ending `:free`; each entry carries `isFree` and **`mayTrainOnYourPrompts`** (true for the first free model). One `POST /chat/completions` with no key and a `:free` model answered 200. | run from this machine, 2026-12-03 |
| Terms | The terms do not mention free models or anonymous use. They say the services need an account for "most features" (section 3(B)), grant Kilo a licence to use Customer Data "to provide and improve the Services" (7(A)), forbid scrapers and other automatic devices that collect data from the Services (5(C)(vi)) and offer the gateway API for "programmatic access" (1(A)). | https://kilo.ai/terms |
| Caveat | The page https://kilo.ai/landing/free-models says free models "do not need an API key or credit card" but also that access "requires only a free Kilo account"; it says "hosted promotions can end" and that availability can change. The two Kilo pages disagree on the account; the gateway page and the live check agree with no key. | https://kilo.ai/landing/free-models |

Reading: no-key use of the free models is documented and works. The terms do not forbid it, but they are written for account
holders, free models may train on prompts (the catalogue says so per model) and the service can end the promotion. So it is
offered as a **try-it**, off by default, never as the built-in default. Implemented.

### OVHcloud AI Endpoints

| What | Verified text / result | Page |
|---|---|---|
| Base URL | `https://oai.endpoints.kepler.ai.cloud.ovh.net/v1` (OVHcloud's own Responses API guide and catalogue use it; the docs say the LLM APIs "are compatible with the OpenAI specifications") | https://docs.ovhcloud.com/en/guides/public-cloud/ai-machine-learning/ai-endpoints-responses-api , https://www.ovhcloud.com/en-ca/public-cloud/ai-endpoints/catalog/ |
| Anonymous use and limit | "Anonymous: 2 requests per minute, per IP and per model." Authenticated: 400 per minute per project and model. "If you exceed this limit, a 429 error code will be returned." | https://docs.ovhcloud.com/en/guides/public-cloud/ai-machine-learning/ai-endpoints-capabilities (last updated 2026-02-03) |
| Key wording | The same page also says users "need to provide an API access key in each request" for secure access; the anonymous tier is listed beside it. | same page |
| Data | "Data is not stored or shared during or after model use"; infrastructure hosted in Europe. Usage metrics are per model: calls and tokens. | same page |
| Live check | `GET /v1/models` with no header answered 200 (33 models: chat, speech, embeddings, image; OpenAI-style `{"object":"list","data":[...]}`). One `POST /v1/chat/completions` with `gpt-oss-20b` and no key answered 200. The answer carried `ratelimit-limit`, `ratelimit-remaining`, `ratelimit-reset` and `retry-after` headers (exposed to browsers). | run from this machine, 2026-12-03 |
| Terms | No text about anonymous use, automated use or "not for production" was found on the capabilities page (the fetch read the first 200000 of 247000 characters). Not found is not the same as allowed: see "What the lead must read". | same page |

Reading: no-key use is documented and works at 2 requests a minute per IP and model. The models list holds non-chat models
(speech, embeddings, image, guard): the client keeps only ids that are not obviously those kinds (see "Model filter"). Implemented.

Neither provider was refused. Open points for the lead are at the end.

## Design

* **Off by default.** No service is contacted, not even for the models list, until the person has agreed to that service.
* **Where.** Settings > Models gets a section "Try without a key". Providers are defined in code beside the other provider data
  (`iyakki-agent::keylessmodels::SERVICES`, the same `Upstream` transport as `ProviderClient`; no new HTTP mechanism). The app
  layer never does network I/O: the Settings page and the chat tools call a core facet.
* **Consent card** (per person, per service), in words: the prompt and the conversation leave this computer and go to
  `<service>`; no account is used; the limit is shared by everyone behind the same IP address (`<verified numbers>`); the service
  may log them (Kilo: some free models may use them for training); do not send secrets or personal data; at the limit the
  assistant says so and when to retry, it does not switch to another service. Consent is stored per person and can be withdrawn
  at once (withdraw = nothing more is sent).
* **Audit** one line per use: `keyless.use <service> <model>` and `keyless.consent|withdraw|choose <service>`; never prompt
  or answer text.
* **Limits client-side.** A sliding window per service (Kilo 200 per hour, per service) or per service and model (OVH 2 per
  minute), with a margin of none: when the window is full the call is refused before sending, in words, with the seconds to
  wait. A 429 from the service is said in words (with its `Retry-After` when given, else the window's wait) and starts a
  cool-down so a retry loop cannot hammer it. No retry, no fallback to another service.
* **Model filter.** Kilo: ids ending `:free` only. OVH: the id list minus ids that are speech, embedding, image or guard models
  (`whisper`, `tts`, `embedding`, `bge`, `stable-diffusion`, `guard`, `translate`/`summarise` task models).
* **Never in the background.** Background jobs and agents use the model the settings choose; a keyless service is used only
  when the person has chosen it (`keyless_choose`) AND the consent is still on. The chosen pair is per person.
* **Chat tools** (every switch has one): `keyless_list` (read), `keyless_models` (read, contacts the service only when agreed),
  `keyless_enable` (asks, shows the consent card), `keyless_disable` (asks), `keyless_choose` (asks). `keyless_enable` and
  `keyless_choose` are hard-ask: Auto mode never approves them, because they send what the person writes to another company.

## In the chooser and the chat (lane K2, alpha.14)

Goal: a person tries the assistant at once, with no key. The core (above) is done; this section is how the screens use it.

1. **The chooser.** The shared chooser (`iyakki_ui_sdk::modelpicker::ModelPicker`, used by the AI IDE assistant and the Chat window) shows what
   `AssistantHost::models` returns. The services host adds a group **Try without a key** (the choice's provider; the chooser already groups by
   provider): one row per service (`keyless/kilo`, `keyless/ovh`) and, once the person agreed and the list was loaded, one row per model
   (`keyless/<service>/<model>`). The flag travels in the choice's own `cost` word, so the core-api `Choice` and the generated surface do not change:
   `needs your yes first` (the person has not agreed to that service) or `free, limited` (agreed). No model list is fetched for a service before the
   yes: before it there is only the service row.
2. **Choosing without consent opens the consent card.** `Assistant::choose` of a keyless id with no consent stores nothing: it puts an ordinary
   approval card (`AssistEvent::Approval`, tool `keyless_enable`, the consent card text of `Keyless::consent_card`) in the session. The window shows it
   like any tool card (Allow, Deny, or y and n). Allow is the person's yes: `Keyless::enable`, the model list is loaded, `Keyless::choose` stores the
   pick (audit lines `keyless.enable`, `keyless.choose`). Deny stores nothing and the session goes back to the model it had. Auto mode and the kept
   approval mode never answer this card (the core answers it only through `decide`, from a person's tap, as for the hard-ask tools). A turn that is
   running refuses the pick in words (finish or stop it first). Choosing a keyless row the person already agreed to stores the choice at once, no card.
3. **Per person, per session, the machine setting is untouched.** The chat model setting (`DynamicChat`, Settings > Models) stays one machine-wide
   value and is not changed. A session's model is `Inner::model` (per person and conversation, kept with the chat); the services host
   `backend(user, model)` reads a `keyless/...` id and builds `Keyless::backend(user, service, model)` for THAT person, so two people on one computer
   have separate consent, separate choice and separate sessions. The stored per-person choice (`Keyless::chosen`) is also the default of a person's
   session when the machine has NO chat model set up at all (so a person who tried a free model keeps it next time); when a Settings model exists the
   default stays that model. Background jobs, flows and agents never read it: they use the Settings model as before.
4. **Words, not silence.** A 429 or the client-side limit comes back from the guard as a sentence with when to retry; the chat shows it as the failed
   turn's line. Withdrawing consent (Settings > Models or `keyless_disable`) makes the next message in a keyless session say "You have not agreed ...
   Nothing was sent." and send nothing.
5. **First screen.** When no model is set up at all (no Settings chat model and no kept keyless choice) the services host marks the `default` choice with
   the cost word `no model set up`. An empty chat then shows one sentence ("No model is set up yet. You can try a free one without a key or an
   account.") and a button **Try a free model**. The button only sets a flag the app reads (`ChatView::take_try_free`); the app opens the chooser at the
   group (`ModelPicker::open_at_group`). Nothing is sent by the button; sending needs the consent card.
6. **Settings > Models.** The page lists the same group read-only: each service with off, on and what is left of its limit now, and a line that says
   where to change it (the chooser in the assistant, or the chat tools). No new Settings page and no new core facet: `ModelsPort::keyless` is a read of
   the local consent file and the in-memory limit windows (no network) in the adapter. The turn on and withdraw buttons stay in the chat tools
   (`keyless_enable`, `keyless_disable`) and the card: F-SDK-9913 is the read-only group, not a separate page.

Design questions left open: (a) the Chat app (`iyakki-app-chat`) keeps its own model tree; it gets the first-screen button through the same
`take_try_free` flag only where a later step wires it; (b) the "Settings > Agents" chooser picks the model of a named agent and does not list the
group (an agent runs in the background, so a keyless service there needs the owner's word); (c) "limit left" is of the current window (an hour for Kilo,
a minute per model for OVHcloud), not "today": neither provider publishes a daily count.

## Tests (no real internet)

All tests use a fake `Upstream` (the transport trait `ProviderClient` already takes). Covered: no call before consent; consent per
person (another person's consent does not count); the 429 message; the Kilo free filter; the OVH chat filter; the audit line has
no content; withdrawing stops use at once; the client-side limit refuses before sending; tools ask and cannot be remembered.

## What the lead must check by hand

1. One real call per service from a booted image (Settings > Models > Try without a key, or the chat tools): a short question
   to a `:free` Kilo model and to `gpt-oss-20b` on OVH.
2. Read Kilo's terms (anonymous use is not addressed) and OVHcloud's AI Endpoints special conditions (not fetched: the page read
   did not contain them) before the services are shown to people outside the team.
3. Kilo's free list changes weekly (nine free models today); a free model may disappear; a "free account" wording on one Kilo
   page disagrees with the gateway page.

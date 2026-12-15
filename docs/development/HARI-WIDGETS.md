# the original widgets, rebuilt (Q-HARI-WIDGETS, alpha.14)

Source: commit `1fbd65979` ("added widgets, status bar, stock bar, frontend changes", the original author, 2026-11-25), based on the alpha.6 shell before the UI/core split. It was not cherry-picked (7 conflicts, and it changes the architecture rules). The pieces below were ported by hand; the commits that carry his code are authored by him and say "Based on 1fbd65979".

## What the commit contains

| Part | What it does | Where it was | Today |
|---|---|---|---|
| Widgets of the sign-in screen: Clock, Calendar, Today (glass cards), Weather | a column of see-through cards on the right of the sign-in card; "Edit Widgets" takes one away or adds it back; the weather asks Open-Meteo | `shell_authscene.rs` (new, 1348 lines) | cards ported (home screen, opt-in); Weather and the sign-in screen are NOT ported |
| Stocks panel ("the stock bar") | a big glass panel: a watch list of up to 10 symbols with price and a green or red percentage pill, and the news of those companies, fetched from Finnhub every minute (news every 15 minutes) with a key built into the binary | `shell_authscene.rs` (`draw_stocks`, `market_tick`), `config/finnhub/api-key.txt` | panel and rows ported; news built 2026-12-07 (D-STOCK-NEWS-1, see below); in-place editing left; the quotes are fetched by the core with the person's own key from their vault |
| `webtools_widget_get`, `webtools_widget_weather` | the shell reached the web through the agent API | `webtools.rs`, `agent-api generated.rs` | not carried: the shell never fetches. The core has `quotes.rs` (see below) |
| "Status bar" | no code in the commit is named this. The nearest parts are the sign-in top bar (`loginbar`, unchanged by the commit) and the stock panel's one-line status ("Live, Finnhub, updated 14:03" or the error). The stock panel's status line is what is ported | see the question below | status line of the stock panel |
| Tablet-style widget board (`Dense`, `ROOMY`/`COMPACT`, round icon discs, hero numbers) | a restyle of the EXISTING machine-page board (Attention, Apps, Vitals...) | `shell_board.rs` | NOT ported (changes the existing board and its goldens; see questions) |
| Home screen look (bigger glass tiles, round edge arrows, dock magnify wave, Home button, swipe) | cosmetic changes | `launcher.rs`, `shell_home.rs`, `shell_look.rs`, `desktop.rs`, `appicon.rs`... | NOT ported (not part of the widgets) |
| Lock screen blurred wallpaper, theme, liverestart, fnkeys, layout, chat_themes tweaks | unrelated | many | NOT ported |
| `config/finnhub/api-key.txt` | a key-shaped 41-byte file built into every binary | | NEVER carried. The owner must revoke that key; it is in the old commit's history |

Which parts draw (UI): the glass card, the analogue clock, the month grid, the today card, the stock rows and pills. Which parts fetch data: only the stock quotes (and the dropped weather and news): a network service, Finnhub (`finnhub.io`).

## What the current architecture requires

* The shell/UI program draws; it never fetches. The core fetches, behind rules, and answers one JSON text (`ServicesHandle::stock_bar_json`, served over the UI socket by `gen_services.py`).
* The service key is the person's own, typed once in Settings into THEIR vault (`finnhub-key`), never in the repository, a file of the home folder, an audit line, or an address (it travels in the header `X-Finnhub-Token`).
* Off by default, two switches (board, stock bar). The stock bar also needs the person's own yes on a consent card (the symbols leave the computer); the yes is given on the Settings page only, no chat tool gives it, and taking it back switches the bar off.
* With no key the bar says in words "Add your Finnhub key in Settings to see quotes" and fetches nothing; a locked vault says so; a network error, a bad key or a rate limit is said in words and the core waits (5 minutes, doubling to 30) with one failed request ending the round (no retry storm).
* Everything reachable by chat with approvals: `desktop_widgets_status` (free) and `desktop_widgets_set` (asks every time; turning the bar on or changing the list is a hard ask). The yes and the key have no tool; the key is asked with `vault_request` (name `finnhub-key`).

## What was built

| Piece | File |
|---|---|
| Rules (switches, consent, key read, rate limit, back-off, words), pure, over fakes | `crates/iyakki-shared/src/quotes.rs`, tests `quotes_tests.rs` |
| Real source (Finnhub through the web tools, key in a header), vault key store, a market per person refreshed in the background, `view_json` | `crates/iyakki-agent/src/quotes.rs`, `webtools.rs` (`get_with_header`) |
| Chat tools | `crates/iyakki-agent/src/settingstools_quotes.rs` (registered in `facets_b4.rs`), hard-ask rule in `toolpolicy.rs` |
| UI link | `ServicesHandle::stock_bar_json` (`facets_h.rs`, recording, agent impl, regenerated `gen_services.rs`) |
| Settings page "Desktop widgets" (SDK, area `look`) | `crates/iyakki-app-settings-look/src/widgets.rs`, port `WidgetsPort` + `MemWidgets` in `ports.rs`, real port `RealWidgets` in `iyakki-apps/.../settings_adapters/look.rs` |
| Drawing on the home screen | `crates/iyakki-shell/src/shell_widgets.rs` (a column at the right edge; the launcher's right inset grows by the column so icons never lie under it; nothing is drawn or reserved with both switches off; screens narrower than 1000 px show none; high contrast shows none, as in the original) |

## The service's terms and limits (verified on the service's own site)

Checked 2026-12-03 by fetching the pages (WebFetch):

* https://finnhub.io/terms-of-service : "All plan listed on Finnhub website is strictly for personal use unless explicitly stated otherwise."; "Personal plan can't be used by any business even internally without a written approval."; "You hereby agree to not redistribute or share access to data or derived results from the data." The page does not describe a free tier or per-minute limits. Consequence: each person uses their own key for their own screen (nothing shares a key between people); the consent card says the plans are for personal use.
* https://finnhub.io/docs/api (the documentation, quote endpoint and rate limit pages) and https://finnhub.io/pricing: the pages are rendered by script and returned only a title; the free-plan rate limit, the quote endpoint's fields and the header name could NOT be confirmed from the site in this run. The numbers in the code (a round of one request per symbol at most once a minute, at most 10 symbols; back-off after any failure) are conservative choices of ours, not Finnhub's published numbers, and the header `X-Finnhub-Token` and the response fields `c d dp pc` are taken from the old commit's use (`token=` query and those fields), the header name from Finnhub's public client libraries; the lead must confirm both against the live documentation and against a real key before the row's Test is raised above fakes.

## Questions for the owner (not guessed)

1. "Status bar": the commit has no separate one. Is the stock panel's status line enough, or did the original author mean a bar across the top of the home screen (clock, weather, a ticker)? Screenshots or a description from Hari were asked for in the queue item and not available to this lane.
2. The tablet-style restyle of the existing machine-page board (`Dense`): bring it, behind its own switch, or leave it? It changes an existing screen and its goldens.
3. The sign-in scene (`shell_authscene.rs`, blurred wallpaper, avatars, widgets on the sign-in screen, weather): a separate optional item. Widgets on the sign-in screen would show before anyone is signed in, so the switches (per person) could not apply; it needs its own decision.
4. Weather (Open-Meteo, no key): add as a third card behind the same consent rule?
5. Finnhub news headlines under the quotes (the old panel had them): the headlines are third-party text shown on the home screen; add behind a separate switch?
6. High contrast hides the cards (as the original did). Better: draw them with the high-contrast colours?
7. The key that was committed in `config/finnhub/api-key.txt` must be revoked at Finnhub by whoever owns it.

## Stock news, Add symbol and the morning brief (alpha.15, 2026-12-07)

* Symbols: `Add symbol` button and a `Remove SYMBOL` menu entry per symbol on Settings -> Desktop widgets (file `crates/iyakki-app-settings-look/src/widgets.rs`, port methods `add_symbol`, `remove_symbol`); chat `add_symbols` / `remove_symbols`.
* News (answers question 5 above: a separate switch, OFF by default): `iyakki_shared::quotes` (`Headline`, `NewsSource`, `parse_news`, `Market::refresh_news`, 15-minute interval, back-off 30 to 60 minutes), the real source in `crates/iyakki-agent/src/quotes.rs` (`/api/v1/company-news`, key in the header), the News card in `shell_widgets.rs` (`draw_news`, a press opens the Browser tile), chat `stock_news` and `news`.
* Morning brief: `crates/iyakki-shared/src/quotes_brief.rs` (counts to a majority word, once a day, catch-up, one a minute), the real analyst source in the agent (`/api/v1/stock/recommendation`, `/api/v1/stock/price-target`), the brief in the person's inbox, `ServicesHandle::stock_brief_now`, the Brief card (`draw_brief`), Settings controls, chat `stock_brief` (read, `make_now`) and `brief`, `brief_time`, `brief_aloud`. The Buy, Hold or Sell word is the analysts' consensus, quoted; never ours; the card says `Not advice`.
* What a real key still has to prove: the live field names of company-news, recommendation and price-target (taken from Finnhub's public documentation by name, not read from the service in this run), whether a free key may read price-target, the real rate limits, and that the poll starts the scheduled brief on a real machine at the set time.

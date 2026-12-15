# Settings, Agents as cards (one line per agent account)

Owner request 2026-12-06 (photo of the real screen): the Agents page was a paragraph of text and two rows of about twenty buttons that all acted on one chosen agent. It must work for several Claude accounts or several Copilot accounts, like the Radio page: each line has its own options. The pattern is the card of Settings, VPN and Settings, SSH tunnels (`cards.rs`: name, badges, state line, switch, own buttons, a "More" menu, details). Button names are `<Action> (<card name>)`, the switch is `<card name> on/off`.

## The page

One sentence at the top, then one card per agent account, then the project context as two small switches. No other text on the page: every other sentence lives in a card's details.

```
1280 x 720
+------------------------------------------------------------------------------------------+
| Coding agents that answer the chat next to the built-in models.                           |
| [+ Add account]                                                                          |
| +--------------------------------------------------------------------------------------+ |
| | Claude Code . work   [Claude Code] [default]                  (o) Use for new chats [..] |
| | * Signed in as Maria                                         [Test]  [ ... ]            |
| +--------------------------------------------------------------------------------------+ |
| | Claude Code . personal   [Claude Code]                         ( ) Use for new chats [..] |
| | ! Not signed in                                              [Sign in]  [ ... ]         |
| +--------------------------------------------------------------------------------------+ |
| | GitHub Copilot . team   [Copilot]                              ( ) Use for new chats [..] |
| | o Not installed                                              [Install]  [ ... ]         |
| +--------------------------------------------------------------------------------------+ |
| Project context of demo:   [Agents may add: never]   [Share via CLAUDE.md: off]          |
+------------------------------------------------------------------------------------------+

360 x 740
+--------------------------+
| Coding agents that answer|
| the chat next to the     |
| built-in models.         |
| [+ Add account] [Look..] |
| +----------------------+ |
| | Claude Code . work   | |
| | [Claude Code][default] |
| | Name wraps, the switch | 
| | and "..." stay on the  |
| | first line.            |
| | * Signed in as Maria   |
| | [Test]                 |
| +----------------------+ |
| | next card ...        | |
+--------------------------+
```

A card:

* Name: `<kind> . <label>` (the label is left off when the kind has one account called `default`, so today's page reads "Claude Code", "GitHub Copilot", and each custom command by its name).
* Badges: the kind, `default` when it is the one for new chats, `hidden`, `writes PDFs`.
* State chip (words, with a sign, never colour alone): `Signed in as <name>` / `Not signed in` / `Not installed` / `Needs you` (a fix is waiting; the sentence says what) / `Looking...`.
* Primary button by state: `Install` (not installed), `Sign in` (installed, not signed in), `Test` (ready). An `Open` (start a chat with this account) is NOT built: it needs a chat call that names an account (planned row F-SDK-9957).
* Switch `Use for new chats`: exactly one default; turning on one turns the others off; turning the default off means "the built-in model".
* "More" (the three dots) holds the rest: Log in again, Log out, Move login to vault, API key, Model, Auto, Resume by itself, Writes PDFs, Copilot advisor (Copilot only), Hide or show, Look again, Edit command (custom only), Remove account. Remove asks first and is red.
* Details (touch the name, Enter or Right; Left closes): what it may do (works in the workspace folder only; with IYAKKI's tools or as a read-only advisor), version, model, mode, Auto, resume, where the login lives (`In your vault (entry claude-code)`, never the secret, never a path), the models list.

Keys: Up and Down choose a card, Right and Left open and close its details, Enter does the primary button, Space switches `Use for new chats`, Delete removes, and the old letters still act on the chosen card (`i` install, `l` log in, `o` log out, `m` model, `a` Auto, `s` resume, `t` test, `u` use for new chats, `n` add). Tab and F6 walk every button of every card in the order they are drawn.

## + Add account

`+ Add account` opens a small form: a choice (Claude Code, GitHub Copilot, a command of your own) and a label (lowercase letters, digits, `-` and `_`, 1 to 28). A command of your own goes on to the existing custom form. For Claude Code and Copilot the page calls the core's `add_account`, then starts the existing login for the new card. A label already used by that kind is refused on the form. Everything asks first and is audited as `settings.agents`.

## Install and sign-in on the card (F-SDK-9954)

Pressing Install (after the question) shows `Installing... <phase>` with a bar and a Cancel on that card at once; the phase and percent are read from the port's install job (`AgentsPort::install_job`), and the installer's output tail is in the card's details. A failed install says in words what failed, offers Try again and opens the details. When a job ends the page looks again by itself (`check`) and the card goes to the next state: `Installed. Not signed in. IYAKKI will open the sign-in page of <vendor>; the login is kept in your vault.` with the main button `Sign in`. Sign in shows `Waiting for you to finish in the browser. Code to enter: <code>` and a Cancel, and turns to `Signed in as <name>` by itself. `Look again` lives only in the card's menu. The menu also holds `Use an API key`, `Move login to vault` and `Test`. The audit lines name the agent only (`cli.install`, `agents.login`, `agents.install.cancel`, `agents.login.cancel`), never a code or a token. The real adapter returns no job yet (the port's default), so on a device the card shows the old one-line answer until F-SDK-9956 feeds the core's job.

## How the core keeps several accounts (data model, additive)

* An account is `(kind, label)`. Its id is the kind alone for `default` (today's ids `claude-code` and `copilot` do not change, so nothing that stores them breaks) and `<kind>@<label>` for the others.
* Vault: today's entries stay the account `default`: `claude-code` and `github-copilot`. Another account keeps its login in the vault tree at `cloud/agents/<kind>/<label>` (the same tree and per-entry enabled flag as `cloud/google-drive/service-account/<label>`). The secret is never shown or logged; the page and the tools show only the entry name.
* Home: each account has its own run and login folder under the person's own folder (`<home>/.iyakki/agents/<kind>/<label>/`), used as the program's `CLAUDE_CONFIG_DIR` or `HOME` for that run. `default` keeps today's `~/.claude`.
* Migration: today's single login is the account `default` of its kind. No data moves. If a later step moves anything, it takes a snapshot first, the same style as `Roots::migrate`, with a rollback.
* The default account is the one used for new chats when none is chosen (the `agent.default` setting holds an account id; an old value is a `default` account).
* Additive API (never removes or renames a call): `AgentsPort::accounts`, `add_account`, `remove_account`, plus the existing `set_default` taking an account id. The agent tools get an optional `account` argument (default `default`): `agents_status`, `agents_set`, `agents_login_status`, `agents_login_move`; and new tools `agents_account_add`, `agents_account_remove`, `agents_default_set`. Every change asks first.

## What is built in this lane, what is planned

Built: the card page over every agent that exists today (each kind is one card, customs too), all the old options in the menu and details, the account label rules and the add-account flow over the port (with the in-memory fake keeping several accounts), the tests at three sizes, the walk and the button names. Planned (new rows): the core side of accounts (vault tree entries, per-account home, facet and RPC calls, the chat tools with `account`, the real-socket test), `Open`, and the snapshot migration if it is ever needed.

## Rows and cards on the other Settings pages (lane set-c, 2026-12-06)

Two shared widgets live in `iyakki-settings-panel` (every area crate already depends on it): `cards` (the card above, one copy) and `rows` (owner inspiration, the Ubuntu Settings Dock page). Use a card for a thing that has a state of its own (an account, a provider, a paired computer, a request, a speech engine). Use a row for a plain setting.

* A group: a bold heading, ONE rounded group under it, thin dividers between the rows. A switch may sit on the heading itself (Developer mode); the rows follow it.
* A row: the title (bold) and one quiet line at the left, ONE control at the right: a switch, a choice (its value and a chevron; a tap opens the options or the chooser), a number (the value with minus and plus; named `Decrease <title>` and `Increase <title>`), a chevron (opens a sub-page, a form or a chooser) or words. The whole row is the control for a switch, a choice and a chevron. The quiet line is one sentence.
* `cardcheck` (test helper): `assert_laid_out` (nothing off the side, nothing under 20 units, no overlap) and `walk_order` (the Tab walk). Every page of this style is tested at 1280x720, 800x480 and 360x740, text 1x and 3x.

Done in this lane: Models (rows plus a card per provider and per keyless model), Browser (a group per section), Developer mode (switch on the heading, cards for the pairing code, the requests and each paired computer, groups for what a computer may do), Sound and keys (the page kit draws groups, so Sound, System sounds and Keyboard), Voice (groups, a card per speech engine). Left: the other pages of those areas (F-SET-16). Known limits: KI-4898, KI-4899, KI-4900.

## Update 2026-12-11: square tiles and a dialog (F-SDK-8631)

Owner: "a list of just square tiles; the details go into a popup; less text, more intuitive buttons". The cards of this design are now square tiles (SDK `StatusTile`, row F-SDK-8630): icon, name, ONE chip (Ready, Not installed, Sign in needed, Signing in, Installing, Checking, Problem) and ONE button by state; the menu, the details and the Copilot cloud route moved into the dialog a tile opens (Sign-in, Models, Permissions and safety, Behaviour, Cloud route, Output, and the buttons Test, Open, Look again, Remove account). The state of an agent is worked out in one place (`tiles::state_of`), so an agent is never between two states (KI-8760). Button names are `<Action> <card>` ("Sign in Claude Code"); the card itself is `Details <card>`.

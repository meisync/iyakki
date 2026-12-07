# Pages only the classic Settings has (the SDK Settings is the default since 2026-12-03)

Written 2026-12-03 for F-SDK-7503 and Q-HP-CHECK-1203. The classic Settings stays reachable: a person can go back to it (the word `classic-settings` in the kept
choice, the Appearance switch), and the SDK host's button "Open this page" opens the classic screen on a page that has no SDK panel. The classic screen is deleted
only when this list is empty (F-SDK-2470, F-SDK-2475). The test `every_classic_page_without_an_sdk_panel_is_listed_and_the_list_is_in_the_parked_pages_document`
(crate iyakki-apps, `settings_adapters/tests_registry.rs`) compares the classic page list (`Tab::ORDER`, 56 pages) with the titles of the SDK panels and fails when a
page appears or disappears without a row here.

Result of the count (updated 2026-12-03, F-SDK-9961): 56 of 56 classic pages have an SDK panel (one under another title: RAG is "Documents (RAG)"). The list is EMPTY.

| Page | State | Reason |
|---|---|---|
| Host name | PORTED | Now `iyakki-app-settings-system::hostname::HostNamePanel` (page `hostname`, administrators): the form checks the name with the installer's rules, a card says in words "Rename this computer from A to B?", and only the yes keeps the name in `system.conf` and uses it through the core's `set_hostname` (audited as `hostname.apply` or `hostname.save`). The chat tools `host_name_status` and `host_name_set` were already there and the page runs the same two. |

Other classic-only things that are not pages: none known. The classic Developer page is retired (F-SDK-7503); see that row. The classic screen itself stays reachable (`classic-settings`); it is deleted only after the SDK pages were seen working on real machines (F-SDK-2470, F-SDK-2475), not because the list is empty.

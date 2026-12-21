# Map port (F-K8S-40): it extends the domain routes, it is not a second feature

Owner words 2026-12-19: "make it accessible outside the iyakkios machine (using the map port feature)" and "on the map port util, we have option to load custom cert or genselfsigned cert and load."

Owner correction the same day: the map-port feature already exists as the domain names (a name mapped to a port or a service of k3s). No second one is built.

## What a map port is, in the existing code

A **domain route** (`iyakki-agent::domains`, tools in `domainstools.rs`, F-DOMAIN-01..06): a host name (and path) served by the device's listener (ports 8080 and 8443 by default) and sent to
a port on this device, a **cluster Service** (`service` = `NAMESPACE/NAME` and `service_port`, reached through a `kubectl port-forward` dialer), an SSH tunnel or a VPN peer.
The scheme is http, https (a certificate NAME of the vault) or TLS passthrough. The firewall opening to the local network is its own approved step (`domains_listener_set open_firewall`), with an end time.

```
other computer --LAN:8443 (TLS ends in the core's listener)--> Service of the dev namespace
```

So "make it reachable from another computer" is: `domain_route_add` (service target, https, certificate) then `domains_listener_set` on, then `domains_listener_set open_firewall`. Each asks.

## What already existed (not touched)

* Service-in-k3s target (`Target::Service`, `domain_route_add service=`), listener on 8080/8443, firewall opening with scope and end time, route list.
* Certificates in the vault (`domain.<name>-chain`/`-key`): `trial` (a self-signed certificate for one host, 365 days, made on request) and PEM import in Settings, Domains (`import_cert`, the engine checks key, host and date).
* `k8s_port_forward` / `dev forward` stay loopback-only (127.0.0.1) on purpose; not changed.

## What was missing and is added here

The choice between "load my certificate" and "generate a self-signed one" was reachable only on the Settings page (import) or as a one-host `trial` inside a route call. Added to the same tool family (`domainstools.rs`, same hard-ask rule, same vault names):

| New | What |
| --- | --- |
| `domain_cert_generate` (asks) | `name`, `hosts` (up to 8 names or addresses, so the LAN address can be covered), `days` (1 to 825, default 90). Made in the core, kept in the vault, the **SHA-256 fingerprint** is returned to compare on the other computer. |
| `domain_cert_load` (asks) | `name`, `host`, `chain_file`, `key_file`: full paths of the person's own PEM files. The core reads them, runs the same check as the page (key belongs to the certificate, covers the host, in date) and keeps them in the vault. The key is never printed; certificate text in a call is refused. |
| fingerprint in `domains_list` | each certificate line shows its SHA-256. |
| `Manager::generate_cert`, `cert_fingerprint`, `import_cert_files` | the core part under both tools (and under a later page button). |
| audit | `domains.cert.generate` (name, fingerprint, names, days), `domains.cert.import` as before. |

Limits unchanged: only the administrator has domain tools; ports below 1024 need the listener's standard-ports approval; no key text in outputs, logs or errors.

## Not built (new planned rows)

* Settings, Domains page buttons and the K8S tile Ports view for the two certificate choices (SDK pattern: facet, fake, port, view, adapter).
* A one-step "expose this Service on the LAN" chat tool that chains route + listener + firewall (today three approved calls).
* Needs a device run: another computer on the LAN reaching the route (real nf_tables rule, real name resolution).

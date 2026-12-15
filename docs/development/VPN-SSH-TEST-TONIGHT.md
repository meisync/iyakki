# Tonight: the home router's OpenVPN, then an SSH tunnel through it, on the Lenovo with mobile internet

Written 2026-12-04 for the owner. Every step below was tested with fakes, temporary folders and a real loopback socket. Nothing was run against a real
router, a real OpenVPN program or a real SSH host: tonight is that run. Where a step cannot work without something only you can supply, it says so first.

## What you must supply first (without these it stops)

1. **The OpenVPN program.** IYAKKI does not ship it (GPL, download only at your click). Since 2026-12-05 (owner decision) the project publishes
   its own static x86_64 OpenVPN 2.6.23 as a SEPARATE GitHub release asset (tag `tools-openvpn-2.6.23`, with the source and the GPL offer in the same
   release), and that address with its SHA-256 is the DEFAULT of the setting `vpn.openvpn_download` on x86_64, so nothing has to be set. Without the
   program, Connect says: `OpenVPN profiles need the OpenVPN program, which you download yourself`. The route:
   * **Download route (default, x86_64 only).** Open the command-line tools list (Settings, the entry **OpenVPN (for .ovpn profiles)**). The entry shows
     the address, the licence text (GPL-2.0, OpenSSL Apache-2.0, libcap-ng LGPL-2.1) and says the complete source is in the same release. Click the
     download: the program is checked against the published SHA-256 and kept in the data folder under `cli/bin/openvpn`. Only `https` is accepted.
     This works only after the owner has PUBLISHED the release (until then GitHub answers 404 and nothing is installed). On aarch64 there is no build
     yet and the entry says so in words.
   * **Another address.** Ask the Assistant: *set the OpenVPN download address to `https://... SHA256`* (tool `download_source_set`, key
     `vpn.openvpn_download`, an administrator approves the card); a set value wins over the default, and clearing it brings the default back.
   * **By hand.** Put the executable at `cli/bin/openvpn` inside the machine's data folder (mode 755). The VPN page then finds it.
   A normal distribution build will not run unless its libraries exist on the image; check with `openvpn --version` first. If you have no suitable
   build, WireGuard on the router is the way that needs no download (the WireGuard steps are in the last section).
2. **A router file that IYAKKI accepts.** The importer refuses lines that would run a program as root. Open your `.ovpn` in a text editor and check:
   * Accepted: `client`, `dev tun`, `proto udp|tcp`, `remote HOST PORT`, `resolv-retry`, `nobind`, `persist-key`, `persist-tun`, `remote-cert-tls server`,
     `cipher`, `data-ciphers`, `auth`, `verb`, `key-direction`, `auth-user-pass` (without a file name), `redirect-gateway def1`, `dhcp-option DNS x.x.x.x`,
     `route`, `ping`, `ping-restart`, and the inline blocks `<ca>`, `<cert>`, `<key>`, `<tls-crypt>`, `<tls-auth>`.
   * **Refused, remove them from the COPY you import:** `up`, `down`, `route-up` and the other script hooks, `script-security` with any value but 0, `plugin`,
     `management`, `user`/`group`, `daemon`/`log`, and a `ca`/`cert`/`key`/`tls-auth` that names a file instead of an inline block. Also **`comp-lzo` and
     `compress` are refused** (they allow the VORACLE attack). Many router exports contain `comp-lzo adaptive` or `compress`: delete that line and, if the
     router insists on compression, set `allow-compression no` on the router. If the server cannot do without it, this profile cannot be used.
   * `auth-user-pass` must stand alone. The user name and password are asked once and kept in your vault, never in the file, the log or a command line.
3. The `.ovpn` copied into your own folder on the Lenovo, for example `Documents/router.ovpn` (it must be INSIDE your folder), and the router's VPN
   user name and password if it uses them.
4. For the tunnel: an SSH host at home that you reach by a private address through the VPN (for example `192.168.1.20`, port 22), your user name there,
   a key it accepts (add one under Settings, Git and SSH keys, or let the tunnel make one and put its public line into `authorized_keys`), and the
   home address and port of the web page you want (for example `192.168.1.30` and `80`, "as the SSH host sees it").

Use port 22 or any port: the SSH client in the image is a real OpenSSH `ssh` (`/usr/libexec/iyakki/git-ssh`), not Dropbear, so jump hosts, any port and
SOCKS all work.

## Step 1: put the Lenovo on the phone's hotspot

Switch on the hotspot on the phone (or plug the phone in with USB tethering). On the Lenovo: Settings, search `network`, open **Network**. Choose the
phone's Wi-Fi name, type its password, join. A card names the connection it would cut (the home LAN) and the page offers **Revert** for 30 seconds:
if you lose the connection, press Revert. For USB tethering the new adapter appears in the same list.

You will lose the link to your PC (the dev connection is on the home LAN). That is expected: do the rest at the Lenovo's own screen.

## Step 2: import the router's file

1. Settings, search `vpn`, open **VPN**.
2. **Import file**. Name `Home` (any name), Profile file `/home/<you>/Documents/router.ovpn` (the path of the file in your folder). Save.
3. Good answer: `Imported "Home". Its keys are in your vault. It is disabled: switch it on to connect.` Warnings (for example a Windows-only line that
   was ignored) are listed after it. A refusal names the line number and the directive, for example `line 7: comp-lzo: compression allows the VORACLE attack`,
   and quotes no value of your file. Fix the copy and import again.
4. The row says it needs a login. Click **Login**, type the router VPN user name and the password. They go to the vault only.

## Step 3: connect

1. Select the profile, leave **Mode and filters** at FULL and the kill switch OFF for tonight (you cannot lock yourself out of the Lenovo's own network).
2. **Enable / Disable**. The state goes `connecting…`, then `connected, N s ago`, and a line `Received X · sent Y` counts the bytes of the tunnel interface.
   FULL mode with `redirect-gateway def1` sends all traffic through the router; the server's own address and the local network are kept reachable.
3. If it stops, the row says why in words:
   * `the OpenVPN server refused the user name or password` (AUTH_FAILED): click **Login** and type them again, then **Retry**. This is not retried by itself.
   * `the secure handshake with the OpenVPN server failed: check the certificates in the profile`: the certificates in the file do not match the router (wrong file, wrong date on the Lenovo, a router that
     needs `tls-crypt` and the file lacks it).
   * A name that cannot be found, or no answer at all (the page then says `the OpenVPN program talked a long time without bringing the tunnel up` or `ended before
     the tunnel was up`): the phone has no internet, the name is wrong, the router's port is not open from outside, or UDP is blocked on the mobile network
     (try a `proto tcp` entry if the router has one). The words for these two are less exact than for the two above; send the log.
   * `OpenVPN profiles need the OpenVPN program ...`: do the first section.
   The page tries again by itself after a pause when it can.
4. To check that it works: open the Browser and look up what your public address is, or in step 4 reach a home address. **Disable** disconnects and removes
   everything it set up. If the page cannot be reached after a failure, Settings, Firewall, the emergency switch removes a kill switch too.

## Step 4: the SSH tunnel over the VPN

1. Settings, search `ssh`, open **SSH tunnels**, **Add**.
2. Page 1: **Name** (`Home page`), **SSH host** the private address (`192.168.1.20`), **SSH port** 22, **User name on that host**, no jump hosts, **Key**.
   Next.
3. Page 2: **One page (local forward)**: **Page host** `192.168.1.30` (or `localhost` for a page on the SSH host itself), **Page port** `80`, **Port on this
   device** empty. Save. The row shows the address to open, `http://127.0.0.1:PORT`. If you made a new key, **Copy key** and add it to the host first.
4. Make sure the VPN row says `connected`. Then click **Test**. The first time a card asks **Trust the host 192.168.1.20:22?** with the host's fingerprint:
   compare it with the real one (on the host: `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub`) and choose "Yes, it matches". It is pinned from then on;
   a changed key is refused for good.
5. Test answers that it reached the page. Click **On / Off** to enable. It starts with the device and reconnects by itself; the VPN must be up first, otherwise
   the row says it cannot reach the host and retries after a pause.
6. Open `http://127.0.0.1:PORT` in the Browser: you see the home page through the SSH host through the VPN.

## What to send back if it fails (never keys, passwords or the file)

* The exact words of the row or the card.
* **Copy log** on the VPN row and on the tunnel row (masked before it is copied).
* The audit lines that start with `vpn.` (`vpn.import`, `vpn.connect`, `vpn.fail`, `vpn.settings`, `vpn.credentials`, `vpn.delete`) and `sshtunnel.`
  (`sshtunnel.save`, `sshtunnel.trust`, `sshtunnel.start`, `sshtunnel.connected`, `sshtunnel.failed`, `sshtunnel.stopped`).
* Which step, and whether `openvpn --version` ran.

## Undo everything

* SSH tunnel: **On / Off** to disable, **Delete** (asks). It removes the key made for it and its pinned host line. Remove the public key from `authorized_keys`
  at home yourself.
* VPN: **Enable / Disable** to disconnect, **Delete** (asks): the profile and its vault entries (`vpn.<id>.blk.key`, `.blk.tls-crypt`, `.auth`) go.
  Delete the copy `Documents/router.ovpn` (it holds the private key in plain text) and the program if you do not want it (command-line tools list).
* Wi-Fi: Settings, Network, forget the phone's network; the home network comes back.

## What is not proven until tonight

* The real OpenVPN program on the Lenovo image (library fit, the tun device), its real log lines, and a real router's answer. The words above come from
  fakes of those lines.
* Whether the phone's mobile network lets the router's port through.
* The `Received X · sent Y` line for OpenVPN reads the interface counters of the tunnel; it was tested with a fake counter only.
* The tunnel's address (the IP the router gives the Lenovo) is not shown on the page yet; the Browser's address check or the router's client list shows it.

## WireGuard instead (no download)

If the router also offers WireGuard, import its `.conf` the same way (a file with `PostUp`, `PreUp`, `PostDown`, `PreDown`, `Table`, `SaveConfig`
is refused; take those lines out of the copy) and use steps 3 and 4 unchanged.

## What changed in the software for this (2026-12-04)

* **Import file** and **Add SSH tunnel** worked nowhere on the split image (`unavailable: this core does not serve this call`, KI-3971): the two managers
  are served now, behind a guard that wants an administrator for every change, and Import file names the path to the core, which opens it only from
  inside your folder (regular file, 256 KB at most).
* A refusal after a key or tap sent from a paired computer now says that only your own press at the device answers a card (KI-3972).
* The OpenVPN tunnel's bytes are read from the interface counters.

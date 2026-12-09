// A WireGuard profile (the wg-quick .conf format) read for the app's own tunnel (EXPERIMENTAL, F-MOB-19). Plain Java, no Android class.
// One interface and ONE peer (the phone's tunnel goes to a single server). Lines that would run commands (PreUp, PostUp, PreDown, PostDown, SaveConfig) are
// counted and never run. The keys live in `privateKey`, `peerPublic`, `preshared` only: `toString` and `summary` hold none of them and no endpoint beyond
// the server's name.
package org.iyakki.mobile;

import java.net.InetAddress;
import java.util.ArrayList;
import java.util.Base64;
import java.util.List;
import java.util.Locale;

public final class WgConfig {
    static final int MAX_CHARS = 20000;
    static final int DEFAULT_MTU = 1280;

    public String error;
    public byte[] privateKey;
    public byte[] peerPublic;
    public byte[] preshared;
    public final List<String> addresses = new ArrayList<String>();
    /** Only addresses (a DNS name cannot be a resolver of the tunnel). */
    public final List<String> dns = new ArrayList<String>();
    public final List<String> allowedIps = new ArrayList<String>();
    public int mtu = DEFAULT_MTU;
    public String endpointHost;
    public int endpointPort;
    public int keepalive;
    public int ignoredCommands;

    private static WgConfig fail(String why) {
        WgConfig c = new WgConfig();
        c.error = why;
        return c;
    }

    public static WgConfig parse(String text) {
        if (text == null || text.trim().isEmpty()) return fail("The profile is empty.");
        if (text.length() > MAX_CHARS) return fail("The profile is too long to be a WireGuard profile.");
        if (!text.contains("[Interface]") && !text.contains("[interface]")) {
            return fail("This is not a WireGuard profile (it has no [Interface] section). OpenVPN profiles are handed to the OpenVPN app instead.");
        }
        WgConfig c = new WgConfig();
        String section = "";
        int peers = 0;
        for (String raw : text.split("\r?\n")) {
            String line = raw;
            int hash = line.indexOf('#');
            if (hash >= 0) line = line.substring(0, hash);
            line = line.trim();
            if (line.isEmpty()) continue;
            if (line.startsWith("[") && line.endsWith("]")) {
                section = line.substring(1, line.length() - 1).trim().toLowerCase(Locale.ROOT);
                if (section.equals("peer") && ++peers > 1) return fail("This version of the tunnel takes one peer (one server); the profile has more than one.");
                if (!section.equals("peer") && !section.equals("interface")) return fail("The profile has a section this tunnel does not know: [" + section + "].");
                continue;
            }
            int eq = line.indexOf('=');
            if (eq < 0) return fail("A line of the profile could not be read (no = in it).");
            String k = line.substring(0, eq).trim().toLowerCase(Locale.ROOT);
            String v = line.substring(eq + 1).trim();
            String err = section.equals("interface") ? c.interfaceLine(k, v) : section.equals("peer") ? c.peerLine(k, v) : "A line of the profile is outside a section.";
            if (err != null) return fail(err);
        }
        if (c.privateKey == null) return fail("The profile has no private key (PrivateKey in [Interface]).");
        if (c.addresses.isEmpty()) return fail("The profile has no Address in [Interface]: the tunnel would not know the phone's own address.");
        if (c.peerPublic == null) return fail("The profile has no peer (PublicKey in [Peer]).");
        if (c.endpointHost == null) return fail("The peer has no Endpoint, so the phone does not know where to connect.");
        if (c.allowedIps.isEmpty()) return fail("The peer has no AllowedIPs: nothing would go through the tunnel.");
        return c;
    }

    private String interfaceLine(String k, String v) {
        switch (k) {
            case "privatekey":
                privateKey = key(v);
                return privateKey == null ? "The private key is not a WireGuard key (44 characters of base64)." : null;
            case "address":
                for (String a : v.split(",")) {
                    if (!cidr(a.trim(), true)) return "An Address of the profile is not an IP address with a prefix: " + clip(a.trim());
                    addresses.add(a.trim());
                }
                return null;
            case "dns":
                for (String a : v.split(",")) {
                    String s = a.trim();
                    if (cidr(s, false) && !s.contains("/")) dns.add(s);
                }
                return null;
            case "mtu":
                try {
                    mtu = Integer.parseInt(v);
                } catch (NumberFormatException e) {
                    return "The MTU of the profile is not a number.";
                }
                return mtu < 576 || mtu > 1500 ? "The MTU of the profile must be between 576 and 1500." : null;
            case "listenport":
            case "fwmark":
            case "table":
                return null;
            case "preup":
            case "postup":
            case "predown":
            case "postdown":
            case "saveconfig":
                ignoredCommands++;
                return null;
            default:
                return null;
        }
    }

    private String peerLine(String k, String v) {
        switch (k) {
            case "publickey":
                peerPublic = key(v);
                return peerPublic == null ? "The peer's public key is not a WireGuard key (44 characters of base64)." : null;
            case "presharedkey":
                preshared = key(v);
                return preshared == null ? "The preshared key is not a WireGuard key (44 characters of base64)." : null;
            case "endpoint": {
                int colon = v.lastIndexOf(':');
                if (colon <= 0) return "The Endpoint must be host:port.";
                String host = v.substring(0, colon);
                if (host.startsWith("[") && host.endsWith("]")) host = host.substring(1, host.length() - 1);
                int port;
                try {
                    port = Integer.parseInt(v.substring(colon + 1));
                } catch (NumberFormatException e) {
                    return "The port of the Endpoint is not a number.";
                }
                if (port < 1 || port > 65535) return "The port of the Endpoint must be between 1 and 65535.";
                if (!host.matches("[A-Za-z0-9.:-]{1,253}")) return "The host of the Endpoint is not a name or an address.";
                endpointHost = host;
                endpointPort = port;
                return null;
            }
            case "allowedips":
                for (String a : v.split(",")) {
                    if (!cidr(a.trim(), false)) return "An AllowedIPs entry is not an IP range (address/prefix): " + clip(a.trim());
                    allowedIps.add(a.trim());
                }
                return null;
            case "persistentkeepalive":
                if (v.equals("off")) return null;
                try {
                    keepalive = Integer.parseInt(v);
                } catch (NumberFormatException e) {
                    return "The PersistentKeepalive is not a number.";
                }
                return keepalive < 0 || keepalive > 65535 ? "The PersistentKeepalive must be between 0 and 65535." : null;
            default:
                return null;
        }
    }

    private static String clip(String s) {
        return s.length() > 48 ? s.substring(0, 48) + "..." : s;
    }

    private static byte[] key(String v) {
        if (v.length() != 44 || !v.endsWith("=")) return null;
        try {
            byte[] b = Base64.getDecoder().decode(v);
            return b.length == 32 ? b : null;
        } catch (IllegalArgumentException e) {
            return null;
        }
    }

    /** An IPv4 or IPv6 literal with an optional /prefix (a missing prefix is allowed when `optional`). */
    static boolean cidr(String s, boolean optional) {
        int slash = s.indexOf('/');
        String ip = slash < 0 ? s : s.substring(0, slash);
        if (slash < 0 && !optional) return ip.matches("[0-9a-fA-F:.]+") && literal(ip) != 0;
        boolean v6 = ip.indexOf(':') >= 0;
        int max = v6 ? 128 : 32;
        if (slash >= 0) {
            try {
                int p = Integer.parseInt(s.substring(slash + 1));
                if (p < 0 || p > max) return false;
            } catch (NumberFormatException e) {
                return false;
            }
        }
        return literal(ip) != 0;
    }

    /** 4, 6, or 0 when it is not an address literal (no name is ever looked up). */
    private static int literal(String ip) {
        if (ip.matches("(25[0-5]|2[0-4][0-9]|1?[0-9]?[0-9])(\\.(25[0-5]|2[0-4][0-9]|1?[0-9]?[0-9])){3}")) return 4;
        if (ip.indexOf(':') >= 0 && ip.matches("[0-9a-fA-F:.]{2,45}")) {
            try {
                InetAddress.getByName(ip);
                return 6;
            } catch (java.net.UnknownHostException | RuntimeException e) {
                return 0;
            }
        }
        return 0;
    }

    /** All traffic of the app goes through the tunnel (a default route among the allowed ranges). */
    public boolean fullTunnel() {
        return allowedIps.contains("0.0.0.0/0") || allowedIps.contains("::/0");
    }

    /** One line for the screen: the server's name and what is routed; no key, no address of the phone. */
    public String summary() {
        return "WireGuard to " + endpointHost + ":" + endpointPort + ", " + (fullTunnel() ? "all traffic of this app" : allowedIps.size() + " range" + (allowedIps.size() == 1 ? "" : "s"))
            + (preshared != null ? ", with a preshared key" : "");
    }

    @Override
    public String toString() {
        return error != null ? "WgConfig(error)" : "WgConfig(" + endpointHost + ")";
    }
}

// The reading of a WireGuard profile for the app's own tunnel (F-MOB-19), with made-up throwaway keys. Plain Java:
//   javac -d OUT src/org/iyakki/mobile/WgConfig.java test/WgConfigTest.java && java -cp OUT org.iyakki.mobile.WgConfigTest
package org.iyakki.mobile;

import java.util.Base64;

public final class WgConfigTest {
    private static int checks;

    private static void same(Object got, Object want, String what) {
        checks++;
        if (!String.valueOf(got).equals(String.valueOf(want))) {
            throw new AssertionError(what + ": got " + got + ", want " + want);
        }
    }

    private static String key(int seed) {
        byte[] k = new byte[32];
        for (int i = 0; i < 32; i++) k[i] = (byte) (seed * 7 + i);
        return Base64.getEncoder().encodeToString(k);
    }

    private static final String GOOD = "# home\n[Interface]\nPrivateKey = " + key(1) + "\nAddress = 10.8.0.2/32, fd00::2/128\nDNS = 10.8.0.1, home.lan\nMTU = 1380\nPostUp = rm -rf /\n\n"
        + "[Peer]\nPublicKey = " + key(2) + "\nPresharedKey = " + key(3) + "\nEndpoint = vpn.example.org:51820\nAllowedIPs = 10.8.0.0/24, 192.168.68.0/22\nPersistentKeepalive = 25\n";

    public static void main(String[] args) {
        WgConfig c = WgConfig.parse(GOOD);
        same(c.error, null, "a good profile has no error");
        same(c.addresses, "[10.8.0.2/32, fd00::2/128]", "addresses");
        same(c.dns, "[10.8.0.1]", "a DNS name that is not an address is left out (the phone resolves with the tunnel's servers only when given addresses)");
        same(c.mtu, 1380, "mtu");
        same(c.endpointHost + " " + c.endpointPort, "vpn.example.org 51820", "endpoint");
        same(c.allowedIps, "[10.8.0.0/24, 192.168.68.0/22]", "routes");
        same(c.keepalive, 25, "keepalive");
        same(c.privateKey.length + " " + c.peerPublic.length + " " + c.preshared.length, "32 32 32", "keys are 32 bytes");
        same(c.ignoredCommands, 1, "a PostUp line is counted and never run");
        same(c.toString().contains(key(1)) || c.toString().contains(key(3)), false, "toString holds no key");
        same(c.summary().contains("vpn.example.org"), true, "the summary names the server");
        same(c.summary().contains(key(1)) || c.summary().contains(key(2)), false, "the summary holds no key");
        // defaults and shapes
        WgConfig d = WgConfig.parse("[Interface]\nprivatekey=" + key(1) + "\naddress=10.0.0.2/32\n[Peer]\npublickey=" + key(2) + "\nendpoint=[2001:db8::1]:443\nallowedips=0.0.0.0/0, ::/0\n");
        same(d.error, null, "keys are not case sensitive, spaces are optional");
        same(d.endpointHost + " " + d.endpointPort, "2001:db8::1 443", "an IPv6 endpoint");
        same(d.mtu, 1280 + 0 * 1, "the default mtu is 1280, safe on every network");
        same(d.keepalive, 0, "no keepalive unless asked");
        same(d.preshared, null, "no preshared key");
        same(d.fullTunnel(), true, "0.0.0.0/0 is a full tunnel");
        same(c.fullTunnel(), false, "two small ranges are not");
        // refusals, each a sentence
        same(WgConfig.parse("").error != null, true, "empty");
        same(WgConfig.parse(GOOD.replace("PrivateKey = " + key(1), "PrivateKey = abc")).error.contains("private key"), true, "a short key");
        same(WgConfig.parse(GOOD.replace("[Peer]", "[Peer]\nPublicKey = " + key(9) + "\n[Peer]")).error.contains("one peer"), true, "two peers");
        same(WgConfig.parse(GOOD.replace("Endpoint = vpn.example.org:51820\n", "")).error.contains("Endpoint"), true, "no endpoint");
        same(WgConfig.parse(GOOD.replace("51820", "99999")).error.contains("port"), true, "a bad port");
        same(WgConfig.parse(GOOD.replace("10.8.0.0/24", "10.8.0.0/99")).error.contains("AllowedIPs"), true, "a bad prefix");
        same(WgConfig.parse(GOOD.replace("MTU = 1380", "MTU = 20")).error.contains("MTU"), true, "a bad MTU");
        same(WgConfig.parse("[Interface]\nPrivateKey = " + key(1) + "\n[Peer]\nPublicKey = " + key(2) + "\nEndpoint = a:1\nAllowedIPs = 10.0.0.0/8\n").error.contains("Address"), true, "no address");
        same(WgConfig.parse("client\ndev tun\nremote vpn.example.org 1194\n").error.contains("WireGuard"), true, "an OpenVPN file is named as not WireGuard");
        same(WgConfig.parse(null).error != null, true, "null");
        StringBuilder big = new StringBuilder(GOOD);
        for (int i = 0; i < 5000; i++) big.append("# padding line ").append(i).append('\n');
        same(WgConfig.parse(big.toString()).error != null, true, "an oversize profile is refused");
        System.out.println("WgConfigTest ok: " + checks + " checks");
    }
}

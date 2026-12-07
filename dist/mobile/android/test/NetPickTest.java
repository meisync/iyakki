// The rules of NetPick over made-up networks. Plain Java, no Android: run by dist/mobile/build-apk.sh before the package is built
//   javac -d OUT src/org/iyakki/mobile/NetPick.java test/NetPickTest.java && java -cp OUT org.iyakki.mobile.NetPickTest
package org.iyakki.mobile;

import java.util.Arrays;
import java.util.Collections;
import java.util.List;

public final class NetPickTest {
    private static int checks;

    private static void same(Object got, Object want, String what) {
        checks++;
        if (!String.valueOf(got).equals(String.valueOf(want))) {
            throw new AssertionError(what + ": got " + got + ", want " + want);
        }
    }

    private static NetPick.Net net(String kind, boolean internet) {
        return new NetPick.Net(kind.equals("vpn"), internet, kind.equals("wifi"), kind.equals("cell"));
    }

    public static void main(String[] args) {
        NetPick.Net vpn = net("vpn", true), wifi = net("wifi", true), cell = net("cell", true), eth = net("eth", true), deadWifi = net("wifi", false);
        // direct, VPN on: Wi-Fi before cellular, never the VPN, whatever the order
        List<NetPick.Net> all = Arrays.asList(vpn, cell, wifi);
        NetPick.Choice c = NetPick.forRadio(all, true);
        same(c.index, 2, "Wi-Fi is preferred");
        same(c.kind, "wifi", "kind");
        same(c.sentence, "The radio goes out directly over Wi-Fi, not through the VPN.", "sentence");
        c = NetPick.forRadio(Arrays.asList(vpn, cell), true);
        same(c.index + " " + c.kind, "1 cellular", "cellular when there is no Wi-Fi");
        same(c.sentence, "The radio goes out directly over the mobile network, not through the VPN.", "sentence");
        c = NetPick.forRadio(Arrays.asList(vpn, eth), true);
        same(c.index + " " + c.kind, "1 other", "another network that is not a VPN");
        // a Wi-Fi that does not reach the internet is not used
        c = NetPick.forRadio(Arrays.asList(deadWifi, vpn, cell), true);
        same(c.index + " " + c.kind, "2 cellular", "a Wi-Fi without internet is skipped");
        // only the VPN is visible to the app: said in words, and the default network is used
        c = NetPick.forRadio(Collections.singletonList(vpn), true);
        same(c.index + " " + c.kind, "-1 vpn", "nothing beside the VPN");
        same(c.sentence, "The phone shows the app no network beside the VPN, so the radio follows the VPN this time.", "sentence");
        c = NetPick.forRadio(Collections.<NetPick.Net>emptyList(), true);
        same(c.index + " " + c.kind, "-1 default", "no network at all");
        // direct, no VPN: the same choice, and the sentence does not speak of a VPN that is not there
        c = NetPick.forRadio(Arrays.asList(cell, wifi), true);
        same(c.index + " " + c.sentence, "1 The radio goes out directly over Wi-Fi (no VPN is on).", "no VPN");
        // follow the VPN: always the app's default network
        c = NetPick.forRadio(all, false);
        same(c.index + " " + c.kind + " " + c.sentence, "-1 vpn The radio follows the VPN, as you chose.", "follow");
        c = NetPick.forRadio(Arrays.asList(wifi), false);
        same(c.index + " " + c.kind, "-1 default", "follow without a VPN");
        // the computer's path
        same(NetPick.computerPath(true, true), "via the VPN", "computer through the VPN");
        same(NetPick.computerPath(true, false), "directly (a VPN is on, but not for this app)", "VPN on for other apps only");
        same(NetPick.computerPath(false, false), "directly", "no VPN");
        System.out.println("NetPickTest: " + checks + " checks pass");
    }
}

// Which network a thing of the app should use when a VPN may be on (EXPERIMENTAL; docs/development/MOBILE-CLIENT-PLAN.md section 15).
// Pure rules over plain facts, no Android class: the activity reads the facts from the phone (ConnectivityManager) and the test
// (dist/mobile/android/test/NetPickTest.java) makes them up. Nothing here knows an address.
package org.iyakki.mobile;

import java.util.List;

final class NetPick {
    /** What is known of one network of the phone. */
    static final class Net {
        final boolean vpn;
        final boolean internet;
        final boolean wifi;
        final boolean cellular;

        Net(boolean vpn, boolean internet, boolean wifi, boolean cellular) {
            this.vpn = vpn;
            this.internet = internet;
            this.wifi = wifi;
            this.cellular = cellular;
        }
    }

    /** The choice: the index of the network in the list (-1: the app's default network, whatever it is), its kind in a word, and a sentence. */
    static final class Choice {
        final int index;
        final String kind; // "wifi", "cellular", "other", "vpn", "default"
        final String sentence;

        Choice(int index, String kind, String sentence) {
            this.index = index;
            this.kind = kind;
            this.sentence = sentence;
        }
    }

    private NetPick() {}

    /**
     * The network for the phone's own radio. `direct` is the person's setting (true: the station's traffic leaves the phone directly,
     * not through a VPN). Direct: the first Wi-Fi network that reaches the internet and is not a VPN, else the first cellular one, else
     * any other that is not a VPN; when there is none, the app's default network with a sentence that says so. Not direct: the app's
     * default network (which is the VPN when one is on for this app).
     */
    static Choice forRadio(List<Net> nets, boolean direct) {
        boolean anyVpn = false;
        for (Net n : nets) {
            anyVpn |= n.vpn;
        }
        if (!direct) {
            return new Choice(-1, anyVpn ? "vpn" : "default", anyVpn ? "The radio follows the VPN, as you chose." : "The radio uses the phone's network (no VPN is on).");
        }
        int wifi = -1, cell = -1, other = -1;
        for (int i = 0; i < nets.size(); i++) {
            Net n = nets.get(i);
            if (n.vpn || !n.internet) {
                continue;
            }
            if (n.wifi && wifi < 0) {
                wifi = i;
            } else if (n.cellular && !n.wifi && cell < 0) {
                cell = i;
            } else if (!n.wifi && !n.cellular && other < 0) {
                other = i;
            }
        }
        String why = anyVpn ? ", not through the VPN." : " (no VPN is on).";
        if (wifi >= 0) {
            return new Choice(wifi, "wifi", "The radio goes out directly over Wi-Fi" + why);
        }
        if (cell >= 0) {
            return new Choice(cell, "cellular", "The radio goes out directly over the mobile network" + why);
        }
        if (other >= 0) {
            return new Choice(other, "other", "The radio goes out directly over the phone's other network" + why);
        }
        return new Choice(-1, anyVpn ? "vpn" : "default", anyVpn
                ? "The phone shows the app no network beside the VPN, so the radio follows the VPN this time."
                : "The phone has no network that reaches the internet right now.");
    }

    /** One line on how this app reaches a computer: through the VPN when the app's own default network is one, else directly. */
    static String computerPath(boolean vpnOn, boolean appDefaultIsVpn) {
        if (appDefaultIsVpn) {
            return "via the VPN";
        }
        return vpnOn ? "directly (a VPN is on, but not for this app)" : "directly";
    }
}

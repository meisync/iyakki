// The phone's own radio goes out directly, also while a VPN is on (EXPERIMENTAL; docs/development/MOBILE-CLIENT-PLAN.md section 15).
//
// Android's player has no way to say which network it uses: it uses the app's default one, which is the VPN when a VPN is on for this
// app. So the player is given an address on the phone itself (http://127.0.0.1:PORT/stream) and this relay fetches the station over
// the network NetPick chose: a Wi-Fi or mobile network that is not a VPN (the person's setting "Radio: direct"), or the app's default
// network ("follow the VPN"). The choice is made again for every connection, so it follows the phone from Wi-Fi to the mobile network.
// Stations are https only, as before; the station's own headers that players read (the content type and its icy- lines) are passed
// on. The relay logs the KIND of network it used (wifi, cellular, vpn), never an address.
package org.iyakki.mobile;

import android.content.Context;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;

import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.Socket;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;

import javax.net.ssl.HttpsURLConnection;

final class RadioRelay {
    /** The networks of the phone as NetPick wants them, and the networks themselves in the same order. */
    static List<NetPick.Net> facts(Context ctx, List<Network> out) {
        ConnectivityManager cm = (ConnectivityManager) ctx.getSystemService(Context.CONNECTIVITY_SERVICE);
        List<NetPick.Net> nets = new ArrayList<>();
        for (Network n : cm.getAllNetworks()) {
            NetworkCapabilities c = cm.getNetworkCapabilities(n);
            if (c == null) {
                continue;
            }
            // "reaches the internet" for an app: the phone says so, has checked it, and lets ordinary apps use it (a mobile operator's own
            // network for calls says internet too, and is closed to apps: found on a real phone, where it was picked first and failed)
            boolean usable = c.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) && c.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) && c.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_RESTRICTED);
            nets.add(new NetPick.Net(c.hasTransport(NetworkCapabilities.TRANSPORT_VPN), usable, c.hasTransport(NetworkCapabilities.TRANSPORT_WIFI),
                    c.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR)));
            if (out != null) {
                out.add(n);
            }
        }
        return nets;
    }

    /** What the last connection of the relay used: the kind of network, and the sentence for the screen. */
    static volatile String lastKind = "";
    static volatile String lastSentence = "";
    /** The phone refused a connection outside the VPN at least once (the VPN that covers this app allows no way around it). */
    static volatile boolean bypassRefused;

    private final Context ctx;
    private final String station;
    private final boolean direct;
    private final ServerSocket server;
    private volatile boolean stopped;

    /** A relay for one station (`url` is https, checked by the caller). `direct`: not through a VPN when there is another network. */
    RadioRelay(Context ctx, String url, boolean direct) throws IOException {
        this.ctx = ctx.getApplicationContext();
        this.station = url;
        this.direct = direct;
        ServerSocket ss = new ServerSocket();
        ss.setReuseAddress(true);
        ss.bind(new InetSocketAddress(InetAddress.getByAddress(new byte[] {127, 0, 0, 1}), 0), 4);
        this.server = ss;
        Thread t = new Thread(new Runnable() {
            @Override
            public void run() {
                while (!stopped) {
                    final Socket client;
                    try {
                        client = server.accept();
                    } catch (IOException e) {
                        return;
                    }
                    Thread c = new Thread(new Runnable() {
                        @Override
                        public void run() {
                            serve(client);
                        }
                    }, "radio-relay-conn");
                    c.setDaemon(true);
                    c.start();
                }
            }
        }, "radio-relay");
        t.setDaemon(true);
        t.start();
    }

    /** What the player is given. */
    String localUrl() {
        return "http://127.0.0.1:" + server.getLocalPort() + "/stream";
    }

    void stop() {
        stopped = true;
        try {
            server.close();
        } catch (IOException e) {
            // closing a closed socket
        }
    }

    private void serve(Socket client) {
        HttpURLConnection up = null;
        try {
            client.setSoTimeout(15000);
            // the player's request: only whether it asks for the station's title lines matters
            InputStream in = client.getInputStream();
            StringBuilder head = new StringBuilder();
            byte[] one = new byte[1];
            while (head.length() < 8192 && !head.toString().endsWith("\r\n\r\n")) {
                if (in.read(one) < 0) {
                    return;
                }
                head.append((char) one[0]);
            }
            boolean wantsTitles = head.toString().toLowerCase(java.util.Locale.ROOT).contains("icy-metadata: 1");
            List<Network> networks = new ArrayList<>();
            List<NetPick.Net> nets = facts(ctx, networks);
            URL u = new URL(station);
            int status = 0;
            // the chosen network first; one that does not carry the station is struck from the list and the choice is made again
            // (at most three times), so a network that only looks usable does not silence the radio
            for (int attempt = 0; attempt < 3; attempt++) {
                NetPick.Choice choice = NetPick.forRadio(nets, direct);
                lastKind = choice.kind;
                lastSentence = choice.sentence;
                android.util.Log.i("IyakkiShell", "radio relay: upstream on " + choice.kind + (direct ? " (direct asked)" : " (following the VPN)") + (attempt > 0 ? ", try " + (attempt + 1) : ""));
                try {
                    up = (HttpURLConnection) (choice.index >= 0 ? networks.get(choice.index).openConnection(u) : u.openConnection());
                    if (!(up instanceof HttpsURLConnection)) {
                        throw new IOException("not https");
                    }
                    up.setConnectTimeout(8000);
                    up.setReadTimeout(15000);
                    up.setInstanceFollowRedirects(true);
                    up.setRequestProperty("User-Agent", "IYAKKI-Radio/1.0");
                    if (wantsTitles) {
                        up.setRequestProperty("Icy-MetaData", "1");
                    }
                    status = up.getResponseCode();
                    break;
                } catch (IOException e) {
                    // "not permitted" is the phone's answer when the VPN that covers this app does not let an app go around it
                    boolean refused = String.valueOf(e.getMessage()).contains("EPERM") || String.valueOf(e.getCause()).contains("EPERM");
                    if (refused && choice.index >= 0) {
                        bypassRefused = true;
                    }
                    android.util.Log.i("IyakkiShell", "radio relay: " + choice.kind + " did not carry the station (" + e.getClass().getSimpleName() + (refused ? ", not permitted: the VPN does not let this app go around it" : "") + ")");
                    up.disconnect();
                    up = null;
                    if (choice.index < 0) {
                        throw e;
                    }
                    NetPick.Net n = nets.get(choice.index);
                    nets.set(choice.index, new NetPick.Net(n.vpn, false, n.wifi, n.cellular));
                }
            }
            if (up == null) {
                throw new IOException("no network carried the station");
            }
            OutputStream out = client.getOutputStream();
            if (status != 200) {
                out.write(("HTTP/1.0 502 Bad Gateway\r\nConnection: close\r\n\r\n").getBytes(StandardCharsets.ISO_8859_1));
                return;
            }
            StringBuilder answer = new StringBuilder("HTTP/1.0 200 OK\r\n");
            String type = up.getContentType();
            answer.append("Content-Type: ").append(type == null ? "audio/mpeg" : type.replaceAll("[\r\n]", "")).append("\r\n");
            for (Map.Entry<String, List<String>> h : up.getHeaderFields().entrySet()) {
                String name = h.getKey();
                if (name != null && name.toLowerCase(java.util.Locale.ROOT).startsWith("icy-") && !h.getValue().isEmpty()) {
                    answer.append(name.replaceAll("[\r\n:]", "")).append(": ").append(h.getValue().get(0).replaceAll("[\r\n]", "")).append("\r\n");
                }
            }
            answer.append("Connection: close\r\n\r\n");
            out.write(answer.toString().getBytes(StandardCharsets.ISO_8859_1));
            client.setSoTimeout(0);
            InputStream body = up.getInputStream();
            byte[] buf = new byte[8192];
            int n;
            while (!stopped && (n = body.read(buf)) >= 0) {
                out.write(buf, 0, n);
            }
        } catch (IOException | RuntimeException e) {
            android.util.Log.i("IyakkiShell", "radio relay: ended (" + e.getClass().getSimpleName() + ")");
            try {
                client.getOutputStream().write("HTTP/1.0 502 Bad Gateway\r\nConnection: close\r\n\r\n".getBytes(StandardCharsets.ISO_8859_1));
            } catch (IOException ignored) {
                // the player hung up
            }
        } finally {
            if (up != null) {
                up.disconnect();
            }
            try {
                client.close();
            } catch (IOException e) {
                // already closed
            }
        }
    }
}

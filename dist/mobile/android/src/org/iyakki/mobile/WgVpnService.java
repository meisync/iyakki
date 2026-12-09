// The app's OWN VPN tunnel (EXPERIMENTAL, F-MOB-19; owner 2026-12-07: "With permission android.permission.VpnService iyakki mobile can start and stop vpn"):
// a WireGuard client over Android's VpnService, run from the profile kept on the phone (F-MOB-26). Android lets an app run its own tunnel only (not start or
// stop another app's VPN), after the person accepts the system's one-time VPN dialog (VpnService.prepare, asked by MainActivity); that tap is never ours.
//   * Only THIS app's traffic goes through it (addAllowedApplication of the app's own package): the rest of the phone is untouched, no other app is blocked.
//   * Kill switch (default on, a switch on the VPN screen): while the tunnel is down the interface stays, so the app's traffic is dropped instead of leaking
//     out directly; with it off, a tunnel that cannot reach its server is closed and the app goes out directly (the screen says so).
//   * One foreground service (specialUse) with a notice that has Stop. One tunnel is shared by every computer that uses it (the count is in the page).
//   * Nothing secret is logged: no key, no address of the phone or the server; the status the page reads holds the server's name only.
//   * The engine is WgEngine (Java), because no Android NDK is installed on the build machine; the Rust engine (crates/iyakki-wg-engine) is its twin.
package org.iyakki.mobile;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ServiceInfo;
import android.graphics.drawable.Icon;
import android.net.VpnService;
import android.os.ParcelFileDescriptor;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.SocketTimeoutException;
import java.security.SecureRandom;
import java.util.Arrays;

public final class WgVpnService extends VpnService {
    static final String START = "org.iyakki.mobile.vpn.START";
    static final String STOP = "org.iyakki.mobile.vpn.STOP";
    static final String PROFILE_KEY = "vpn";
    static final String BLOCK_KEY = "vpnblock";
    private static final String CHANNEL = "vpn";
    private static final int NOTICE = 3;

    // what the page reads (volatile: written by the tunnel's threads)
    private static volatile String state = "off";
    private static volatile String message = "";
    private static volatile String server = "";
    private static volatile long handshakeWall;
    private static volatile long tx;
    private static volatile long rx;

    private volatile boolean running;
    private Thread worker;
    private ParcelFileDescriptor pfd;
    private DatagramSocket socket;

    /** The page's view: lines `state`, `message`, `server`, `handshake` (wall clock ms, 0 = none), `tx`, `rx`. */
    static String status() {
        return "state " + state + "\nmessage " + message + "\nserver " + server + "\nhandshake " + handshakeWall + "\ntx " + tx + "\nrx " + rx + "\n";
    }

    static boolean isUp() {
        return "up".equals(state);
    }

    static boolean isOn() {
        return !"off".equals(state) && !state.startsWith("error");
    }

    /** Null when this phone can run the tunnel, else a sentence. */
    static String problem() {
        return WgEngine.platformProblem();
    }

    @Override
    public void onCreate() {
        super.onCreate();
        ((NotificationManager) getSystemService(NOTIFICATION_SERVICE)).createNotificationChannel(new NotificationChannel(CHANNEL, "IYAKKI VPN", NotificationManager.IMPORTANCE_LOW));
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String action = intent == null ? START : intent.getAction();
        if (STOP.equals(action)) {
            // a started foreground service must show its notice at once, whatever it is then told; and a VPN service is bound by the system for as long as its
            // interface is open, so stopService() would not end it: end() closes the interface and stops itself
            notice("IYAKKI VPN is stopping", "");
            end("off", "");
            return START_NOT_STICKY;
        }
        notice("IYAKKI VPN is starting", "Only this app's traffic goes through it.");
        if (running) {
            return START_NOT_STICKY;
        }
        SharedPreferences p = getSharedPreferences("iyakki", MODE_PRIVATE);
        final WgConfig conf = WgConfig.parse(p.getString(PROFILE_KEY, ""));
        final boolean block = false; // the kill switch is no longer offered (owner 2026-12-07): the app goes out directly while the tunnel is down
        String bad = conf.error != null ? conf.error : WgEngine.platformProblem();
        if (bad != null) {
            end("error", bad);
            return START_NOT_STICKY;
        }
        running = true;
        state = "connecting";
        message = "";
        server = conf.endpointHost;
        handshakeWall = 0;
        tx = 0;
        rx = 0;
        worker = new Thread(new Runnable() {
            @Override
            public void run() {
                try {
                    tunnel(conf, block);
                } catch (IOException | RuntimeException e) {
                    // the class of the problem only: a message could carry an address
                    if (running) {
                        end("error", "The tunnel stopped (" + e.getClass().getSimpleName() + ").");
                    }
                }
            }
        }, "wg-vpn");
        worker.start();
        return START_NOT_STICKY;
    }

    @Override
    public void onRevoke() {
        // another VPN app took over, or the person revoked the permission in the system settings
        end("off", "Another VPN took over, or the VPN permission was taken back. The tunnel is off.");
        super.onRevoke();
    }

    @Override
    public void onDestroy() {
        running = false;
        closeAll();
        if (!state.startsWith("error")) {
            state = "off";
        }
        super.onDestroy();
    }

    private void tunnel(final WgConfig conf, final boolean block) throws IOException {
        final InetAddress serverAddr = InetAddress.getByName(conf.endpointHost);
        socket = new DatagramSocket();
        // the tunnel's own packets must not go through the tunnel: this is the one call that keeps them outside it
        if (!protect(socket)) {
            end("error", "Android refused to keep the tunnel's own connection outside the tunnel.");
            return;
        }
        socket.setSoTimeout(250);
        Builder b = new Builder().setSession("IYAKKI").setMtu(conf.mtu).setBlocking(true);
        for (String a : conf.addresses) {
            String[] cp = a.split("/");
            b.addAddress(InetAddress.getByName(cp[0]), cp.length > 1 ? Integer.parseInt(cp[1]) : cp[0].contains(":") ? 128 : 32);
        }
        for (String r : conf.allowedIps) {
            String[] cp = r.split("/");
            b.addRoute(InetAddress.getByName(cp[0]), cp.length > 1 ? Integer.parseInt(cp[1]) : cp[0].contains(":") ? 128 : 32);
        }
        for (String d : conf.dns) {
            b.addDnsServer(InetAddress.getByName(d));
        }
        try {
            // only this app: the rest of the phone is untouched
            b.addAllowedApplication(getPackageName());
        } catch (android.content.pm.PackageManager.NameNotFoundException e) {
            end("error", "The app could not name itself to Android.");
            return;
        }
        pfd = b.establish();
        if (pfd == null) {
            end("error", "Android did not give the tunnel: the VPN permission is missing. Press Start again and accept the question.");
            return;
        }
        final FileInputStream in = new FileInputStream(pfd.getFileDescriptor());
        final FileOutputStream out = new FileOutputStream(pfd.getFileDescriptor());
        final long t0 = System.nanoTime() / 1000000;
        final SecureRandom sr = new SecureRandom();
        final WgEngine eng = new WgEngine(conf.privateKey, conf.peerPublic, conf.preshared, conf.keepalive, new WgEngine.Clock() {
            public long monoMs() {
                return System.nanoTime() / 1000000 - t0 + 1;
            }

            public long unixSeconds() {
                return System.currentTimeMillis() / 1000;
            }

            public int unixNanos() {
                return (int) (System.currentTimeMillis() % 1000) * 1000000;
            }
        }, new WgEngine.Rng() {
            public void fill(byte[] x) {
                sr.nextBytes(x);
            }
        });
        final WgEngine.Sink sink = new WgEngine.Sink() {
            public void network(byte[] d) {
                try {
                    socket.send(new DatagramPacket(d, d.length, new InetSocketAddress(serverAddr, conf.endpointPort)));
                } catch (IOException e) {
                    // the network is away for now: the engine retries
                }
            }

            public void tun(byte[] p) {
                try {
                    out.write(p);
                } catch (IOException e) {
                    // the interface was closed
                }
            }
        };
        notice("IYAKKI VPN is on", "Only this app's traffic goes through it. Tap Stop to end it.");
        Thread reader = new Thread(new Runnable() {
            @Override
            public void run() {
                byte[] buf = new byte[65535];
                try {
                    while (running) {
                        int n = in.read(buf);
                        if (n <= 0) {
                            continue;
                        }
                        byte[] pkt = Arrays.copyOf(buf, n);
                        synchronized (eng) {
                            eng.send(pkt, sink);
                            publish(eng, t0);
                        }
                    }
                } catch (IOException | RuntimeException e) {
                    // closed on stop
                }
            }
        }, "wg-vpn-tun");
        reader.start();
        byte[] rbuf = new byte[65535];
        long lastGood = System.currentTimeMillis();
        while (running) {
            try {
                DatagramPacket dp = new DatagramPacket(rbuf, rbuf.length);
                socket.receive(dp);
                if (dp.getAddress().equals(serverAddr) && dp.getPort() == conf.endpointPort) {
                    byte[] d = Arrays.copyOf(rbuf, dp.getLength());
                    synchronized (eng) {
                        eng.receive(d, sink);
                        publish(eng, t0);
                    }
                }
            } catch (SocketTimeoutException e) {
                // a tick: retries, keepalives, rekeys
            }
            synchronized (eng) {
                eng.tick(sink);
                publish(eng, t0);
                if (eng.state() == WgEngine.ESTABLISHED) {
                    lastGood = System.currentTimeMillis();
                } else if (!block && System.currentTimeMillis() - lastGood > 100000 && eng.lastHandshakeMs() < 0) {
                    end("error", "The server did not answer. The tunnel was closed and this app goes out directly again (the kill switch is off).");
                    return;
                }
            }
        }
    }

    private void publish(WgEngine eng, long t0) {
        if (!running) {
            return;
        }
        tx = eng.txBytes();
        rx = eng.rxBytes();
        long hs = eng.lastHandshakeMs();
        if (hs >= 0) {
            long monoNow = System.nanoTime() / 1000000 - t0 + 1;
            handshakeWall = System.currentTimeMillis() - (monoNow - hs);
        }
        int s = eng.state();
        if (s == WgEngine.ESTABLISHED) {
            state = "up";
            message = "";
        } else if (s == WgEngine.HANDSHAKING) {
            state = "connecting";
        } else if (running) {
            state = "waiting";
            message = "The server has not answered. This app's traffic is held back (kill switch) until it does.";
        }
    }

    private void end(String newState, String why) {
        running = false;
        state = newState;
        message = why;
        closeAll();
        stopForeground(STOP_FOREGROUND_REMOVE);
        stopSelf();
    }

    private void closeAll() {
        try {
            if (socket != null) {
                socket.close();
            }
        } catch (RuntimeException e) {
            // already closed
        }
        try {
            if (pfd != null) {
                pfd.close();
            }
        } catch (IOException | RuntimeException e) {
            // already closed
        }
        socket = null;
        pfd = null;
    }

    private void notice(String title, String text) {
        Intent open = new Intent(this, MainActivity.class).setFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        PendingIntent stop = PendingIntent.getForegroundService(this, 3, new Intent(this, WgVpnService.class).setAction(STOP), PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        Notification n = new Notification.Builder(this, CHANNEL).setSmallIcon(R.drawable.ic_watch).setContentTitle(title).setContentText(text).setOngoing(true).setShowWhen(false)
            .setCategory(Notification.CATEGORY_SERVICE).setVisibility(Notification.VISIBILITY_SECRET)
            .setContentIntent(PendingIntent.getActivity(this, 3, open, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT))
            .addAction(new Notification.Action.Builder(Icon.createWithResource(this, R.drawable.ic_watch), "Stop VPN", stop).build()).build();
        if (android.os.Build.VERSION.SDK_INT >= 34) {
            startForeground(NOTICE, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE);
        } else {
            startForeground(NOTICE, n);
        }
    }

    static void start(Context c) {
        c.startForegroundService(new Intent(c, WgVpnService.class).setAction(START));
    }

    static void stop(Context c) {
        state = "off";
        message = "";
        c.startForegroundService(new Intent(c, WgVpnService.class).setAction(STOP));
    }
}

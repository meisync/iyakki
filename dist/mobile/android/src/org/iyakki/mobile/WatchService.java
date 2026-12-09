// The phone's background watching (EXPERIMENTAL; plan: docs/development/MOBILE-CLIENT-PLAN.md section 17, F-MOB-122, F-MOB-123): for each computer the person
// switched Watching on for, ONE connection through the pinned relay (the same relay and device key the app uses), kept by a hidden copy of the computer's own
// client page (`?watch=1`), which signs in with the kept sign-in ticket (never a password) and asks the computer to tell it when an agent waits. What it is
// told becomes an Android notice. No Google services: this connection is the mechanism. A small ongoing notice says it is on. It stops when the person
// switches it off, forgets the computer, or the computer signs the phone out; it waits and tries again (5 s doubling to 5 min) when the network or the
// computer goes away; while the person has that computer open in the app, its watcher is paused (one session per ticket, one relay per computer).
// Nothing is logged but the kind of an event; a title is never logged; the notice on the lock screen says only that an agent needs you.
package org.iyakki.mobile;

import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.RemoteInput;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.ServiceInfo;
import android.graphics.drawable.Icon;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.Uri;
import android.net.http.SslError;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.webkit.JavascriptInterface;
import android.webkit.SslErrorHandler;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import java.io.ByteArrayInputStream;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;

public final class WatchService extends Service {
    static final String START = "org.iyakki.mobile.watch.START";
    static final String STOP = "org.iyakki.mobile.watch.STOP";
    static final String LIST_KEY = "watch.list";
    private static final String CHANNEL_ONGOING = "watching";
    private static final String CHANNEL_WAITING = "agents";
    private static final int ONGOING = 2;
    private static final String TAG = "IyakkiWatch";

    /** The one running service, for the notice buttons (same process). */
    static volatile WatchService instance;
    /** Computers the person has open in the app now: their watcher waits (one session per ticket, one relay per computer). */
    private static final Set<String> PAUSED = Collections.synchronizedSet(new HashSet<String>());
    /** What each computer's watcher says, by key, for the app's page: connecting, watching, reconnecting, signin, stopped. */
    /** What each watcher last heard waiting on its computer (F-MOB-28), kept in memory only. */
    private static final Map<String, Integer> COUNTS = Collections.synchronizedMap(new HashMap<String, Integer>());
    private static final Map<String, String> STATES = Collections.synchronizedMap(new HashMap<String, String>());

    private final Handler main = new Handler(Looper.getMainLooper());
    private final Map<String, Watcher> watchers = new HashMap<String, Watcher>();
    private ConnectivityManager.NetworkCallback network;

    // ------------------------------------------------------------------------------------------------ what the app calls

    static SharedPreferences prefs(Context c) {
        return c.getSharedPreferences("iyakki", MODE_PRIVATE);
    }

    static List<Watch.Entry> list(Context c) {
        return Watch.decode(prefs(c).getString(LIST_KEY, ""));
    }

    static int countOf(String key) {
        Integer n = COUNTS.get(key);
        return n == null ? -1 : n;
    }

    static String stateOf(String key) {
        String s = STATES.get(key);
        return s == null ? "off" : s;
    }

    /** Make the service match the list kept on the phone: start it when there is a computer to watch, stop it when there is none. */
    static void sync(Context c) {
        if (list(c).isEmpty()) {
            if (instance != null) {
                c.startService(new Intent(c, WatchService.class).setAction(STOP));
            }
            return;
        }
        c.startForegroundService(new Intent(c, WatchService.class).setAction(START));
    }

    /** The person opens this computer in the app: its watcher lets go of the relay and the session first (called off the main thread). */
    static void pause(final String key) {
        PAUSED.add(key);
        final WatchService s = instance;
        if (s == null) {
            return;
        }
        final CountDownLatch done = new CountDownLatch(1);
        s.main.post(new Runnable() {
            @Override
            public void run() {
                Watcher w = s.watchers.get(key);
                if (w != null) {
                    w.stop("paused");
                }
                done.countDown();
            }
        });
        try {
            done.await(3, TimeUnit.SECONDS);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }

    static void resume(Context c, String key) {
        PAUSED.remove(key);
        sync(c);
    }

    // ------------------------------------------------------------------------------------------------ the service

    @Override
    public IBinder onBind(Intent intent) {
        return null;
    }

    @Override
    public void onCreate() {
        super.onCreate();
        instance = this;
        NotificationManager nm = (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
        nm.createNotificationChannel(new NotificationChannel(CHANNEL_ONGOING, "IYAKKI is watching", NotificationManager.IMPORTANCE_LOW));
        NotificationChannel c = new NotificationChannel(CHANNEL_WAITING, Watch.CHANNEL_WAITING_NAME, NotificationManager.IMPORTANCE_HIGH);
        c.setDescription("An agent on one of your computers needs your answer.");
        nm.createNotificationChannel(c);
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int startId) {
        String action = intent == null ? START : intent.getAction();
        // a service started as a foreground service must show its notice at once, whatever it is then told
        showOngoing();
        if (STOP.equals(action)) {
            prefs(this).edit().putString(LIST_KEY, "").commit();
            stopAll();
            stopForeground(STOP_FOREGROUND_REMOVE);
            stopSelf();
            return START_NOT_STICKY;
        }
        List<Watch.Entry> entries = list(this);
        Set<String> keep = new HashSet<String>();
        for (Watch.Entry e : entries) {
            keep.add(e.key());
            if (!watchers.containsKey(e.key())) {
                watchers.put(e.key(), new Watcher(e));
            }
            Watcher w = watchers.get(e.key());
            if (!PAUSED.contains(e.key()) && !w.running() && !w.parked) {
                w.start();
            }
        }
        for (String k : new ArrayList<String>(watchers.keySet())) {
            if (!keep.contains(k)) {
                watchers.remove(k).stop("removed");
                STATES.remove(k);
                COUNTS.remove(k);
            }
        }
        if (entries.isEmpty()) {
            stopForeground(STOP_FOREGROUND_REMOVE);
            stopSelf();
            return START_NOT_STICKY;
        }
        watchNetwork();
        showOngoing();
        return START_STICKY;
    }

    @Override
    public void onDestroy() {
        stopAll();
        if (network != null) {
            try {
                ((ConnectivityManager) getSystemService(CONNECTIVITY_SERVICE)).unregisterNetworkCallback(network);
            } catch (RuntimeException e) {
                // already gone
            }
            network = null;
        }
        instance = null;
        super.onDestroy();
    }

    private void stopAll() {
        for (Watcher w : new ArrayList<Watcher>(watchers.values())) {
            w.stop("stopped");
        }
        watchers.clear();
        STATES.clear();
        COUNTS.clear();
    }

    /** A network that comes back ends the waiting: every watcher that is not watching tries at once. */
    private void watchNetwork() {
        if (network != null) {
            return;
        }
        network = new ConnectivityManager.NetworkCallback() {
            @Override
            public void onAvailable(Network n) {
                main.post(new Runnable() {
                    @Override
                    public void run() {
                        for (Watcher w : watchers.values()) {
                            if (!w.running() && !w.parked && !PAUSED.contains(w.e.key())) {
                                w.attempt = 0;
                                w.start();
                            }
                        }
                    }
                });
            }
        };
        ((ConnectivityManager) getSystemService(CONNECTIVITY_SERVICE)).registerDefaultNetworkCallback(network);
    }

    private void showOngoing() {
        int computers = 0, watching = 0;
        for (Watch.Entry e : list(this)) {
            computers++;
            if ("watching".equals(stateOf(e.key()))) {
                watching++;
            }
        }
        Intent open = new Intent(this, MainActivity.class).setFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        PendingIntent stop = PendingIntent.getService(this, 1, new Intent(this, WatchService.class).setAction(STOP), PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        Notification n = new Notification.Builder(this, CHANNEL_ONGOING).setSmallIcon(R.drawable.ic_watch).setContentTitle(Watch.ongoing(computers, watching)).setContentText("Tap to open. Switch it off per computer in the app.")
                .setOngoing(true).setShowWhen(false).setCategory(Notification.CATEGORY_SERVICE).setVisibility(Notification.VISIBILITY_SECRET)
                .setContentIntent(PendingIntent.getActivity(this, 1, open, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT))
                .addAction(new Notification.Action.Builder(Icon.createWithResource(this, R.drawable.ic_watch), "Stop watching", stop).build()).build();
        if (android.os.Build.VERSION.SDK_INT >= 34) {
            startForeground(ONGOING, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE);
        } else {
            startForeground(ONGOING, n);
        }
    }

    /** A button of a notice: `kind` reply (the words were typed in the notice) or snooze. */
    void act(String key, String run, String kind, String text) {
        Watcher w = watchers.get(key);
        if (w == null || w.view == null || !Watch.safeId(run)) {
            return;
        }
        if ("reply".equals(kind) && text != null && !text.trim().isEmpty()) {
            w.note(run, "Sending your reply...", null);
            w.view.evaluateJavascript("window.IyakkiWatchPage && window.IyakkiWatchPage.reply(" + MainActivity.quote(run) + "," + MainActivity.quote(text) + ");", null);
        } else if ("snooze".equals(kind)) {
            ((NotificationManager) getSystemService(NOTIFICATION_SERVICE)).cancel(w.noteId(run));
            w.view.evaluateJavascript("window.IyakkiWatchPage && window.IyakkiWatchPage.snooze(" + MainActivity.quote(run) + "," + w.lastNow + ");", null);
        }
    }

    // ------------------------------------------------------------------------------------------------ one computer

    private final class Watcher {
        final Watch.Entry e;
        PinnedRelay relay;
        WebView view;
        int attempt;
        long lastNow;
        /** Stopped for good until the person switches it on again (signed out, certificate changed, the computer says no). */
        boolean parked;
        String lastRun = "";
        final Set<String> notified = new LinkedHashSet<String>();
        private Runnable retry;
        private int generation;

        Watcher(Watch.Entry e) {
            this.e = e;
        }

        boolean running() {
            return view != null || relay != null || retry != null;
        }

        void state(String s) {
            STATES.put(e.key(), s);
            showOngoing();
        }

        int noteId(String run) {
            return (e.key() + "/" + run).hashCode() & 0x7fffffff;
        }

        void start() {
            if (view != null || parked) {
                return;
            }
            if (retry != null) {
                main.removeCallbacks(retry);
                retry = null;
            }
            state(attempt == 0 ? "connecting" : "reconnecting");
            final int gen = ++generation;
            new Thread(new Runnable() {
                @Override
                public void run() {
                    final PinnedRelay r;
                    try {
                        r = startRelay();
                        r.upstream().close();
                    } catch (final PinnedRelay.Problem p) {
                        main.post(new Runnable() { public void run() { if (gen == generation) { failed(p.kind); } } });
                        return;
                    } catch (java.io.IOException io) {
                        main.post(new Runnable() { public void run() { if (gen == generation) { failed("io"); } } });
                        return;
                    }
                    main.post(new Runnable() {
                        @Override
                        public void run() {
                            if (gen != generation) {
                                r.stop();
                                return;
                            }
                            relay = r;
                            open(r);
                        }
                    });
                }
            }, "watch-relay").start();
        }

        /** The relay on this computer's own local port (the page's storage, its device key, belongs to that port). */
        private PinnedRelay startRelay() throws java.io.IOException {
            final String key = MainActivity.portKey(e.addr, e.pin);
            final int port = prefs(WatchService.this).getInt(key, 0);
            PinnedRelay.Listener l = new PinnedRelay.Listener() {
                @Override
                public void connected() {
                }

                @Override
                public void failed(final PinnedRelay.Problem p) {
                    final int gen = generation;
                    main.post(new Runnable() { public void run() { if (gen == generation && view != null) { Watcher.this.failed(p.kind); } } });
                }
            };
            synchronized (MainActivity.RELAYS) {
                PinnedRelay old = MainActivity.RELAYS.remove(key);
                if (old != null) {
                    old.stop();
                }
                PinnedRelay r = null;
                java.io.IOException last = null;
                for (int i = 0; i < 15 && r == null; i++) {
                    try {
                        r = new PinnedRelay(e.addr, e.pin, port, l);
                    } catch (java.io.IOException io) {
                        last = io;
                        if (port == 0) {
                            break;
                        }
                        try {
                            Thread.sleep(100);
                        } catch (InterruptedException ie) {
                            break;
                        }
                    }
                }
                if (r == null) {
                    // never a new port here: that would cost the page its saved device key; the app's own open decides that
                    throw last == null ? new java.io.IOException("no port") : last;
                }
                if (r.localPort() != port) {
                    prefs(WatchService.this).edit().putInt(key, r.localPort()).commit();
                }
                MainActivity.RELAYS.put(key, r);
                return r;
            }
        }

        private void open(final PinnedRelay r) {
            final String origin = "http://127.0.0.1:" + r.localPort();
            WebView v = new WebView(getApplicationContext());
            WebSettings s = v.getSettings();
            s.setJavaScriptEnabled(true);
            s.setDomStorageEnabled(true);
            s.setDatabaseEnabled(true);
            s.setAllowFileAccess(false);
            s.setAllowContentAccess(false);
            s.setGeolocationEnabled(false);
            s.setSaveFormData(false);
            s.setSupportMultipleWindows(false);
            // the same name the computer lists this phone under as the app's own view
            s.setUserAgentString(s.getUserAgentString() + " IYAKKI-App/1.0 (" + String.valueOf(android.os.Build.MODEL).replaceAll("[^A-Za-z0-9 ._-]", "") + ")");
            v.addJavascriptInterface(new Bridge(), "IyakkiWatch");
            v.setWebViewClient(new WebViewClient() {
                @Override
                public void onReceivedSslError(WebView view, SslErrorHandler handler, SslError error) {
                    handler.cancel();
                }

                @Override
                public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                    return !String.valueOf(request.getUrl()).startsWith(origin + "/");
                }

                @Override
                public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                    Uri u = request.getUrl();
                    String scheme = u.getScheme();
                    if ("data".equals(scheme) || "blob".equals(scheme) || "about".equals(scheme) || String.valueOf(u).startsWith(origin + "/")) {
                        return null;
                    }
                    return new WebResourceResponse("text/plain", "utf-8", 403, "Refused", new HashMap<String, String>(), new ByteArrayInputStream(new byte[0]));
                }

                @Override
                public void onReceivedError(WebView view, WebResourceRequest request, android.webkit.WebResourceError error) {
                    if (request.isForMainFrame()) {
                        failed("page");
                    }
                }

                @Override
                public void onReceivedHttpError(WebView view, WebResourceRequest request, WebResourceResponse response) {
                    if (request.isForMainFrame() && response.getStatusCode() != 502) {
                        park("The computer's client page is off (Settings, Remote access, Connect a client).");
                    } else if (request.isForMainFrame()) {
                        failed("unreachable");
                    }
                }
            });
            view = v;
            v.loadUrl(Watch.pageUrl(r.localPort(), e.pin));
        }

        /** The connection is gone or never came: wait, then try again (5 s doubling to 5 min). */
        void failed(String kind) {
            android.util.Log.i(TAG, "watch: " + kind);
            if ("certificate".equals(kind)) {
                park("This is not the computer you paired any more (its certificate changed). Pair it again in the app.");
                return;
            }
            teardown();
            state("reconnecting");
            final long wait = Watch.backoffMs(attempt++);
            retry = new Runnable() {
                @Override
                public void run() {
                    retry = null;
                    start();
                }
            };
            main.postDelayed(retry, wait);
        }

        /** Stopped until the person switches Watching on again: say why once. */
        void park(String why) {
            teardown();
            parked = true;
            state("stopped");
            nm().notify(noteId("stopped"), new Notification.Builder(WatchService.this, CHANNEL_WAITING).setSmallIcon(R.drawable.ic_watch).setContentTitle("Watching stopped: " + e.name).setContentText(why).setStyle(new Notification.BigTextStyle().bigText(why))
                    .setAutoCancel(true).setContentIntent(openApp(noteId("stopped"), "")).build());
        }

        void teardown() {
            generation++;
            if (retry != null) {
                main.removeCallbacks(retry);
                retry = null;
            }
            if (view != null) {
                try {
                    view.stopLoading();
                    view.destroy();
                } catch (RuntimeException ex) {
                    // already gone
                }
                view = null;
            }
            if (relay != null) {
                relay.stop();
                synchronized (MainActivity.RELAYS) {
                    MainActivity.RELAYS.values().remove(relay);
                }
                relay = null;
            }
        }

        /** Let go of everything (paused, removed, the service ends). The notices stay until the person answers them. */
        void stop(String why) {
            teardown();
            attempt = 0;
            if (!"paused".equals(why)) {
                STATES.remove(e.key());
            } else {
                STATES.put(e.key(), "paused");
            }
        }

        NotificationManager nm() {
            return (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
        }

        PendingIntent openApp(int code, String run) {
            Intent i = new Intent(WatchService.this, MainActivity.class).setFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_SINGLE_TOP).putExtra("watch_addr", e.addr).putExtra("watch_pin", e.pin).putExtra("watch_run", run);
            return PendingIntent.getActivity(WatchService.this, code, i, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT);
        }

        /** Raise or update the notice of one agent. `item` null: only change the line (after a reply). */
        void note(String run, String line, Watch.Item item) {
            Notification.Builder b = new Notification.Builder(WatchService.this, CHANNEL_WAITING).setSmallIcon(R.drawable.ic_watch).setAutoCancel(true).setCategory(Notification.CATEGORY_MESSAGE)
                    .setVisibility(Notification.VISIBILITY_PRIVATE).setOnlyAlertOnce(item == null).setContentIntent(openApp(noteId(run), run)).setWhen(System.currentTimeMillis()).setShowWhen(true);
            b.setPublicVersion(new Notification.Builder(WatchService.this, CHANNEL_WAITING).setSmallIcon(R.drawable.ic_watch).setContentTitle(Watch.PUBLIC_LINE).build());
            if (item != null) {
                b.setContentTitle(Watch.title(item)).setContentText(e.name);
                if (item.canReply()) {
                    Intent ri = new Intent(WatchService.this, WatchActionReceiver.class).setAction("reply").putExtra("key", e.key()).putExtra("run", run);
                    b.addAction(new Notification.Action.Builder(Icon.createWithResource(WatchService.this, R.drawable.ic_watch), "Reply", PendingIntent.getBroadcast(WatchService.this, noteId(run), ri, PendingIntent.FLAG_MUTABLE | PendingIntent.FLAG_UPDATE_CURRENT))
                            .addRemoteInput(new RemoteInput.Builder("reply").setLabel("Reply to the agent").build()).setAllowGeneratedReplies(false).build());
                }
                Intent si = new Intent(WatchService.this, WatchActionReceiver.class).setAction("snooze").putExtra("key", e.key()).putExtra("run", run);
                b.addAction(new Notification.Action.Builder(Icon.createWithResource(WatchService.this, R.drawable.ic_watch), "Snooze 1 h", PendingIntent.getBroadcast(WatchService.this, noteId(run) ^ 0x1000000, si, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT)).build());
            } else {
                b.setContentTitle(line).setContentText(e.name).setTimeoutAfter(15000);
            }
            lastRun = run;
            nm().notify(noteId(run), b.build());
        }

        void onWaiting(String text) {
            Watch.Summary s = Watch.parse(text);
            if (s == null) {
                return;
            }
            lastNow = s.now;
            COUNTS.put(e.key(), s.count);
            Watch.Diff d = Watch.diff(notified, s);
            for (String gone : d.cancel) {
                nm().cancel(noteId(gone));
            }
            if (nm().areNotificationsEnabled()) {
                for (Watch.Item i : d.raise) {
                    note(i.id, "", i);
                }
            }
            if (d.more > 0 && nm().areNotificationsEnabled()) {
                nm().notify(noteId("more"), new Notification.Builder(WatchService.this, CHANNEL_WAITING).setSmallIcon(R.drawable.ic_watch).setContentTitle(Watch.moreLine(d.more)).setContentText(e.name).setAutoCancel(true).setContentIntent(openApp(noteId("more"), "")).build());
            } else {
                nm().cancel(noteId("more"));
            }
        }

        void onState(String kind, String text) {
            if ("watching".equals(kind)) {
                attempt = 0;
                state("watching");
            } else if ("signin".equals(kind)) {
                teardown();
                parked = true;
                state("signin");
                nm().notify(noteId("signin"), new Notification.Builder(WatchService.this, CHANNEL_WAITING).setSmallIcon(R.drawable.ic_watch).setContentTitle("Sign in again: " + e.name).setContentText("Watching needs you to sign in once more. Open the app.").setAutoCancel(true).setContentIntent(openApp(noteId("signin"), "")).build());
            } else if ("ended".equals(kind) || "off".equals(kind) || "refused".equals(kind) || "problem".equals(kind) || "unsupported".equals(kind)) {
                park(text == null || text.isEmpty() ? "The computer ended the session (" + kind + ")." : text);
            }
        }

        /** What the hidden page may say to the app: three small calls, text only. */
        final class Bridge {
            @JavascriptInterface
            public void state(final String kind, final String text) {
                main.post(new Runnable() { public void run() { onState(String.valueOf(kind), Watch.clean(String.valueOf(text), 300)); } });
            }

            @JavascriptInterface
            public void waiting(final String text) {
                main.post(new Runnable() { public void run() { onWaiting(String.valueOf(text)); } });
            }

            @JavascriptInterface
            public void said(final String text) {
                main.post(new Runnable() { public void run() { if (!lastRun.isEmpty()) { note(lastRun, Watch.clean(String.valueOf(text), 120), null); } } });
            }
        }
    }
}

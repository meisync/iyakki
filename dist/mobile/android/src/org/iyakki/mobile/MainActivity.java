// The IYAKKI mobile client for Android (EXPERIMENTAL): the whole shell is this one file. Plan: docs/development/MOBILE-CLIENT-PLAN.md.
//
// Two web views, kept apart on purpose:
//  * the APP view shows the app's own page from the files inside the package (assets/app). It has no network: every request that is
//    not one of those files is answered with "refused" here. Only this view gets the shell's functions (clipboard, the saved list of
//    computers, looking at a certificate, opening a computer).
//  * the COMPUTER view shows the client page an IYAKKI computer serves. It gets no shell function at all, may not leave the computer's
//    own address, and its connection is accepted only when the certificate has the fingerprint learnt at pairing.
// No library is used beside the Android platform; there are no Google Play services.
package org.iyakki.mobile;

import android.Manifest;
import android.app.Activity;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.graphics.Color;
import android.net.ConnectivityManager;
import android.net.Network;
import android.net.NetworkCapabilities;
import android.net.Uri;
import android.net.http.SslError;
import android.os.Bundle;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.webkit.JavascriptInterface;
import android.webkit.PermissionRequest;
import android.webkit.SslErrorHandler;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebResourceResponse;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.io.ByteArrayInputStream;
import java.io.InputStream;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.security.cert.Certificate;
import java.security.cert.X509Certificate;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;

import javax.net.ssl.SSLContext;
import javax.net.ssl.SSLSocket;
import javax.net.ssl.TrustManager;
import javax.net.ssl.X509TrustManager;

public final class MainActivity extends Activity {
    /** The made-up address the app's own page lives at. Nothing is ever sent there: requests for it are answered from the package. */
    static final String APP_HOST = "app.iyakki.invalid";
    static final String APP_ORIGIN = "https://" + APP_HOST;
    private static final int CAMERA_REQUEST = 1;
    private static final int NOTIFY_REQUEST = 2;
    private static final int PICK_FILE = 10;
    private static final int SAVE_FILE = 11;
    private static final int VPN_CONSENT = 12;
    private static final int VPN_ALLOW = 13;
    private static final int PROBE_TIMEOUT_MS = 4000;
    /** The longest text the shell stores or puts on the clipboard for the page. */
    private static final int MAX_TEXT = 256 * 1024;
    /** The log tag. What is logged is the kind of an event and numbers, never an address's fragment, a code, a key or clipboard text. */
    private static final String TAG = "IyakkiShell";

    private FrameLayout root;
    private WebView app;
    private LinearLayout computerPanel;
    private WebView computer;
    private TextView computerTitle;
    /** One line under the computer's name: connecting, connected and how the certificate was checked. A stop is said on the app's own page. */
    private TextView computerState;
    private PermissionRequest waitingCamera;
    /** The phone's side of the computer's Files: the picker for what to send and the "save as" for a download (F-MOB-70). */
    private final FileBridge files = new FileBridge(this, new FileBridge.Host() {
        @Override
        public WebView view() {
            return computer;
        }
    });
    /** The page's file field waiting for the person's choice (a VPN profile). */
    private ValueCallback<Uri[]> waitingFile;
    /** The text waiting to be written to the place the person chooses ("Save as a file"). Held in memory only. */
    private String waitingExport;
    /** What the open computer must be: its address (host:port) and certificate fingerprint (64 hex digits, or "" when the code named none). */
    private String openAddr = "";
    private String openPin = "";
    /** The open computer's page failed to load and the view is about to close: later callbacks of that load say nothing more. */
    private boolean openFailed;
    /** The relay that carries the open computer's view to the computer over the trusted certificate, and the local address the view loads from. */
    private PinnedRelay relay;
    private String openOrigin = "";
    /** A tap on a watching notice asked for this computer (address TAB fingerprint); the app's page takes it. */
    private volatile String pendingOpen = "";
    /** The computer being opened now: its watcher stays paused while the view of another one closes. */
    private volatile String openingKey = "";

    @Override
    protected void onCreate(Bundle saved) {
        super.onCreate(saved);
        // a profile handed to an OpenVPN app earlier is not kept: it is removed every time this app starts
        ProfileProvider.clear(getCacheDir());
        root = new FrameLayout(this);
        root.setFitsSystemWindows(true);
        app = new WebView(this);
        setUpAppView(app);
        root.addView(app, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        setContentView(root);
        takeWatchIntent(getIntent());
        // the computers the person asked to be watched are watched again whenever the app starts (after the phone restarted, or the system ended the service)
        WatchService.sync(this);
        app.loadUrl(APP_ORIGIN + "/index.html");
        RadioService.listener = new RadioService.Listener() {
            @Override
            public void changed(String state, String name) {
                callPage("radio", state, name);
            }
        };
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        takeWatchIntent(intent);
        callPage("watchOpen");
    }

    /** A tap on a watching notice: remember which computer it was for (the page opens it in the Mobile view). Only this app's own notices carry the extras. */
    private void takeWatchIntent(Intent intent) {
        String addr = intent == null ? null : intent.getStringExtra("watch_addr");
        String pin = intent == null ? null : intent.getStringExtra("watch_pin");
        if (addr != null && Watch.okAddr(addr) && pin != null && (pin.isEmpty() || pin.matches("[0-9a-f]{64}"))) {
            pendingOpen = addr + "\t" + pin;
        }
    }

    // ------------------------------------------------------------------------------------------------------------ the app view

    private void setUpAppView(WebView v) {
        WebSettings s = v.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(false);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        s.setGeolocationEnabled(false);
        s.setSaveFormData(false);
        s.setSupportMultipleWindows(false);
        s.setMediaPlaybackRequiresUserGesture(false);
        // the app's own page is never zoomed by the person or by the system's text size, and is laid out at the screen's width
        s.setSupportZoom(false);
        s.setBuiltInZoomControls(false);
        s.setDisplayZoomControls(false);
        s.setTextZoom(100);
        s.setUseWideViewPort(false);
        s.setLoadWithOverviewMode(false);
        v.setInitialScale(0);
        v.setBackgroundColor(Color.TRANSPARENT);
        v.addJavascriptInterface(new Shell(), "IyakkiShell");
        v.addJavascriptInterface(new WalletBridge(), "IyakkiWallet");
        v.setWebViewClient(new WebViewClient() {
            @Override
            public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                Uri u = request.getUrl();
                if ("https".equals(u.getScheme()) && APP_HOST.equals(u.getHost()) && "GET".equals(request.getMethod())) {
                    return asset(u.getPath());
                }
                return refused();
            }

            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                // the app's page never goes anywhere else
                return !APP_HOST.equals(request.getUrl().getHost());
            }
        });
        v.setWebChromeClient(new WebChromeClient() {
            @Override
            public void onPermissionRequest(PermissionRequest request) {
                // the camera, for the app's own page only; anything else (microphone, protected media) is refused
                boolean ours = APP_HOST.equals(request.getOrigin().getHost());
                boolean onlyCamera = request.getResources().length == 1 && PermissionRequest.RESOURCE_VIDEO_CAPTURE.equals(request.getResources()[0]);
                if (!ours || !onlyCamera) {
                    request.deny();
                    return;
                }
                if (checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) {
                    request.grant(new String[] {PermissionRequest.RESOURCE_VIDEO_CAPTURE});
                    return;
                }
                if (waitingCamera != null) {
                    waitingCamera.deny();
                }
                waitingCamera = request;
                requestPermissions(new String[] {Manifest.permission.CAMERA}, CAMERA_REQUEST);
            }

            @Override
            public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
                // the page's file field (a VPN profile): the phone's own file picker; the app asks for no storage permission
                if (waitingFile != null) {
                    waitingFile.onReceiveValue(null);
                }
                waitingFile = callback;
                Intent pick = new Intent(Intent.ACTION_GET_CONTENT);
                pick.addCategory(Intent.CATEGORY_OPENABLE);
                // a field that asks for pictures (the photo of a QR code) gets the picture picker; any other gets every file
                String[] kinds = params == null ? null : params.getAcceptTypes();
                pick.setType(kinds != null && kinds.length > 0 && kinds[0] != null && kinds[0].startsWith("image/") ? "image/*" : "*/*");
                try {
                    startActivityForResult(pick, PICK_FILE);
                } catch (RuntimeException e) {
                    waitingFile = null;
                    callback.onReceiveValue(null);
                }
                return true;
            }
        });
    }

    @Override
    public void onRequestPermissionsResult(int code, String[] permissions, int[] results) {
        super.onRequestPermissionsResult(code, permissions, results);
        if (code != CAMERA_REQUEST || waitingCamera == null) {
            return;
        }
        PermissionRequest r = waitingCamera;
        waitingCamera = null;
        if (results.length > 0 && results[0] == PackageManager.PERMISSION_GRANTED) {
            r.grant(new String[] {PermissionRequest.RESOURCE_VIDEO_CAPTURE});
        } else {
            r.deny();
        }
    }

    @Override
    protected void onActivityResult(int request, int result, Intent data) {
        super.onActivityResult(request, result, data);
        if (files.onResult(request, result, data)) {
            return;
        }
        if (request == PICK_FILE && waitingFile != null) {
            ValueCallback<Uri[]> cb = waitingFile;
            waitingFile = null;
            cb.onReceiveValue(result == RESULT_OK && data != null && data.getData() != null ? new Uri[] {data.getData()} : null);
        }
        if (request == VPN_CONSENT) {
            // the person's answer to Android's own question: never answered by the app
            if (result == RESULT_OK) {
                WgVpnService.start(this);
                callPage("vpnAsked", "1");
            } else {
                callPage("vpnAsked", "");
            }
            return;
        }
        if (request == VPN_ALLOW) {
            callPage("vpnAllowed", result == RESULT_OK ? "1" : "");
            return;
        }
        if (request == SAVE_FILE) {
            String text = waitingExport;
            waitingExport = null;
            boolean ok = false;
            if (result == RESULT_OK && data != null && data.getData() != null && text != null) {
                try (java.io.OutputStream out = getContentResolver().openOutputStream(data.getData())) {
                    if (out != null) {
                        out.write(text.getBytes(java.nio.charset.StandardCharsets.UTF_8));
                        ok = true;
                    }
                } catch (java.io.IOException | RuntimeException e) {
                    ok = false;
                }
            }
            callPage("exported", ok ? "1" : "");
        }
    }

    /** One of the app's own files. Only plain names in assets/app are served; the answer carries a strict content policy. */
    private WebResourceResponse asset(String path) {
        String name = path == null || path.equals("/") ? "index.html" : path.substring(1);
        if (!name.matches("[a-z0-9][a-z0-9._-]{0,40}")) {
            return refused();
        }
        String type = name.endsWith(".html") ? "text/html" : name.endsWith(".js") ? "text/javascript" : name.endsWith(".css") ? "text/css" : name.endsWith(".wasm") ? "application/wasm" : name.endsWith(".json") ? "application/json" : name.endsWith(".png") ? "image/png" : null;
        if (type == null) {
            return refused();
        }
        try {
            InputStream in = getAssets().open("app/" + name);
            Map<String, String> headers = new HashMap<>();
            headers.put("Content-Security-Policy", "default-src 'none'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; connect-src 'self'; base-uri 'none'; form-action 'none'");
            headers.put("X-Content-Type-Options", "nosniff");
            headers.put("Cache-Control", "no-store");
            return new WebResourceResponse(type, type.startsWith("text/") || type.endsWith("json") ? "utf-8" : null, 200, "OK", headers, in);
        } catch (java.io.IOException e) {
            return refused();
        }
    }

    private static WebResourceResponse refused() {
        return new WebResourceResponse("text/plain", "utf-8", 403, "Refused", new HashMap<String, String>(), new ByteArrayInputStream(new byte[0]));
    }

    /** Run a function of the app's page. The arguments are quoted here, so nothing a network sent can become script. */
    private void callPage(final String function, final String... args) {
        final StringBuilder js = new StringBuilder("window.IyakkiApp && window.IyakkiApp.").append(function).append('(');
        for (int i = 0; i < args.length; i++) {
            js.append(i == 0 ? "" : ",").append(quote(args[i]));
        }
        js.append(");");
        runOnUiThread(new Runnable() {
            @Override
            public void run() {
                app.evaluateJavascript(js.toString(), null);
            }
        });
    }

    static String quote(String s) {
        StringBuilder o = new StringBuilder("\"");
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '"' || c == '\\') {
                o.append('\\').append(c);
            } else if (c < 0x20 || c == 0x2028 || c == 0x2029 || c == '<' || c == '>' || c == '&') {
                o.append(String.format(Locale.ROOT, "\\u%04x", (int) c));
            } else {
                o.append(c);
            }
        }
        return o.append('"').toString();
    }

    // ------------------------------------------------------------------------------------------------------------ the shell's functions

    /** What the app's page may ask of the phone. Every method is called on a web view thread, not the main thread. */
    private QrWallet wallet;
    private int walletSeq;

    private QrWallet wallet() {
        if (wallet == null) {
            wallet = new QrWallet(this);
        }
        return wallet;
    }

    /** The QR wallet's bridge (F-MOB-156): the page asks, the phone's own lock answers; the saved list never leaves the phone. */
    private final class WalletBridge {
        @JavascriptInterface
        public boolean hasLock() {
            return wallet().hasLock();
        }

        @JavascriptInterface
        public boolean exists() {
            return wallet().exists();
        }

        /** Asks for the phone's lock; returns a number, and the answer comes as window.IyakkiWalletDone(code, number) so an old prompt's late answer is told apart. */
        @JavascriptInterface
        public int unlock() {
            final int seq = ++walletSeq;
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    wallet().unlock(new QrWallet.Result() {
                        @Override
                        public void done(String code) {
                            app.evaluateJavascript("window.IyakkiWalletDone && window.IyakkiWalletDone('" + code + "'," + seq + ");", null);
                        }
                    });
                }
            });
            return seq;
        }

        @JavascriptInterface
        public String load() {
            return wallet().load();
        }

        @JavascriptInterface
        public String save(String json) {
            return wallet().save(json);
        }

        @JavascriptInterface
        public void reset() {
            wallet().reset();
        }

        @JavascriptInterface
        public void secure(boolean on) {
            wallet().secure(on);
        }

        @JavascriptInterface
        public void bright(boolean on) {
            wallet().bright(on);
        }
    }

    private final class Shell {
        @JavascriptInterface
        public String storeGet(String key) {
            return prefs().getString(cleanKey(key), "");
        }

        @JavascriptInterface
        public void storeSet(String key, String value) {
            if (value != null && value.length() <= MAX_TEXT) {
                prefs().edit().putString(cleanKey(key), value).apply();
            }
        }

        /** The text on the phone's clipboard ("" when there is none). Android lets an app read it only while it is in front. */
        @JavascriptInterface
        public String clipboardGet() {
            try {
                ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
                ClipData d = cm.getPrimaryClip();
                if (d == null || d.getItemCount() == 0) {
                    return "";
                }
                CharSequence t = d.getItemAt(0).coerceToText(MainActivity.this);
                return t == null || t.length() > MAX_TEXT ? "" : t.toString();
            } catch (RuntimeException e) {
                return "";
            }
        }

        @JavascriptInterface
        public void clipboardSet(String text) {
            if (text == null || text.length() > MAX_TEXT) {
                return;
            }
            ClipboardManager cm = (ClipboardManager) getSystemService(Context.CLIPBOARD_SERVICE);
            cm.setPrimaryClip(ClipData.newPlainText("IYAKKI", text));
        }

        /** "up" when a VPN is on on this phone (any VPN: the shell cannot tell whose), else "none". */
        /** The phone's own volume, shown by the phone (the speaker of the top bar on the phone's Home). Nothing is changed by the call. */
        @JavascriptInterface
        public void volume() {
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    android.media.AudioManager am = (android.media.AudioManager) getSystemService(Context.AUDIO_SERVICE);
                    if (am != null) {
                        am.adjustStreamVolume(android.media.AudioManager.STREAM_MUSIC, android.media.AudioManager.ADJUST_SAME, android.media.AudioManager.FLAG_SHOW_UI);
                    }
                }
            });
        }

        /** A short tick under the finger (a long press that opened a menu). Does nothing on a phone without a vibrator or with the permission off. */
        @JavascriptInterface
        public void vibrate(final int ms) {
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    try {
                        android.os.Vibrator v = (android.os.Vibrator) getSystemService(Context.VIBRATOR_SERVICE);
                        if (v != null && v.hasVibrator()) {
                            v.vibrate(Math.max(1, Math.min(ms, 60)));
                        }
                    } catch (RuntimeException e) {
                        // no tick: the menu is on the screen anyway
                    }
                }
            });
        }

        /** Back on the first screen: the app goes to the background (it is not ended: the radio may be playing). */
        @JavascriptInterface
        public void leave() {
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    moveTaskToBack(true);
                }
            });
        }

        @JavascriptInterface
        public String tunnel() {
            return vpnIsOn() || WgVpnService.isUp() ? "up" : "none";
        }

        /** Null-like "" when this phone can run the app's own tunnel, else a sentence that says what is missing. */
        @JavascriptInterface
        public String vpnProblem() {
            String p = WgVpnService.problem();
            return p == null ? "" : p;
        }

        /** The app's own tunnel: lines `state`, `message`, `server`, `handshake`, `tx`, `rx` (nothing secret). */
        @JavascriptInterface
        public String vpnStatus() {
            return WgVpnService.status();
        }

        /**
         * Start the app's own tunnel from the kept WireGuard profile. The first time Android asks the person its own question (the VPN connection
         * request); the answer comes back to the page as `vpnAsked`. Nothing starts without that tap.
         */
        @JavascriptInterface
        public void vpnStart() {
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    String problem = WgVpnService.problem();
                    if (problem != null) {
                        callPage("vpnAsked", "");
                        return;
                    }
                    Intent ask = android.net.VpnService.prepare(MainActivity.this);
                    if (ask == null) {
                        WgVpnService.start(MainActivity.this);
                        callPage("vpnAsked", "1");
                    } else {
                        startActivityForResult(ask, VPN_CONSENT);
                    }
                }
            });
        }

        /** "1" when Android's one-time VPN permission for this app is already given (nothing is asked), else "". */
        @JavascriptInterface
        public String vpnPermission() {
            return android.net.VpnService.prepare(MainActivity.this) == null ? "1" : "";
        }

        /**
         * Ask Android's one-time VPN question without starting anything, so a later start needs no box. The answer goes to the page as `vpnAllowed`
         * ("1" given, "" refused). The tap is the person's; the app never answers it.
         */
        @JavascriptInterface
        public void vpnAllow() {
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    Intent ask = android.net.VpnService.prepare(MainActivity.this);
                    if (ask == null) {
                        callPage("vpnAllowed", "1");
                    } else {
                        startActivityForResult(ask, VPN_ALLOW);
                    }
                }
            });
        }

        @JavascriptInterface
        public void vpnStop() {
            WgVpnService.stop(MainActivity.this);
        }

        /** Look at an address: connect, read the certificate that is shown, send nothing, hang up. The answer goes to IyakkiApp.probed. */
        @JavascriptInterface
        public void probe(final String id, final String addr) {
            new Thread(new Runnable() {
                @Override
                public void run() {
                    callPage("probed", id == null ? "" : id, fingerprintAt(addr));
                }
            }, "probe").start();
        }

        /**
         * What the page needs to choose a range: "tunnel 10.8.0.6" and "wifi 192.168.68.64" (the phone's own private addresses on the VPN and on Wi-Fi) and
         * "route 192.168.68.0/22" (a private /22 to /30 route the VPN added). Only these kinds, only private ranges.
         */
        @JavascriptInterface
        public String networks() {
            return privateNetworks();
        }

        /**
         * One look for Find computers: a TLS connection to host:port that accepts any certificate, ONLY to read /.well-known/iyakki and the certificate
         * shown; the one plain request carries no cookie, no credential, no body. The host must be a private IPv4 address (checked again here, whatever the
         * page says). The answer goes to IyakkiApp.discovered(id, text): the answer's JSON, or "" when nothing answered, it was not IYAKKI, or the answer
         * did not name the certificate that was shown.
         */
        @JavascriptInterface
        public void discover(final String id, final String host, final int port) {
            new Thread(new Runnable() {
                @Override
                public void run() {
                    callPage("discovered", id == null ? "" : id, discoveryAt(host, port));
                }
            }, "discover").start();
        }

        /** The OpenVPN apps installed on the phone, one package name a line (only the two known ones are looked for; the manifest lists them). */
        @JavascriptInterface
        public String openvpnApps() {
            StringBuilder b = new StringBuilder();
            for (String pkg : OPENVPN_APPS) {
                try {
                    getPackageManager().getPackageInfo(pkg, 0);
                    b.append(pkg).append('\n');
                } catch (PackageManager.NameNotFoundException e) {
                    // not installed
                }
            }
            return b.toString();
        }

        /** The profile handed over earlier is removed (the person removed the profile from this phone). */
        @JavascriptInterface
        public void clearHandoff() {
            ProfileProvider.clear(getCacheDir());
        }

        /**
         * Hand the kept OpenVPN profile to the OpenVPN app `pkg` (one of the two known packages) so that it offers to import it. The file is
         * written to the app's private cache, served by {@link ProfileProvider} with a read grant for that one app, and removed when the profile is
         * removed or the app starts again. This only opens the other app's import screen: the phone's tunnel is started by that app, never here.
         * The answer goes to IyakkiApp.handed: "1" when the other app was opened, else a sentence.
         */
        @JavascriptInterface
        public void handToOpenvpn(final String pkg, final String name, final String text) {
            final boolean known = pkg != null && java.util.Arrays.asList(OPENVPN_APPS).contains(pkg);
            if (!known || name == null || !name.matches(ProfileProvider.NAME) || text == null || text.isEmpty() || text.length() > MAX_TEXT) {
                callPage("handed", "This profile cannot be handed over.");
                return;
            }
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    callPage("handed", handOver(pkg, name, text));
                }
            });
        }

        /**
         * Write a text to a file the person names in the phone's own "save as" dialog (the VPN profile, for their VPN app). The text
         * is held in memory until they chose and is never logged.
         */
        @JavascriptInterface
        public void exportFile(final String name, final String text) {
            if (name == null || !name.matches("[a-z0-9][a-z0-9._-]{0,40}") || text == null || text.length() > MAX_TEXT) {
                callPage("exported", "");
                return;
            }
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    waitingExport = text;
                    Intent save = new Intent(Intent.ACTION_CREATE_DOCUMENT);
                    save.addCategory(Intent.CATEGORY_OPENABLE);
                    save.setType("application/octet-stream");
                    save.putExtra(Intent.EXTRA_TITLE, name);
                    try {
                        startActivityForResult(save, SAVE_FILE);
                    } catch (RuntimeException e) {
                        waitingExport = null;
                        callPage("exported", "");
                    }
                }
            });
        }

        /**
         * Forget a computer for good on this phone: what its page kept (its device key, its settings) and its port. The list entry is
         * the page's to remove. `pin` is the computer's fingerprint or "" and `addr` its first address, as when it was opened.
         */
        @JavascriptInterface
        public void forget(final String addr, final String pin) {
            final String want = pin == null ? "" : pin.toLowerCase(Locale.ROOT);
            if (!addrOk(addr) || !(want.isEmpty() || want.matches("[0-9a-f]{64}"))) {
                return;
            }
            final String key = portKey(addr, want);
            final int port = prefs().getInt(key, 0);
            // a forgotten computer is not watched any more
            prefs().edit().putString(WatchService.LIST_KEY, Watch.encode(Watch.without(WatchService.list(MainActivity.this), addr, want))).commit();
            WatchService.sync(MainActivity.this);
            synchronized (RELAYS) {
                PinnedRelay old = RELAYS.remove(key);
                if (old != null) {
                    old.stop();
                }
            }
            prefs().edit().remove(key).commit();
            if (port != 0) {
                runOnUiThread(new Runnable() {
                    @Override
                    public void run() {
                        android.webkit.WebStorage.getInstance().deleteOrigin("http://127.0.0.1:" + port);
                    }
                });
            }
        }

        /**
         * Watching (F-MOB-122): the computers the person asked to be told about, each with what its watcher is doing now (`connecting`, `watching`,
         * `reconnecting`, `signin`, `stopped`, `paused`), one `address TAB fingerprint TAB state [TAB count]` line each (the count is what the watcher last heard waiting, F-MOB-28); the first line says whether Android lets this
         * app show notices (`granted`, `denied` or `na` for an older Android). Off for every computer until the person switches it on.
         */
        @JavascriptInterface
        public String watchState() {
            StringBuilder o = new StringBuilder();
            boolean ask = android.os.Build.VERSION.SDK_INT >= 33;
            o.append(!ask ? "na" : checkSelfPermission("android.permission.POST_NOTIFICATIONS") == PackageManager.PERMISSION_GRANTED ? "granted" : "denied").append('\n');
            for (Watch.Entry e : WatchService.list(MainActivity.this)) {
                o.append(Watch.stateLine(e.addr, e.pin, WatchService.stateOf(e.key()), WatchService.countOf(e.key()))).append('\n');
            }
            return o.toString();
        }

        /** Switch Watching on or off for one computer. On asks Android for the notice permission once (Android 13 and newer). */
        @JavascriptInterface
        public void watchSet(final String name, final String addr, final String pin, final boolean on) {
            final String want = pin == null ? "" : pin.toLowerCase(Locale.ROOT);
            if (!Watch.okAddr(addr) || !(want.isEmpty() || want.matches("[0-9a-f]{64}"))) {
                return;
            }
            List<Watch.Entry> list = WatchService.list(MainActivity.this);
            list = on ? Watch.with(list, new Watch.Entry(addr, want, Watch.clean(name == null ? addr : name, 40), "https://" + addr + "/connect")) : Watch.without(list, addr, want);
            prefs().edit().putString(WatchService.LIST_KEY, Watch.encode(list)).commit();
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    if (on && android.os.Build.VERSION.SDK_INT >= 33 && checkSelfPermission("android.permission.POST_NOTIFICATIONS") != PackageManager.PERMISSION_GRANTED) {
                        requestPermissions(new String[] {"android.permission.POST_NOTIFICATIONS"}, NOTIFY_REQUEST);
                    }
                    WatchService.sync(MainActivity.this);
                }
            });
        }

        /** What the person reads before switching Watching on (one wording, kept in Watch). */
        @JavascriptInterface
        public String watchConsent() {
            return Watch.CONSENT;
        }

        /** A tap on a notice asked for a computer: its address and fingerprint (tab between), once; the page opens it. */
        @JavascriptInterface
        public String takeOpen() {
            String o = pendingOpen;
            pendingOpen = "";
            return o;
        }

        /** Play a station on the phone itself (https only; the page checked the form, the shell checks it again). */
        @JavascriptInterface
        public void radioPlay(final String name, final String url) {
            if (name == null || url == null || name.isEmpty() || name.length() > 60 || url.length() > 512 || !url.startsWith("https://") || !url.matches("[\\x21-\\x7e]+")) {
                callPage("radio", "error", name == null ? "" : name);
                return;
            }
            runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    // Android 13 and newer ask before an app may show a notification; the radio plays either way
                    if (android.os.Build.VERSION.SDK_INT >= 33 && checkSelfPermission("android.permission.POST_NOTIFICATIONS") != PackageManager.PERMISSION_GRANTED) {
                        requestPermissions(new String[] {"android.permission.POST_NOTIFICATIONS"}, NOTIFY_REQUEST);
                    }
                    // "Radio: direct" unless the person chose to follow the VPN (kept by the page under `radiopath`)
                    boolean direct = !"vpn".equals(prefs().getString("radiopath", ""));
                    Intent play = new Intent(MainActivity.this, RadioService.class).setAction(RadioService.PLAY).putExtra("name", name).putExtra("url", url).putExtra("direct", direct);
                    startForegroundService(play);
                }
            });
        }

        /**
         * Which way this app's traffic takes right now, for the screen "Which path will my traffic take?": four lines of text, each
         * `key=value`: `vpn` (on or off on the phone), `app` (through the VPN or direct: the app's own default network), `computer`
         * (how a computer is reached), `radio` (the network the radio would use with the setting as it is) and `radiokind`. Kinds of
         * network only, never an address.
         */
        @JavascriptInterface
        public String paths() {
            boolean appVpn = appDefaultIsVpn();
            boolean vpn = vpnIsOn();
            boolean direct = !"vpn".equals(prefs().getString("radiopath", ""));
            NetPick.Choice c = NetPick.forRadio(RadioRelay.facts(MainActivity.this, null), direct);
            return "vpn=" + (vpn ? "on" : "off") + "\napp=" + (appVpn ? "vpn" : "direct") + "\ncomputer=" + NetPick.computerPath(vpn, appVpn) + "\nradio=" + c.sentence + "\nradiokind=" + c.kind
                    + "\nradioused=" + RadioRelay.lastKind + "\nbypass=" + (RadioRelay.bypassRefused ? "refused" : "");
        }

        @JavascriptInterface
        public void radioStop() {
            startService(new Intent(MainActivity.this, RadioService.class).setAction(RadioService.STOP));
        }

        /** What the radio does now: state, a line break, the station's name ("stopped" and nothing when it is quiet). */
        @JavascriptInterface
        public String radioNow() {
            return RadioService.state + "\n" + RadioService.station;
        }

        /**
         * Show a computer's client page. A relay on the phone's own loopback address carries the whole view (page, files, WebSocket) to
         * the computer over TLS with the trusted certificate; the address is tried once first, so a computer that cannot be reached or
         * shows another certificate opens nothing and the page is told why.
         */
        @JavascriptInterface
        public void open(final String name, final String addr, final String pin, final String url) {
            new Thread(new Runnable() {
                @Override
                public void run() {
                    final String want = pin == null ? "" : pin.toLowerCase(Locale.ROOT);
                    if (!addrOk(addr) || url == null || !url.startsWith("https://" + addr + "/connect") || !(want.isEmpty() || want.matches("[0-9a-f]{64}"))) {
                        callPage("closed", getString(R.string.stop_left_computer), "The app asked for an address that is not the computer's client page.");
                        return;
                    }
                    // the background watcher of this computer lets go of the relay and the session first (one of each per computer)
                    openingKey = portKey(addr, want);
                    WatchService.pause(openingKey);
                    final PinnedRelay r;
                    try {
                        r = startRelay(addr, want);
                    } catch (java.io.IOException e) {
                        WatchService.resume(MainActivity.this, openingKey);
                        openingKey = "";
                        callPage("closed", getString(R.string.stop_relay), "The phone could not open a local port for the view (" + e.getClass().getSimpleName() + ").");
                        return;
                    }
                    try {
                        r.upstream().close();
                    } catch (PinnedRelay.Problem p) {
                        r.stop();
                        WatchService.resume(MainActivity.this, openingKey);
                        openingKey = "";
                        android.util.Log.i(TAG, "computer not opened: " + p.kind);
                        callPage("closed", reasonFor(p), detailFor(p));
                        return;
                    } catch (java.io.IOException e) {
                        // closing the trial connection
                    }
                    final String local = "http://127.0.0.1:" + r.localPort() + url.substring(("https://" + addr).length());
                    runOnUiThread(new Runnable() {
                        @Override
                        public void run() {
                            showComputer(name == null ? addr : name, addr, want, local, r);
                        }
                    });
                }
            }, "open").start();
        }
    }

    /** The two OpenVPN apps the shell knows: OpenVPN Connect, and OpenVPN for Android. */
    static final String[] OPENVPN_APPS = {"net.openvpn.openvpn", "de.blinkt.openvpn"};

    /** "1" when the OpenVPN app was opened at the import of the profile, else a sentence for the person. */
    private String handOver(String pkg, String name, String text) {
        try {
            java.io.File dir = new java.io.File(getCacheDir(), ProfileProvider.FOLDER);
            ProfileProvider.clear(getCacheDir());
            if (!dir.isDirectory() && !dir.mkdirs()) {
                return "The phone could not make room for the profile.";
            }
            java.io.File f = new java.io.File(dir, name);
            try (java.io.FileOutputStream out = new java.io.FileOutputStream(f)) {
                out.write(text.getBytes(java.nio.charset.StandardCharsets.UTF_8));
            }
            f.setReadable(false, false);
            f.setReadable(true, true);
            Uri uri = new Uri.Builder().scheme("content").authority(ProfileProvider.AUTHORITY).appendPath(name).build();
            Intent view = new Intent(Intent.ACTION_VIEW);
            view.setDataAndType(uri, ProfileProvider.TYPE);
            view.setPackage(pkg);
            view.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
            // the grant names the one app, so nothing else may read the file even if the address leaks
            grantUriPermission(pkg, uri, Intent.FLAG_GRANT_READ_URI_PERMISSION);
            startActivity(view);
            return "1";
        } catch (android.content.ActivityNotFoundException e) {
            ProfileProvider.clear(getCacheDir());
            return "That app did not open the profile. Save it as a file instead and import it there.";
        } catch (java.io.IOException | RuntimeException e) {
            ProfileProvider.clear(getCacheDir());
            return "The profile could not be handed over (" + e.getClass().getSimpleName() + ").";
        }
    }

    /** The words for the person when a computer cannot be reached. */
    private String reasonFor(PinnedRelay.Problem p) {
        switch (p.kind) {
            case "refused":
                return getString(R.string.stop_refused);
            case "timeout":
                return getString(R.string.stop_no_answer);
            case "unreachable":
                return getString(R.string.stop_unreachable);
            case "name":
                return getString(R.string.stop_name);
            case "certificate":
                return getString(R.string.stop_wrong_certificate);
            default:
                return getString(R.string.stop_tls);
        }
    }

    /** What the phone saw, safe to read aloud: the address, the kind of failure and whether a VPN is on. Never a code or a key. */
    private String detailFor(PinnedRelay.Problem p) {
        return p.detail + (appDefaultIsVpn() ? " This app goes through the VPN, so the address must be reachable through it." : vpnIsOn() ? " A VPN is on on this phone, but not for this app: the address was tried directly." : " No VPN is on on this phone.");
    }

    /**
     * The relay for a computer, on the local port that computer always gets (kept in the app's settings under the start of its
     * fingerprint, or of its address when it has none), so the page's own storage stays the same for one computer and apart from
     * every other. A port that is taken gets a new one.
     */
    private PinnedRelay startRelay(String addr, String pin) throws java.io.IOException {
        final String key = portKey(addr, pin);
        int port = prefs().getInt(key, 0);
        final boolean[] first = {true};
        PinnedRelay.Listener l = new PinnedRelay.Listener() {
            @Override
            public void connected() {
                runOnUiThread(new Runnable() {
                    @Override
                    public void run() {
                        if (computerState != null) {
                            computerState.setText(getString(openPin.isEmpty() ? R.string.state_public : R.string.state_pinned) + " Reached " + NetPick.computerPath(vpnIsOn(), appDefaultIsVpn()) + ".");
                        }
                    }
                });
            }

            @Override
            public void failed(PinnedRelay.Problem p) {
                android.util.Log.i(TAG, "relay: " + p.kind);
                // a failure while the view is open (the computer went away, or shows another certificate now): the view closes with the reason
                if (first[0]) {
                    first[0] = false;
                    openFailed = true;
                    closeComputer(reasonFor(p), detailFor(p));
                }
            }
        };
        // The port is this computer's for good: the page keeps its device key in storage that belongs to the address it was loaded from,
        // so another port would make the computer ask for a one-time code again ("No link"). A relay of this computer that is still
        // running (a second open before the first view closed, an older screen of the app) is stopped first, and the same port is
        // tried for a moment before a new one is ever taken.
        synchronized (RELAYS) {
            PinnedRelay old = RELAYS.remove(key);
            if (old != null) {
                old.stop();
            }
            PinnedRelay r = null;
            java.io.IOException last = null;
            for (int i = 0; i < 15 && r == null; i++) {
                try {
                    r = new PinnedRelay(addr, pin, port, l);
                } catch (java.io.IOException e) {
                    last = e;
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
            if (r == null && port != 0) {
                // another program holds this computer's port: a new one, which costs the page its saved device (said in the log)
                android.util.Log.i(TAG, "relay: the port of this computer is taken, a new one is used; the page will ask for a one-time code");
                r = new PinnedRelay(addr, pin, 0, l);
            }
            if (r == null) {
                throw last == null ? new java.io.IOException("no port") : last;
            }
            if (r.localPort() != port) {
                // kept at once (commit, not apply): the app may be closed right after the first connection
                prefs().edit().putInt(key, r.localPort()).commit();
            }
            RELAYS.put(key, r);
            return r;
        }
    }

    /** The relays that run, by the computer's key, so a computer never has two (and never a second port because the first was busy). */
    static final Map<String, PinnedRelay> RELAYS = new HashMap<>();

    /** The settings key of a computer's port: the start of its fingerprint, or of a digest of its address when it has none. */
    static String portKey(String addr, String pin) {
        String who;
        try {
            who = pin == null || pin.isEmpty() ? sha256Hex(String.valueOf(addr).getBytes(java.nio.charset.StandardCharsets.UTF_8)).substring(0, 16) : pin.substring(0, 16);
        } catch (java.security.NoSuchAlgorithmException e) {
            who = "other";
        }
        return "port." + who;
    }

    private SharedPreferences prefs() {
        return getSharedPreferences("iyakki", MODE_PRIVATE);
    }

    private static String cleanKey(String key) {
        return key != null && key.matches("[a-z]{1,24}") ? key : "other";
    }

    private boolean vpnIsOn() {
        ConnectivityManager cm = (ConnectivityManager) getSystemService(Context.CONNECTIVITY_SERVICE);
        for (Network n : cm.getAllNetworks()) {
            NetworkCapabilities caps = cm.getNetworkCapabilities(n);
            if (caps != null && caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN)) {
                return true;
            }
        }
        return false;
    }

    /** Is the network this app's own connections use by default a VPN (the VPN is on AND this app is one of its apps)? */
    private boolean appDefaultIsVpn() {
        ConnectivityManager cm = (ConnectivityManager) getSystemService(Context.CONNECTIVITY_SERVICE);
        Network n = cm.getActiveNetwork();
        NetworkCapabilities caps = n == null ? null : cm.getNetworkCapabilities(n);
        return caps != null && caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN);
    }

    static boolean addrOk(String addr) {
        return addr != null && addr.matches("[a-z0-9]([a-z0-9.-]{0,60}[a-z0-9])?:[0-9]{1,5}");
    }

    /**
     * The SHA-256 (64 hex digits) of the certificate shown at host:port, or "" when nothing answered in time. The connection accepts
     * any certificate ON PURPOSE: it is only looked at, nothing is sent over it, and it is closed at once; whether the certificate is
     * the right one is decided by comparing this fingerprint with the one learnt at pairing.
     */
    static String fingerprintAt(String addr) {
        if (!addrOk(addr)) {
            return "";
        }
        int colon = addr.lastIndexOf(':');
        String host = addr.substring(0, colon);
        int port;
        try {
            port = Integer.parseInt(addr.substring(colon + 1));
        } catch (NumberFormatException e) {
            return "";
        }
        if (port < 1 || port > 65535) {
            return "";
        }
        try {
            SSLContext ctx = SSLContext.getInstance("TLS");
            ctx.init(null, new TrustManager[] {new LookOnly()}, new SecureRandom());
            try (Socket plain = new Socket()) {
                plain.connect(new InetSocketAddress(host, port), PROBE_TIMEOUT_MS);
                plain.setSoTimeout(PROBE_TIMEOUT_MS);
                try (SSLSocket tls = (SSLSocket) ctx.getSocketFactory().createSocket(plain, host, port, true)) {
                    tls.startHandshake();
                    Certificate[] chain = tls.getSession().getPeerCertificates();
                    return chain.length == 0 ? "" : sha256Hex(chain[0].getEncoded());
                }
            }
        } catch (Exception e) {
            return "";
        }
    }

    static final int DISCOVER_TIMEOUT_MS = 600;
    static final int DISCOVER_MAX_BYTES = 3072;

    /** An IPv4 address in 10/8, 172.16/12 or 192.168/16, written plainly. */
    static boolean privateV4(String host) {
        if (host == null || !host.matches("(\\d{1,3})\\.(\\d{1,3})\\.(\\d{1,3})\\.(\\d{1,3})")) {
            return false;
        }
        String[] p = host.split("\\.");
        int a = Integer.parseInt(p[0]);
        int b = Integer.parseInt(p[1]);
        for (String x : p) {
            if (Integer.parseInt(x) > 255) {
                return false;
            }
        }
        return a == 10 || (a == 172 && b >= 16 && b <= 31) || (a == 192 && b == 168);
    }

    /** The discovery answer of a computer at host:port ("" when there is none that names its own certificate). See {@link Shell#discover}. */
    static String discoveryAt(String host, int port) {
        if (!privateV4(host) || port < 1 || port > 65535) {
            return "";
        }
        long deadline = System.currentTimeMillis() + DISCOVER_TIMEOUT_MS;
        try {
            SSLContext ctx = SSLContext.getInstance("TLS");
            ctx.init(null, new TrustManager[] {new LookOnly()}, new SecureRandom());
            try (Socket plain = new Socket()) {
                plain.connect(new InetSocketAddress(host, port), DISCOVER_TIMEOUT_MS);
                plain.setSoTimeout(DISCOVER_TIMEOUT_MS);
                try (SSLSocket tls = (SSLSocket) ctx.getSocketFactory().createSocket(plain, host, port, true)) {
                    tls.startHandshake();
                    Certificate[] chain = tls.getSession().getPeerCertificates();
                    if (chain.length == 0) {
                        return "";
                    }
                    String shown = sha256Hex(chain[0].getEncoded());
                    // the same plain request as crates/iyakki-mobile-proto discover::request: nothing that identifies or authenticates the asker
                    String req = "GET /.well-known/iyakki HTTP/1.1\r\nHost: " + host + ":" + port + "\r\nAccept: application/json\r\nConnection: close\r\n\r\n";
                    tls.getOutputStream().write(req.getBytes(java.nio.charset.StandardCharsets.US_ASCII));
                    tls.getOutputStream().flush();
                    java.io.ByteArrayOutputStream got = new java.io.ByteArrayOutputStream();
                    byte[] buf = new byte[1024];
                    InputStream in = tls.getInputStream();
                    while (got.size() < DISCOVER_MAX_BYTES && System.currentTimeMillis() < deadline) {
                        int n;
                        try {
                            n = in.read(buf);
                        } catch (java.io.IOException e) {
                            break;
                        }
                        if (n <= 0) {
                            break;
                        }
                        got.write(buf, 0, n);
                    }
                    String reply = new String(got.toByteArray(), java.nio.charset.StandardCharsets.UTF_8);
                    int split = reply.indexOf("\r\n\r\n");
                    if (split < 0 || !reply.startsWith("HTTP/1.1 200")) {
                        return "";
                    }
                    String body = reply.substring(split + 4);
                    // a computer cannot claim another one's certificate: the answer must name the one that was shown
                    java.util.regex.Matcher m = java.util.regex.Pattern.compile("\"fingerprint\"\\s*:\\s*\"([0-9a-f]{64})\"").matcher(body);
                    return m.find() && m.group(1).equals(shown) ? body : "";
                }
            }
        } catch (Exception e) {
            return "";
        }
    }

    /** The phone's private IPv4 networks on a VPN or on Wi-Fi, "vpn 10.8.0.0/24" a line. */
    private String privateNetworks() {
        StringBuilder out = new StringBuilder();
        java.util.HashSet<String> seen = new java.util.HashSet<>();
        try {
            ConnectivityManager cm = (ConnectivityManager) getSystemService(Context.CONNECTIVITY_SERVICE);
            for (Network n : cm.getAllNetworks()) {
                NetworkCapabilities caps = cm.getNetworkCapabilities(n);
                android.net.LinkProperties lp = cm.getLinkProperties(n);
                if (caps == null || lp == null) {
                    continue;
                }
                String kind = caps.hasTransport(NetworkCapabilities.TRANSPORT_VPN) ? "vpn" : caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) ? "wifi" : "";
                if (kind.isEmpty()) {
                    continue;
                }
                for (android.net.LinkAddress la : lp.getLinkAddresses()) {
                    java.net.InetAddress a = la.getAddress();
                    if (a instanceof java.net.Inet4Address && privateV4(a.getHostAddress())) {
                        // the phone's OWN address: the page works the /24 around it out (the tunnel's is "tunnel", the Wi-Fi's "wifi")
                        String line = ("vpn".equals(kind) ? "tunnel " : "wifi ") + a.getHostAddress();
                        if (seen.add(line)) {
                            out.append(line).append('\n');
                        }
                    }
                }
                for (android.net.RouteInfo r : lp.getRoutes()) {
                    android.net.IpPrefix d = r.getDestination();
                    // only the private routes a VPN adds say where the home network is
                    if ("vpn".equals(kind) && d != null && d.getAddress() instanceof java.net.Inet4Address && privateV4(d.getAddress().getHostAddress()) && d.getPrefixLength() >= 22 && d.getPrefixLength() <= 30) {
                        addNetwork(out, seen, "route", d.getAddress().getHostAddress(), d.getPrefixLength());
                    }
                }
            }
        } catch (RuntimeException e) {
            // no network information: the person types a range instead
        }
        return out.toString();
    }

    private static void addNetwork(StringBuilder out, java.util.HashSet<String> seen, String kind, String addr, int prefix) {
        String[] p = addr.split("\\.");
        long n = (Long.parseLong(p[0]) << 24) | (Long.parseLong(p[1]) << 16) | (Long.parseLong(p[2]) << 8) | Long.parseLong(p[3]);
        long mask = (0xffffffffL << (32 - prefix)) & 0xffffffffL;
        long net = n & mask;
        String text = ((net >> 24) & 255) + "." + ((net >> 16) & 255) + "." + ((net >> 8) & 255) + "." + (net & 255) + "/" + prefix;
        if (seen.add(text)) {
            out.append(kind).append(' ').append(text).append('\n');
        }
    }

    /** Accepts every certificate; used only by {@link #fingerprintAt} (sends nothing, the fingerprint is compared afterwards) and {@link #discoveryAt} (one plain request, no credential; the answer must name this certificate). */
    private static final class LookOnly implements X509TrustManager {
        @Override
        public void checkClientTrusted(X509Certificate[] chain, String authType) {}

        @Override
        public void checkServerTrusted(X509Certificate[] chain, String authType) {}

        @Override
        public X509Certificate[] getAcceptedIssuers() {
            return new X509Certificate[0];
        }
    }

    static String sha256Hex(byte[] data) throws java.security.NoSuchAlgorithmException {
        byte[] d = MessageDigest.getInstance("SHA-256").digest(data);
        StringBuilder o = new StringBuilder(64);
        for (byte b : d) {
            o.append(String.format(Locale.ROOT, "%02x", b & 0xff));
        }
        return o.toString();
    }

    // ------------------------------------------------------------------------------------------------------------ the computer view

    private void showComputer(String name, String addr, String pin, String url, PinnedRelay r) {
        closeNow(null);
        openAddr = addr;
        openPin = pin;
        openFailed = false;
        relay = r;
        final String origin = "http://127.0.0.1:" + r.localPort();
        openOrigin = origin;
        computerPanel = new LinearLayout(this);
        computerPanel.setOrientation(LinearLayout.VERTICAL);
        computerPanel.setBackgroundColor(Color.BLACK);
        LinearLayout bar = new LinearLayout(this);
        bar.setOrientation(LinearLayout.HORIZONTAL);
        bar.setGravity(Gravity.CENTER_VERTICAL);
        computerTitle = new TextView(this);
        computerTitle.setText(name);
        computerTitle.setTextColor(Color.WHITE);
        computerTitle.setPadding(24, 0, 24, 0);
        computerTitle.setSingleLine(true);
        Button close = new Button(this);
        close.setText(R.string.close);
        close.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                closeComputer("");
            }
        });
        computerState = new TextView(this);
        computerState.setText(R.string.state_connecting);
        computerState.setTextColor(Color.LTGRAY);
        computerState.setTextSize(12f);
        computerState.setPadding(24, 0, 24, 0);
        computerState.setSingleLine(true);
        LinearLayout names = new LinearLayout(this);
        names.setOrientation(LinearLayout.VERTICAL);
        names.addView(computerTitle);
        names.addView(computerState);
        bar.addView(names, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));
        bar.addView(close, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        computer = new WebView(this);
        WebSettings s = computer.getSettings();
        s.setJavaScriptEnabled(true);
        // the client page keeps its device key in the web view's own storage, as it does in a browser tab; the storage belongs to the
        // relay's address, which is one port per computer, so one computer's page never sees another's
        s.setDomStorageEnabled(true);
        s.setDatabaseEnabled(true);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        s.setGeolocationEnabled(false);
        s.setSaveFormData(false);
        s.setSupportMultipleWindows(false);
        // the page is told it runs in the IYAKKI app and on which phone model, so the computer lists this device as "IYAKKI app on <model>"
        // and not as a browser (the model's name is all it adds; the computer's page reads it for the device's default name)
        s.setUserAgentString(s.getUserAgentString() + " IYAKKI-App/1.0 (" + String.valueOf(android.os.Build.MODEL).replaceAll("[^A-Za-z0-9 ._-]", "") + ")");
        // the computer's sound (the RADIO app) may start without a tap on the phone
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setUseWideViewPort(true);
        s.setLoadWithOverviewMode(true);
        computer.addJavascriptInterface(files.save(), "IyakkiSave");
        computer.setWebViewClient(new WebViewClient() {
            @Override
            public void onReceivedSslError(WebView view, SslErrorHandler handler, SslError error) {
                // the view talks only to the relay on this phone, in the clear; anything that wants TLS here is not the computer's page
                handler.cancel();
            }

            @Override
            public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
                if (String.valueOf(request.getUrl()).startsWith(origin + "/")) {
                    return false;
                }
                if (request.isForMainFrame()) {
                    openFailed = true;
                    closeComputer(getString(R.string.stop_left_computer), "The computer's page tried to open another address.");
                }
                return true;
            }

            @Override
            public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
                // nothing is fetched from anywhere but the computer itself, through the relay (no third-party scripts, pictures or trackers)
                Uri u = request.getUrl();
                String scheme = u.getScheme();
                if ("data".equals(scheme) || "blob".equals(scheme) || "about".equals(scheme) || String.valueOf(u).startsWith(origin + "/")) {
                    return null;
                }
                return refused();
            }

            @Override
            public void onReceivedError(WebView view, WebResourceRequest request, android.webkit.WebResourceError error) {
                android.util.Log.i(TAG, "load error " + error.getErrorCode() + " main frame " + request.isForMainFrame());
                if (request.isForMainFrame() && !openFailed) {
                    openFailed = true;
                    closeComputer(getString(R.string.stop_no_answer), "The view lost its connection (" + error.getDescription() + ", " + error.getErrorCode() + ")." + (vpnIsOn() ? " A VPN is on on this phone." : " No VPN is on on this phone."));
                }
            }

            @Override
            public void onReceivedHttpError(WebView view, WebResourceRequest request, WebResourceResponse response) {
                android.util.Log.i(TAG, "http status " + response.getStatusCode() + " main frame " + request.isForMainFrame());
                // 502 is the relay saying the computer could not be reached: the relay has told why already
                if (request.isForMainFrame() && !openFailed && response.getStatusCode() != 502) {
                    openFailed = true;
                    closeComputer(getString(R.string.stop_http), "The computer answered " + response.getStatusCode() + " for its client page at " + openAddr + ". 404 means Connect a client is switched off there.");
                }
            }

            @Override
            public void onPageFinished(WebView view, String url) {
                android.util.Log.i(TAG, "page finished, blank " + (url == null || url.startsWith("about:")) + ", failed " + openFailed);
            }
        });
        computer.setWebChromeClient(new WebChromeClient() {
            @Override
            public void onPermissionRequest(PermissionRequest request) {
                // the phone's camera and microphone are not handed to a computer yet (the plan asks for an approval on both ends first)
                request.deny();
            }

            @Override
            public boolean onShowFileChooser(WebView view, ValueCallback<Uri[]> callback, FileChooserParams params) {
                return files.onChooser(callback, params);
            }
        });
        computerPanel.addView(bar, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
        computerPanel.addView(computer, new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
        root.addView(computerPanel, new FrameLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        openingKey = "";
        computer.loadUrl(url);
    }

    /** host:port of an address, with 443 when it names no port. */
    static String hostPort(Uri u) {
        String host = u.getHost();
        if (host == null) {
            return "";
        }
        return host.toLowerCase(Locale.ROOT) + ":" + (u.getPort() == -1 ? 443 : u.getPort());
    }

    /**
     * Close the computer view, a moment later: this is called from inside the view's own callbacks, where it must not be destroyed.
     * `reason` "": the person closed it; else a sentence for the app's page.
     */
    private void closeComputer(final String reason) {
        closeComputer(reason, "");
    }

    /** As above, with a line of detail for the app's page: what the phone saw, safe to read aloud (no code, no key). */
    private void closeComputer(final String reason, final String detail) {
        android.util.Log.i(TAG, "computer view closes: " + detail);
        root.post(new Runnable() {
            @Override
            public void run() {
                closeNow(reason, detail);
            }
        });
    }

    /** Close the computer view now (main thread only). `reason` null: say nothing (another one is about to open). */
    private void closeNow(String reason) {
        closeNow(reason, "");
    }

    private void closeNow(String reason, String detail) {
        if (computerPanel != null) {
            files.closeAll();
            root.removeView(computerPanel);
            computer.stopLoading();
            computer.destroy();
            computer = null;
            computerPanel = null;
            if (relay != null) {
                relay.stop();
                synchronized (RELAYS) {
                    RELAYS.values().remove(relay);
                }
                relay = null;
            }
            // the watcher of the computer that was open starts again (unless the person is opening that same one just now)
            String was = openAddr.isEmpty() ? "" : portKey(openAddr, openPin);
            openOrigin = "";
            openAddr = "";
            openPin = "";
            if (!was.isEmpty() && !was.equals(openingKey)) {
                WatchService.resume(this, was);
            }
            resetAppScale();
        }
        if (reason != null) {
            callPage("closed", reason, detail == null ? "" : detail);
        }
    }

    /** The app's own page goes back to its own scale and width (KI-5954): zoom reset, text size 100, laid out again, and the page pins its viewport. */
    private void resetAppScale() {
        WebSettings s = app.getSettings();
        s.setTextZoom(100);
        s.setSupportZoom(false);
        s.setUseWideViewPort(false);
        s.setLoadWithOverviewMode(false);
        app.setInitialScale(0);
        app.requestLayout();
        app.evaluateJavascript("window.IyakkiViewport && window.IyakkiViewport.enforce(window);", null);
    }

    @Override
    public void onConfigurationChanged(android.content.res.Configuration c) {
        super.onConfigurationChanged(c);
        // a turn of the phone: the app's page is told its new width and pinned again
        resetAppScale();
    }

    @Override
    public void onBackPressed() {
        if (computerPanel != null) {
            if (computer != null && computer.canGoBack()) {
                computer.goBack();
            } else {
                closeComputer("");
            }
            return;
        }
        // the app's own page decides what Back means on its screen (one screen up; from the first one it asks to leave)
        callPage("back");
    }

    @Override
    protected void onPause() {
        super.onPause();
        // the wallet locks when the app leaves the front (F-MOB-156)
        app.evaluateJavascript("window.IyakkiWalletLock && window.IyakkiWalletLock();", null);
        // the camera does not stay on behind another app
        app.evaluateJavascript("window.IyakkiTest && document.getElementById('scan').hidden === false && window.IyakkiTest.show('home');", null);
    }

    @Override
    protected void onDestroy() {
        RadioService.listener = null;
        if (computer != null) {
            computer.destroy();
        }
        app.destroy();
        super.onDestroy();
    }
}

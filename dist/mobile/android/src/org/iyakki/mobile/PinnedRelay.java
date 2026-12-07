// The way from the computer view to the computer (EXPERIMENTAL; plan: docs/development/MOBILE-CLIENT-PLAN.md section 14).
//
// The view loads the computer's client page from http://127.0.0.1:PORT, and this relay carries every connection of it (the page, its
// files and its WebSocket alike) to the computer over TLS, accepting exactly one certificate: the one whose SHA-256 fingerprint the
// person trusted (from the scanned code, or by saying yes to the fingerprint shown). A computer at home has a certificate it made itself;
// this is how the whole view works with it, and how a different certificate at that address is refused for every byte, not only for
// the first page. The phone's web engine never makes a TLS connection to the computer itself (on a real phone its own handling of a
// self-made certificate left the view blank, KI-4954).
//
// One relay serves one computer on one port that stays the same for that computer, so the page's own storage (its device key) is kept
// apart from every other computer's. It listens on the phone's loopback address only. It keeps nothing and logs no content.
package org.iyakki.mobile;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.ConnectException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.NoRouteToHostException;
import java.net.ServerSocket;
import java.net.Socket;
import java.net.SocketTimeoutException;
import java.net.UnknownHostException;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.SecureRandom;
import java.security.cert.CertificateException;
import java.security.cert.X509Certificate;
import java.util.Locale;

import javax.net.ssl.HttpsURLConnection;
import javax.net.ssl.SSLContext;
import javax.net.ssl.SSLException;
import javax.net.ssl.SSLSocket;
import javax.net.ssl.SSLSocketFactory;
import javax.net.ssl.TrustManager;
import javax.net.ssl.X509TrustManager;

final class PinnedRelay {
    /** Why the computer could not be reached. The words for the person are in the activity; `detail` is safe to read aloud. */
    static final class Problem extends IOException {
        final String kind; // "refused", "timeout", "unreachable", "name", "certificate", "tls", "other"
        final String detail;

        Problem(String kind, String detail) {
            super(kind);
            this.kind = kind;
            this.detail = detail;
        }
    }

    interface Listener {
        /** The first connection reached the computer and its certificate is the trusted one. */
        void connected();

        /** A connection could not be made; told once per relay for the first failure of a kind. */
        void failed(Problem p);
    }

    private static final int CONNECT_MS = 6000;
    private static final int HEAD_MAX = 64 * 1024;
    /** The largest TCP segment asked of the computer (bytes), and Linux's number for that socket option. */
    private static final int SEGMENT = 1200;
    private static final int TCP_MAXSEG = 2;

    private final String host;
    private final int port;
    private final String pin; // 64 hex digits, or "" for a computer whose certificate the phone checks by itself
    private final Listener listener;
    private final ServerSocket server;
    private volatile boolean stopped;
    private volatile boolean toldConnected;
    private volatile String toldFailure = "";

    PinnedRelay(String addr, String pin, int localPort, Listener listener) throws IOException {
        int colon = addr.lastIndexOf(':');
        this.host = addr.substring(0, colon);
        this.port = Integer.parseInt(addr.substring(colon + 1));
        this.pin = pin == null ? "" : pin.toLowerCase(Locale.ROOT);
        this.listener = listener;
        // the port is this computer's for good (the page's storage, its device key, belongs to it): it is taken again even when a
        // connection of the last relay on it has not quite gone yet
        ServerSocket ss = new ServerSocket();
        ss.setReuseAddress(true);
        try {
            ss.bind(new InetSocketAddress(InetAddress.getByAddress(new byte[] {127, 0, 0, 1}), localPort), 32);
        } catch (IOException e) {
            ss.close();
            throw e;
        }
        this.server = ss;
        Thread t = new Thread(new Runnable() {
            @Override
            public void run() {
                accept();
            }
        }, "relay-accept");
        t.setDaemon(true);
        t.start();
    }

    int localPort() {
        return server.getLocalPort();
    }

    void stop() {
        stopped = true;
        try {
            server.close();
        } catch (IOException e) {
            // closing a closed socket
        }
    }

    private void accept() {
        while (!stopped) {
            final Socket client;
            try {
                client = server.accept();
            } catch (IOException e) {
                return;
            }
            Thread t = new Thread(new Runnable() {
                @Override
                public void run() {
                    serve(client);
                }
            }, "relay-conn");
            t.setDaemon(true);
            t.start();
        }
    }

    /** Accepts exactly the pinned certificate. */
    private final class PinOnly implements X509TrustManager {
        @Override
        public void checkClientTrusted(X509Certificate[] chain, String authType) throws CertificateException {
            throw new CertificateException("not a server");
        }

        @Override
        public void checkServerTrusted(X509Certificate[] chain, String authType) throws CertificateException {
            String seen;
            try {
                seen = chain == null || chain.length == 0 ? "" : hex(MessageDigest.getInstance("SHA-256").digest(chain[0].getEncoded()));
            } catch (java.security.NoSuchAlgorithmException e) {
                seen = "";
            }
            if (!seen.equals(pin)) {
                throw new CertificateException("pin:" + seen);
            }
        }

        @Override
        public X509Certificate[] getAcceptedIssuers() {
            return new X509Certificate[0];
        }
    }

    static String hex(byte[] d) {
        StringBuilder o = new StringBuilder(d.length * 2);
        for (byte b : d) {
            o.append(String.format(Locale.ROOT, "%02x", b & 0xff));
        }
        return o.toString();
    }

    /** A TLS connection to the computer with the pinned certificate (or, without a pin, one the phone's own store and the name accept). */
    Socket upstream() throws Problem {
        String at = host + ":" + port;
        Socket plain = new Socket();
        try {
            smallSegments(plain);
            plain.connect(new InetSocketAddress(host, port), CONNECT_MS);
            plain.setTcpNoDelay(true);
            SSLSocketFactory f;
            if (pin.isEmpty()) {
                f = (SSLSocketFactory) SSLSocketFactory.getDefault();
            } else {
                SSLContext ctx = SSLContext.getInstance("TLS");
                ctx.init(null, new TrustManager[] {new PinOnly()}, new SecureRandom());
                f = ctx.getSocketFactory();
            }
            SSLSocket tls = (SSLSocket) f.createSocket(plain, host, port, true);
            tls.setSoTimeout(CONNECT_MS);
            tls.startHandshake();
            if (pin.isEmpty() && !HttpsURLConnection.getDefaultHostnameVerifier().verify(host, tls.getSession())) {
                tls.close();
                throw new Problem("certificate", "The certificate at " + at + " is for another name.");
            }
            tls.setSoTimeout(0);
            return tls;
        } catch (Problem p) {
            throw p;
        } catch (ConnectException e) {
            close(plain);
            throw new Problem("refused", "Port " + port + " at " + host + " refused the connection.");
        } catch (SocketTimeoutException e) {
            close(plain);
            throw new Problem("timeout", "No answer from " + at + " within " + (CONNECT_MS / 1000) + " seconds.");
        } catch (NoRouteToHostException e) {
            close(plain);
            throw new Problem("unreachable", "The phone has no way to " + host + " on the network it is on now.");
        } catch (UnknownHostException e) {
            close(plain);
            throw new Problem("name", "The name " + host + " could not be found on this network.");
        } catch (SSLException e) {
            close(plain);
            String m = String.valueOf(e.getMessage()) + " " + (e.getCause() == null ? "" : String.valueOf(e.getCause().getMessage()));
            int i = m.indexOf("pin:");
            if (i >= 0) {
                String seen = m.substring(i + 4).trim();
                seen = seen.length() >= 16 ? seen.substring(0, 16) : seen;
                throw new Problem("certificate", "The certificate at " + at + " starts " + (seen.isEmpty() ? "(unreadable)" : seen) + ", the trusted one starts " + pin.substring(0, 16) + ".");
            }
            throw new Problem(pin.isEmpty() ? "certificate" : "tls", "The secure connection to " + at + " was not completed (" + e.getClass().getSimpleName() + ").");
        } catch (IOException e) {
            close(plain);
            String m = String.valueOf(e.getMessage());
            if (m.contains("ENETUNREACH") || m.contains("EHOSTUNREACH")) {
                throw new Problem("unreachable", "The phone has no way to " + host + " on the network it is on now.");
            }
            throw new Problem("other", "The connection to " + at + " failed (" + e.getClass().getSimpleName() + ").");
        } catch (java.security.GeneralSecurityException e) {
            close(plain);
            throw new Problem("tls", "The phone could not set up a secure connection.");
        }
    }

    /**
     * Ask the computer for small packets (a TCP segment of at most SEGMENT bytes), before the connection is made. Found on a real phone
     * (KI-4954): reaching a computer at home through a VPN, the small packets of the TLS handshake arrived and every full-size packet
     * of the page was lost on the way, so the view stayed blank. With small segments nothing on that way is too big. It costs a few
     * percent of speed on a good network and is asked for every connection, so no path has to be guessed. A phone that does not allow
     * the option connects as before.
     */
    private static void smallSegments(Socket plain) {
        try {
            plain.bind(null); // the socket gets its number here, before it connects
            android.os.ParcelFileDescriptor pfd = android.os.ParcelFileDescriptor.fromSocket(plain);
            try {
                android.system.Os.setsockoptInt(pfd.getFileDescriptor(), android.system.OsConstants.IPPROTO_TCP, TCP_MAXSEG, SEGMENT);
            } finally {
                pfd.close();
            }
        } catch (Exception e) {
            android.util.Log.i("IyakkiShell", "relay: small segments not set (" + e.getClass().getSimpleName() + ")");
        }
    }

    private static void close(Socket s) {
        try {
            s.close();
        } catch (IOException e) {
            // already closed
        }
    }

    private void serve(Socket client) {
        Socket up = null;
        try {
            client.setSoTimeout(15000);
            client.setTcpNoDelay(true);
            InputStream in = client.getInputStream();
            // the request's head, up to the empty line; what was read past it goes to the computer unchanged
            ByteArrayOutputStream buf = new ByteArrayOutputStream();
            byte[] chunk = new byte[4096];
            int end = -1;
            while (end < 0) {
                int n = in.read(chunk);
                if (n < 0 || buf.size() + n > HEAD_MAX) {
                    return;
                }
                buf.write(chunk, 0, n);
                end = indexOfBlankLine(buf.toByteArray());
            }
            byte[] all = buf.toByteArray();
            String head = new String(all, 0, end, StandardCharsets.ISO_8859_1);
            byte[] newHead = rewrite(head).getBytes(StandardCharsets.ISO_8859_1);
            final String what = pathOf(head);
            try {
                try {
                    up = upstream();
                } catch (Problem first) {
                    // one more try before the view is told: a single lost connection on a phone network is common
                    android.util.Log.i("IyakkiShell", "relay " + what + ": " + first.kind + ", trying once more");
                    up = upstream();
                }
            } catch (Problem p) {
                android.util.Log.i("IyakkiShell", "relay " + what + ": " + p.kind + ", gave up");
                tell(p);
                String body = "The computer could not be reached.";
                client.getOutputStream().write(("HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/plain\r\nContent-Length: " + body.length() + "\r\nConnection: close\r\n\r\n" + body).getBytes(StandardCharsets.ISO_8859_1));
                return;
            }
            if (!toldConnected) {
                toldConnected = true;
                listener.connected();
            }
            client.setSoTimeout(0);
            OutputStream upOut = up.getOutputStream();
            upOut.write(newHead);
            upOut.write(all, end + 4, all.length - end - 4);
            upOut.flush();
            final Socket upF = up;
            final Socket clientF = client;
            Thread back = new Thread(new Runnable() {
                @Override
                public void run() {
                    // what came back for which file, for the next diagnosis (the path without its question mark part; sizes; never content)
                    pump(upF, clientF, "relay " + what + " answered");
                }
            }, "relay-back");
            back.setDaemon(true);
            back.start();
            pump(client, up, null);
        } catch (IOException e) {
            // the view or the computer hung up
        } finally {
            close(client);
            if (up != null) {
                close(up);
            }
        }
    }

    private void tell(Problem p) {
        if (!toldFailure.equals(p.kind) && !stopped) {
            toldFailure = p.kind;
            listener.failed(p);
        }
    }

    private static void pump(Socket from, Socket to) {
        pump(from, to, null);
    }

    /** Copy one way until either side closes; `what` names the direction for the log (byte counts only, never content). */
    private static void pump(Socket from, Socket to, String what) {
        byte[] b = new byte[16 * 1024];
        long total = 0;
        try {
            InputStream in = from.getInputStream();
            OutputStream out = to.getOutputStream();
            int n;
            while ((n = in.read(b)) >= 0) {
                out.write(b, 0, n);
                out.flush();
                total += n;
            }
        } catch (IOException e) {
            // one side closed
        } finally {
            if (what != null) {
                android.util.Log.i("IyakkiShell", what + " " + total + " bytes");
            }
            close(from);
            close(to);
        }
    }

    /** The method and the path of a request's first line, without what follows a question mark (a fingerprint is no secret, but it is long). */
    private static String pathOf(String head) {
        String line = head.contains("\r\n") ? head.substring(0, head.indexOf("\r\n")) : head;
        String[] parts = line.split(" ");
        if (parts.length < 2) {
            return "?";
        }
        String path = parts[1];
        int q = path.indexOf('?');
        path = q < 0 ? path : path.substring(0, q);
        return parts[0] + " " + (path.length() > 60 ? path.substring(0, 60) : path);
    }

    private static int indexOfBlankLine(byte[] b) {
        for (int i = 0; i + 3 < b.length; i++) {
            if (b[i] == '\r' && b[i + 1] == '\n' && b[i + 2] == '\r' && b[i + 3] == '\n') {
                return i;
            }
        }
        return -1;
    }

    /**
     * The request as the computer must see it: addressed to the computer (Host), coming from the computer's own page (Origin), with
     * nothing that names the phone's loopback address (Referer), and one request to a connection unless it is a WebSocket.
     */
    String rewrite(String head) {
        String[] lines = head.split("\r\n");
        StringBuilder out = new StringBuilder(lines[0]).append("\r\n");
        boolean upgrade = false;
        boolean hadOrigin = false;
        for (int i = 1; i < lines.length; i++) {
            String l = lines[i];
            String name = l.contains(":") ? l.substring(0, l.indexOf(':')).trim().toLowerCase(Locale.ROOT) : "";
            if (name.equals("upgrade")) {
                upgrade = true;
            }
            if (name.equals("origin")) {
                hadOrigin = true;
            }
        }
        String at = host + ":" + port;
        out.append("Host: ").append(at).append("\r\n");
        if (hadOrigin) {
            out.append("Origin: https://").append(at).append("\r\n");
        }
        for (int i = 1; i < lines.length; i++) {
            String l = lines[i];
            String name = l.contains(":") ? l.substring(0, l.indexOf(':')).trim().toLowerCase(Locale.ROOT) : "";
            if (name.equals("host") || name.equals("origin") || name.equals("referer") || (name.equals("connection") && !upgrade) || name.isEmpty()) {
                continue;
            }
            out.append(l).append("\r\n");
        }
        if (!upgrade) {
            out.append("Connection: close\r\n");
        }
        return out.append("\r\n").toString();
    }
}

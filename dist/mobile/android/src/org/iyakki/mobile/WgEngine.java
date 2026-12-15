// A WireGuard engine for the phone's own tunnel, client side (EXPERIMENTAL, F-MOB-19, docs/development/MOBILE-CLIENT-PLAN.md section 6).
// The same protocol as crates/iyakki-wg-engine (Rust), written again here because the Android NDK is not installed on the build machine; the two
// are held together by tests/data/wg-vectors.txt (made by an independent Python reference) and a loopback test. Plain Java, no Android class, no
// socket and no clock of its own: the caller gives time and random bytes and takes what must be sent. This side only starts handshakes (a phone is
// the client); it answers cookie replies, keeps the session, rekeys, sends keepalives and checks every packet it receives.
package org.iyakki.mobile;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

public final class WgEngine {
    public interface Clock {
        long monoMs();

        long unixSeconds();

        int unixNanos();
    }

    public interface Rng {
        void fill(byte[] b);
    }

    public interface Sink {
        /** A datagram for the peer. */
        void network(byte[] datagram);

        /** An IP packet that came through the tunnel, for the phone's interface. */
        void tun(byte[] packet);
    }

    public static final int IDLE = 0;
    public static final int HANDSHAKING = 1;
    public static final int ESTABLISHED = 2;

    private static final byte[] CONSTRUCTION = ascii("Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s");
    private static final byte[] IDENTIFIER = ascii("WireGuard v1 zx2c4 Jason@zx2c4.com");
    private static final byte[] LABEL_MAC1 = ascii("mac1----");
    private static final byte[] LABEL_COOKIE = ascii("cookie--");
    private static final long REKEY_AFTER_MS = 120000;
    private static final long REJECT_AFTER_MS = 180000;
    private static final long REKEY_ATTEMPT_MS = 90000;
    private static final long REKEY_TIMEOUT_MS = 5000;
    private static final long KEEPALIVE_TIMEOUT_MS = 10000;
    private static final long COOKIE_LIFE_MS = 120000;
    private static final long REKEY_AFTER_MESSAGES = 1L << 60;
    private static final int WINDOW = 2048;
    private static final int QUEUE_MAX = 16;

    private static final class Keypair {
        byte[] send;
        byte[] recv;
        int local;
        int remote;
        long counter;
        long born;
        long last;
        boolean seen;
        final long[] bits = new long[WINDOW / 64];

        boolean accept(long c) {
            if (!seen) {
                seen = true;
                last = c;
                mark(c);
                return true;
            }
            if (Long.compareUnsigned(c, last) > 0) {
                long d = c - last;
                if (Long.compareUnsigned(d, WINDOW) >= 0) {
                    Arrays.fill(bits, 0);
                } else {
                    for (long n = last + 1; n <= c; n++) clear(n);
                }
                last = c;
                mark(c);
                return true;
            }
            if (last - c >= WINDOW) return false;
            if ((bits[(int) ((c % WINDOW) / 64)] & (1L << (c % 64))) != 0) return false;
            mark(c);
            return true;
        }

        private void mark(long c) {
            bits[(int) ((c % WINDOW) / 64)] |= 1L << (c % 64);
        }

        private void clear(long c) {
            bits[(int) ((c % WINDOW) / 64)] &= ~(1L << (c % 64));
        }
    }

    private final byte[] priv;
    private final byte[] pub;
    private final byte[] peerPub;
    private final byte[] psk;
    private final int keepaliveSecs;
    private final Clock clock;
    private final Rng rng;
    private final byte[] mac1Key;
    private final byte[] peerMac1Key;
    private final byte[] peerCookieKey;

    private Keypair current;
    private Keypair previous;
    private byte[] hsEph;
    private byte[] hsChain;
    private byte[] hsHash;
    private int hsIndex;
    private long hsFirst;
    private long hsLast;
    private byte[] hsMessage;
    private final List<byte[]> queue = new ArrayList<byte[]>();
    private byte[] lastMac1;
    private byte[] cookie;
    private long cookieAt;
    private long lastHandshake = -1;
    private long lastSent;
    private long keepaliveDue = -1;
    private long lastAttempt = -1;
    private long tx;
    private long rx;

    public WgEngine(byte[] privateKey, byte[] peerPublic, byte[] presharedOrNull, int keepaliveSecs, Clock clock, Rng rng) {
        this.priv = privateKey.clone();
        this.pub = WgCrypto.publicOf(priv);
        this.peerPub = peerPublic.clone();
        this.psk = presharedOrNull == null ? new byte[32] : presharedOrNull.clone();
        this.keepaliveSecs = keepaliveSecs;
        this.clock = clock;
        this.rng = rng;
        this.mac1Key = WgCrypto.hash(LABEL_MAC1, pub);
        this.peerMac1Key = WgCrypto.hash(LABEL_MAC1, peerPub);
        this.peerCookieKey = WgCrypto.hash(LABEL_COOKIE, peerPub);
    }

    /** Null when this phone can run the engine; else a sentence that says what is missing. */
    public static String platformProblem() {
        return WgCrypto.platformProblem();
    }

    private static byte[] ascii(String s) {
        return s.getBytes(java.nio.charset.StandardCharsets.US_ASCII);
    }

    private byte[] random(int n) {
        byte[] b = new byte[n];
        rng.fill(b);
        return b;
    }

    private static int rd32(byte[] b, int o) {
        return (b[o] & 0xff) | (b[o + 1] & 0xff) << 8 | (b[o + 2] & 0xff) << 16 | (b[o + 3] & 0xff) << 24;
    }

    private static void wr32(byte[] b, int o, int v) {
        for (int i = 0; i < 4; i++) b[o + i] = (byte) (v >>> (8 * i));
    }

    private static void wr64(byte[] b, int o, long v) {
        for (int i = 0; i < 8; i++) b[o + i] = (byte) (v >>> (8 * i));
    }

    private boolean usable(Keypair k, long now) {
        return k != null && now - k.born < REJECT_AFTER_MS;
    }

    public int state() {
        long now = clock.monoMs();
        if (usable(current, now)) return ESTABLISHED;
        return hsMessage != null ? HANDSHAKING : IDLE;
    }

    /** Monotonic time of the last completed handshake, or -1. */
    public long lastHandshakeMs() {
        return lastHandshake;
    }

    public long txBytes() {
        return tx;
    }

    public long rxBytes() {
        return rx;
    }

    private boolean attemptAllowed(long now) {
        return lastAttempt < 0 || now - lastAttempt >= REKEY_TIMEOUT_MS;
    }

    private void startHandshake(Sink sink) {
        long now = clock.monoMs();
        byte[] eph = random(32);
        int index = rd32(random(4), 0);
        byte[] ePub = WgCrypto.publicOf(eph);
        byte[] c = WgCrypto.hash(CONSTRUCTION);
        byte[] h = WgCrypto.hash(c, IDENTIFIER);
        h = WgCrypto.hash(h, peerPub);
        c = WgCrypto.kdf(1, c, ePub)[0];
        h = WgCrypto.hash(h, ePub);
        byte[] shared = WgCrypto.dh(eph, peerPub);
        if (shared == null) return;
        byte[][] k2 = WgCrypto.kdf(2, c, shared);
        c = k2[0];
        byte[] encStatic = WgCrypto.seal(k2[1], 0, pub, h);
        h = WgCrypto.hash(h, encStatic);
        shared = WgCrypto.dh(priv, peerPub);
        if (shared == null) return;
        k2 = WgCrypto.kdf(2, c, shared);
        c = k2[0];
        byte[] ts = new byte[12];
        wr64Be(ts, 0, 0x400000000000000aL + clock.unixSeconds());
        int nanos = clock.unixNanos();
        for (int i = 0; i < 4; i++) ts[8 + i] = (byte) (nanos >>> (24 - 8 * i));
        byte[] encTs = WgCrypto.seal(k2[1], 0, ts, h);
        h = WgCrypto.hash(h, encTs);
        byte[] m = new byte[148];
        wr32(m, 0, 1);
        wr32(m, 4, index);
        System.arraycopy(ePub, 0, m, 8, 32);
        System.arraycopy(encStatic, 0, m, 40, 48);
        System.arraycopy(encTs, 0, m, 88, 28);
        byte[] mac1 = WgCrypto.mac16(peerMac1Key, Arrays.copyOf(m, 116));
        System.arraycopy(mac1, 0, m, 116, 16);
        lastMac1 = mac1;
        addMac2(m, now);
        if (hsMessage == null) hsFirst = now;
        hsEph = eph;
        hsChain = c;
        hsHash = h;
        hsIndex = index;
        hsLast = now;
        hsMessage = m;
        lastAttempt = now;
        lastSent = now;
        sink.network(m.clone());
    }

    private static void wr64Be(byte[] b, int o, long v) {
        for (int i = 0; i < 8; i++) b[o + i] = (byte) (v >>> (56 - 8 * i));
    }

    private void addMac2(byte[] m, long now) {
        byte[] mac2 = new byte[16];
        if (cookie != null && now - cookieAt < COOKIE_LIFE_MS) mac2 = WgCrypto.mac16(cookie, Arrays.copyOf(m, 132));
        System.arraycopy(mac2, 0, m, 132, 16);
    }

    private void handleResponse(byte[] d, Sink sink) {
        long now = clock.monoMs();
        if (d.length != 92 || hsMessage == null) return;
        if (!Arrays.equals(WgCrypto.mac16(mac1Key, Arrays.copyOf(d, 60)), Arrays.copyOfRange(d, 60, 76))) return;
        if (rd32(d, 8) != hsIndex) return;
        int remote = rd32(d, 4);
        byte[] eR = Arrays.copyOfRange(d, 12, 44);
        byte[] c = WgCrypto.kdf(1, hsChain, eR)[0];
        byte[] h = WgCrypto.hash(hsHash, eR);
        byte[] s1 = WgCrypto.dh(hsEph, eR);
        byte[] s2 = WgCrypto.dh(priv, eR);
        if (s1 == null || s2 == null) return;
        c = WgCrypto.kdf(1, c, s1)[0];
        c = WgCrypto.kdf(1, c, s2)[0];
        byte[][] k3 = WgCrypto.kdf(3, c, psk);
        h = WgCrypto.hash(h, k3[1]);
        byte[] empty = WgCrypto.open(k3[2], 0, d, 44, 16, h);
        if (empty == null || empty.length != 0) return;
        byte[][] t = WgCrypto.kdf(2, k3[0], new byte[0]);
        Keypair kp = new Keypair();
        kp.send = t[0];
        kp.recv = t[1];
        kp.local = hsIndex;
        kp.remote = remote;
        kp.born = now;
        previous = current;
        current = kp;
        hsMessage = null;
        hsEph = null;
        lastMac1 = null;
        lastHandshake = now;
        List<byte[]> queued = new ArrayList<byte[]>(queue);
        queue.clear();
        if (queued.isEmpty()) sendTransport(new byte[0], sink);
        for (byte[] p : queued) sendTransport(p, sink);
    }

    private void handleCookieReply(byte[] d, Sink sink) {
        if (lastMac1 == null || hsMessage == null || d.length != 64 || rd32(d, 4) != hsIndex) return;
        byte[] nonce = Arrays.copyOfRange(d, 8, 32);
        byte[] c = WgCrypto.xopen(peerCookieKey, nonce, d, 32, 32, lastMac1);
        if (c == null || c.length != 16) return;
        long now = clock.monoMs();
        cookie = c;
        cookieAt = now;
        addMac2(hsMessage, now);
        lastSent = now;
        sink.network(hsMessage.clone());
    }

    private void sendTransport(byte[] packet, Sink sink) {
        long now = clock.monoMs();
        if (current == null) return;
        long counter = current.counter++;
        byte[] padded = packet;
        if (packet.length > 0) padded = Arrays.copyOf(packet, (packet.length + 15) / 16 * 16);
        byte[] sealed = WgCrypto.seal(current.send, counter, padded, new byte[0]);
        byte[] m = new byte[16 + sealed.length];
        wr32(m, 0, 4);
        wr32(m, 4, current.remote);
        wr64(m, 8, counter);
        System.arraycopy(sealed, 0, m, 16, sealed.length);
        tx += m.length;
        lastSent = now;
        keepaliveDue = -1;
        sink.network(m);
    }

    private void handleTransport(byte[] d, Sink sink) {
        long now = clock.monoMs();
        if (d.length < 32) return;
        int receiver = rd32(d, 4);
        Keypair kp = current != null && current.local == receiver ? current : previous != null && previous.local == receiver ? previous : null;
        if (kp == null) return;
        long counter = 0;
        for (int i = 7; i >= 0; i--) counter = counter << 8 | (d[8 + i] & 0xff);
        if (now - kp.born >= REJECT_AFTER_MS) return;
        byte[] plain = WgCrypto.open(kp.recv, counter, d, 16, d.length - 16, new byte[0]);
        if (plain == null) return;
        if (!kp.accept(counter)) return;
        rx += d.length;
        if (plain.length == 0) return;
        if (keepaliveDue < 0) keepaliveDue = now + KEEPALIVE_TIMEOUT_MS;
        int n = ipLen(plain);
        if (n > 0) sink.tun(Arrays.copyOf(plain, n));
    }

    /** What an IP header says its packet is long, if that fits what was decrypted; else 0. */
    static int ipLen(byte[] p) {
        if (p.length == 0) return 0;
        int n;
        int v = (p[0] & 0xff) >> 4;
        if (v == 4 && p.length >= 20) n = (p[2] & 0xff) << 8 | (p[3] & 0xff);
        else if (v == 6 && p.length >= 40) n = 40 + ((p[4] & 0xff) << 8 | (p[5] & 0xff));
        else return 0;
        return n >= 20 && n <= p.length ? n : 0;
    }

    /** An IP packet from the phone's interface, to go to the peer. */
    public void send(byte[] packet, Sink sink) {
        if (packet.length == 0) return;
        long now = clock.monoMs();
        if (usable(current, now)) {
            boolean rekey = now - current.born >= REKEY_AFTER_MS || Long.compareUnsigned(current.counter, REKEY_AFTER_MESSAGES) >= 0;
            sendTransport(packet, sink);
            if (rekey && hsMessage == null && attemptAllowed(now)) startHandshake(sink);
            return;
        }
        if (queue.size() >= QUEUE_MAX) queue.remove(0);
        queue.add(packet.clone());
        if (hsMessage == null && attemptAllowed(now)) startHandshake(sink);
    }

    /** A datagram from the network. */
    public void receive(byte[] d, Sink sink) {
        if (d.length < 4 || d[1] != 0 || d[2] != 0 || d[3] != 0) return;
        switch (d[0]) {
            case 2:
                handleResponse(d, sink);
                break;
            case 3:
                handleCookieReply(d, sink);
                break;
            case 4:
                handleTransport(d, sink);
                break;
            default:
                break; // a phone does not answer handshakes
        }
    }

    /** About every 250 ms, and after a long sleep: retries, rekeys, keepalives, expiry. */
    public void tick(Sink sink) {
        long now = clock.monoMs();
        if (hsMessage != null) {
            if (now - hsFirst >= REKEY_ATTEMPT_MS) {
                hsMessage = null;
                hsEph = null;
                queue.clear();
                lastMac1 = null;
            } else if (now - hsLast >= REKEY_TIMEOUT_MS) {
                startHandshake(sink);
            }
            return;
        }
        if (!usable(current, now)) {
            if (keepaliveSecs > 0 && attemptAllowed(now)) startHandshake(sink);
            return;
        }
        if (keepaliveDue >= 0 && now >= keepaliveDue) sendTransport(new byte[0], sink);
        else if (keepaliveSecs > 0 && now - lastSent >= keepaliveSecs * 1000L) sendTransport(new byte[0], sink);
        if (now - current.born >= REKEY_AFTER_MS && attemptAllowed(now)) startHandshake(sink);
    }
}

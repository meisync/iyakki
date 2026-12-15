// The phone's WireGuard engine against the bytes of an independent reference (crates/iyakki-wg-engine/tests/data/wg-vectors.txt, made by
// dist/mobile/test/wg_reference.py) and against the same rules the Rust engine is tested with. Plain Java, run on a host JVM:
//   javac -d OUT src/org/iyakki/mobile/Wg*.java test/WgEngineTest.java && java -cp OUT org.iyakki.mobile.WgEngineTest crates/iyakki-wg-engine/tests/data/wg-vectors.txt
package org.iyakki.mobile;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

public final class WgEngineTest {
    private static int checks;

    private static void same(Object got, Object want, String what) {
        checks++;
        if (!String.valueOf(got).equals(String.valueOf(want))) {
            throw new AssertionError(what + ": got " + got + ", want " + want);
        }
    }

    private static void yes(boolean b, String what) {
        same(b, true, what);
    }

    static byte[] hex(String s) {
        byte[] b = new byte[s.length() / 2];
        for (int i = 0; i < b.length; i++) b[i] = (byte) Integer.parseInt(s.substring(2 * i, 2 * i + 2), 16);
        return b;
    }

    static String hex(byte[] b) {
        StringBuilder o = new StringBuilder();
        for (byte x : b) o.append(String.format("%02x", x));
        return o.toString();
    }

    static final class Time implements WgEngine.Clock {
        long ms = 1000;

        public long monoMs() {
            return ms;
        }

        public long unixSeconds() {
            return 1700000000L + (ms - 1000) / 1000;
        }

        public int unixNanos() {
            return 123456789;
        }

        void advance(long secs) {
            ms += secs * 1000;
        }
    }

    static final class Script implements WgEngine.Rng {
        final List<byte[]> first = new ArrayList<byte[]>();
        int counter = 1;

        public void fill(byte[] b) {
            if (!first.isEmpty()) {
                byte[] c = first.remove(0);
                same(c.length, b.length, "the engine asked for the random bytes the script holds");
                System.arraycopy(c, 0, b, 0, b.length);
                return;
            }
            for (int i = 0; i < b.length; i++) {
                counter = counter * 73 + 41;
                b[i] = (byte) counter;
            }
        }
    }

    static final class Wire implements WgEngine.Sink {
        final List<byte[]> net = new ArrayList<byte[]>();
        final List<byte[]> tun = new ArrayList<byte[]>();

        public void network(byte[] d) {
            net.add(d);
        }

        public void tun(byte[] p) {
            tun.add(p);
        }
    }

    static byte[] reversed(byte[] b) {
        byte[] r = new byte[b.length];
        for (int i = 0; i < b.length; i++) r[i] = b[b.length - 1 - i];
        return r;
    }

    public static void main(String[] args) throws Exception {
        same(WgEngine.platformProblem(), null, "this JVM has X25519 and ChaCha20-Poly1305");
        // primitives
        same(hex(WgCrypto.hash("abc".getBytes(StandardCharsets.US_ASCII))), "508c5e8c327c14e2e1a72ba34eeb452f37458b209ed63a294d999b4c86675982", "BLAKE2s of abc (RFC 7693)");
        byte[] c = WgCrypto.hash("Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s".getBytes(StandardCharsets.US_ASCII));
        same(hex(c), "60e26daef327efc02ec335e2a025d2d016eb4206f87277f52d38d1988b78cd36", "the construction hash");
        same(hex(WgCrypto.hash(c, "WireGuard v1 zx2c4 Jason@zx2c4.com".getBytes(StandardCharsets.US_ASCII))), "2211b361081ac566691243db458ad5322d9c6c662293e8b70ee19c65ba079ef3", "the identifier hash");
        byte[] key = new byte[32];
        for (int i = 0; i < 32; i++) key[i] = (byte) i;
        same(hex(WgCrypto.hmac(key, "iyakki".getBytes(StandardCharsets.US_ASCII))), "9967eac6c73e9c1760c065f101ab9cfb313b841a075357ae5e7a06f9ae7be08c", "HMAC-BLAKE2s as python's hmac");
        byte[] a = hex("77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a");
        byte[] bPub = hex("de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f");
        same(hex(WgCrypto.publicOf(a)), "8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a", "X25519 public key (RFC 7748)");
        same(hex(WgCrypto.dh(a, bPub)), "4a5d9d5ba4ce2de1728e3bf480350f25e07e21c947d19e3376f09b3c1e161742", "X25519 shared secret (RFC 7748)");
        byte[] sealed = WgCrypto.seal(key, 5, "hello".getBytes(StandardCharsets.US_ASCII), new byte[] {1});
        same(sealed.length, 21, "the tag is 16 bytes");
        same(WgCrypto.open(key, 6, sealed, 0, sealed.length, new byte[] {1}), null, "another counter fails the tag");
        // the nonce of a cookie: XChaCha20 against HChaCha20's published test vector (draft-irtf-cfrg-xchacha, section 2.2.1)
        same(hex(WgCrypto.hchacha20(hex("000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f"), hex("000000090000004a0000000031415927"))), "82413b4227b27bfed30e42508a877d73a0f9e4d58a74a853c12ec41326d3ecdc", "HChaCha20 test vector");

        // the reference's bytes
        Map<String, byte[]> v = new HashMap<String, byte[]>();
        for (String line : Files.readAllLines(Paths.get(args[0]), StandardCharsets.UTF_8)) {
            int eq = line.indexOf('=');
            if (eq > 0) v.put(line.substring(0, eq), hex(line.substring(eq + 1)));
        }
        Time time = new Time();
        Script rng = new Script();
        rng.first.add(v.get("initiator_ephemeral_private"));
        rng.first.add(reversed(v.get("initiator_index")));
        WgEngine eng = new WgEngine(v.get("initiator_private"), v.get("responder_public"), v.get("preshared"), 0, time, rng);
        Wire w = new Wire();
        eng.send(v.get("packet"), w);
        same(w.net.size(), 1, "one initiation goes out");
        same(hex(w.net.get(0)), hex(v.get("initiation")), "the initiation is the reference's, byte for byte");
        eng.receive(v.get("response"), w);
        same(eng.state(), WgEngine.ESTABLISHED, "the reference's response completes the handshake");
        same(w.net.size(), 2, "the queued packet goes out");
        same(hex(w.net.get(1)), hex(v.get("transport_initiator_to_responder")), "the transport packet is the reference's, byte for byte");
        eng.receive(v.get("transport_responder_to_initiator"), w);
        same(w.tun.size(), 1, "the reference's reply comes out");
        same(hex(w.tun.get(0)), hex(v.get("packet")), "the padding is cut by the packet's own length");
        eng.receive(v.get("transport_responder_to_initiator"), w);
        same(w.tun.size(), 1, "the same counter twice is a replay");
        byte[] changed = v.get("transport_responder_to_initiator").clone();
        changed[changed.length - 1] ^= 1;
        eng.receive(changed, w);
        same(w.tun.size(), 1, "a changed byte fails the tag");
        byte[] badMac = v.get("response").clone();
        badMac[70] ^= 1;
        WgEngine second = new WgEngine(v.get("initiator_private"), v.get("responder_public"), v.get("preshared"), 0, time, rng2(v));
        Wire w2 = new Wire();
        second.send(v.get("packet"), w2);
        second.receive(badMac, w2);
        same(second.state(), WgEngine.HANDSHAKING, "a response with a bad first mac is ignored");

        // timers on a fake clock
        Time t3 = new Time();
        WgEngine e3 = new WgEngine(v.get("initiator_private"), v.get("responder_public"), null, 0, t3, new Script());
        Wire w3 = new Wire();
        e3.send(new byte[] {0x45, 0, 0, 30, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0}, w3);
        same(w3.net.size(), 1, "a handshake");
        t3.advance(4);
        e3.tick(w3);
        same(w3.net.size(), 1, "not yet after four seconds");
        t3.advance(1);
        e3.tick(w3);
        same(w3.net.size(), 2, "again after five seconds");
        for (int i = 0; i < 30; i++) {
            t3.advance(5);
            e3.tick(w3);
        }
        int tries = w3.net.size();
        yes(tries >= 17 && tries <= 20, "about eighteen tries in ninety seconds, got " + tries);
        t3.advance(10);
        e3.tick(w3);
        same(w3.net.size(), tries, "no more after ninety seconds");
        same(e3.state(), WgEngine.IDLE, "given up");

        // an odd input never throws
        Wire w4 = new Wire();
        for (int n = 0; n < 200; n++) {
            byte[] d = new byte[n];
            for (int i = 0; i < n; i++) d[i] = (byte) (i * 31 + n);
            for (int t = 1; t <= 4; t++) {
                if (n > 0) d[0] = (byte) t;
                eng.receive(d, w4);
                e3.receive(d, w4);
            }
        }
        eng.send(new byte[0], w4);
        eng.send(new byte[] {0x45}, w4);
        eng.tick(w4);
        same(w4.tun.size(), 0, "nothing comes out of noise");
        System.out.println("WgEngineTest ok: " + checks + " checks");
    }

    private static Script rng2(Map<String, byte[]> v) {
        Script s = new Script();
        s.first.add(v.get("initiator_ephemeral_private"));
        s.first.add(reversed(v.get("initiator_index")));
        return s;
    }
}

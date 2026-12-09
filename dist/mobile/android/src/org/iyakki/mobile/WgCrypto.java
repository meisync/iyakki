// The primitives of WireGuard for the phone's own tunnel (EXPERIMENTAL, F-MOB-19): BLAKE2s (written here, the platform has none), HMAC, the KDF, and
// the platform's X25519 and ChaCha20-Poly1305. Plain Java with no Android class, so a host JVM runs its test (test/WgEngineTest.java).
package org.iyakki.mobile;

import java.security.GeneralSecurityException;
import java.security.KeyFactory;
import javax.crypto.Cipher;
import javax.crypto.KeyAgreement;
import javax.crypto.spec.IvParameterSpec;
import javax.crypto.spec.SecretKeySpec;
import java.security.spec.PKCS8EncodedKeySpec;
import java.security.spec.X509EncodedKeySpec;

final class WgCrypto {
    private WgCrypto() {}

    // ---- BLAKE2s (RFC 7693) ----
    private static final int[] IV = {0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A, 0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19};
    private static final byte[][] SIGMA = {
        {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15}, {14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3},
        {11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4}, {7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8},
        {9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13}, {2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9},
        {12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11}, {13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10},
        {6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5}, {10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0}};

    private static final class Blake2s {
        final int[] h = new int[8];
        final byte[] buf = new byte[64];
        int fill;
        long total;
        final int outLen;

        Blake2s(int outLen, byte[] key) {
            this.outLen = outLen;
            System.arraycopy(IV, 0, h, 0, 8);
            h[0] ^= 0x01010000 ^ (key.length << 8) ^ outLen;
            if (key.length > 0) {
                byte[] block = new byte[64];
                System.arraycopy(key, 0, block, 0, key.length);
                update(block, 0, 64);
            }
        }

        void update(byte[] in, int off, int len) {
            for (int i = 0; i < len; i++) {
                if (fill == 64) { // a full block is kept back until more arrives: the last block is compressed with the final flag
                    total += 64;
                    compress(false);
                    fill = 0;
                }
                buf[fill++] = in[off + i];
            }
        }

        byte[] digest() {
            total += fill;
            for (int i = fill; i < 64; i++) buf[i] = 0;
            compress(true);
            byte[] out = new byte[outLen];
            for (int i = 0; i < outLen; i++) out[i] = (byte) (h[i >> 2] >>> (8 * (i & 3)));
            return out;
        }

        private void compress(boolean last) {
            int[] m = new int[16];
            for (int i = 0; i < 16; i++) {
                m[i] = (buf[4 * i] & 0xff) | (buf[4 * i + 1] & 0xff) << 8 | (buf[4 * i + 2] & 0xff) << 16 | (buf[4 * i + 3] & 0xff) << 24;
            }
            int[] v = new int[16];
            System.arraycopy(h, 0, v, 0, 8);
            System.arraycopy(IV, 0, v, 8, 8);
            v[12] ^= (int) total;
            v[13] ^= (int) (total >>> 32);
            if (last) v[14] = ~v[14];
            for (int r = 0; r < 10; r++) {
                byte[] s = SIGMA[r];
                g(v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
                g(v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
                g(v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
                g(v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
                g(v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
                g(v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
                g(v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
                g(v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
            }
            for (int i = 0; i < 8; i++) h[i] ^= v[i] ^ v[i + 8];
        }

        private static void g(int[] v, int a, int b, int c, int d, int x, int y) {
            v[a] = v[a] + v[b] + x;
            v[d] = Integer.rotateRight(v[d] ^ v[a], 16);
            v[c] = v[c] + v[d];
            v[b] = Integer.rotateRight(v[b] ^ v[c], 12);
            v[a] = v[a] + v[b] + y;
            v[d] = Integer.rotateRight(v[d] ^ v[a], 8);
            v[c] = v[c] + v[d];
            v[b] = Integer.rotateRight(v[b] ^ v[c], 7);
        }
    }

    static byte[] hash(byte[]... parts) {
        Blake2s b = new Blake2s(32, new byte[0]);
        for (byte[] p : parts) b.update(p, 0, p.length);
        return b.digest();
    }

    /** Keyed BLAKE2s with a 16-byte output (mac1, mac2). */
    static byte[] mac16(byte[] key, byte[]... parts) {
        Blake2s b = new Blake2s(16, key);
        for (byte[] p : parts) b.update(p, 0, p.length);
        return b.digest();
    }

    static byte[] hmac(byte[] key, byte[] data) {
        byte[] k = new byte[64];
        System.arraycopy(key.length > 64 ? hash(key) : key, 0, k, 0, Math.min(key.length > 64 ? 32 : key.length, 64));
        byte[] ipad = new byte[64];
        byte[] opad = new byte[64];
        for (int i = 0; i < 64; i++) {
            ipad[i] = (byte) (k[i] ^ 0x36);
            opad[i] = (byte) (k[i] ^ 0x5c);
        }
        return hash(opad, hash(ipad, data));
    }

    private static byte[] cat(byte[] a, int b) {
        byte[] o = new byte[a.length + 1];
        System.arraycopy(a, 0, o, 0, a.length);
        o[a.length] = (byte) b;
        return o;
    }

    /** KDF with n outputs (1 to 3). */
    static byte[][] kdf(int n, byte[] key, byte[] input) {
        byte[] t0 = hmac(key, input);
        byte[][] out = new byte[n][];
        byte[] prev = new byte[0];
        for (int i = 1; i <= n; i++) {
            byte[] in = new byte[prev.length + 1];
            System.arraycopy(prev, 0, in, 0, prev.length);
            in[prev.length] = (byte) i;
            prev = hmac(t0, in);
            out[i - 1] = prev;
        }
        return out;
    }

    // ---- ChaCha20-Poly1305 from the platform ----
    private static byte[] nonce12(long counter) {
        byte[] n = new byte[12];
        for (int i = 0; i < 8; i++) n[4 + i] = (byte) (counter >>> (8 * i));
        return n;
    }

    private static byte[] aead(boolean seal, byte[] key, byte[] nonce, byte[] data, byte[] ad) throws GeneralSecurityException {
        Cipher c = Cipher.getInstance("ChaCha20-Poly1305");
        c.init(seal ? Cipher.ENCRYPT_MODE : Cipher.DECRYPT_MODE, new SecretKeySpec(key, "ChaCha20"), new IvParameterSpec(nonce));
        c.updateAAD(ad);
        return c.doFinal(data);
    }

    static byte[] seal(byte[] key, long counter, byte[] plain, byte[] ad) {
        try {
            return aead(true, key, nonce12(counter), plain, ad);
        } catch (GeneralSecurityException e) {
            throw new IllegalStateException("ChaCha20-Poly1305 is not available on this phone", e);
        }
    }

    /** The plain text, or null when the tag does not match. */
    static byte[] open(byte[] key, long counter, byte[] sealed, int off, int len, byte[] ad) {
        try {
            byte[] part = new byte[len];
            System.arraycopy(sealed, off, part, 0, len);
            return aead(false, key, nonce12(counter), part, ad);
        } catch (GeneralSecurityException e) {
            return null;
        }
    }

    /** XChaCha20-Poly1305 open (cookie replies): HChaCha20 gives the key, the rest of the nonce goes in the counter nonce. */
    static byte[] xopen(byte[] key, byte[] nonce24, byte[] sealed, int off, int len, byte[] ad) {
        try {
            byte[] sub = hchacha20(key, nonce24);
            byte[] n = new byte[12];
            System.arraycopy(nonce24, 16, n, 4, 8);
            byte[] part = new byte[len];
            System.arraycopy(sealed, off, part, 0, len);
            return aead(false, sub, n, part, ad);
        } catch (GeneralSecurityException e) {
            return null;
        }
    }

    static byte[] hchacha20(byte[] key, byte[] nonce) {
        int[] s = new int[16];
        s[0] = 0x61707865;
        s[1] = 0x3320646e;
        s[2] = 0x79622d32;
        s[3] = 0x6b206574;
        for (int i = 0; i < 8; i++) s[4 + i] = le32(key, 4 * i);
        for (int i = 0; i < 4; i++) s[12 + i] = le32(nonce, 4 * i);
        for (int r = 0; r < 10; r++) {
            q(s, 0, 4, 8, 12);
            q(s, 1, 5, 9, 13);
            q(s, 2, 6, 10, 14);
            q(s, 3, 7, 11, 15);
            q(s, 0, 5, 10, 15);
            q(s, 1, 6, 11, 12);
            q(s, 2, 7, 8, 13);
            q(s, 3, 4, 9, 14);
        }
        byte[] out = new byte[32];
        int[] idx = {0, 1, 2, 3, 12, 13, 14, 15};
        for (int i = 0; i < 8; i++) {
            for (int j = 0; j < 4; j++) out[4 * i + j] = (byte) (s[idx[i]] >>> (8 * j));
        }
        return out;
    }

    private static int le32(byte[] b, int o) {
        return (b[o] & 0xff) | (b[o + 1] & 0xff) << 8 | (b[o + 2] & 0xff) << 16 | (b[o + 3] & 0xff) << 24;
    }

    private static void q(int[] s, int a, int b, int c, int d) {
        s[a] += s[b];
        s[d] = Integer.rotateLeft(s[d] ^ s[a], 16);
        s[c] += s[d];
        s[b] = Integer.rotateLeft(s[b] ^ s[c], 12);
        s[a] += s[b];
        s[d] = Integer.rotateLeft(s[d] ^ s[a], 8);
        s[c] += s[d];
        s[b] = Integer.rotateLeft(s[b] ^ s[c], 7);
    }

    // ---- X25519 from the platform ----
    private static final byte[] PKCS8_PREFIX = {0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x04, 0x22, 0x04, 0x20};
    private static final byte[] X509_PREFIX = {0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x03, 0x21, 0x00};
    private static final String[] NAMES = {"X25519", "XDH"};

    /**
     * The shared secret, or null for a key that gives nothing (all zero) or a phone that cannot do it. The keys are handed over in their standard encodings
     * (PKCS#8 and X.509 with the X25519 identifier), which the platform's providers take under either name: Android 14's "XDH" key factory only takes
     * EC specs, so the XEC key specs of Java 11 are not used.
     */
    static byte[] dh(byte[] priv, byte[] pub) {
        byte[] p8 = new byte[PKCS8_PREFIX.length + 32];
        System.arraycopy(PKCS8_PREFIX, 0, p8, 0, PKCS8_PREFIX.length);
        System.arraycopy(priv, 0, p8, PKCS8_PREFIX.length, 32);
        byte[] x509 = new byte[X509_PREFIX.length + 32];
        System.arraycopy(X509_PREFIX, 0, x509, 0, X509_PREFIX.length);
        System.arraycopy(pub, 0, x509, X509_PREFIX.length, 32);
        x509[x509.length - 1] &= 0x7f; // RFC 7748: the top bit of u is ignored
        String why = "";
        for (String name : NAMES) {
            try {
                KeyFactory kf = KeyFactory.getInstance(name);
                KeyAgreement ka = KeyAgreement.getInstance(name);
                ka.init(kf.generatePrivate(new PKCS8EncodedKeySpec(p8)));
                ka.doPhase(kf.generatePublic(new X509EncodedKeySpec(x509)), true);
                byte[] s = ka.generateSecret();
                int any = 0;
                for (byte b : s) any |= b;
                return any == 0 ? null : s;
            } catch (GeneralSecurityException | RuntimeException e) {
                why += name + " " + e.getClass().getSimpleName() + "; ";
            }
        }
        lastDhError = why;
        return null;
    }

    /** The class and message of the last X25519 failure (no key is ever in either), for the sentence that says what is missing. */
    static volatile String lastDhError = "";

    static byte[] publicOf(byte[] priv) {
        byte[] nine = new byte[32];
        nine[0] = 9;
        return dh(priv, nine);
    }

    /** Null when this phone can run the engine, else a sentence that says what is missing. */
    static String platformProblem() {
        try {
            KeyAgreement.getInstance("X25519");
        } catch (GeneralSecurityException e) {
            try {
                KeyAgreement.getInstance("XDH");
            } catch (GeneralSecurityException e2) {
                return "This phone has no X25519 key agreement (Android 13 or newer has it), so the app's own VPN tunnel cannot run here.";
            }
        }
        try {
            Cipher.getInstance("ChaCha20-Poly1305");
        } catch (GeneralSecurityException e) {
            return "This phone has no ChaCha20-Poly1305 (Android 9 or newer has it), so the app's own VPN tunnel cannot run here.";
        }
        byte[] k = new byte[32];
        k[0] = 1;
        if (publicOf(k) == null) {
            return "This phone's X25519 did not answer (" + lastDhError + "), so the app's own VPN tunnel cannot run here.";
        }
        return null;
    }
}

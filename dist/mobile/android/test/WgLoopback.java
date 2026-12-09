// The phone's WireGuard engine against the Rust engine over a real UDP socket on the loopback (dist/mobile/test/wg-loopback.sh starts the Rust peer).
//   java -cp OUT org.iyakki.mobile.WgLoopback wg-vectors.txt PORT
package org.iyakki.mobile;

import java.net.DatagramPacket;
import java.net.DatagramSocket;
import java.net.InetAddress;
import java.net.SocketTimeoutException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.security.SecureRandom;
import java.util.Arrays;
import java.util.HashMap;
import java.util.Map;

public final class WgLoopback {
    public static void main(String[] args) throws Exception {
        Map<String, byte[]> v = new HashMap<String, byte[]>();
        for (String line : Files.readAllLines(Paths.get(args[0]), StandardCharsets.UTF_8)) {
            int eq = line.indexOf('=');
            if (eq > 0) v.put(line.substring(0, eq), WgEngineTest.hex(line.substring(eq + 1)));
        }
        final long t0 = System.nanoTime() / 1000000;
        final SecureRandom sr = new SecureRandom();
        WgEngine eng = new WgEngine(v.get("initiator_private"), v.get("responder_public"), v.get("preshared"), 0, new WgEngine.Clock() {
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
            public void fill(byte[] b) {
                sr.nextBytes(b);
            }
        });
        final DatagramSocket sock = new DatagramSocket();
        sock.setSoTimeout(250);
        final InetAddress lo = InetAddress.getByName("127.0.0.1");
        final int port = Integer.parseInt(args[1]);
        final byte[][] got = new byte[1][];
        WgEngine.Sink sink = new WgEngine.Sink() {
            public void network(byte[] d) {
                try {
                    sock.send(new DatagramPacket(d, d.length, lo, port));
                } catch (java.io.IOException e) {
                    throw new IllegalStateException(e);
                }
            }

            public void tun(byte[] p) {
                got[0] = p;
            }
        };
        byte[] packet = v.get("packet");
        eng.send(packet, sink);
        byte[] buf = new byte[2048];
        long end = System.currentTimeMillis() + 15000;
        while (got[0] == null && System.currentTimeMillis() < end) {
            try {
                DatagramPacket p = new DatagramPacket(buf, buf.length);
                sock.receive(p);
                eng.receive(Arrays.copyOf(buf, p.getLength()), sink);
            } catch (SocketTimeoutException e) {
                eng.tick(sink);
            }
        }
        if (got[0] == null || !Arrays.equals(got[0], packet)) {
            System.out.println("LOOPBACK FAILED: no echo of the packet");
            System.exit(1);
        }
        System.out.println("LOOPBACK ok: handshake, packet out, echo back, state " + eng.state() + ", tx " + eng.txBytes() + ", rx " + eng.rxBytes());
    }
}

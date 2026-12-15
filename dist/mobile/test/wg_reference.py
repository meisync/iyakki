#!/usr/bin/env python3
"""An independent WireGuard handshake written from the whitepaper with Python's hashlib/hmac and the `cryptography` package, to make
crates/iyakki-wg-engine/tests/data/wg-vectors.txt: fixed throwaway keys in, the bytes of the first handshake messages and of one
transport packet out. The Rust engine and the Java engine (WgEngine.java) must produce and accept exactly these bytes.
  python3 dist/mobile/test/wg_reference.py > crates/iyakki-wg-engine/tests/data/wg-vectors.txt
The keys are made up here for the test (hashes of labels); none is used anywhere else."""
import hashlib, hmac, struct
from cryptography.hazmat.primitives.asymmetric.x25519 import X25519PrivateKey, X25519PublicKey
from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305
from cryptography.hazmat.primitives import serialization as S

def H(*p):
    h = hashlib.blake2s()
    for x in p: h.update(x)
    return h.digest()
def MAC(key, *p):
    h = hashlib.blake2s(key=key, digest_size=16)
    for x in p: h.update(x)
    return h.digest()
def HMAC(k, d): return hmac.new(k, d, 'blake2s').digest()
def KDF(n, key, inp):
    t0 = HMAC(key, inp); out = []; prev = b''
    for i in range(1, n + 1):
        prev = HMAC(t0, prev + bytes([i])); out.append(prev)
    return out
def priv(label): return hashlib.sha256(b'iyakki-wg-test-' + label.encode()).digest()
def pub(p): return X25519PrivateKey.from_private_bytes(p).public_key().public_bytes(S.Encoding.Raw, S.PublicFormat.Raw)
def DH(p, q): return X25519PrivateKey.from_private_bytes(p).exchange(X25519PublicKey.from_public_bytes(q))
def seal(k, ctr, pt, ad): return ChaCha20Poly1305(k).encrypt(b'\0' * 4 + struct.pack('<Q', ctr), pt, ad)

CONSTRUCTION = b'Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s'
IDENT = b'WireGuard v1 zx2c4 Jason@zx2c4.com'
Si, Sr = priv('static-initiator'), priv('static-responder')
Ei, Er = priv('ephemeral-initiator'), priv('ephemeral-responder')
PSK = priv('preshared')
SIDX_I, SIDX_R = 0x11223344, 0x55667788
UNIX, NANOS = 1700000000, 123456789
Spi, Spr, Epi, Epr = pub(Si), pub(Sr), pub(Ei), pub(Er)

C = H(CONSTRUCTION); Hh = H(C, IDENT); Hh = H(Hh, Spr)
# initiation
C = KDF(1, C, Epi)[0]; Hh = H(Hh, Epi)
C, k = KDF(2, C, DH(Ei, Spr))
enc_static = seal(k, 0, Spi, Hh); Hh = H(Hh, enc_static)
C, k = KDF(2, C, DH(Si, Spr))
ts = struct.pack('>QI', 0x400000000000000a + UNIX, NANOS)
enc_ts = seal(k, 0, ts, Hh); Hh = H(Hh, enc_ts)
init = struct.pack('<II', 1, SIDX_I) + Epi + enc_static + enc_ts
init += MAC(H(b'mac1----', Spr), init) + b'\0' * 16
# response
C = KDF(1, C, Epr)[0]; Hh = H(Hh, Epr)
C = KDF(1, C, DH(Er, Epi))[0]
C = KDF(1, C, DH(Er, Spi))[0]
C, tau, k = KDF(3, C, PSK)
Hh = H(Hh, tau)
enc_empty = seal(k, 0, b'', Hh); Hh = H(Hh, enc_empty)
resp = struct.pack('<III', 2, SIDX_R, SIDX_I) + Epr + enc_empty
resp += MAC(H(b'mac1----', Spi), resp) + b'\0' * 16
t_i_send, t_i_recv = KDF(2, C, b'')       # initiator sends with the first, receives with the second
packet = bytes.fromhex('4500001c000000004001') + b'\0\0' + bytes([10, 0, 0, 2, 10, 0, 0, 1]) + b'\x08\x00\xf7\xff\x00\x00\x00\x00'  # 28 bytes, an IPv4 header and an echo
padded = packet + b'\0' * (-len(packet) % 16)
transport = struct.pack('<IIQ', 4, SIDX_R, 0) + seal(t_i_send, 0, padded, b'')
reply = struct.pack('<IIQ', 4, SIDX_I, 0) + seal(t_i_recv, 0, padded, b'')
for name, v in [('initiator_private', Si), ('responder_private', Sr), ('initiator_ephemeral_private', Ei), ('responder_ephemeral_private', Er),
                ('preshared', PSK), ('initiator_public', Spi), ('responder_public', Spr),
                ('initiator_index', struct.pack('>I', SIDX_I)), ('responder_index', struct.pack('>I', SIDX_R)),
                ('unix_seconds', struct.pack('>Q', UNIX)), ('unix_nanos', struct.pack('>I', NANOS)),
                ('initiation', init), ('response', resp), ('packet', packet),
                ('transport_initiator_to_responder', transport), ('transport_responder_to_initiator', reply)]:
    print(name + '=' + v.hex())

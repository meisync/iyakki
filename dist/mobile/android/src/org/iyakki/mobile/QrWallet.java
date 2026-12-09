package org.iyakki.mobile;

import android.app.Activity;
import android.app.KeyguardManager;
import android.content.Context;
import android.hardware.biometrics.BiometricManager;
import android.hardware.biometrics.BiometricPrompt;
import android.os.Build;
import android.os.CancellationSignal;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.security.keystore.UserNotAuthenticatedException;
import android.security.keystore.KeyPermanentlyInvalidatedException;
import android.view.WindowManager;

import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.security.KeyStore;
import java.util.Arrays;

import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;

/**
 * The QR wallet's lock (F-MOB-156, D-MOB-QRWALLET-1). The saved codes are one file in the app's private folder, AES-256-GCM encrypted
 * with an Android Keystore key made with setUserAuthenticationRequired(true) and a 30 s validity: the key works only for 30 s after the
 * phone's own fingerprint, face, PIN, pattern or password was accepted, so the file is unreadable without that unlock even if it is
 * copied. Without a screen lock nothing is stored. No network, no log of the content.
 */
final class QrWallet {
    static final String ALIAS = "iyakki_qr_wallet_v1";
    static final int VALID_SECONDS = 30;
    static final int MAX_FILE = 512 * 1024;

    interface Result {
        void done(String code); // "ok", "cancelled", "nolock" or "error"
    }

    private final Activity act;
    private final File file;
    private CancellationSignal showing;

    QrWallet(Activity a) {
        act = a;
        file = new File(a.getFilesDir(), "qrwallet.bin");
    }

    boolean hasLock() {
        KeyguardManager km = (KeyguardManager) act.getSystemService(Context.KEYGUARD_SERVICE);
        return km != null && km.isDeviceSecure();
    }

    boolean exists() {
        return file.isFile();
    }

    /** The phone's own unlock. On success the key is usable for VALID_SECONDS. */
    void unlock(final Result r) {
        if (!hasLock()) {
            r.done("nolock");
            return;
        }
        try {
            BiometricPrompt.Builder b = new BiometricPrompt.Builder(act).setTitle("Wallet");
            if (Build.VERSION.SDK_INT >= 30) {
                b.setAllowedAuthenticators(BiometricManager.Authenticators.BIOMETRIC_STRONG | BiometricManager.Authenticators.DEVICE_CREDENTIAL);
            } else {
                b.setDeviceCredentialAllowed(true);
            }
            BiometricPrompt p = b.build();
            if (showing != null) {
                showing.cancel();
            }
            showing = new CancellationSignal();
            p.authenticate(showing, act.getMainExecutor(), new BiometricPrompt.AuthenticationCallback() {
                @Override
                public void onAuthenticationSucceeded(BiometricPrompt.AuthenticationResult result) {
                    r.done("ok");
                }

                @Override
                public void onAuthenticationError(int code, CharSequence msg) {
                    r.done("cancelled");
                }
            });
        } catch (RuntimeException e) {
            r.done("error");
        }
    }

    private SecretKey key(boolean create) throws Exception {
        KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
        ks.load(null);
        if (ks.containsAlias(ALIAS)) {
            return (SecretKey) ks.getKey(ALIAS, null);
        }
        if (!create) {
            return null;
        }
        KeyGenParameterSpec.Builder s = new KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .setUserAuthenticationRequired(true)
                .setInvalidatedByBiometricEnrollment(false);
        if (Build.VERSION.SDK_INT >= 30) {
            s.setUserAuthenticationParameters(VALID_SECONDS, KeyProperties.AUTH_BIOMETRIC_STRONG | KeyProperties.AUTH_DEVICE_CREDENTIAL);
        } else {
            s.setUserAuthenticationValidityDurationSeconds(VALID_SECONDS);
        }
        KeyGenerator g = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore");
        g.init(s.build());
        return g.generateKey();
    }

    /** The saved list as JSON text; "" when there is none yet; "auth" when the unlock is older than 30 s; "error" when it cannot be read. */
    String load() {
        if (!hasLock()) {
            return "nolock";
        }
        try {
            if (!file.isFile()) {
                return "";
            }
            byte[] all = readAll();
            if (all.length < 13 + 16) {
                return "error";
            }
            SecretKey k = key(false);
            if (k == null) {
                return "error";
            }
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.DECRYPT_MODE, k, new GCMParameterSpec(128, Arrays.copyOfRange(all, 0, 12)));
            byte[] plain = c.doFinal(all, 12, all.length - 12);
            return new String(plain, "UTF-8");
        } catch (UserNotAuthenticatedException e) {
            return "auth";
        } catch (Exception e) {
            return "error";
        }
    }

    /** Encrypts and stores the list: "ok", "nolock", "auth" or "error". Never writes anything unencrypted. */
    String save(String json) {
        if (!hasLock()) {
            return "nolock";
        }
        if (json == null || json.length() > MAX_FILE) {
            return "error";
        }
        try {
            SecretKey k = key(true);
            Cipher c = Cipher.getInstance("AES/GCM/NoPadding");
            c.init(Cipher.ENCRYPT_MODE, k);
            byte[] iv = c.getIV();
            byte[] ct = c.doFinal(json.getBytes("UTF-8"));
            byte[] out = new byte[iv.length + ct.length];
            System.arraycopy(iv, 0, out, 0, iv.length);
            System.arraycopy(ct, 0, out, iv.length, ct.length);
            File tmp = new File(file.getPath() + ".tmp");
            try (FileOutputStream o = new FileOutputStream(tmp)) {
                o.write(out);
                o.getFD().sync();
            }
            if (!tmp.renameTo(file)) {
                tmp.delete();
                return "error";
            }
            return "ok";
        } catch (UserNotAuthenticatedException e) {
            return "auth";
        } catch (KeyPermanentlyInvalidatedException e) {
            return "error";
        } catch (Exception e) {
            return "error";
        }
    }

    /** A wallet whose key is gone (the screen lock was removed) cannot be read; this clears it so a new one can start. */
    void reset() {
        file.delete();
        try {
            KeyStore ks = KeyStore.getInstance("AndroidKeyStore");
            ks.load(null);
            ks.deleteEntry(ALIAS);
        } catch (Exception e) {
            // nothing more to do
        }
    }

    /** No screenshots and no recents thumbnail while the wallet is open. */
    void secure(final boolean on) {
        act.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                if (on) {
                    act.getWindow().addFlags(WindowManager.LayoutParams.FLAG_SECURE);
                } else {
                    act.getWindow().clearFlags(WindowManager.LayoutParams.FLAG_SECURE);
                }
            }
        });
    }

    /** While a code is shown: full brightness and the screen stays on. */
    void bright(final boolean on) {
        act.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                WindowManager.LayoutParams p = act.getWindow().getAttributes();
                p.screenBrightness = on ? 1f : WindowManager.LayoutParams.BRIGHTNESS_OVERRIDE_NONE;
                act.getWindow().setAttributes(p);
                if (on) {
                    act.getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                } else {
                    act.getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
                }
            }
        });
    }

    private byte[] readAll() throws Exception {
        try (FileInputStream i = new FileInputStream(file)) {
            byte[] b = new byte[(int) Math.min(file.length(), MAX_FILE + 64)];
            int n = 0;
            while (n < b.length) {
                int r = i.read(b, n, b.length - n);
                if (r < 0) {
                    break;
                }
                n += r;
            }
            return Arrays.copyOf(b, n);
        }
    }
}

package org.iyakki.mobile;

import android.app.Activity;
import android.content.ClipData;
import android.content.Intent;
import android.net.Uri;
import android.util.Base64;
import android.webkit.JavascriptInterface;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebView;

import java.io.IOException;
import java.io.OutputStream;

/**
 * The phone's side of the computer's Files (F-MOB-70, D-MOBILE-50 and 52): the system file picker for what to send (several files) and the system
 * "save as" for where a download goes. The person chooses every time; the app asks for no storage permission and writes nowhere else.
 *
 * Two small pieces, both only on the computer's view:
 *  - `onChooser` answers the page's file field (an `input type=file multiple`) with the picker, nothing more;
 *  - `Save` is the one JavaScript interface the computer's page gets (`IyakkiSave`: begin, part, finish, cancel). It cannot read anything from the
 *    phone and cannot write anywhere the person did not just choose; it holds at most {@link #MAX_BYTES} bytes a file. A page that calls `begin`
 *    only makes the system "save as" screen appear, as any web page can make a browser's download prompt appear.
 * No file name, address or content is logged.
 */
final class FileBridge {
    static final int REQ_UPLOAD = 20;
    static final int REQ_SAVE = 21;
    /** The most one file may carry (the computer's own limit is 8 MB); a page that sends more is stopped. */
    static final long MAX_BYTES = 9L * 1024 * 1024;

    interface Host {
        /** The computer's view, or null when none is open. */
        WebView view();
    }

    private final Activity activity;
    private final Host host;
    private ValueCallback<Uri[]> waitingUpload;
    private OutputStream saving;
    private Uri savingUri;
    private long written;
    private boolean asking;

    FileBridge(Activity activity, Host host) {
        this.activity = activity;
        this.host = host;
    }

    /** The page's file field: the system picker, several files when the field allows it. Returns true (the request is taken). */
    boolean onChooser(ValueCallback<Uri[]> callback, WebChromeClient.FileChooserParams params) {
        if (waitingUpload != null) {
            waitingUpload.onReceiveValue(null);
        }
        waitingUpload = callback;
        Intent pick = new Intent(Intent.ACTION_GET_CONTENT);
        pick.addCategory(Intent.CATEGORY_OPENABLE);
        pick.setType("*/*");
        if (params != null && params.getMode() == WebChromeClient.FileChooserParams.MODE_OPEN_MULTIPLE) {
            pick.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true);
        }
        try {
            activity.startActivityForResult(pick, REQ_UPLOAD);
        } catch (RuntimeException e) {
            waitingUpload = null;
            callback.onReceiveValue(null);
        }
        return true;
    }

    /** The result of one of the two screens above; false when the request was not ours. */
    boolean onResult(int request, int result, Intent data) {
        if (request == REQ_UPLOAD) {
            ValueCallback<Uri[]> cb = waitingUpload;
            waitingUpload = null;
            if (cb != null) {
                cb.onReceiveValue(result == Activity.RESULT_OK && data != null ? uris(data) : null);
            }
            return true;
        }
        if (request == REQ_SAVE) {
            asking = false;
            boolean ok = false;
            if (result == Activity.RESULT_OK && data != null && data.getData() != null) {
                try {
                    savingUri = data.getData();
                    saving = activity.getContentResolver().openOutputStream(savingUri);
                    written = 0;
                    ok = saving != null;
                } catch (IOException | RuntimeException e) {
                    ok = false;
                }
            }
            reply(ok);
            return true;
        }
        return false;
    }

    private static Uri[] uris(Intent data) {
        ClipData clip = data.getClipData();
        if (clip != null && clip.getItemCount() > 0) {
            Uri[] all = new Uri[clip.getItemCount()];
            for (int i = 0; i < all.length; i++) {
                all[i] = clip.getItemAt(i).getUri();
            }
            return all;
        }
        return data.getData() == null ? null : new Uri[] {data.getData()};
    }

    private void reply(final boolean ok) {
        activity.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                WebView v = host.view();
                if (v != null) {
                    v.evaluateJavascript("window.__iyakkiSaveReply && window.__iyakkiSaveReply(" + ok + ");", null);
                }
            }
        });
    }

    /** A file name safe to offer the system: no folder part, no control characters, at most 120 characters, never empty. */
    static String safeName(String name) {
        String n = name == null ? "" : name.replaceAll("[\\p{Cntrl}/\\\\]", "_").trim();
        if (n.length() > 120) {
            n = n.substring(n.length() - 120);
        }
        return n.isEmpty() || n.equals(".") || n.equals("..") ? "file" : n;
    }

    /** Close what is open, a page that went away included. */
    void closeAll() {
        closeStream(true);
        if (waitingUpload != null) {
            waitingUpload.onReceiveValue(null);
            waitingUpload = null;
        }
    }

    private void closeStream(boolean discard) {
        OutputStream s = saving;
        Uri u = savingUri;
        saving = null;
        savingUri = null;
        written = 0;
        if (s != null) {
            try {
                s.close();
            } catch (IOException e) {
                // nothing more to do for it
            }
        }
        if (discard && u != null) {
            try {
                android.provider.DocumentsContract.deleteDocument(activity.getContentResolver(), u);
            } catch (RuntimeException | java.io.FileNotFoundException e) {
                // a half file that cannot be removed is left to the person
            }
        }
    }

    /** The interface the computer's page gets as `IyakkiSave`. */
    final class Save {
        /** Show the system "save as" screen for `name`; the page's `__iyakkiSaveReply(true|false)` says whether the person chose a place. */
        @JavascriptInterface
        public boolean begin(String name) {
            if (asking || saving != null) {
                return false;
            }
            asking = true;
            final Intent save = new Intent(Intent.ACTION_CREATE_DOCUMENT);
            save.addCategory(Intent.CATEGORY_OPENABLE);
            save.setType("application/octet-stream");
            save.putExtra(Intent.EXTRA_TITLE, safeName(name));
            activity.runOnUiThread(new Runnable() {
                @Override
                public void run() {
                    try {
                        activity.startActivityForResult(save, REQ_SAVE);
                    } catch (RuntimeException e) {
                        asking = false;
                        reply(false);
                    }
                }
            });
            return true;
        }

        /** One piece of the file, in base64. False when nothing is open for writing, the file is over the limit, or the phone could not write it. */
        @JavascriptInterface
        public boolean part(String base64) {
            if (saving == null || base64 == null) {
                return false;
            }
            try {
                byte[] b = Base64.decode(base64, Base64.DEFAULT);
                if (written + b.length > MAX_BYTES) {
                    cancel();
                    return false;
                }
                saving.write(b);
                written += b.length;
                return true;
            } catch (IOException | IllegalArgumentException e) {
                cancel();
                return false;
            }
        }

        /** The file is whole: close it. */
        @JavascriptInterface
        public boolean finish() {
            if (saving == null) {
                return false;
            }
            try {
                saving.flush();
            } catch (IOException e) {
                cancel();
                return false;
            }
            closeStream(false);
            return true;
        }

        /** Throw away what was written (the half file is removed when the system lets it). */
        @JavascriptInterface
        public void cancel() {
            closeStream(true);
        }
    }

    Save save() {
        return new Save();
    }
}

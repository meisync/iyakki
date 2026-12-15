package org.iyakki.mobile;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;

import java.io.File;
import java.io.FileNotFoundException;
import java.util.Locale;

/**
 * Hands ONE kept VPN profile to the VPN app the person chose (OpenVPN Connect or OpenVPN for Android), read-only and only for the app that was
 * given the address with the read grant of that one intent. Not exported: no other app can ask for it. The file lives in the app's private
 * cache folder and is deleted when the profile is removed and every time this app starts (see {@link #clear}). A platform class only
 * (no support library): the same job as a FileProvider, for one folder and one kind of file.
 */
public final class ProfileProvider extends ContentProvider {
    public static final String AUTHORITY = "org.iyakki.mobile.profiles";
    static final String FOLDER = "profiles";
    static final String TYPE = "application/x-openvpn-profile";
    /** A plain name ending in .ovpn: no folder, no dot at the start. */
    static final String NAME = "[a-z0-9][a-z0-9_-]{0,40}\\.ovpn";

    @Override
    public boolean onCreate() {
        return true;
    }

    private File fileFor(Uri uri) throws FileNotFoundException {
        String name = uri.getLastPathSegment();
        if (name == null || !name.matches(NAME) || uri.getPathSegments().size() != 1) {
            throw new FileNotFoundException("not a profile");
        }
        File f = new File(new File(getContext().getCacheDir(), FOLDER), name);
        if (!f.isFile()) {
            throw new FileNotFoundException("no such profile");
        }
        return f;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (!"r".equals(mode)) {
            throw new FileNotFoundException("read only");
        }
        return ParcelFileDescriptor.open(fileFor(uri), ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public Cursor query(Uri uri, String[] projection, String selection, String[] args, String order) {
        try {
            File f = fileFor(uri);
            MatrixCursor c = new MatrixCursor(new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE});
            c.addRow(new Object[] {f.getName(), f.length()});
            return c;
        } catch (FileNotFoundException e) {
            return null;
        }
    }

    @Override
    public String getType(Uri uri) {
        String n = uri.getLastPathSegment();
        return n != null && n.toLowerCase(Locale.ROOT).endsWith(".ovpn") ? TYPE : null;
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        throw new UnsupportedOperationException("read only");
    }

    @Override
    public int delete(Uri uri, String selection, String[] args) {
        throw new UnsupportedOperationException("read only");
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] args) {
        throw new UnsupportedOperationException("read only");
    }

    /** Remove every handed-over profile of the private cache folder. */
    static void clear(File cache) {
        File[] all = new File(cache, FOLDER).listFiles();
        if (all != null) {
            for (File f : all) {
                f.delete();
            }
        }
    }
}

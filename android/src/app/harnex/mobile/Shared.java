package app.harnex.mobile;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import java.io.File;
import java.io.FileNotFoundException;
import java.util.List;
import java.util.Locale;

/** Hands one file at a time to the app the person chose to send it with. Nobody else can ask for it, and it can only be read. */
public final class Shared extends ContentProvider {
    static final String AT = "app.harnex.mobile.shared";
    static File folder(Context context) { return new File(context.getCacheDir(), "shared"); }
    static Uri of(File file) { return new Uri.Builder().scheme("content").authority(AT).appendPath(file.getParentFile().getName()).appendPath(file.getName()).build(); }
    static String kind(String name) {
        String kind = android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substring(name.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT));
        return kind == null ? "application/octet-stream" : kind;
    }
    /** What was shared before is old by now. Another app may still read what is only minutes old. */
    static void tidy(Context context) {
        File[] all = folder(context).listFiles();
        if (all != null) for (File each : all) if (System.currentTimeMillis() - each.lastModified() > 3_600_000L) { File[] in = each.listFiles(); if (in != null) for (File file : in) file.delete(); each.delete(); }
    }

    private File file(Uri uri) throws FileNotFoundException {
        List<String> parts = uri.getPathSegments();
        if (parts.size() != 2 || !parts.get(0).matches("[0-9a-f]{8,32}") || parts.get(1).contains("/") || parts.get(1).startsWith("..")) throw new FileNotFoundException();
        File file = new File(new File(folder(getContext()), parts.get(0)), parts.get(1));
        if (!file.isFile()) throw new FileNotFoundException();
        return file;
    }
    @Override public boolean onCreate() { return true; }
    @Override public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (!"r".equals(mode)) throw new FileNotFoundException("It can only be read");
        return ParcelFileDescriptor.open(file(uri), ParcelFileDescriptor.MODE_READ_ONLY);
    }
    @Override public String getType(Uri uri) { return kind(String.valueOf(uri.getLastPathSegment())); }
    @Override public Cursor query(Uri uri, String[] wanted, String where, String[] with, String order) {
        try {
            File file = file(uri);
            String[] names = wanted == null ? new String[]{OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE} : wanted;
            Object[] row = new Object[names.length];
            for (int i = 0; i < names.length; i++) row[i] = names[i].equals(OpenableColumns.DISPLAY_NAME) ? file.getName() : names[i].equals(OpenableColumns.SIZE) ? (Object) file.length() : null;
            MatrixCursor all = new MatrixCursor(names, 1);
            all.addRow(row);
            return all;
        } catch (FileNotFoundException gone) { return null; }
    }
    @Override public Uri insert(Uri uri, ContentValues values) { throw new UnsupportedOperationException(); }
    @Override public int update(Uri uri, ContentValues values, String where, String[] with) { throw new UnsupportedOperationException(); }
    @Override public int delete(Uri uri, String where, String[] with) { throw new UnsupportedOperationException(); }
}

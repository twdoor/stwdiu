package org.twdoor.twome;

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

public final class UpdateApkProvider extends ContentProvider {
    static final String APK_MIME = "application/vnd.android.package-archive";
    static final String APK_FILE_NAME = "Stwdiu-Android-arm64-v8a.apk";
    private static final String STAGED_DIR = "pending-update";

    static File stagedApk(Context context) {
        return new File(new File(context.getCacheDir(), STAGED_DIR), APK_FILE_NAME);
    }

    static Uri contentUri(Context context) {
        return new Uri.Builder()
                .scheme("content")
                .authority(context.getPackageName() + ".updateapk")
                .appendPath(APK_FILE_NAME)
                .build();
    }

    static void clearStaged(Context context) {
        File apk = stagedApk(context);
        if (apk.exists()) {
            apk.delete();
        }
    }

    private File resolveApk(Uri uri) throws FileNotFoundException {
        Context context = getContext();
        if (context == null || uri == null || !("/" + APK_FILE_NAME).equals(uri.getPath())) {
            throw new FileNotFoundException("Unknown update APK URI");
        }
        File apk = stagedApk(context);
        if (!apk.isFile()) {
            throw new FileNotFoundException("Staged update APK not found");
        }
        return apk;
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public String getType(Uri uri) {
        return ("/" + APK_FILE_NAME).equals(uri != null ? uri.getPath() : null) ? APK_MIME : null;
    }

    @Override
    public Cursor query(
            Uri uri,
            String[] projection,
            String selection,
            String[] selectionArgs,
            String sortOrder) {
        File apk;
        try {
            apk = resolveApk(uri);
        } catch (FileNotFoundException missing) {
            return null;
        }
        String[] cols = (projection != null && projection.length > 0)
                ? projection
                : new String[] { OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE };
        Object[] row = new Object[cols.length];
        for (int i = 0; i < cols.length; i++) {
            if (OpenableColumns.DISPLAY_NAME.equals(cols[i])) {
                row[i] = APK_FILE_NAME;
            } else if (OpenableColumns.SIZE.equals(cols[i])) {
                row[i] = apk.length();
            } else {
                row[i] = null;
            }
        }
        MatrixCursor cursor = new MatrixCursor(cols, 1);
        cursor.addRow(row);
        return cursor;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (mode != null && !mode.startsWith("r")) {
            throw new SecurityException("Update APK provider is read-only");
        }
        return ParcelFileDescriptor.open(resolveApk(uri), ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        throw new UnsupportedOperationException("Read-only provider");
    }

    @Override
    public int delete(Uri uri, String selection, String[] selectionArgs) {
        throw new UnsupportedOperationException("Read-only provider");
    }

    @Override
    public int update(Uri uri, ContentValues values, String selection, String[] selectionArgs) {
        throw new UnsupportedOperationException("Read-only provider");
    }
}

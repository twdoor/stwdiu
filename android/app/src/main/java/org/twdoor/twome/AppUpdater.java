package org.twdoor.twome;

import android.app.Activity;
import android.app.PendingIntent;
import android.content.ActivityNotFoundException;
import android.content.ClipData;
import android.content.Intent;
import android.content.pm.PackageInfo;
import android.content.pm.PackageInstaller;
import android.content.pm.PackageManager;
import android.content.pm.ResolveInfo;
import android.net.Uri;
import android.os.Build;
import android.provider.Settings;
import android.widget.Toast;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URI;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.HashSet;
import java.util.Locale;

import javax.net.ssl.HttpsURLConnection;

final class AppUpdater {
    private static final int CONNECT_TIMEOUT_MS = 15_000;
    private static final int READ_TIMEOUT_MS = 60_000;
    private static final int MAX_REDIRECTS = 5;

    static String handle(Activity activity, String request) {
        try {
            JSONObject args = new JSONObject(request);
            String op = args.getString("op");
            Object value;
            switch (op) {
                case "httpGet":
                    value = httpGet(args.getString("url"), args.optInt("maxBytes", 8 * 1024 * 1024));
                    break;
                case "downloadFile":
                    value = downloadFile(
                            args.getString("url"),
                            new File(args.getString("destination")),
                            args.optLong("maxBytes", 512L * 1024L * 1024L));
                    break;
                case "permission":
                    value = activity.getPackageManager().canRequestPackageInstalls();
                    if (Boolean.FALSE.equals(value)) {
                        activity.startActivity(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                                Uri.parse("package:" + activity.getPackageName())));
                    }
                    break;
                case "openUrl":
                    Uri uri = Uri.parse(args.getString("url"));
                    boolean mail = "mailto".equals(uri.getScheme());
                    if (!mail && !"https".equals(uri.getScheme()) && !"http".equals(uri.getScheme())) {
                        throw new IOException("Unsupported link type.");
                    }
                    try {
                        activity.startActivity(new Intent(mail ? Intent.ACTION_SENDTO : Intent.ACTION_VIEW, uri));
                    } catch (ActivityNotFoundException missing) {
                        String message = mail ? "No email app is available." : "No browser is available.";
                        activity.runOnUiThread(() -> Toast.makeText(activity, message, Toast.LENGTH_SHORT).show());
                    }
                    value = true;
                    break;
                case "apkInstallers":
                    value = apkInstallers(activity);
                    break;
                case "installApk":
                    installApk(
                            activity,
                            new File(args.getString("apk")),
                            args.getString("version"),
                            args.optString("mode", "default"));
                    value = true;
                    break;
                default:
                    throw new IOException("Unknown update operation.");
            }
            return new JSONObject().put("value", value).toString();
        } catch (Exception error) {
            String message = error.getMessage();
            if (message == null || message.isEmpty()) message = error.getClass().getSimpleName();
            try {
                return new JSONObject().put("error", message).toString();
            } catch (Exception ignored) {
                return "{\"error\":\"Update failed\"}";
            }
        }
    }

    private static HttpsURLConnection openHttps(String rawUrl) throws IOException {
        URI current = URI.create(rawUrl);
        for (int hops = 0; hops <= MAX_REDIRECTS; hops++) {
            URL url = current.toURL();
            if (!"https".equalsIgnoreCase(url.getProtocol())) {
                throw new IOException("Only HTTPS URLs are allowed.");
            }
            HttpsURLConnection conn = (HttpsURLConnection) url.openConnection();
            conn.setInstanceFollowRedirects(false);
            conn.setConnectTimeout(CONNECT_TIMEOUT_MS);
            conn.setReadTimeout(READ_TIMEOUT_MS);
            conn.setRequestProperty("User-Agent", "Stwdiu");
            conn.setRequestProperty("Accept", "application/vnd.github+json, application/octet-stream");
            int status = conn.getResponseCode();
            if (status == HttpURLConnection.HTTP_MOVED_PERM
                    || status == HttpURLConnection.HTTP_MOVED_TEMP
                    || status == HttpURLConnection.HTTP_SEE_OTHER
                    || status == 307
                    || status == 308) {
                String location = conn.getHeaderField("Location");
                conn.disconnect();
                if (location == null || location.isEmpty()) {
                    throw new IOException("Redirect without Location header.");
                }
                current = current.resolve(location);
                continue;
            }
            if (status < 200 || status >= 300) {
                conn.disconnect();
                throw new IOException("Server returned HTTP " + status);
            }
            return conn;
        }
        throw new IOException("Too many redirects.");
    }

    private static String httpGet(String url, int maxBytes) throws IOException {
        HttpsURLConnection conn = openHttps(url);
        try (InputStream in = conn.getInputStream();
             ByteArrayOutputStream out = new ByteArrayOutputStream()) {
            byte[] buf = new byte[16_384];
            int total = 0;
            int n;
            while ((n = in.read(buf)) != -1) {
                total += n;
                if (total > maxBytes) {
                    throw new IOException("Response exceeded size limit.");
                }
                out.write(buf, 0, n);
            }
            return new String(out.toByteArray(), StandardCharsets.UTF_8);
        } finally {
            conn.disconnect();
        }
    }

    private static String downloadFile(String url, File destination, long maxBytes) throws Exception {
        File parent = destination.getParentFile();
        if (parent != null && !parent.exists() && !parent.mkdirs()) {
            throw new IOException("Could not create download folder.");
        }
        File part = new File(destination.getPath() + ".part");
        HttpsURLConnection conn = openHttps(url);
        MessageDigest sha = MessageDigest.getInstance("SHA-256");
        try (InputStream in = conn.getInputStream();
             OutputStream out = new FileOutputStream(part)) {
            byte[] buf = new byte[65_536];
            long total = 0;
            int n;
            while ((n = in.read(buf)) != -1) {
                total += n;
                if (total > maxBytes) {
                    throw new IOException("Download exceeded size limit.");
                }
                sha.update(buf, 0, n);
                out.write(buf, 0, n);
            }
            out.flush();
        } catch (Exception error) {
            part.delete();
            throw error;
        } finally {
            conn.disconnect();
        }
        if (destination.exists() && !destination.delete()) {
            part.delete();
            throw new IOException("Could not replace previous download.");
        }
        if (!part.renameTo(destination)) {
            part.delete();
            throw new IOException("Could not finalize download.");
        }
        byte[] digest = sha.digest();
        StringBuilder hex = new StringBuilder(digest.length * 2);
        for (byte b : digest) {
            hex.append(String.format(Locale.ROOT, "%02x", b & 0xff));
        }
        return hex.toString();
    }

    @SuppressWarnings("deprecation")
    private static void installApk(Activity activity, File apk, String version, String mode)
            throws IOException {
        PackageInfo info = activity.getPackageManager().getPackageArchiveInfo(apk.getPath(), 0);
        if (info == null || !activity.getPackageName().equals(info.packageName)
                || !version.equals(info.versionName)) {
            throw new IOException("Downloaded APK does not match this app and release.");
        }
        if (!"session".equals(mode)) {
            installViaApp(activity, apk, version, mode);
            return;
        }
        UpdateApkProvider.clearStaged(activity);
        PackageInstaller installer = activity.getPackageManager().getPackageInstaller();
        PackageInstaller.SessionParams params =
                new PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL);
        params.setAppPackageName(activity.getPackageName());
        params.setSize(apk.length());
        if (Build.VERSION.SDK_INT >= 31) {
            params.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_REQUIRED);
        }
        int sessionId = installer.createSession(params);
        try (PackageInstaller.Session session = installer.openSession(sessionId)) {
            try (InputStream in = new FileInputStream(apk);
                 OutputStream out = session.openWrite("stwdiu-update.apk", 0, apk.length())) {
                byte[] buf = new byte[65_536];
                int n;
                while ((n = in.read(buf)) != -1) {
                    out.write(buf, 0, n);
                }
                session.fsync(out);
            }
            Intent callback = new Intent(activity, UpdateInstallReceiver.class);
            int flags = PendingIntent.FLAG_UPDATE_CURRENT
                    | (Build.VERSION.SDK_INT >= 31 ? PendingIntent.FLAG_MUTABLE : 0);
            PendingIntent statusReceiver =
                    PendingIntent.getBroadcast(activity, sessionId, callback, flags);
            session.commit(statusReceiver.getIntentSender());
        } catch (IOException | RuntimeException error) {
            installer.abandonSession(sessionId);
            throw error;
        }
    }

    private static Intent apkIntent(Activity activity) {
        return new Intent(Intent.ACTION_VIEW).setDataAndType(
                UpdateApkProvider.contentUri(activity), UpdateApkProvider.APK_MIME);
    }

    @SuppressWarnings("deprecation")
    private static JSONArray apkInstallers(Activity activity) throws Exception {
        PackageManager manager = activity.getPackageManager();
        JSONArray apps = new JSONArray();
        HashSet<String> seen = new HashSet<>();
        for (ResolveInfo match : manager.queryIntentActivities(
                apkIntent(activity), PackageManager.MATCH_DEFAULT_ONLY)) {
            if (match.activityInfo == null || !match.activityInfo.exported) continue;
            String name = match.activityInfo.packageName;
            if (name.equals(activity.getPackageName()) || !seen.add(name)) continue;
            CharSequence label = match.activityInfo.applicationInfo != null
                    ? match.activityInfo.applicationInfo.loadLabel(manager)
                    : match.loadLabel(manager);
            apps.put(new JSONObject().put("package", name)
                    .put("label", label == null ? name : label.toString()));
        }
        return apps;
    }

    private static void installViaApp(Activity activity, File apk, String version, String mode)
            throws IOException {
        Intent view = apkIntent(activity);
        if (mode.startsWith("app:")) {
            view.setPackage(mode.substring(4));
            if (view.resolveActivity(activity.getPackageManager()) == null) {
                throw new IOException("Selected installer unavailable. Choose another APK installer in Updates.");
            }
        }
        File staged = UpdateApkProvider.stagedApk(activity);
        File parent = staged.getParentFile();
        if (parent != null && !parent.exists() && !parent.mkdirs()) {
            throw new IOException("Could not create staged APK folder.");
        }
        File part = new File(staged.getPath() + ".part");
        try (InputStream in = new FileInputStream(apk);
             OutputStream out = new FileOutputStream(part)) {
            byte[] buf = new byte[65_536];
            int n;
            while ((n = in.read(buf)) != -1) {
                out.write(buf, 0, n);
            }
            out.flush();
        } catch (IOException error) {
            part.delete();
            throw error;
        }
        if (staged.exists() && !staged.delete()) {
            part.delete();
            throw new IOException("Could not replace previously staged APK.");
        }
        if (!part.renameTo(staged)) {
            part.delete();
            throw new IOException("Could not finalize staged APK.");
        }

        view.setClipData(ClipData.newRawUri("Stwdiu update", view.getData()));
        view.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_ACTIVITY_NEW_TASK);

        // An ordinary VIEW intent honors the user's Android default. Only the
        // explicit "Ask every time" option should force the chooser.
        Intent target = "system".equals(mode)
                ? Intent.createChooser(view, "Install Stwdiu " + version)
                : view;
        target.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION | Intent.FLAG_ACTIVITY_NEW_TASK);
        try {
            activity.startActivity(target);
        } catch (ActivityNotFoundException missing) {
            throw new IOException("No APK installer app is available.");
        }
    }
}

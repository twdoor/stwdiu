package org.twdoor.twome;

import android.content.ContentResolver;
import android.content.Intent;
import android.content.UriPermission;
import android.database.Cursor;
import android.net.Uri;
import android.provider.DocumentsContract;
import android.provider.DocumentsContract.Document;

import org.json.JSONArray;
import org.json.JSONObject;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.Arrays;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.regex.Pattern;

/** Storage Access Framework operations. Document IDs are opaque, even on local storage. */
final class VaultDocuments {
    // Match the native vault scanner without transferring unrelated entries over JNI.
    private static final Pattern VAULT_FILE = Pattern.compile(
            ".+\\.(md|png|jpg|jpeg|webp|gif|svg|bmp|ico|avif|tif|tiff|wav|mp3|ogg|flac|m4a|aac|opus|mp4|webm|mov|mkv)",
            Pattern.CASE_INSENSITIVE);
    private static final int ACCESS = Intent.FLAG_GRANT_READ_URI_PERMISSION
            | Intent.FLAG_GRANT_WRITE_URI_PERMISSION;
    private static final int MAX_TEXT_BYTES = 64 * 1024 * 1024;
    private static final String[] COLUMNS = {
        Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE
    };
    private static final String[] INDEX_COLUMNS = {
        Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE,
        Document.COLUMN_LAST_MODIFIED, Document.COLUMN_SIZE
    };
    private static final String[] FLAGS_COLUMNS = { Document.COLUMN_FLAGS };
    private static final Uri NON_FILE = Uri.EMPTY;

    // Keep only identifiers per tree URI, never the contents of a file.
    // Concurrent per-tree maps allow saves and image loads to proceed while a scan runs.
    private final ConcurrentHashMap<Uri, ConcurrentHashMap<String, Uri>> listedByTree =
            new ConcurrentHashMap<>();

    String handle(ContentResolver resolver, String request) {
        try {
            JSONObject args = new JSONObject(request);
            if (args.getString("op").equals("pickedImage")) {
                copyFromUriToFile(resolver, Uri.parse(args.getString("uri")), args.getString("cache"));
                return "{\"value\":true}";
            }
            Uri tree = Uri.parse(args.getString("tree"));
            return new JSONObject().put("value", execute(resolver, tree, args)).toString();
        } catch (Exception error) {
            String message = error instanceof SecurityException
                    ? "Folder access was lost. Open the folder again from the library."
                    : error.getMessage();
            if (message == null || message.isEmpty()) message = "Could not access this folder.";
            return "{\"error\":" + JSONObject.quote(message) + "}";
        }
    }

    private ConcurrentHashMap<String, Uri> listedFor(Uri tree) {
        return listedByTree.computeIfAbsent(tree, ignored -> new ConcurrentHashMap<>());
    }

    private Object execute(ContentResolver resolver, Uri tree, JSONObject args) throws Exception {
        String op = args.getString("op");
        if (op.equals("access")) {
            for (UriPermission grant : resolver.getPersistedUriPermissions()) {
                if (tree.equals(grant.getUri()) && grant.isReadPermission()) return true;
            }
            throw new SecurityException();
        }
        if (op.equals("forget")) {
            listedByTree.remove(tree);
            for (UriPermission grant : resolver.getPersistedUriPermissions()) {
                if (tree.equals(grant.getUri())) resolver.releasePersistableUriPermission(tree, ACCESS);
            }
            return true;
        }

        Uri current = DocumentsContract.buildDocumentUriUsingTree(tree,
                DocumentsContract.getTreeDocumentId(tree));
        if (op.equals("link")) {
            resolver.takePersistableUriPermission(tree, ACCESS);
            return nameOf(resolver, current);
        }
        String path = args.optString("path");
        String[] parts = path.isEmpty() ? new String[0] : path.split("/", -1);
        boolean isListOp = op.equals("list") || op.equals("listPlugin");
        boolean category = path.endsWith("/.twome-category.toml");
        boolean session = path.matches("\\.twome/[a-zA-Z0-9]{24}\\.toml");
        boolean twomeMeta = path.equals(".twome/spellcheck.toml")
                || path.equals(".twome/dictionary.txt")
                || path.equals(".twome/plugins.toml")
                || path.equals(".twome/modules.toml")
                || path.matches("\\.twome/plugin-data/[a-zA-Z0-9][a-zA-Z0-9._-]*\\.json");
        boolean cover = (op.equals("readImage") || op.equals("createImage"))
                && path.matches("\\.twome/cover-[a-zA-Z0-9]+\\.[a-zA-Z0-9]+");
        boolean sessions = op.equals("list") && path.equals(".twome");
        boolean pluginDataDir = op.equals("list") && path.equals(".twome/plugin-data");
        boolean pluginDataFile = path.matches("\\.twome/plugin-data/[a-zA-Z0-9][a-zA-Z0-9._-]*\\.json");
        for (int i = 0; i < parts.length; i++) {
            String part = parts[i];
            if (category && i == parts.length - 1
                    || (session || sessions || cover || twomeMeta || pluginDataDir) && i == 0) {
                continue;
            }
            if (part.isEmpty() || part.startsWith(".")) {
                throw new IOException("Invalid vault path.");
            }
        }
        if (pluginDataFile && parts[parts.length - 1].contains("..")) {
            throw new IOException("Invalid vault path.");
        }
        if (!isListOp && parts.length == 0) throw new IOException("Choose a Markdown file.");

        ConcurrentHashMap<String, Uri> listed = listedFor(tree);
        // A scan consumes the listing immediately. Only Android's local storage
        // provider uses path-based IDs we can also reuse on a later open.
        // Writes always resolve the entire path and check the original bytes.
        if (op.equals("read") && (args.optBoolean("listed")
                || "com.android.externalstorage.documents".equals(tree.getAuthority()))) {
            Uri document = listed.get(path);
            if (document != null && !NON_FILE.equals(document)) {
                try {
                    return textOf(resolver, document);
                } catch (java.io.FileNotFoundException missing) {
                    listed.remove(path, document);
                }
            }
        }
        boolean create = op.equals("create")
                || op.equals("mkdir")
                || op.equals("createImage")
                || op.equals("exportFile");
        Uri parent = current;
        for (int i = 0; i < parts.length - (create ? 1 : 0); i++) {
            parent = current;
            Uri next = child(resolver, tree, current, parts[i]);
            if (next == null && create) next = makeFolder(resolver, current, parts[i]);
            if (next == null && (sessions || pluginDataDir)) return new JSONArray();
            if (next == null && op.equals("optional")) return JSONObject.NULL;
            current = next;
            if (current == null) throw new IOException("File or folder moved. Refresh the vault.");
        }
        switch (op) {
            case "list": return list(resolver, tree, listed, current, path);
            case "listPlugin": return listPlugin(resolver, tree, current);
            case "mkdir":
                String folder = parts[parts.length - 1];
                if (child(resolver, tree, current, folder) != null) {
                    throw new IOException("That name is already in use.");
                }
                makeFolder(resolver, current, folder);
                return true;
            case "trash":
                if (!supportsMove(resolver, current)) {
                    throw new IOException("This storage provider cannot move items to the vault trash.");
                }
                Uri root = DocumentsContract.buildDocumentUriUsingTree(tree,
                        DocumentsContract.getTreeDocumentId(tree));
                Uri trash = folderInside(resolver, tree, folderInside(resolver, tree, root, ".twome"), "trash");
                Uri batch = makeFolder(resolver, trash, "deleted-" + java.util.UUID.randomUUID());
                try {
                    Uri destination = batch;
                    for (int i = 0; i < parts.length - 1; i++) {
                        destination = makeFolder(resolver, destination, parts[i]);
                    }
                    if (DocumentsContract.moveDocument(resolver, current, parent, destination) == null) {
                        throw new IOException("Could not move the item to the vault trash.");
                    }
                } catch (Exception error) {
                    tryDelete(resolver, batch);
                    throw error;
                }
                listed.clear();
                return true;
            case "optional":
            case "read":
                return textOf(resolver, current);
            case "readImage":
                copyFromUriToFile(resolver, current, args.getString("cache"));
                return true;
            case "remove":
                if (!Arrays.equals(read(resolver, current), bytes(args, "expected"))) {
                    throw new IOException("File changed elsewhere. Kept both versions.");
                }
                if (!DocumentsContract.deleteDocument(resolver, current)) {
                    throw new IOException("The provider could not remove this file.");
                }
                listed.remove(path);
                return true;
            case "exportFile": {
                String name = parts[parts.length - 1];
                Uri existing = child(resolver, tree, current, name);
                if (existing != null) {
                    DocumentsContract.deleteDocument(resolver, existing);
                    listed.remove(path);
                }
                String mime = args.optString("mime", "application/octet-stream");
                Uri created = DocumentsContract.createDocument(resolver, current, mime, name);
                if (created == null) {
                    throw new IOException("The provider could not create the exported file.");
                }
                try {
                    File file = new File(args.getString("cache"));
                    copyFromFileToUri(resolver, file, created);
                    if (!Arrays.equals(digestFile(file), digestUri(resolver, created))) {
                        throw new IOException("Could not verify the exported file.");
                    }
                    return true;
                } catch (Exception error) {
                    tryDelete(resolver, created);
                    throw error;
                }
            }
            case "createImage":
            case "create": {
                String name = parts[parts.length - 1];
                if (child(resolver, tree, current, name) != null) {
                    throw new IOException("That name is already in use.");
                }
                String type = !name.toLowerCase(Locale.ROOT).endsWith(".md")
                        ? "application/octet-stream"
                        : "text/markdown";
                if (op.equals("createImage")) {
                    type = android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(
                            name.substring(name.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT));
                    if (type == null || !type.startsWith("image/")) {
                        throw new IOException("Unsupported image format.");
                    }
                }
                Uri created = DocumentsContract.createDocument(resolver, current, type, name);
                if (created == null) {
                    throw new IOException("The provider could not create that filename. Refresh the folder.");
                }
                try {
                    if (!name.equals(nameOf(resolver, created))) {
                        throw new IOException("The provider could not create that filename. Refresh the folder.");
                    }
                    if (op.equals("createImage")) {
                        File file = new File(args.getString("cache"));
                        copyFromFileToUri(resolver, file, created);
                        if (!Arrays.equals(digestFile(file), digestUri(resolver, created))) {
                            throw new IOException("Could not verify the saved image.");
                        }
                        return true;
                    }
                    writeAndVerify(resolver, created, bytes(args, "text"));
                    return true;
                } catch (Exception error) {
                    tryDelete(resolver, created);
                    throw error;
                }
            }
            case "write":
                byte[] text = bytes(args, "text");
                byte[] original = read(resolver, current);
                if (Arrays.equals(original, text)) return true;
                if (!Arrays.equals(original, bytes(args, "expected"))) {
                    throw new IOException("File changed elsewhere. Your edits are kept on this device.");
                }
                writeAndVerify(resolver, current, text);
                return true;
            default: throw new IOException("Unknown vault operation.");
        }
    }

    private static void writeAndVerify(ContentResolver resolver, Uri target, byte[] text) throws IOException {
        try (OutputStream out = openWriteStream(resolver, target)) {
            out.write(text);
        }
        if (!Arrays.equals(read(resolver, target), text)) {
            throw new IOException("Could not verify the saved file.");
        }
    }

    private static OutputStream openWriteStream(ContentResolver resolver, Uri target) throws IOException {
        for (String mode : new String[]{"wt", "rwt", "w"}) {
            try {
                OutputStream out = resolver.openOutputStream(target, mode);
                if (out != null) return out;
            } catch (IllegalArgumentException | UnsupportedOperationException unsupported) {
                if (mode.equals("w")) throw new IOException("Could not write this file.", unsupported);
            }
        }
        throw new IOException("Could not write this file.");
    }

    private static void tryDelete(ContentResolver resolver, Uri document) {
        try {
            DocumentsContract.deleteDocument(resolver, document);
        } catch (Exception ignored) {
        }
    }

    private static boolean supportsMove(ContentResolver resolver, Uri document) {
        try (Cursor cursor = resolver.query(document, FLAGS_COLUMNS, null, null, null)) {
            if (cursor != null && cursor.moveToFirst() && !cursor.isNull(0)) {
                return (cursor.getInt(0) & Document.FLAG_SUPPORTS_MOVE) != 0;
            }
        } catch (Exception ignored) {
        }
        return false;
    }

    private static byte[] digestFile(File file) throws Exception {
        try (InputStream in = new FileInputStream(file)) {
            return digestStream(in);
        }
    }

    private static byte[] digestUri(ContentResolver resolver, Uri uri) throws Exception {
        try (InputStream in = resolver.openInputStream(uri)) {
            if (in == null) throw new IOException("Could not read the saved image.");
            return digestStream(in);
        }
    }

    private static byte[] digestStream(InputStream in) throws Exception {
        MessageDigest hash = MessageDigest.getInstance("SHA-256");
        byte[] buffer = new byte[32768];
        int n;
        while ((n = in.read(buffer)) != -1) hash.update(buffer, 0, n);
        return hash.digest();
    }

    private static void copyFromUriToFile(ContentResolver resolver, Uri source, String destPath) throws IOException {
        try (InputStream in = resolver.openInputStream(source)) {
            if (in == null) throw new IOException("Could not access this image.");
            try (OutputStream out = new FileOutputStream(destPath)) {
                copyStreams(in, out);
            }
        }
    }

    private static void copyFromFileToUri(ContentResolver resolver, File source, Uri target) throws IOException {
        try (InputStream in = new FileInputStream(source);
             OutputStream out = openWriteStream(resolver, target)) {
            copyStreams(in, out);
        }
    }

    private static void copyStreams(InputStream in, OutputStream out) throws IOException {
        byte[] buffer = new byte[32768];
        int n;
        while ((n = in.read(buffer)) != -1) out.write(buffer, 0, n);
    }

    private static byte[] bytes(JSONObject args, String key) throws Exception {
        return args.getString(key).getBytes(StandardCharsets.UTF_8);
    }

    private static String nameOf(ContentResolver resolver, Uri document) throws IOException {
        try (Cursor cursor = resolver.query(document, COLUMNS, null, null, null)) {
            if (cursor == null || !cursor.moveToFirst()) throw new IOException("Folder is unavailable.");
            return cursor.getString(1);
        }
    }

    private static Cursor children(ContentResolver resolver, Uri tree, Uri parent) throws IOException {
        return children(resolver, tree, parent, COLUMNS);
    }

    private static Cursor children(
            ContentResolver resolver, Uri tree, Uri parent, String[] columns) throws IOException {
        Uri uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree,
                DocumentsContract.getDocumentId(parent));
        Cursor cursor;
        try {
            cursor = resolver.query(uri, columns, null, null, null);
        } catch (IllegalArgumentException unsupported) {
            // Some providers reject projections with optional metadata.
            if (columns == INDEX_COLUMNS) return children(resolver, tree, parent, COLUMNS);
            throw unsupported;
        }
        if (cursor == null) throw new IOException("Cannot read this folder.");
        if (cursor.getExtras().getBoolean(DocumentsContract.EXTRA_LOADING)) {
            cursor.close();
            throw new IOException("Folder is still loading. Refresh to try again.");
        }
        return cursor;
    }

    private static Uri makeFolder(ContentResolver resolver, Uri parent, String name) throws IOException {
        Uri folder = DocumentsContract.createDocument(resolver, parent, Document.MIME_TYPE_DIR, name);
        if (folder == null) {
            throw new IOException("The provider could not create that folder. Refresh the vault.");
        }
        if (!name.equals(nameOf(resolver, folder))) {
            tryDelete(resolver, folder);
            throw new IOException("The provider could not create that folder. Refresh the vault.");
        }
        return folder;
    }

    private static Uri folderInside(
            ContentResolver resolver, Uri tree, Uri parent, String name) throws IOException {
        Uri existing = child(resolver, tree, parent, name);
        return existing != null ? existing : makeFolder(resolver, parent, name);
    }

    private static Uri child(
            ContentResolver resolver, Uri tree, Uri parent, String name) throws IOException {
        Uri match = null;
        try (Cursor cursor = children(resolver, tree, parent)) {
            while (cursor.moveToNext()) {
                if (!name.equals(cursor.getString(1))) continue;
                if (match != null) throw new IOException("More than one item has this name.");
                match = DocumentsContract.buildDocumentUriUsingTree(tree, cursor.getString(0));
            }
        }
        return match;
    }

    private static JSONArray list(
            ContentResolver resolver,
            Uri tree,
            ConcurrentHashMap<String, Uri> listed,
            Uri parent,
            String path) throws Exception {
        if (path.isEmpty()) listed.clear();
        String prefix = path.isEmpty() ? "" : path + "/";
        Map<String, Uri> files = new HashMap<>();
        JSONArray items = new JSONArray();
        try (Cursor cursor = children(resolver, tree, parent, INDEX_COLUMNS)) {
            int modified = cursor.getColumnIndex(Document.COLUMN_LAST_MODIFIED);
            int size = cursor.getColumnIndex(Document.COLUMN_SIZE);
            while (cursor.moveToNext()) {
                String name = cursor.getString(1);
                boolean folder = Document.MIME_TYPE_DIR.equals(cursor.getString(2));
                if (name == null || name.isEmpty()
                        || (name.startsWith(".") && !name.equals(".twome-category.toml"))
                        || name.contains("/")) {
                    continue;
                }
                if (path.equals(".twome") ? !folder && name.matches("[a-zA-Z0-9]{24}\\.toml")
                        : path.equals(".twome/plugin-data")
                        ? !folder && name.matches("[a-zA-Z0-9][a-zA-Z0-9._-]*\\.json") && !name.contains("..")
                        : folder || name.equals(".twome-category.toml")
                        || name.equals("board.toml") || name.equals("kanban.toml")
                        || VAULT_FILE.matcher(name).matches()) {
                    JSONObject item = new JSONObject().put("name", name).put("folder", folder);
                    if (!folder && modified >= 0 && size >= 0 && !cursor.isNull(modified)
                            && !cursor.isNull(size) && cursor.getLong(modified) > 0
                            && cursor.getLong(size) >= 0 && !cursor.isNull(0)) {
                        item.put("version", new JSONObject().put("id", cursor.getString(0))
                                .put("modified", cursor.getLong(modified))
                                .put("size", cursor.getLong(size)));
                    }
                    items.put(item);
                    String key = prefix + name;
                    // Ambiguous names must go through child() and report an error.
                    if (files.containsKey(key)) files.put(key, NON_FILE);
                    else if (listed.size() + files.size() < 10000) {
                        files.put(key, folder ? NON_FILE : DocumentsContract.buildDocumentUriUsingTree(
                                tree, cursor.getString(0)));
                    }
                }
            }
        }
        listed.putAll(files);
        return items;
    }

    private static JSONArray listPlugin(
            ContentResolver resolver,
            Uri tree,
            Uri parent) throws Exception {
        JSONArray items = new JSONArray();
        try (Cursor cursor = children(resolver, tree, parent, INDEX_COLUMNS)) {
            while (cursor.moveToNext()) {
                String name = cursor.getString(1);
                boolean folder = Document.MIME_TYPE_DIR.equals(cursor.getString(2));
                if (name == null || name.isEmpty() || name.startsWith(".") || name.contains("/")) {
                    continue;
                }
                if (folder || allowedPluginFile(name)) {
                    items.put(new JSONObject().put("name", name).put("folder", folder));
                }
            }
        }
        return items;
    }

    private static boolean allowedPluginFile(String name) {
        int dot = name.lastIndexOf('.');
        if (dot <= 0 || dot == name.length() - 1) return false;
        String ext = name.substring(dot + 1).toLowerCase(Locale.ROOT);
        return ext.equals("toml") || ext.equals("md") || ext.equals("lua")
                || ext.equals("css") || ext.equals("txt") || ext.equals("json");
    }

    private static String textOf(ContentResolver resolver, Uri document) throws IOException {
        // Reject malformed UTF-8 rather than replacing bytes on the next save.
        return StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(read(resolver, document))).toString();
    }

    private static byte[] read(ContentResolver resolver, Uri document) throws IOException {
        try (InputStream input = resolver.openInputStream(document)) {
            if (input == null) throw new IOException("Cannot open this file.");
            ByteArrayOutputStream output = new ByteArrayOutputStream();
            byte[] buffer = new byte[16384];
            int total = 0;
            int count;
            while ((count = input.read(buffer)) != -1) {
                total += count;
                if (total > MAX_TEXT_BYTES) {
                    throw new IOException("File is too large to open in Stwdiu.");
                }
                output.write(buffer, 0, count);
            }
            return output.toByteArray();
        }
    }
}

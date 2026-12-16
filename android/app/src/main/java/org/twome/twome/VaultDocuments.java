package org.twome.twome;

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

/** Storage Access Framework operations. Document IDs are opaque, even on local storage. */
final class VaultDocuments {
    private static final int ACCESS = Intent.FLAG_GRANT_READ_URI_PERMISSION
            | Intent.FLAG_GRANT_WRITE_URI_PERMISSION;
    private static final String[] COLUMNS = {
        Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE
    };
    private static final String[] INDEX_COLUMNS = {
        Document.COLUMN_DOCUMENT_ID, Document.COLUMN_DISPLAY_NAME, Document.COLUMN_MIME_TYPE,
        Document.COLUMN_LAST_MODIFIED, Document.COLUMN_SIZE
    };

    // Keep only identifiers for this tree, never the contents of a file.
    private final Map<String, Uri> listed = new HashMap<>();
    private ContentResolver resolver;
    private Uri tree;

    synchronized String handle(ContentResolver resolver, String request) {
        try {
            JSONObject args = new JSONObject(request);
            if (args.getString("op").equals("pickedImage")) {
                copy(resolver.openInputStream(Uri.parse(args.getString("uri"))),
                        new FileOutputStream(args.getString("cache")));
                return "{\"value\":true}";
            }
            Uri next = Uri.parse(args.getString("tree"));
            if (!next.equals(tree)) listed.clear();
            tree = next;
            this.resolver = resolver;
            return new JSONObject().put("value", execute(args)).toString();
        } catch (Exception error) {
            String message = error instanceof SecurityException
                    ? "Folder access was lost. Open the folder again from the library."
                    : error.getMessage();
            if (message == null || message.isEmpty()) message = "Could not access this folder.";
            return "{\"error\":" + JSONObject.quote(message) + "}";
        }
    }

    private Object execute(JSONObject args) throws Exception {
        String op = args.getString("op");
        if (op.equals("access")) {
            for (UriPermission grant : resolver.getPersistedUriPermissions()) {
                if (tree.equals(grant.getUri()) && grant.isReadPermission()) return true;
            }
            throw new SecurityException();
        }
        if (op.equals("forget")) {
            listed.clear();
            for (UriPermission grant : resolver.getPersistedUriPermissions()) {
                if (tree.equals(grant.getUri())) resolver.releasePersistableUriPermission(tree, ACCESS);
            }
            return true;
        }

        Uri current = DocumentsContract.buildDocumentUriUsingTree(tree,
                DocumentsContract.getTreeDocumentId(tree));
        if (op.equals("link")) {
            resolver.takePersistableUriPermission(tree, ACCESS);
            return nameOf(current);
        }
        String path = args.optString("path");
        String[] parts = path.isEmpty() ? new String[0] : path.split("/", -1);
        boolean category = path.endsWith("/.twome-category.toml");
        boolean session = path.matches("\\.twome/[a-zA-Z0-9]{24}\\.toml");
        boolean cover = (op.equals("readImage") || op.equals("createImage"))
                && path.matches("\\.twome/cover-[a-zA-Z0-9]+\\.[a-zA-Z0-9]+");
        boolean sessions = op.equals("list") && path.equals(".twome");
        for (int i = 0; i < parts.length; i++) {
            String part = parts[i];
            if (category && i == parts.length - 1 || (session || sessions || cover) && i == 0) continue;
            if (part.isEmpty() || part.startsWith(".")) throw new IOException("Invalid vault path.");
        }
        if (!op.equals("list") && parts.length == 0) throw new IOException("Choose a Markdown file.");
        // A scan consumes the listing immediately. Only Android's local storage
        // provider uses path-based IDs we can also reuse on a later open.
        // Writes always resolve the entire path and check the original bytes.
        if (op.equals("read") && (args.optBoolean("listed")
                || "com.android.externalstorage.documents".equals(tree.getAuthority()))) {
            Uri document = listed.get(path);
            if (document != null) {
                try {
                    return textOf(document);
                } catch (java.io.FileNotFoundException missing) {
                    listed.remove(path);
                }
            }
        }
        boolean create = op.equals("create") || op.equals("mkdir") || op.equals("createImage");
        Uri parent = current;
        for (int i = 0; i < parts.length - (create ? 1 : 0); i++) {
            parent = current;
            Uri next = child(current, parts[i]);
            if (next == null && create) next = makeFolder(current, parts[i]);
            if (next == null && sessions) return new JSONArray();
            if (next == null && op.equals("optional")) return JSONObject.NULL;
            current = next;
            if (current == null) throw new IOException("File or folder moved. Refresh the vault.");
        }
        switch (op) {
            case "list": return list(current, path);
            case "mkdir":
                String folder = parts[parts.length - 1];
                if (child(current, folder) != null) throw new IOException("That name is already in use.");
                makeFolder(current, folder);
                return true;
            case "trash":
                Uri root = DocumentsContract.buildDocumentUriUsingTree(tree,
                        DocumentsContract.getTreeDocumentId(tree));
                Uri trash = folderInside(folderInside(root, ".twome"), "trash");
                Uri destination = makeFolder(trash, "deleted-" + java.util.UUID.randomUUID());
                for (int i = 0; i < parts.length - 1; i++) destination = makeFolder(destination, parts[i]);
                if (DocumentsContract.moveDocument(resolver, current, parent, destination) == null) {
                    throw new IOException("Could not move the item to the vault trash.");
                }
                listed.clear();
                return true;
            case "optional":
            case "read":
                return textOf(current);
            case "readImage":
                copy(resolver.openInputStream(current), new FileOutputStream(args.getString("cache")));
                return true;
            case "remove":
                if (!Arrays.equals(read(current), bytes(args, "expected"))) {
                    throw new IOException("File changed elsewhere. Kept both versions.");
                }
                if (!DocumentsContract.deleteDocument(resolver, current)) {
                    throw new IOException("The provider could not remove this file.");
                }
                listed.remove(path);
                return true;
            case "createImage":
            case "create":
                String name = parts[parts.length - 1];
                if (child(current, name) != null) throw new IOException("That name is already in use.");
                String type = category || session ? "application/octet-stream" : "text/markdown";
                if (op.equals("createImage")) {
                    type = android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(
                            name.substring(name.lastIndexOf('.') + 1).toLowerCase(Locale.ROOT));
                    if (type == null || !type.startsWith("image/")) throw new IOException("Unsupported image format.");
                }
                current = DocumentsContract.createDocument(resolver, current, type, name);
                if (current == null || !name.equals(nameOf(current))) {
                    throw new IOException("The provider could not create that filename. Refresh the folder.");
                }
                if (op.equals("createImage")) {
                    File file = new File(args.getString("cache"));
                    copy(new FileInputStream(file), resolver.openOutputStream(current, "wt"));
                    if (!Arrays.equals(digest(new FileInputStream(file)), digest(resolver.openInputStream(current)))) {
                        throw new IOException("Could not verify the saved image.");
                    }
                    return true;
                }
                break;
            case "write":
                byte[] original = read(current);
                if (Arrays.equals(original, bytes(args, "text"))) return true;
                if (!Arrays.equals(original, bytes(args, "expected"))) {
                    throw new IOException("File changed elsewhere. Your edits are kept on this device.");
                }
                break;
            default: throw new IOException("Unknown vault operation.");
        }
        byte[] text = bytes(args, "text");
        try (OutputStream out = resolver.openOutputStream(current, "wt")) {
            if (out == null) throw new IOException("Could not write this file.");
            out.write(text);
        }
        if (!Arrays.equals(read(current), text)) throw new IOException("Could not verify the saved file.");
        return true;
    }

    private static byte[] digest(InputStream input) throws Exception {
        try (InputStream in = input) {
            if (in == null) throw new IOException("Could not read the saved image.");
            MessageDigest hash = MessageDigest.getInstance("SHA-256");
            byte[] buffer = new byte[32768];
            int n;
            while ((n = in.read(buffer)) != -1) hash.update(buffer, 0, n);
            return hash.digest();
        }
    }

    private static void copy(InputStream input, OutputStream output) throws IOException {
        try (InputStream in = input; OutputStream out = output) {
            if (in == null || out == null) throw new IOException("Could not access this image.");
            byte[] buffer = new byte[32768];
            int n;
            while ((n = in.read(buffer)) != -1) out.write(buffer, 0, n);
        }
    }

    private static byte[] bytes(JSONObject args, String key) throws Exception {
        return args.getString(key).getBytes(StandardCharsets.UTF_8);
    }

    private String nameOf(Uri document) throws IOException {
        try (Cursor cursor = resolver.query(document, COLUMNS, null, null, null)) {
            if (cursor == null || !cursor.moveToFirst()) throw new IOException("Folder is unavailable.");
            return cursor.getString(1);
        }
    }

    private Cursor children(Uri parent) throws IOException {
        return children(parent, COLUMNS);
    }

    private Cursor children(Uri parent, String[] columns) throws IOException {
        Uri uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree,
                DocumentsContract.getDocumentId(parent));
        Cursor cursor;
        try {
            cursor = resolver.query(uri, columns, null, null, null);
        } catch (IllegalArgumentException unsupported) {
            // Some providers reject projections with optional metadata.
            if (columns == INDEX_COLUMNS) return children(parent, COLUMNS);
            throw unsupported;
        }
        if (cursor == null) throw new IOException("Cannot read this folder.");
        if (cursor.getExtras().getBoolean(DocumentsContract.EXTRA_LOADING)) {
            cursor.close();
            throw new IOException("Folder is still loading. Refresh to try again.");
        }
        return cursor;
    }

    private Uri makeFolder(Uri parent, String name) throws IOException {
        Uri folder = DocumentsContract.createDocument(resolver, parent, Document.MIME_TYPE_DIR, name);
        if (folder == null || !name.equals(nameOf(folder))) {
            throw new IOException("The provider could not create that folder. Refresh the vault.");
        }
        return folder;
    }

    private Uri folderInside(Uri parent, String name) throws IOException {
        Uri existing = child(parent, name);
        return existing != null ? existing : makeFolder(parent, name);
    }

    private Uri child(Uri parent, String name) throws IOException {
        Uri match = null;
        try (Cursor cursor = children(parent)) {
            while (cursor.moveToNext()) {
                if (!name.equals(cursor.getString(1))) continue;
                if (match != null) throw new IOException("More than one item has this name.");
                match = DocumentsContract.buildDocumentUriUsingTree(tree, cursor.getString(0));
            }
        }
        return match;
    }

    private JSONArray list(Uri parent, String path) throws Exception {
        if (path.isEmpty()) listed.clear();
        String prefix = path.isEmpty() ? "" : path + "/";
        Map<String, Uri> files = new HashMap<>();
        JSONArray items = new JSONArray();
        try (Cursor cursor = children(parent, INDEX_COLUMNS)) {
            int modified = cursor.getColumnIndex(Document.COLUMN_LAST_MODIFIED);
            int size = cursor.getColumnIndex(Document.COLUMN_SIZE);
            while (cursor.moveToNext()) {
                String name = cursor.getString(1);
                boolean folder = Document.MIME_TYPE_DIR.equals(cursor.getString(2));
                if (name == null || name.isEmpty() || (name.startsWith(".") && !name.equals(".twome-category.toml")) || name.contains("/")) continue;
                if (path.equals(".twome") ? !folder && name.matches("[a-zA-Z0-9]{24}\\.toml")
                        : folder || name.equals(".twome-category.toml") || name.toLowerCase(Locale.ROOT).endsWith(".md")) {
                    JSONObject item = new JSONObject().put("name", name).put("folder", folder);
                    if (!folder && modified >= 0 && size >= 0 && !cursor.isNull(modified)
                            && !cursor.isNull(size) && cursor.getLong(modified) > 0
                            && cursor.getLong(size) >= 0 && !cursor.isNull(0)) {
                        item.put("version", new JSONObject().put("id", cursor.getString(0))
                                .put("modified", cursor.getLong(modified)).put("size", cursor.getLong(size)));
                    }
                    items.put(item);
                    String key = prefix + name;
                    // Ambiguous names must go through child() and report an error.
                    if (files.containsKey(key)) files.put(key, null);
                    else if (listed.size() + files.size() < 10000) {
                        files.put(key, folder ? null : DocumentsContract.buildDocumentUriUsingTree(
                                tree, cursor.getString(0)));
                    }
                }
            }
        }
        listed.putAll(files);
        return items;
    }

    private String textOf(Uri document) throws IOException {
        // Reject malformed UTF-8 rather than replacing bytes on the next save.
        return StandardCharsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(read(document))).toString();
    }

    private byte[] read(Uri document) throws IOException {
        try (InputStream input = resolver.openInputStream(document)) {
            if (input == null) throw new IOException("Cannot open this file.");
            ByteArrayOutputStream output = new ByteArrayOutputStream();
            byte[] buffer = new byte[16384];
            int count;
            while ((count = input.read(buffer)) != -1) output.write(buffer, 0, count);
            return output.toByteArray();
        }
    }
}

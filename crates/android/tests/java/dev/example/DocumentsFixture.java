package dev.example;

import android.app.Activity;
import android.content.ContentResolver;
import android.content.Context;
import android.content.Intent;
import android.database.Cursor;
import android.net.Uri;
import android.os.Bundle;
import android.provider.DocumentsContract.Document;
import java.io.File;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/** What Android, other applications and the user do around the documents classes. */
public final class DocumentsFixture {
    static final String TREE = "content://files/tree/primary%3AMovies";
    private static final String CHILDREN = TREE + "/document/primary%3AMovies";
    private static final StringBuilder log = new StringBuilder();
    private static ContentResolver resolver;
    private static Context context;

    /** Everything that was started or asked since the last call. */
    public static String log() {
        String text = log.toString().trim();
        log.setLength(0);
        return text;
    }

    public static void prepare(Context application, String video) {
        context = application;
        resolver = application.getContentResolver();
        resolver.files.put("content://files/document/1", new File(video));
        resolver.files.put("content://files/document/gone", new File(video + ".gone"));
        named("content://files/document/1", "Film.mkv");
        named(CHILDREN, "Movies");
        // The provider's own order, a column more and none for the time.
        String[] columns = {
            Document.COLUMN_MIME_TYPE, "flags", Document.COLUMN_DISPLAY_NAME,
            Document.COLUMN_SIZE, Document.COLUMN_DOCUMENT_ID,
        };
        List<Object[]> rows = new ArrayList<>();
        rows.add(new Object[] {Document.MIME_TYPE_DIR, 1, "Série", null, "primary:Movies/Série"});
        rows.add(new Object[] {"video/x-matroska", 1, "a.mkv", 5L << 32, "primary:Movies/a.mkv"});
        resolver.answers.put(CHILDREN + "/children", asked -> new Cursor(columns, rows, null));
        Bundle loading = new Bundle();
        loading.putBoolean("loading", true);
        resolver.answers.put(TREE + "/document/slow/children",
                asked -> new Cursor(columns, new ArrayList<>(), loading));
        resolver.answers.put(TREE + "/document/ejected/children", asked -> null);
        resolver.answers.put("content://media/external/video/media", asked -> {
            if (asked.length != 6) throw new AssertionError();
            return new Cursor(asked, Collections.singletonList(new Object[] {
                7L, "b.mp4", 9L, 1700000000L, "Movies/Old/", "external_primary",
            }), null);
        });
    }

    private static void named(String address, String name) {
        resolver.answers.put(address, asked ->
                new Cursor(asked, Collections.singletonList(new Object[] {name}), null));
    }

    public static int openCursors() {
        return Cursor.open;
    }

    public static String kept() {
        return String.join(" ", resolver.kept);
    }

    /** From now on the user answers so: an address, "cancel", "leave", "allow"... */
    public static void user(String answer) {
        Activity.noPicker = answer.equals("no picker");
        if (answer.startsWith("content:")) resolver.granted.add(answer);
        Context.starter = intent -> {
            // Android's main thread, never the one that asked.
            Thread main = new Thread(() -> show(new Intent(intent), answer));
            main.start();
        };
    }

    private static void show(Intent intent, String answer) {
        ExampleDocumentPicker first = new ExampleDocumentPicker();
        first.deliver(intent);
        first.onCreate(null);
        if (first.isFinishing()) {
            log.append("unavailable\n");
            first.onDestroy();
            return;
        }
        if (first.askedPermissions != null) {
            log.append("permission ").append(first.askedPermissions[0]).append('\n');
            if (answer.equals("allow")) Context.permissions.add(first.askedPermissions[0]);
            first.onRequestPermissionsResult(0x6d, first.askedPermissions, new int[0]);
        } else {
            log.append(first.asked.getAction()).append(' ').append(first.asked.getFlags())
                    .append(' ').append(first.asked.mimeTypes == null
                            ? 0 : first.asked.mimeTypes.length).append('\n');
            if (first.asked.initial != null) {
                log.append("from ").append(first.asked.initial).append('\n');
            }
            if (answer.equals("leave")) {
                first.finish();
            } else {
                // Android may destroy and recreate it below the picker.
                Bundle saved = new Bundle();
                first.onSaveInstanceState(saved);
                first.onDestroy();
                ExampleDocumentPicker second = new ExampleDocumentPicker();
                second.deliver(intent);
                second.onCreate(saved);
                if (second.asked != null) throw new AssertionError("asked twice");
                boolean picked = answer.startsWith("content:");
                second.onActivityResult(0x6d,
                        picked ? Activity.RESULT_OK : Activity.RESULT_CANCELED,
                        picked ? new Intent("").setData(Uri.parse(answer)) : null);
                first = second;
            }
        }
        if (!first.isFinishing()) throw new AssertionError("still there");
        first.onDestroy();
    }

    public static void folders(String packageName) {
        context.getPackageManager().folders = packageName;
    }

    /** Another application opens something with this one. */
    public static void send(String action, String address, String type) {
        send(new Intent(action)
                .setDataAndType(address.isEmpty() ? null : Uri.parse(address),
                        type.isEmpty() ? null : type), null);
    }

    public static void sendFromHistory(String address) {
        send(new Intent(Intent.ACTION_VIEW).setData(Uri.parse(address))
                .addFlags(Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY), null);
        send(new Intent(Intent.ACTION_VIEW).setData(Uri.parse(address)), new Bundle());
    }

    private static void send(Intent intent, Bundle state) {
        Context.starter = started -> {
            boolean grants = (started.getFlags() & Intent.FLAG_GRANT_READ_URI_PERMISSION) != 0;
            if (grants && started.getData().toString().contains("forbidden")) {
                throw new SecurityException("UID does not have permission");
            }
            log.append(started.target.getSimpleName()).append(' ')
                    .append(grants ? started.getData() : "without").append('\n');
        };
        ExampleOpenActivity activity = new ExampleOpenActivity();
        activity.deliver(intent);
        activity.onCreate(state);
        if (!activity.isFinishing()) throw new AssertionError("still there");
    }

    public static void type(String address, String type) {
        resolver.types.put(address, type);
    }
}

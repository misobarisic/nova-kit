package android.content;

import android.database.Cursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/** Providers that answer what a test put in, by address. */
public final class ContentResolver {
    public interface Answer {
        Cursor get(String[] columns);
    }

    public final Map<String, Answer> answers = new HashMap<>();
    public final Map<String, File> files = new HashMap<>();
    public final Map<String, String> types = new HashMap<>();
    /** What the user's answer allows to keep. */
    public final Set<String> granted = new LinkedHashSet<>();
    public final Set<String> kept = new LinkedHashSet<>();

    public Cursor query(Uri uri, String[] columns, String where, String[] args, String order) {
        if (where != null || args != null || order != null) throw new AssertionError();
        Answer answer = answers.get(uri.toString());
        if (answer == null) throw new SecurityException("Permission Denial: " + uri);
        return answer.get(columns);
    }

    public ParcelFileDescriptor openFileDescriptor(Uri uri, String mode) throws IOException {
        if (!"r".equals(mode)) throw new AssertionError("only reading");
        if (!files.containsKey(uri.toString())) throw new SecurityException("Permission Denial");
        File file = files.get(uri.toString());
        if (!file.exists()) throw new FileNotFoundException("gone");
        return new ParcelFileDescriptor(file);
    }

    public String getType(Uri uri) {
        return types.get(uri.toString());
    }

    public void takePersistableUriPermission(Uri uri, int flags) {
        if (flags != Intent.FLAG_GRANT_READ_URI_PERMISSION) throw new AssertionError("only reading");
        if (!granted.contains(uri.toString())) throw new SecurityException("No persistable grant");
        kept.add(uri.toString());
    }

    public void releasePersistableUriPermission(Uri uri, int flags) {
        if (!kept.remove(uri.toString())) throw new SecurityException("No persisted grant");
    }

    public List<UriPermission> getPersistedUriPermissions() {
        List<UriPermission> list = new ArrayList<>();
        for (String uri : kept) list.add(new UriPermission(Uri.parse(uri)));
        return list;
    }
}

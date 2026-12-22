package android.content;

import android.content.pm.PackageManager;
import android.net.Uri;
import java.util.HashMap;
import java.util.Map;

public final class Intent {
    public static final String ACTION_VIEW = "android.intent.action.VIEW";
    public static final String ACTION_OPEN_DOCUMENT = "android.intent.action.OPEN_DOCUMENT";
    public static final String ACTION_OPEN_DOCUMENT_TREE =
            "android.intent.action.OPEN_DOCUMENT_TREE";
    public static final String CATEGORY_OPENABLE = "android.intent.category.OPENABLE";
    public static final String EXTRA_MIME_TYPES = "android.intent.extra.MIME_TYPES";
    public static final int FLAG_GRANT_READ_URI_PERMISSION = 0x00000001;
    public static final int FLAG_GRANT_PERSISTABLE_URI_PERMISSION = 0x00000040;
    public static final int FLAG_ACTIVITY_NEW_TASK = 0x10000000;
    public static final int FLAG_ACTIVITY_CLEAR_TOP = 0x04000000;
    public static final int FLAG_ACTIVITY_SINGLE_TOP = 0x20000000;
    public static final int FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY = 0x00100000;
    public final Class<?> target;
    private final Map<String, String> extras;
    private String action;
    private int flags;
    private Uri data;
    private String type;
    public String[] mimeTypes;
    public Uri initial;

    public Intent(Context context, Class<?> target) {
        this.target = target;
        extras = new HashMap<>();
    }

    public Intent(String action) {
        target = null;
        extras = new HashMap<>();
        this.action = action;
    }

    /** What Android delivers: a copy, so a consumed one can be sent again. */
    public Intent(Intent other) {
        target = other.target;
        extras = new HashMap<>(other.extras);
        action = other.action;
        flags = other.flags;
        data = other.data;
        type = other.type;
        mimeTypes = other.mimeTypes;
        initial = other.initial;
    }

    public ComponentName resolveActivity(PackageManager packages) {
        return packages.folders == null ? null : new ComponentName(packages.folders);
    }

    public Intent addCategory(String category) {
        return this;
    }

    public Intent setData(Uri value) {
        data = value;
        type = null;
        return this;
    }

    public Uri getData() {
        return data;
    }

    public Intent setDataAndType(Uri value, String mime) {
        data = value;
        type = mime;
        return this;
    }

    public Intent setType(String value) {
        type = value;
        data = null;
        return this;
    }

    public String getType() {
        return type;
    }

    public Intent putExtra(String key, Uri value) {
        if (!"android.provider.extra.INITIAL_URI".equals(key)) throw new AssertionError(key);
        initial = value;
        return this;
    }

    public Intent putExtra(String key, String[] value) {
        if (!EXTRA_MIME_TYPES.equals(key)) throw new AssertionError(key);
        mimeTypes = value;
        return this;
    }

    public Intent setAction(String value) {
        action = value;
        return this;
    }

    public String getAction() {
        return action;
    }

    public Intent addFlags(int value) {
        flags |= value;
        return this;
    }

    public int getFlags() {
        return flags;
    }

    public Intent putExtra(String key, String value) {
        extras.put(key, value);
        return this;
    }

    public boolean hasExtra(String key) {
        return extras.containsKey(key);
    }

    public String getStringExtra(String key) {
        return extras.get(key);
    }

    public void removeExtra(String key) {
        extras.remove(key);
    }
}

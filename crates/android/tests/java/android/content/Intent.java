package android.content;

import java.util.HashMap;
import java.util.Map;

public final class Intent {
    public static final int FLAG_ACTIVITY_CLEAR_TOP = 0x04000000;
    public static final int FLAG_ACTIVITY_SINGLE_TOP = 0x20000000;
    public static final int FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY = 0x00100000;
    public final Class<?> target;
    private final Map<String, String> extras;
    private String action;
    private int flags;

    public Intent(Context context, Class<?> target) {
        this.target = target;
        extras = new HashMap<>();
    }

    /** What Android delivers: a copy, so a consumed one can be sent again. */
    public Intent(Intent other) {
        target = other.target;
        extras = new HashMap<>(other.extras);
        action = other.action;
        flags = other.flags;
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

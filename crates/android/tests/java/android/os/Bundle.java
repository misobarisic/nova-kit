package android.os;

import java.util.HashSet;
import java.util.Set;

public final class Bundle {
    private final Set<String> set = new HashSet<>();

    public void putBoolean(String key, boolean value) {
        if (value) set.add(key);
        else set.remove(key);
    }

    public boolean getBoolean(String key) {
        return set.contains(key);
    }
}

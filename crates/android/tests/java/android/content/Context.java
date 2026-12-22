package android.content;

import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import java.util.HashMap;
import java.util.Map;

/** The few Context members nova-android calls, so a host JVM can stand in for Android. */
public abstract class Context {
    public static final int MODE_PRIVATE = 0;
    private static final Map<String, SharedPreferences> preferences = new HashMap<>();
    private static final Map<Class<?>, Object> services = new HashMap<>();
    public static boolean notificationsGranted;

    public Context getApplicationContext() {
        return this;
    }

    public ClassLoader getClassLoader() {
        return Context.class.getClassLoader();
    }

    public java.io.File getFilesDir() {
        return new java.io.File(System.getProperty("fixture.files", "/tmp/fixture-files"));
    }

    /** One instance per class, like Android's system services. */
    public <T> T getSystemService(Class<T> type) {
        return type.cast(services.computeIfAbsent(type, key -> {
            try {
                return key.getConstructor().newInstance();
            } catch (ReflectiveOperationException error) {
                throw new IllegalStateException(error);
            }
        }));
    }

    public int checkSelfPermission(String permission) {
        return notificationsGranted
                ? PackageManager.PERMISSION_GRANTED : PackageManager.PERMISSION_DENIED;
    }

    public ApplicationInfo getApplicationInfo() {
        return new ApplicationInfo();
    }

    public SharedPreferences getSharedPreferences(String name, int mode) {
        return preferences.computeIfAbsent(name, key -> new SharedPreferences());
    }
}

package android.content;

import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Map;
import java.util.Set;
import java.util.function.Consumer;

/** The few Context members nova-android calls, so a host JVM can stand in for Android. */
public abstract class Context {
    public static final int MODE_PRIVATE = 0;
    private static final Map<String, SharedPreferences> preferences = new HashMap<>();
    private static final Map<Class<?>, Object> services = new HashMap<>();
    private static final ContentResolver resolver = new ContentResolver();
    private static final PackageManager packages = new PackageManager();
    public static boolean notificationsGranted;
    public static final Set<String> permissions = new HashSet<>();
    /** What Android does with a started Activity. */
    public static Consumer<Intent> starter;

    public String getPackageName() {
        return "dev.example";
    }

    public PackageManager getPackageManager() {
        return packages;
    }

    public ContentResolver getContentResolver() {
        return resolver;
    }

    public void startActivity(Intent intent) {
        starter.accept(new Intent(intent));
    }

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
        return notificationsGranted || permissions.contains(permission)
                ? PackageManager.PERMISSION_GRANTED : PackageManager.PERMISSION_DENIED;
    }

    public ApplicationInfo getApplicationInfo() {
        return new ApplicationInfo();
    }

    public SharedPreferences getSharedPreferences(String name, int mode) {
        return preferences.computeIfAbsent(name, key -> new SharedPreferences());
    }
}

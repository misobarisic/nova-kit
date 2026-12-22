package android.content;

public final class ComponentName {
    private final Class<?> target;
    private final String packageName;

    public ComponentName(Context context, Class<?> target) {
        this.target = target;
        packageName = context.getPackageName();
    }

    ComponentName(String packageName) {
        target = null;
        this.packageName = packageName;
    }

    public String getPackageName() {
        return packageName;
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof ComponentName && ((ComponentName) other).target == target;
    }

    @Override
    public int hashCode() {
        return target == null ? 0 : target.hashCode();
    }
}

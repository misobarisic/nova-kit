package android.content;

public final class ComponentName {
    private final Class<?> target;

    public ComponentName(Context context, Class<?> target) {
        this.target = target;
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof ComponentName && ((ComponentName) other).target == target;
    }

    @Override
    public int hashCode() {
        return target.hashCode();
    }
}

package android.app;

public final class NotificationChannel {
    private final String id;
    private final int importance;
    public final CharSequence name;

    public NotificationChannel(String id, CharSequence name, int importance) {
        this.id = id;
        this.name = name;
        this.importance = importance;
    }

    public String getId() {
        return id;
    }

    public int getImportance() {
        return importance;
    }
}

package android.app;

import java.util.HashMap;
import java.util.Map;

public final class NotificationManager {
    public static final int IMPORTANCE_NONE = 0;
    public static final int IMPORTANCE_DEFAULT = 3;
    public final Map<String, NotificationChannel> channels = new HashMap<>();
    /** By tag and ID, as Android replaces them. */
    public final Map<String, Notification> shown = new HashMap<>();

    public boolean areNotificationsEnabled() {
        return true;
    }

    public NotificationChannel getNotificationChannel(String id) {
        return channels.get(id);
    }

    public void createNotificationChannel(NotificationChannel channel) {
        channels.putIfAbsent(channel.getId(), channel);
    }

    public void notify(String tag, int id, Notification notification) {
        shown.put(tag + "#" + id, notification);
    }

    public void cancel(String tag, int id) {
        shown.remove(tag + "#" + id);
    }
}

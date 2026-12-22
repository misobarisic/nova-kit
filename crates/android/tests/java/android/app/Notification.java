package android.app;

import android.content.Context;

public final class Notification {
    public static final int GROUP_ALERT_SUMMARY = 1;
    public PendingIntent contentIntent;
    public PendingIntent deleteIntent;
    public String title;
    public String text;
    public boolean silent;

    public static final class BigTextStyle {
        public BigTextStyle bigText(CharSequence text) { return this; }
    }

    public static final class Builder {
        private final Notification built = new Notification();

        public Builder(Context context, String channel) {}
        public Builder setSmallIcon(int icon) { return this; }
        public Builder setContentTitle(CharSequence title) { built.title = title.toString(); return this; }
        public Builder setContentText(CharSequence text) { built.text = text.toString(); return this; }
        public Builder setStyle(BigTextStyle style) { return this; }
        public Builder setContentIntent(PendingIntent intent) { built.contentIntent = intent; return this; }
        public Builder setDeleteIntent(PendingIntent intent) { built.deleteIntent = intent; return this; }
        public Builder setAutoCancel(boolean cancel) { return this; }
        public Builder setOnlyAlertOnce(boolean once) { return this; }
        public Builder setGroup(String group) { return this; }
        public Builder setGroupAlertBehavior(int behavior) { built.silent = behavior == GROUP_ALERT_SUMMARY; return this; }
        public Builder setSound(Object sound) { return this; }
        public Builder setVibrate(long[] pattern) { return this; }
        public Notification build() { return built; }
    }
}

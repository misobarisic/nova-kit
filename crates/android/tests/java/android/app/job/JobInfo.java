package android.app.job;

import android.content.ComponentName;

public final class JobInfo {
    private int id;
    private ComponentName service;
    private long interval;
    private int network;
    private boolean charging;
    private boolean persisted;

    public int getId() { return id; }
    public ComponentName getService() { return service; }
    public boolean isPeriodic() { return interval > 0; }
    public long getIntervalMillis() { return interval; }
    public int getNetworkType() { return network; }
    public boolean isRequireCharging() { return charging; }
    public boolean isPersisted() { return persisted; }

    public static final class Builder {
        private final JobInfo built = new JobInfo();

        public Builder(int id, ComponentName service) {
            built.id = id;
            built.service = service;
        }

        public Builder setPeriodic(long interval) { built.interval = interval; return this; }
        public Builder setRequiredNetworkType(int network) { built.network = network; return this; }
        public Builder setRequiresCharging(boolean charging) { built.charging = charging; return this; }
        public Builder setPersisted(boolean persisted) { built.persisted = persisted; return this; }
        public JobInfo build() { return built; }
    }
}

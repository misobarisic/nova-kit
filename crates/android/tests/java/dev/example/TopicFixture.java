package dev.example;

import android.app.Notification;
import android.app.NotificationManager;
import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import java.util.concurrent.TimeUnit;

/** What Android and the user do around the rendered topic classes. */
public final class TopicFixture {
    private static final ExampleNewsJobService service = new ExampleNewsJobService();

    private static JobScheduler scheduler(Context context) {
        return context.getSystemService(JobScheduler.class);
    }

    private static Notification shown(Context context, String key) {
        int id = 0x54000000 ^ key.hashCode();
        return context.getSystemService(NotificationManager.class).shown.get(key + "#" + id);
    }

    /** "scheduled-count interval network charging persisted", or "none". */
    public static String job(Context context) {
        JobInfo job = scheduler(context).getPendingJob(0x55);
        return job == null ? "none" : scheduler(context).scheduled + " " + job.getIntervalMillis()
                + " " + job.getNetworkType() + " " + job.isRequireCharging() + " " + job.isPersisted();
    }

    public static void occupyJobId(Context context) {
        scheduler(context).schedule(new JobInfo.Builder(0x55,
                new ComponentName(context, TopicFixture.class)).build());
    }

    public static void grantNotifications() {
        Context.notificationsGranted = true;
    }

    public static int requestedPermission() {
        return ExampleActivity.requestedPermission;
    }

    /** "title/text/silent/channel name", or "none". */
    public static String notification(Context context, String key) {
        Notification notification = shown(context, key);
        return notification == null ? "none" : notification.title + "/" + notification.text + "/"
                + notification.silent + "/" + context.getSystemService(NotificationManager.class)
                        .getNotificationChannel("example-news-v1").name;
    }

    /** Taps the notification; {@code how}: "", "restored", "history" or "forged". */
    public static void tap(Context context, String key, String how) {
        Intent intent = shown(context, key).contentIntent.deliver();
        if (intent.target != ExampleActivity.class) throw new IllegalStateException();
        if (how.equals("history")) intent.addFlags(Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY);
        if (how.equals("forged")) intent.putExtra("example.news.token", "guess");
        ExampleNewsNotifications.captureTap(context, intent, how.equals("restored"));
        // The Activity keeps the intent and may hand it over again.
        ExampleNewsNotifications.captureTap(context, intent, false);
    }

    public static boolean dismiss(Context context, String key) throws InterruptedException {
        Intent intent = shown(context, key).deleteIntent.deliver();
        ExampleNewsDismissReceiver receiver = new ExampleNewsDismissReceiver();
        receiver.onReceive(context, intent);
        return receiver.finished.await(10, TimeUnit.SECONDS);
    }

    /** One pass of the job; returns whether it was started and finished. */
    public static boolean runJob() throws InterruptedException {
        if (!service.onStartJob(new JobParameters())) return false;
        boolean finished = service.finished.tryAcquire(10, TimeUnit.SECONDS);
        // The worker clears its running mark right after.
        Thread.sleep(50);
        return finished;
    }

    /** Android stops a pass that is running; the job must not finish itself. */
    public static boolean stopJob() throws InterruptedException {
        if (!service.onStartJob(new JobParameters())) return false;
        if (service.onStartJob(new JobParameters())) return false;
        boolean again = service.onStopJob(new JobParameters());
        return again && !service.finished.tryAcquire(300, TimeUnit.MILLISECONDS);
    }
}

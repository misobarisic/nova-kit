package android.content;

import java.util.concurrent.CountDownLatch;

public abstract class BroadcastReceiver {
    public final CountDownLatch finished = new CountDownLatch(1);

    public abstract void onReceive(Context context, Intent intent);

    public final PendingResult goAsync() {
        return new PendingResult();
    }

    public final class PendingResult {
        public void finish() {
            finished.countDown();
        }
    }
}

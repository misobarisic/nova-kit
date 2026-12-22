package android.app.job;

import android.content.Context;
import java.util.concurrent.Semaphore;

public abstract class JobService extends Context {
    public final Semaphore finished = new Semaphore(0);

    public abstract boolean onStartJob(JobParameters params);

    public abstract boolean onStopJob(JobParameters params);

    public final void jobFinished(JobParameters params, boolean again) {
        finished.release();
    }
}

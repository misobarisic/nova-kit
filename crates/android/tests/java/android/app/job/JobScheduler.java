package android.app.job;

import java.util.HashMap;
import java.util.Map;

public final class JobScheduler {
    public static final int RESULT_SUCCESS = 1;
    private final Map<Integer, JobInfo> jobs = new HashMap<>();
    /** How often a schedule was replaced, which stops a running pass. */
    public int scheduled;

    public JobInfo getPendingJob(int id) {
        return jobs.get(id);
    }

    public int schedule(JobInfo job) {
        scheduled++;
        jobs.put(job.getId(), job);
        return RESULT_SUCCESS;
    }

    public void cancel(int id) {
        jobs.remove(id);
    }
}

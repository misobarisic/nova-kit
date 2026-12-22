package android.app;

import android.content.Context;
import android.content.Intent;
import android.os.Bundle;

/** An Activity whose questions a test answers. */
public abstract class Activity extends Context {
    public static final int RESULT_OK = -1;
    public static final int RESULT_CANCELED = 0;

    private Intent intent;
    private boolean finishing;
    public Intent asked;
    public String[] askedPermissions;
    public static boolean noPicker;

    public final void deliver(Intent value) {
        intent = value;
    }

    public Intent getIntent() {
        return intent;
    }

    public void setTheme(int theme) {}

    public boolean setTranslucent(boolean translucent) {
        return true;
    }

    protected void onCreate(Bundle state) {}

    protected void onSaveInstanceState(Bundle state) {}

    protected void onDestroy() {}

    protected void onActivityResult(int code, int result, Intent data) {}

    public void onRequestPermissionsResult(int code, String[] names, int[] results) {}

    public void startActivityForResult(Intent value, int code) {
        if (noPicker) throw new android.content.ActivityNotFoundException();
        asked = value;
    }

    public void requestPermissions(String[] names, int code) {
        askedPermissions = names;
    }

    public void finish() {
        finishing = true;
    }

    public boolean isFinishing() {
        return finishing;
    }

    public boolean isChangingConfigurations() {
        return false;
    }
}

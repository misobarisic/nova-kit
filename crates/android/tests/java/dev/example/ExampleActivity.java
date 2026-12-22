package dev.example;

/** The application's launcher Activity, as far as the rendered classes know it. */
public final class ExampleActivity {
    public static int requestedPermission;

    public static void requestNotificationPermission(int requestCode) {
        requestedPermission = requestCode;
    }
}

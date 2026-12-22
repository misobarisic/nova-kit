package android.provider;

import android.net.Uri;

public final class MediaStore {
    public static final class Video {
        public static final class Media {
            public static final Uri EXTERNAL_CONTENT_URI =
                    Uri.parse("content://media/external/video/media");
            public static final String _ID = "_id";
            public static final String DISPLAY_NAME = "_display_name";
            public static final String SIZE = "_size";
            public static final String DATE_MODIFIED = "date_modified";
        }
    }
}

package android.provider;

import android.net.Uri;

public final class DocumentsContract {
    public static final String EXTRA_LOADING = "loading";
    public static final String EXTRA_INITIAL_URI = "android.provider.extra.INITIAL_URI";

    public static final class Document {
        public static final String COLUMN_DOCUMENT_ID = "document_id";
        public static final String COLUMN_DISPLAY_NAME = "_display_name";
        public static final String COLUMN_MIME_TYPE = "mime_type";
        public static final String COLUMN_SIZE = "_size";
        public static final String COLUMN_LAST_MODIFIED = "last_modified";
        public static final String MIME_TYPE_DIR = "vnd.android.document/directory";
    }

    public static boolean isTreeUri(Uri uri) {
        return uri.after("tree") != null;
    }

    public static String getTreeDocumentId(Uri uri) {
        String id = uri.after("tree");
        if (id == null) throw new IllegalArgumentException("Invalid URI");
        return id;
    }

    public static Uri buildDocumentUriUsingTree(Uri tree, String id) {
        return Uri.parse("content://" + tree.getAuthority() + "/tree/"
                + Uri.encode(getTreeDocumentId(tree)) + "/document/" + Uri.encode(id));
    }

    public static Uri buildChildDocumentsUriUsingTree(Uri tree, String id) {
        return Uri.parse(buildDocumentUriUsingTree(tree, id) + "/children");
    }
}

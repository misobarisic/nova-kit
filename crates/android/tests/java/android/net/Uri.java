package android.net;

import java.net.URLDecoder;
import java.net.URLEncoder;
import java.nio.charset.StandardCharsets;

/** An address as text: scheme://authority/path, with encoded segments. */
public final class Uri {
    private final String text;

    private Uri(String text) {
        this.text = text;
    }

    public static Uri parse(String text) {
        if (text == null) throw new NullPointerException("uriString");
        return new Uri(text);
    }

    public String getScheme() {
        int end = text.indexOf(':');
        return end < 0 ? null : text.substring(0, end);
    }

    public String getAuthority() {
        int start = text.indexOf("://");
        if (start < 0) return null;
        int end = text.indexOf('/', start + 3);
        return decode(end < 0 ? text.substring(start + 3) : text.substring(start + 3, end));
    }

    /** The decoded segment after the last `name` in the path, or null. */
    public String after(String name) {
        String[] segments = text.split("/");
        for (int i = segments.length - 2; i > 2; i--) {
            if (segments[i].equals(name)) return decode(segments[i + 1]);
        }
        return null;
    }

    public static String encode(String text) {
        try {
            return URLEncoder.encode(text, "UTF-8").replace("+", "%20").replace("%27", "'");
        } catch (java.io.UnsupportedEncodingException error) {
            throw new IllegalStateException(error);
        }
    }

    private static String decode(String text) {
        try {
            return URLDecoder.decode(text, StandardCharsets.UTF_8.name());
        } catch (java.io.UnsupportedEncodingException error) {
            throw new IllegalStateException(error);
        }
    }

    @Override
    public String toString() {
        return text;
    }
}

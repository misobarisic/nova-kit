package android.database;

import android.os.Bundle;
import java.util.Arrays;
import java.util.List;

/** Rows in memory, with the columns in the provider's own order. */
public final class Cursor implements AutoCloseable {
    public static int open;
    private final List<String> columns;
    private final List<Object[]> rows;
    private final Bundle extras;
    private int row = -1;

    public Cursor(String[] columns, List<Object[]> rows, Bundle extras) {
        this.columns = Arrays.asList(columns);
        this.rows = rows;
        this.extras = extras;
        open++;
    }

    public boolean moveToFirst() {
        row = 0;
        return !rows.isEmpty();
    }

    public boolean moveToNext() {
        return ++row < rows.size();
    }

    public int getColumnIndex(String name) {
        return columns.indexOf(name);
    }

    public boolean isNull(int column) {
        return rows.get(row)[column] == null;
    }

    public String getString(int column) {
        Object value = rows.get(row)[column];
        return value == null ? null : value.toString();
    }

    public long getLong(int column) {
        return ((Number) rows.get(row)[column]).longValue();
    }

    public Bundle getExtras() {
        return extras;
    }

    @Override
    public void close() {
        open--;
    }
}

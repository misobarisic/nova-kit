package android.os;

import java.io.File;
import java.io.FileDescriptor;
import java.io.IOException;
import java.io.RandomAccessFile;
import java.util.ArrayList;
import java.util.List;

public final class ParcelFileDescriptor implements AutoCloseable {
    // Java closes a file nobody holds, also one whose descriptor went away.
    private static final List<RandomAccessFile> detached = new ArrayList<>();
    private RandomAccessFile file;

    public ParcelFileDescriptor(File path) throws IOException {
        file = new RandomAccessFile(path, "r");
    }

    public int detachFd() {
        try {
            java.lang.reflect.Field number = FileDescriptor.class.getDeclaredField("fd");
            number.setAccessible(true);
            int fd = number.getInt(file.getFD());
            detached.add(file);
            file = null;
            return fd;
        } catch (ReflectiveOperationException | IOException error) {
            throw new IllegalStateException(error);
        }
    }

    @Override
    public void close() throws IOException {
        if (file != null) file.close();
    }
}

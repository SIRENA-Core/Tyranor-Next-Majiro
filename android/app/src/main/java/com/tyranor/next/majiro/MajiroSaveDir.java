package com.tyranor.next.majiro;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.channels.FileChannel;
import java.nio.charset.StandardCharsets;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.StandardOpenOption;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashSet;
import java.util.Locale;
import java.util.Set;
import java.util.UUID;

/**
 * Resolves and prepares the PC-compatible save directory inside the game root ({@code savedata/}),
 * and performs a safe one-time migration from legacy host-private {@code userdata/} directories.
 */
public final class MajiroSaveDir {
    public static final String DEFAULT_DIR_NAME = "savedata";
    public static final String MIGRATION_MARKER = "migrated-to-game-dir";

    public enum ErrorKind {
        INVALID_PATH,
        NOT_A_DIRECTORY,
        SYMLINK_ESCAPE,
        CREATE_FAILED,
        NOT_WRITABLE
    }

    public static final class SaveDirException extends Exception {
        public final ErrorKind kind;

        public SaveDirException(ErrorKind kind, String message) {
            super(message);
            this.kind = kind;
        }

        public SaveDirException(ErrorKind kind, String message, Throwable cause) {
            super(message, cause);
            this.kind = kind;
        }
    }

    public static final class MigrationResult {
        public final int copied;
        public final int skipped;
        public final int failed;
        public final boolean markerWritten;

        public MigrationResult(int copied, int skipped, int failed, boolean markerWritten) {
            this.copied = copied;
            this.skipped = skipped;
            this.failed = failed;
            this.markerWritten = markerWritten;
        }
    }

    private MajiroSaveDir() {}

    /**
     * Resolves {@code <canonicalGameRoot>/<dirName>} (matching existing directory names
     * case-insensitively), verifies the resolved path stays strictly inside the game root,
     * creates the directory if absent, and probes writability.
     */
    public static File resolveAndPrepare(File canonicalGameRoot, String dirName) throws SaveDirException {
        if (canonicalGameRoot == null || !canonicalGameRoot.isDirectory()) {
            throw new SaveDirException(ErrorKind.INVALID_PATH, "Game root directory does not exist.");
        }
        if (!isSafeDirName(dirName)) {
            throw new SaveDirException(ErrorKind.INVALID_PATH, "Invalid save directory name: " + dirName);
        }
        final Path rootReal;
        try {
            rootReal = canonicalGameRoot.toPath().toRealPath();
        } catch (IOException e) {
            throw new SaveDirException(ErrorKind.INVALID_PATH, "Cannot resolve game root path.", e);
        }

        File existing = findExistingCaseInsensitive(rootReal.toFile(), dirName);
        final Path targetReal;
        if (existing != null) {
            Path existingPath = existing.toPath();
            try {
                targetReal = existingPath.toRealPath();
            } catch (IOException e) {
                if (Files.isSymbolicLink(existingPath)) {
                    throw new SaveDirException(ErrorKind.SYMLINK_ESCAPE,
                            "Save directory symlink cannot be resolved.", e);
                }
                throw new SaveDirException(ErrorKind.CREATE_FAILED,
                        "Cannot resolve existing save directory.", e);
            }
            if (!isStrictlyInside(rootReal, targetReal)) {
                throw new SaveDirException(ErrorKind.SYMLINK_ESCAPE,
                        "Save directory escapes the game root.");
            }
            if (!Files.isDirectory(targetReal)) {
                throw new SaveDirException(ErrorKind.NOT_A_DIRECTORY,
                        "A non-directory file occupies the save directory path: " + existing.getName());
            }
        } else {
            File candidate = new File(rootReal.toFile(), dirName);
            if (!candidate.mkdir() && !candidate.isDirectory()) {
                throw new SaveDirException(ErrorKind.CREATE_FAILED,
                        "Cannot create save directory: " + candidate.getPath());
            }
            try {
                targetReal = candidate.toPath().toRealPath();
            } catch (IOException e) {
                throw new SaveDirException(ErrorKind.CREATE_FAILED,
                        "Cannot resolve created save directory.", e);
            }
            if (!isStrictlyInside(rootReal, targetReal)) {
                throw new SaveDirException(ErrorKind.SYMLINK_ESCAPE,
                        "Created save directory escapes the game root.");
            }
            if (!Files.isDirectory(targetReal)) {
                throw new SaveDirException(ErrorKind.NOT_A_DIRECTORY,
                        "Created save path is not a directory.");
            }
        }

        probeWritable(targetReal);
        return targetReal.toFile();
    }

    /**
     * One-time migration from legacy host-private {@code userdata/} to {@code targetSaveDir}.
     * Copies only missing files (case-insensitive check), preserves originals in {@code legacyDir},
     * never overwrites existing PC saves, and writes {@code markerFile} in host-private storage
     * only after all missing files succeed.
     */
    public static MigrationResult migrateLegacyIfNeeded(
            File legacyDir, File markerFile, File targetSaveDir) {
        if (markerFile != null && markerFile.isFile()) {
            return new MigrationResult(0, 0, 0, true);
        }
        if (legacyDir == null || !legacyDir.isDirectory()) {
            return new MigrationResult(0, 0, 0, false);
        }
        if (targetSaveDir == null || !targetSaveDir.isDirectory()) {
            return new MigrationResult(0, 0, 1, false);
        }

        File[] legacyEntries = legacyDir.listFiles();
        if (legacyEntries == null) {
            return new MigrationResult(0, 0, 1, false);
        }
        Arrays.sort(legacyEntries, Comparator.comparing(File::getName));

        Set<String> existingLower = new HashSet<>();
        File[] targetEntries = targetSaveDir.listFiles();
        if (targetEntries != null) {
            for (File f : targetEntries) {
                if (f != null) {
                    existingLower.add(f.getName().toLowerCase(Locale.ROOT));
                }
            }
        }

        int copied = 0;
        int skipped = 0;
        int failed = 0;

        for (File src : legacyEntries) {
            if (src == null) continue;
            Path srcPath = src.toPath();
            if (Files.isSymbolicLink(srcPath) || !src.isFile()) continue;
            String name = src.getName();
            if (isTempFileName(name)) continue;

            String lower = name.toLowerCase(Locale.ROOT);
            if (existingLower.contains(lower)) {
                skipped++;
                continue;
            }
            Path dstPath = targetSaveDir.toPath().resolve(name);
            if (copyAtomicallyWithoutOverwrite(src, dstPath)) {
                copied++;
                existingLower.add(lower);
            } else {
                failed++;
            }
        }

        boolean markerWritten = false;
        if (failed == 0 && markerFile != null) {
            markerWritten = writeMarkerAtomically(markerFile, targetSaveDir);
        }
        return new MigrationResult(copied, skipped, failed, markerWritten);
    }

    private static boolean isSafeDirName(String name) {
        if (name == null || name.isEmpty() || ".".equals(name) || "..".equals(name)) {
            return false;
        }
        for (int i = 0; i < name.length(); i++) {
            char c = name.charAt(i);
            if (c < 0x20 || c == '/' || c == '\\' || c == ':') {
                return false;
            }
        }
        return true;
    }

    private static boolean isTempFileName(String name) {
        return name.startsWith(".") && name.endsWith(".tmp");
    }

    private static File findExistingCaseInsensitive(File root, String dirName) {
        File[] entries = root.listFiles();
        if (entries == null) return null;
        Arrays.sort(entries, Comparator.comparing(File::getName));
        File matched = null;
        for (File entry : entries) {
            if (entry == null) continue;
            String name = entry.getName();
            if (name.equals(dirName)) {
                return entry;
            }
            if (matched == null && name.equalsIgnoreCase(dirName)) {
                matched = entry;
            }
        }
        return matched;
    }

    private static boolean isStrictlyInside(Path rootReal, Path candidateReal) {
        return candidateReal.startsWith(rootReal) && !candidateReal.equals(rootReal);
    }

    private static void probeWritable(Path dir) throws SaveDirException {
        String probeName = ".tyn-probe-" + UUID.randomUUID() + ".tmp";
        Path probe = dir.resolve(probeName);
        try {
            try (OutputStream out = Files.newOutputStream(probe,
                    StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE)) {
                out.write(0);
            }
            Files.deleteIfExists(probe);
        } catch (IOException | SecurityException e) {
            try {
                Files.deleteIfExists(probe);
            } catch (IOException ignored) {
                // Best-effort cleanup of failed probe.
            }
            throw new SaveDirException(ErrorKind.NOT_WRITABLE,
                    "Save directory is not writable: " + dir, e);
        }
    }

    private static boolean copyAtomicallyWithoutOverwrite(File src, Path dstPath) {
        if (Files.exists(dstPath)) {
            return true;
        }
        Path parent = dstPath.getParent();
        if (parent == null) return false;
        Path tmp = parent.resolve("." + dstPath.getFileName() + ".migrate." + UUID.randomUUID() + ".tmp");
        try {
            try (InputStream in = Files.newInputStream(src.toPath());
                 FileChannel out = FileChannel.open(tmp,
                         StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE)) {
                byte[] buf = new byte[16384];
                int n;
                while ((n = in.read(buf)) != -1) {
                    int off = 0;
                    while (off < n) {
                        off += out.write(java.nio.ByteBuffer.wrap(buf, off, n - off));
                    }
                }
                out.force(true);
            }
            if (Files.exists(dstPath)) {
                Files.deleteIfExists(tmp);
                return true;
            }
            try {
                Files.move(tmp, dstPath, StandardCopyOption.ATOMIC_MOVE);
            } catch (AtomicMoveNotSupportedException e) {
                Files.move(tmp, dstPath);
            }
            long mtime = src.lastModified();
            if (mtime > 0) {
                dstPath.toFile().setLastModified(mtime);
            }
            return true;
        } catch (IOException | SecurityException e) {
            try {
                Files.deleteIfExists(tmp);
            } catch (IOException ignored) {
                // Best-effort cleanup.
            }
            return false;
        }
    }

    private static boolean writeMarkerAtomically(File markerFile, File targetSaveDir) {
        File parent = markerFile.getParentFile();
        if (parent != null && !parent.isDirectory() && !parent.mkdirs()) {
            return false;
        }
        Path markerPath = markerFile.toPath();
        Path tmp = markerPath.resolveSibling("." + markerFile.getName() + "." + UUID.randomUUID() + ".tmp");
        String content = "target=" + targetSaveDir.getPath() + "\ntime=" + System.currentTimeMillis() + "\n";
        try {
            Files.write(tmp, content.getBytes(StandardCharsets.UTF_8),
                    StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE);
            try {
                Files.move(tmp, markerPath,
                        StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
            } catch (AtomicMoveNotSupportedException e) {
                Files.move(tmp, markerPath, StandardCopyOption.REPLACE_EXISTING);
            }
            return true;
        } catch (IOException | SecurityException e) {
            try {
                Files.deleteIfExists(tmp);
            } catch (IOException ignored) {
                // Best-effort cleanup.
            }
            return false;
        }
    }
}

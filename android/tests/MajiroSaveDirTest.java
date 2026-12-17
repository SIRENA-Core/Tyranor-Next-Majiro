// Synthetic checks for com.tyranor.next.majiro.MajiroSaveDir. Pure Java, no JUnit:
//
//   javac -encoding UTF-8 -d target/save-dir-tests -sourcepath android/app/src/main/java android/tests/MajiroSaveDirTest.java
//   java -cp target/save-dir-tests MajiroSaveDirTest target/save-dir-fixtures
import com.tyranor.next.majiro.MajiroSaveDir;
import java.io.File;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;

public final class MajiroSaveDirTest {
    private static int checks;

    public static void main(String[] args) throws Exception {
        if (args.length != 1 || args[0] == null || args[0].trim().isEmpty()) {
            System.err.println("usage: MajiroSaveDirTest <work-dir>");
            System.exit(2);
            return;
        }
        File work = new File(args[0]);
        if (!work.isDirectory() && !work.mkdirs()) {
            System.err.println("work directory is not usable: " + work);
            System.exit(3);
            return;
        }
        File root = new File(work, "majiro-savedir-" + Long.toHexString(System.nanoTime()));
        if (!root.mkdir()) throw new IOException("test directory must be new: " + root);
        try {
            testCreateDefaultAndNoStrayTemp(root);
            testCaseInsensitiveReuse(root);
            testRejectFileCollision(root);
            testRejectInvalidDirName(root);
            testRejectSymlinkEscape(root);
            testRejectUnwritable(root);
            testLegacyMigrationOneTimeAndNoOverwrite(root);
            testLegacyMigrationPartialRetry(root);
            System.out.println("MajiroSaveDirTest passed (" + checks + " checks)");
        } finally {
            deleteRecursively(root);
        }
    }

    private static void testCreateDefaultAndNoStrayTemp(File work) throws Exception {
        File game = mkdir(work, "game-default");
        File save = MajiroSaveDir.resolveAndPrepare(game, MajiroSaveDir.DEFAULT_DIR_NAME);
        assertTrue(save.isDirectory(), "savedata should be created");
        assertEq("savedata", save.getName(), "default directory name");
        String[] entries = save.list();
        assertTrue(entries != null && entries.length == 0, "probe temp file must be cleaned up");
    }

    private static void testCaseInsensitiveReuse(File work) throws Exception {
        File game = mkdir(work, "game-case");
        File existing = mkdir(game, "SaveData");
        writeBytes(new File(existing, "majiro_0001.sav"), "pc-save".getBytes(StandardCharsets.UTF_8));
        File resolved = MajiroSaveDir.resolveAndPrepare(game, "savedata");
        assertEq(existing.getCanonicalPath(), resolved.getCanonicalPath(), "should reuse SaveData");
        assertTrue(new File(resolved, "majiro_0001.sav").isFile(), "existing save preserved");
    }

    private static void testRejectFileCollision(File work) throws Exception {
        File game = mkdir(work, "game-collision");
        writeBytes(new File(game, "savedata"), "not-a-dir".getBytes(StandardCharsets.UTF_8));
        try {
            MajiroSaveDir.resolveAndPrepare(game, "savedata");
            fail("expected SaveDirException for file collision");
        } catch (MajiroSaveDir.SaveDirException e) {
            assertEq(MajiroSaveDir.ErrorKind.NOT_A_DIRECTORY, e.kind, "collision error kind");
        }
    }

    private static void testRejectInvalidDirName(File work) throws Exception {
        File game = mkdir(work, "game-invalid-name");
        for (String bad : new String[]{"", ".", "..", "../escape", "a/b", "a\\b"}) {
            try {
                MajiroSaveDir.resolveAndPrepare(game, bad);
                fail("expected SaveDirException for bad name: " + bad);
            } catch (MajiroSaveDir.SaveDirException e) {
                assertEq(MajiroSaveDir.ErrorKind.INVALID_PATH, e.kind, "invalid name kind");
            }
        }
    }

    private static void testRejectSymlinkEscape(File work) throws Exception {
        File game = mkdir(work, "game-symlink");
        File outside = mkdir(work, "outside-dir");
        Path link = game.toPath().resolve("savedata");
        try {
            Files.createSymbolicLink(link, outside.toPath());
        } catch (UnsupportedOperationException | IOException | SecurityException e) {
            // Windows without Developer Mode / symlink privilege: skip only symlink assertion.
            System.out.println("  [skip] symlink creation unavailable on this host: " + e.getMessage());
            return;
        }
        try {
            MajiroSaveDir.resolveAndPrepare(game, "savedata");
            fail("expected SYMLINK_ESCAPE for symlink outside game root");
        } catch (MajiroSaveDir.SaveDirException e) {
            assertEq(MajiroSaveDir.ErrorKind.SYMLINK_ESCAPE, e.kind, "symlink escape kind");
        }
    }

    private static void testRejectUnwritable(File work) throws Exception {
        File game = mkdir(work, "game-readonly");
        File save = mkdir(game, "savedata");
        boolean restricted = save.setWritable(false, false);
        try {
            // On Windows/root, setWritable(false) on a directory may not prevent file creation.
            File probeCheck = new File(save, ".perm-check");
            boolean canActuallyWrite = false;
            try {
                if (probeCheck.createNewFile()) {
                    canActuallyWrite = true;
                    probeCheck.delete();
                }
            } catch (IOException ignored) {
                canActuallyWrite = false;
            }
            if (!restricted || canActuallyWrite) {
                System.out.println("  [skip] OS does not enforce read-only directory permission here");
                return;
            }
            try {
                MajiroSaveDir.resolveAndPrepare(game, "savedata");
                fail("expected NOT_WRITABLE for read-only savedata");
            } catch (MajiroSaveDir.SaveDirException e) {
                assertEq(MajiroSaveDir.ErrorKind.NOT_WRITABLE, e.kind, "not writable kind");
            }
        } finally {
            save.setWritable(true, false);
        }
    }

    private static void testLegacyMigrationOneTimeAndNoOverwrite(File work) throws Exception {
        File game = mkdir(work, "game-migrate");
        File save = MajiroSaveDir.resolveAndPrepare(game, "savedata");
        File priv = mkdir(work, "private-game-key");
        File legacy = mkdir(priv, "userdata");
        File marker = new File(priv, MajiroSaveDir.MIGRATION_MARKER);

        // Existing PC save in target must NOT be overwritten (even with different case).
        File pcExisting = new File(save, "MAJIRO_0001.SAV");
        writeBytes(pcExisting, "pc-newer".getBytes(StandardCharsets.UTF_8));

        File leg1 = new File(legacy, "majiro_0001.sav");
        File leg2 = new File(legacy, "majiro_0002.sav");
        File legTmp = new File(legacy, ".majiro_0003.sav.1.tmp");
        writeBytes(leg1, "legacy-old".getBytes(StandardCharsets.UTF_8));
        writeBytes(leg2, "legacy-slot2".getBytes(StandardCharsets.UTF_8));
        writeBytes(legTmp, "stray-tmp".getBytes(StandardCharsets.UTF_8));
        long expectedMtime = 1700000000000L;
        leg2.setLastModified(expectedMtime);

        MajiroSaveDir.MigrationResult r1 = MajiroSaveDir.migrateLegacyIfNeeded(legacy, marker, save);
        assertEq(1, r1.copied, "only missing slot2 should copy");
        assertEq(1, r1.skipped, "existing slot1 should skip");
        assertEq(0, r1.failed, "zero failures");
        assertTrue(r1.markerWritten, "marker written in private dir");
        assertTrue(marker.isFile(), "marker file exists in private dir");
        assertTrue(!new File(save, MajiroSaveDir.MIGRATION_MARKER).exists(),
                "marker must NOT be placed inside savedata");
        assertTrue(Arrays.equals("pc-newer".getBytes(StandardCharsets.UTF_8), Files.readAllBytes(pcExisting.toPath())),
                "existing PC save must not be overwritten");
        File migrated2 = new File(save, "majiro_0002.sav");
        assertTrue(migrated2.isFile(), "slot2 copied");
        assertTrue(Arrays.equals("legacy-slot2".getBytes(StandardCharsets.UTF_8), Files.readAllBytes(migrated2.toPath())),
                "slot2 content intact");
        assertTrue(Math.abs(migrated2.lastModified() - expectedMtime) <= 2000L, "mtime preserved");
        assertTrue(!new File(save, ".majiro_0003.sav.1.tmp").exists(), "temp files skipped");
        assertTrue(leg1.isFile() && leg2.isFile(), "legacy originals preserved");

        // User deletes slot2; second launch MUST NOT resurrect it!
        assertTrue(migrated2.delete(), "delete migrated slot2");
        MajiroSaveDir.MigrationResult r2 = MajiroSaveDir.migrateLegacyIfNeeded(legacy, marker, save);
        assertEq(0, r2.copied, "second run must not copy");
        assertTrue(!migrated2.exists(), "deleted save must not resurrect");
    }

    private static void testLegacyMigrationPartialRetry(File work) throws Exception {
        File priv = mkdir(work, "private-retry");
        File legacy = mkdir(priv, "userdata");
        File marker = new File(priv, MajiroSaveDir.MIGRATION_MARKER);
        writeBytes(new File(legacy, "majiro_system.mss"), "sys".getBytes(StandardCharsets.UTF_8));

        // First call with non-existent target fails without writing marker.
        File missingTarget = new File(work, "not-yet-created-savedata");
        MajiroSaveDir.MigrationResult rFail = MajiroSaveDir.migrateLegacyIfNeeded(legacy, marker, missingTarget);
        assertTrue(rFail.failed > 0, "missing target should report failure");
        assertTrue(!rFail.markerWritten && !marker.exists(), "marker must not be written on failure");

        // Once target exists, retry succeeds and writes marker.
        File game = mkdir(work, "game-retry");
        File save = MajiroSaveDir.resolveAndPrepare(game, "savedata");
        MajiroSaveDir.MigrationResult rOk = MajiroSaveDir.migrateLegacyIfNeeded(legacy, marker, save);
        assertEq(1, rOk.copied, "retry should copy missing file");
        assertEq(0, rOk.failed, "retry should have 0 failures");
        assertTrue(rOk.markerWritten && marker.isFile(), "marker written after retry");
    }

    private static File mkdir(File parent, String name) throws IOException {
        File dir = new File(parent, name);
        if (!dir.mkdirs()) throw new IOException("failed to mkdir " + dir);
        return dir;
    }

    private static void writeBytes(File file, byte[] bytes) throws IOException {
        Files.write(file.toPath(), bytes);
    }

    private static void assertTrue(boolean cond, String msg) {
        checks++;
        if (!cond) fail(msg);
    }

    private static void assertEq(Object expected, Object actual, String msg) {
        checks++;
        if (expected == null ? actual != null : !expected.equals(actual)) {
            fail(msg + ": expected=" + expected + " actual=" + actual);
        }
    }

    private static void fail(String msg) {
        throw new AssertionError(msg);
    }

    private static void deleteRecursively(File f) {
        if (f == null || !f.exists()) return;
        if (!Files.isSymbolicLink(f.toPath()) && f.isDirectory()) {
            File[] children = f.listFiles();
            if (children != null) {
                for (File child : children) deleteRecursively(child);
            }
        }
        f.delete();
    }
}

// Synthetic checks for com.tyranor.next.majiro.MajiroProfile. Pure Java, no JUnit:
// every assertion is a local check so this runs on a plain JVM.
//
//   javac -encoding UTF-8 -d target/profile-tests -sourcepath android/app/src/main/java android/tests/MajiroProfileTest.java android/tests/MajiroLaunchRequestTest.java
//   java -cp target/profile-tests MajiroProfileTest target/profile-fixtures
//
// The work directory is supplied at run time and must be writable: the test creates unique
// temporary game directories inside it, writes synthetic files there, and removes them afterwards.
import com.tyranor.next.majiro.MajiroProfile;
import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;

public final class MajiroProfileTest {
    private static final String VECTOR_ARCS = "mjo-af5a92930e06";
    private static final String VECTOR_START = "mjo-8608122a5012";
    private static final String HEX = "0123456789abcdef";
    private static int checks;

    public static void main(String[] args) throws IOException {
        if (args.length != 1 || args[0] == null || args[0].trim().isEmpty()) {
            System.err.println("usage: MajiroProfileTest <work-dir>");
            System.exit(2);
            return;
        }
        File work = new File(args[0]);
        if (!work.isDirectory() && !work.mkdirs()) {
            System.err.println("work directory is not usable: " + work);
            System.exit(3);
            return;
        }
        File gameDir = new File(work, "majiro-profile-" + Long.toHexString(System.nanoTime()));
        if (!gameDir.mkdir()) throw new IOException("test directory must be new: " + gameDir);
        try {
            explicitChecks();
            arcVectorChecks(gameDir);
            startVectorChecks(gameDir);
            missingChecks(gameDir);
        } finally {
            deleteTree(gameDir);
        }
        System.out.println("MajiroProfileTest: " + checks + " checks passed");
    }

    private static void explicitChecks() {
        equal("an unknown explicit profile is kept verbatim",
            "unknown_profile", MajiroProfile.explicitProfile("unknown_profile"));
        equal("a one character profile is accepted", "majiro", MajiroProfile.explicitProfile("majiro"));
        equal("a digit leading profile is accepted", "0", MajiroProfile.explicitProfile("0"));
        equal("underscores and dashes are accepted", "a_b-c9", MajiroProfile.explicitProfile("a_b-c9"));
        check("auto is not an explicit profile", MajiroProfile.explicitProfile("auto") == null);
        check("AUTO is not an explicit profile", MajiroProfile.explicitProfile("AUTO") == null);
        check("Auto is not an explicit profile", MajiroProfile.explicitProfile("Auto") == null);
        check("null is not an explicit profile", MajiroProfile.explicitProfile(null) == null);
        check("empty is not an explicit profile", MajiroProfile.explicitProfile("") == null);
        check("a 64 character profile is accepted", MajiroProfile.isProfileName(repeat('a', 64)));
        check("a 65 character profile is refused", !MajiroProfile.isProfileName(repeat('a', 65)));
        check("null is not a profile name", !MajiroProfile.isProfileName(null));
        check("empty is not a profile name", !MajiroProfile.isProfileName(""));
        reject("../game");
        reject("../../profile");
        reject("majiro/main");
        reject("Majiro");
        reject("MAJIRO");
        reject("majiro main");
        reject("majiro.profile");
        reject("-majiro");
        reject("_majiro");
        reject(" majiro");
        reject("majiro ");
        reject("majiro\n");
        reject("游戏");
        reject(repeat('a', 65));
    }

    private static void arcVectorChecks(File gameDir) throws IOException {
        // Created in reverse order: derivation must sort by lowercase name.
        writeFile(gameDir, "Beta.ARC", 5);
        File alpha = writeFile(gameDir, "alpha.arc", 3);
        writeFile(gameDir, "readme.txt", 4);
        equal("alpha.arc (3) + Beta.ARC (5) derives the fixed vector",
            VECTOR_ARCS, MajiroProfile.derive(gameDir));
        equal("resolve(auto) matches derive()", VECTOR_ARCS, MajiroProfile.resolve("auto", gameDir));
        equal("resolve(null) derives the same profile", VECTOR_ARCS, MajiroProfile.resolve(null, gameDir));
        equal("resolve(empty) derives the same profile", VECTOR_ARCS, MajiroProfile.resolve("", gameDir));
        equal("resolve(AUTO) derives the same profile", VECTOR_ARCS, MajiroProfile.resolve("AUTO", gameDir));
        equal("the vector has 16 characters", 16, VECTOR_ARCS.length());
        check("the derived profile is a valid name", MajiroProfile.isProfileName(VECTOR_ARCS));
        check("the derived profile has the mjo- prefix", VECTOR_ARCS.startsWith(MajiroProfile.FALLBACK_PREFIX));
        check("the suffix is 12 lowercase hex characters", isHex(VECTOR_ARCS.substring("mjo-".length()), 12));

        equal("an explicit profile wins over the archives",
            "custom_profile", MajiroProfile.resolve("custom_profile", gameDir));

        writeFile(gameDir, "readme.txt", 64);
        writeFile(gameDir, "notes.mjo", 2);
        writeFile(gameDir, "other.dat", 9);
        equal("non-.arc files do not affect the profile", VECTOR_ARCS, MajiroProfile.derive(gameDir));
        equal("the expected material matches the fixed vector",
            VECTOR_ARCS, expected("alpha.arc\0" + "3\n" + "beta.arc\0" + "5\n"));

        File start = writeFile(gameDir, "start.mjo", 7);
        equal("start.mjo does not affect the profile while .arc files exist",
            VECTOR_ARCS, MajiroProfile.derive(gameDir));
        File subdir = new File(gameDir, "sub.arc");
        check("sub.arc directory can be created", subdir.mkdir());
        equal("directories ending in .arc are ignored", VECTOR_ARCS, MajiroProfile.derive(gameDir));
        check("sub.arc directory can be removed", subdir.delete());
        check("start.mjo can be removed", start.delete());

        appendByte(alpha);
        String resized = expected("alpha.arc\0" + "4\n" + "beta.arc\0" + "5\n");
        check("changing an .arc size changes the profile",
            !resized.equals(VECTOR_ARCS) && resized.equals(MajiroProfile.derive(gameDir)));
        writeFile(gameDir, "alpha.arc", 3);
        equal("restoring the .arc size restores the profile", VECTOR_ARCS, MajiroProfile.derive(gameDir));

        File renamed = new File(gameDir, "alpha2.arc");
        check("alpha.arc can be renamed", alpha.renameTo(renamed));
        String renamedProfile = expected("alpha2.arc\0" + "3\n" + "beta.arc\0" + "5\n");
        check("renaming an .arc changes the profile",
            !renamedProfile.equals(VECTOR_ARCS) && renamedProfile.equals(MajiroProfile.derive(gameDir)));
        check("alpha2.arc can be removed", renamed.delete());
        equal("removing one archive changes the profile",
            expected("beta.arc\0" + "5\n"), MajiroProfile.derive(gameDir));
        writeFile(gameDir, "delta.arc", 2);
        String added = MajiroProfile.derive(gameDir);
        check("adding an .arc changes the profile",
            !added.equals(VECTOR_ARCS) && added.equals(expected("beta.arc\0" + "5\n" + "delta.arc\0" + "2\n")));

        // Lowercase ties are broken by the original name so the result stays deterministic.
        deleteTree(gameDir, true);
        check("game directory can be recreated", gameDir.mkdir());
        writeFile(gameDir, "foo.arc", 4);
        writeFile(gameDir, "Foo.arc", 2);
        equal("same lowercase name is ordered by original name",
            expected("foo.arc\0" + "2\n" + "foo.arc\0" + "4\n"), MajiroProfile.derive(gameDir));
        equal("derivation is repeatable", MajiroProfile.derive(gameDir), MajiroProfile.derive(gameDir));
    }

    private static void startVectorChecks(File gameDir) throws IOException {
        deleteTree(gameDir, true);
        check("game directory can be recreated", gameDir.mkdir());
        writeFile(gameDir, "start.mjo", 7);
        writeFile(gameDir, "readme.txt", 3);
        equal("start.mjo (7) derives the fixed vector", VECTOR_START, MajiroProfile.derive(gameDir));
        equal("resolve(auto) matches derive() for start.mjo", VECTOR_START, MajiroProfile.resolve("auto", gameDir));
        equal("resolve(null) matches derive() for start.mjo", VECTOR_START, MajiroProfile.resolve(null, gameDir));
        equal("resolve(empty) matches derive() for start.mjo", VECTOR_START, MajiroProfile.resolve("", gameDir));
        equal("the start vector has 16 characters", 16, VECTOR_START.length());
        check("the start vector is a valid name", MajiroProfile.isProfileName(VECTOR_START));
        equal("the expected start material matches the fixed vector",
            VECTOR_START, expected("start.mjo\0" + "7\n"));

        check("start.mjo can be removed", new File(gameDir, "start.mjo").delete());
        writeFile(gameDir, "Start.MJO", 7);
        equal("start.mjo is matched case-insensitively", VECTOR_START, MajiroProfile.derive(gameDir));
        writeFile(gameDir, "START.mjo", 7);
        equal("multiple case variants still resolve deterministically", VECTOR_START, MajiroProfile.derive(gameDir));
        writeFile(gameDir, "start.mjo", 8);
        String resized = expected("start.mjo\0" + "8\n");
        check("changing start.mjo size changes the profile",
            !resized.equals(VECTOR_START) && resized.equals(MajiroProfile.derive(gameDir)));
    }

    private static void missingChecks(File gameDir) throws IOException {
        deleteTree(gameDir, true);
        check("game directory can be recreated", gameDir.mkdir());
        writeFile(gameDir, "readme.txt", 8);
        check("start.mjo directory can be created", new File(gameDir, "start.mjo").mkdir());
        check("dir.arc directory can be created", new File(gameDir, "dir.arc").mkdir());
        rejectsDerive(gameDir, "no .arc and no start.mjo");
        rejectsResolve("auto", gameDir, "resolve(auto) without game data");
        rejectsResolve(null, gameDir, "resolve(null) without game data");
        rejectsResolve("", gameDir, "resolve(empty) without game data");
        equal("an explicit profile needs no game data",
            "custom_profile", MajiroProfile.resolve("custom_profile", gameDir));
        File missing = new File(gameDir.getParentFile(), gameDir.getName() + "-missing");
        rejectsResolve(null, missing, "missing game directory");
    }

    private static void rejectsDerive(File gameDir, String label) {
        checks++;
        try {
            MajiroProfile.derive(gameDir);
        } catch (IllegalArgumentException expected) {
            check(label + " explains the cause: " + expected.getMessage(),
                expected.getMessage().contains("无法推导作品身份")
                    && expected.getMessage().contains(".arc")
                    && expected.getMessage().contains("start.mjo"));
            return;
        }
        throw new AssertionError("expected IllegalArgumentException: " + label);
    }

    private static void rejectsResolve(String supplied, File gameDir, String label) {
        checks++;
        try {
            MajiroProfile.resolve(supplied, gameDir);
        } catch (IllegalArgumentException expected) {
            return;
        }
        throw new AssertionError("expected IllegalArgumentException: " + label);
    }

    /** The spec formula: SHA-256 of the material, first 6 bytes as lowercase hex behind mjo-. */
    private static String expected(String material) {
        try {
            byte[] digest = MessageDigest.getInstance("SHA-256")
                .digest(material.getBytes(StandardCharsets.UTF_8));
            StringBuilder name = new StringBuilder(MajiroProfile.FALLBACK_PREFIX);
            for (int i = 0; i < 6; i++) {
                int value = digest[i] & 255;
                name.append(HEX.charAt(value >>> 4)).append(HEX.charAt(value & 15));
            }
            return name.toString();
        } catch (Exception error) {
            throw new IllegalStateException("SHA-256 is unavailable", error);
        }
    }

    private static boolean isHex(String value, int length) {
        if (value == null || value.length() != length) return false;
        for (int i = 0; i < value.length(); i++) {
            if (HEX.indexOf(value.charAt(i)) < 0) return false;
        }
        return true;
    }

    private static void reject(String value) {
        checks++;
        try {
            MajiroProfile.explicitProfile(value);
        } catch (IllegalArgumentException expected) {
            check("invalid profile message mentions PROFILE 不合法: " + value,
                expected.getMessage() != null && expected.getMessage().contains("PROFILE 不合法"));
            return;
        }
        throw new AssertionError("an invalid explicit profile was accepted: " + value);
    }

    private static void check(String label, boolean condition) {
        checks++;
        if (!condition) {
            throw new AssertionError(label);
        }
    }

    private static void equal(String label, String expected, String actual) {
        check(label + " (expected " + expected + ", got " + actual + ")", expected.equals(actual));
    }

    private static void equal(String label, int expected, int actual) {
        check(label + " (expected " + expected + ", got " + actual + ")", expected == actual);
    }

    private static String repeat(char c, int count) {
        StringBuilder text = new StringBuilder(count);
        for (int i = 0; i < count; i++) text.append(c);
        return text.toString();
    }

    private static File writeFile(File dir, String name, int size) throws IOException {
        File file = new File(dir, name);
        try (FileOutputStream out = new FileOutputStream(file)) {
            out.write(new byte[size]);
        }
        return file;
    }

    private static void appendByte(File file) throws IOException {
        try (FileOutputStream out = new FileOutputStream(file, true)) {
            out.write(new byte[] {0x2a});
        }
    }

    /** Removes every child of the test directory, or the directory itself when asked. */
    private static void deleteTree(File dir, boolean removeDir) {
        File[] children = dir.listFiles();
        if (children != null) {
            for (File child : children) {
                if (child.isDirectory()) {
                    deleteTree(child, true);
                } else if (!child.delete()) {
                    System.err.println("could not remove " + child);
                }
            }
        }
        if (removeDir && dir.exists() && !dir.delete()) {
            System.err.println("could not remove " + dir);
        }
    }

    private static void deleteTree(File dir) {
        deleteTree(dir, true);
    }
}

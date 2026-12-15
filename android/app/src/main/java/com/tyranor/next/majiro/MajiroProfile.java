package com.tyranor.next.majiro;

import java.io.File;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;

/**
 * Resolves the TYN {@code PROFILE} extra into the profile string used for the
 * {@code GAME_KEY} and handed to the native layer.
 *
 * <p>An explicit profile other than {@code auto} is only checked against the
 * naming rule and then kept verbatim. A missing, empty, or {@code auto}
 * profile is derived from the top-level archives so that a game directory
 * needs no explicit profile.
 */
public final class MajiroProfile {
    public static final String AUTO = "auto";
    /** Prefix of the derived profile, followed by 12 hex characters. */
    public static final String FALLBACK_PREFIX = "mjo-";
    private static final int FALLBACK_BYTES = 6;
    private static final String START_FILE = "start.mjo";

    private MajiroProfile() {}

    /**
     * Returns the profile to use: the validated explicit value, or a value derived
     * from the archives inside {@code gameDir}.
     *
     * @param supplied the raw {@code PROFILE} extra, may be {@code null}
     * @param gameDir  the canonical game directory
     * @throws IllegalArgumentException when an explicit profile breaks the naming rule
     *                                  or no identity can be derived from {@code gameDir}
     */
    public static String resolve(String supplied, File gameDir) {
        String explicit = explicitProfile(supplied);
        if (explicit != null) {
            return explicit;
        }
        return derive(gameDir);
    }

    /**
     * Returns the explicit profile, or {@code null} when {@code PROFILE} is absent,
     * empty, or {@code auto} and therefore has to be derived.
     */
    public static String explicitProfile(String supplied) {
        if (supplied == null) {
            return null;
        }
        if (supplied.isEmpty() || AUTO.equalsIgnoreCase(supplied)) {
            return null;
        }
        if (!isProfileName(supplied)) {
            throw new IllegalArgumentException(
                "PROFILE 不合法，仅允许小写字母、数字、_、-，首字符须为字母或数字，最长 64 字符：" + supplied);
        }
        return supplied;
    }

    /** {@code [a-z0-9][a-z0-9_-]{0,63}} without a regular expression. */
    public static boolean isProfileName(String value) {
        if (value == null || value.isEmpty() || value.length() > 64) {
            return false;
        }
        if (!isProfileStart(value.charAt(0))) {
            return false;
        }
        for (int i = 1; i < value.length(); i++) {
            if (!isProfileChar(value.charAt(i))) {
                return false;
            }
        }
        return true;
    }

    /**
     * Derives a stable {@code mjo-xxxxxxxxxxxx} profile from the top-level regular
     * files of {@code gameDir}.
     */
    public static String derive(File gameDir) {
        File[] entries = gameDir == null ? null : gameDir.listFiles();
        List<File> archives = new ArrayList<>();
        File start = null;
        if (entries != null) {
            for (File entry : entries) {
                if (entry == null || !entry.isFile()) continue;
                String lower = entry.getName().toLowerCase(Locale.ROOT);
                if (lower.endsWith(".arc")) {
                    archives.add(entry);
                } else if (lower.equals(START_FILE)) {
                    if (start == null || entry.getName().equals(START_FILE)) start = entry;
                }
            }
        }
        archives.sort(Comparator.comparing((File file) -> file.getName().toLowerCase(Locale.ROOT))
                .thenComparing(File::getName));
        StringBuilder material = new StringBuilder();
        if (!archives.isEmpty()) {
            for (File archive : archives) {
                material.append(archive.getName().toLowerCase(Locale.ROOT))
                        .append('\0').append(archive.length()).append('\n');
            }
        } else if (start != null) {
            material.append(START_FILE).append('\0').append(start.length()).append('\n');
        } else {
            throw new IllegalArgumentException("无法推导作品身份：目录中没有 .arc 或 start.mjo：" + gameDir);
        }
        byte[] digest;
        try {
            digest = MessageDigest.getInstance("SHA-256")
                    .digest(material.toString().getBytes(StandardCharsets.UTF_8));
        } catch (Exception error) {
            throw new IllegalStateException("SHA-256 unavailable", error);
        }
        StringBuilder name = new StringBuilder(FALLBACK_PREFIX);
        for (int i = 0; i < FALLBACK_BYTES; i++) {
            name.append(String.format(Locale.ROOT, "%02x", digest[i] & 255));
        }
        return name.toString();
    }

    private static boolean isProfileStart(char c) {
        return (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9');
    }

    private static boolean isProfileChar(char c) {
        return isProfileStart(c) || c == '_' || c == '-';
    }
}

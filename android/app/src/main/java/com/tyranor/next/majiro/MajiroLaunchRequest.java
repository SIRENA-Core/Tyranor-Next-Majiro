package com.tyranor.next.majiro;

import java.util.function.Consumer;
import java.util.function.Function;
import java.util.function.Predicate;

/** Transport validation independent of Android so the launch contract can be tested on the JVM. */
final class MajiroLaunchRequest {
    static final String PREFIX = "com.tyranor.next.extra.";
    static final String LEGACY_PREFIX = "com.tyranor.next.majiro.extra.";
    final String gameDir, gameId, gameName, locale, settingsJson;
    final String legacyLanguage, legacyProfile, legacyKey;

    private MajiroLaunchRequest(String gameDir, String gameId, String gameName, String locale,
                                String settingsJson, String legacyLanguage, String legacyProfile,
                                String legacyKey) {
        this.gameDir = gameDir;
        this.gameId = gameId;
        this.gameName = gameName;
        this.locale = locale;
        this.settingsJson = settingsJson;
        this.legacyLanguage = legacyLanguage;
        this.legacyProfile = legacyProfile;
        this.legacyKey = legacyKey;
    }

    enum Error { INVALID_VERSION, UPDATE_REQUIRED, WRONG_ENGINE, MISSING_DIRECTORY }

    static final class InvalidRequest extends IllegalArgumentException {
        final Error reason;

        InvalidRequest(Error reason) {
            super(reason.name());
            this.reason = reason;
        }
    }

    static MajiroLaunchRequest parse(Function<String, Object> read, Predicate<String> has,
                                     Consumer<String> warn) {
        boolean standard = false;
        for (String key : new String[]{"PROTOCOL_VERSION", "ENGINE", "GAME_ID", "GAME_NAME",
                "GAME_DIR", "SETTINGS_JSON", "LOCALE"}) {
            standard |= has.test(PREFIX + key);
        }
        if (!standard) {
            String dir = directory(read.apply(LEGACY_PREFIX + "GAME_DIR"));
            return new MajiroLaunchRequest(dir, "", "", "", "{}",
                    optionalString(read, LEGACY_PREFIX + "LANGUAGE", warn),
                    optionalString(read, LEGACY_PREFIX + "PROFILE", warn),
                    legacyKey(read.apply(LEGACY_PREFIX + "GAME_KEY")));
        }

        Object version = read.apply(PREFIX + "PROTOCOL_VERSION");
        if (!(version instanceof Integer) || (Integer) version < 1) {
            throw new InvalidRequest(Error.INVALID_VERSION);
        }
        if ((Integer) version > 1) {
            throw new InvalidRequest(Error.UPDATE_REQUIRED);
        }
        if (!"majiro".equals(read.apply(PREFIX + "ENGINE"))) {
            throw new InvalidRequest(Error.WRONG_ENGINE);
        }
        String dir = directory(read.apply(PREFIX + "GAME_DIR"));
        String name = optionalString(read, PREFIX + "GAME_NAME", warn);
        if (name.length() > 200) {
            warn.accept("Ignoring overlong GAME_NAME");
            name = "";
        }
        return new MajiroLaunchRequest(dir, optionalString(read, PREFIX + "GAME_ID", warn), name,
                optionalString(read, PREFIX + "LOCALE", warn),
                optionalString(read, PREFIX + "SETTINGS_JSON", warn), "", "", null);
    }

    private static String directory(Object value) {
        if (!(value instanceof String) || ((String) value).trim().isEmpty()) {
            throw new InvalidRequest(Error.MISSING_DIRECTORY);
        }
        return (String) value;
    }

    private static String legacyKey(Object value) {
        // The existing identity check must reject any supplied value other than the derived key.
        if (value == null) return null;
        return value instanceof String ? (String) value : "";
    }

    private static String optionalString(Function<String, Object> read, String key, Consumer<String> warn) {
        Object value = read.apply(key);
        if (value instanceof String) return (String) value;
        if (value != null) warn.accept("Ignoring non-string " + key);
        return "";
    }
}

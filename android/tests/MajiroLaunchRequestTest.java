package com.tyranor.next.majiro;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

import static com.tyranor.next.majiro.MajiroLaunchRequest.LEGACY_PREFIX;
import static com.tyranor.next.majiro.MajiroLaunchRequest.PREFIX;

public final class MajiroLaunchRequestTest {
    private static final String DIRECTORY = "/storage/emulated/0/games/sample";

    public static void main(String[] args) {
        Map<String, Object> extras = new HashMap<>(Map.of(
                PREFIX + "PROTOCOL_VERSION", 1,
                PREFIX + "ENGINE", "majiro",
                PREFIX + "GAME_ID", "content://example/game",
                PREFIX + "GAME_NAME", "Sample",
                PREFIX + "GAME_DIR", DIRECTORY,
                PREFIX + "SETTINGS_JSON", "{\"gameLanguage\":\"zh-CN\",\"textSpeed\":100}",
                PREFIX + "LOCALE", "ja",
                LEGACY_PREFIX + "GAME_DIR", "/ignored",
                LEGACY_PREFIX + "LANGUAGE", "ja",
                LEGACY_PREFIX + "GAME_KEY", "ignored"));
        extras.put(LEGACY_PREFIX + "PROFILE", "ignored");
        extras.put(LEGACY_PREFIX + "TITLE", "ignored");
        List<String> warnings = new ArrayList<>();
        MajiroLaunchRequest request = parse(extras, warnings);
        equal(DIRECTORY, request.gameDir);
        equal("content://example/game", request.gameId);
        equal("Sample", request.gameName);
        equal("ja", request.locale);
        equal("{\"gameLanguage\":\"zh-CN\",\"textSpeed\":100}", request.settingsJson);
        equal("", request.legacyLanguage);
        equal("", request.legacyProfile);
        equal(null, request.legacyKey);
        equal(0, warnings.size());

        extras.remove(PREFIX + "SETTINGS_JSON");
        equal("", parse(extras, warnings).settingsJson);
        extras.put(PREFIX + "SETTINGS_JSON", 42);
        equal("", parse(extras, warnings).settingsJson);
        equal(1, warnings.size());
        extras.put(PREFIX + "SETTINGS_JSON", "{}");
        extras.put(PREFIX + "GAME_NAME", repeat('n', 201));
        warnings.clear();
        equal("", parse(extras, warnings).gameName);
        equal(1, warnings.size());
        extras.put(PREFIX + "GAME_NAME", repeat('n', 200));
        equal(200, parse(extras, warnings).gameName.length());
        extras.put(PREFIX + "GAME_NAME", "Sample");
        extras.put(PREFIX + "GAME_DIR", 42);
        rejects(extras, MajiroLaunchRequest.Error.MISSING_DIRECTORY);
        extras.put(PREFIX + "GAME_DIR", DIRECTORY);
        extras.put(PREFIX + "ENGINE", "minori");
        rejects(extras, MajiroLaunchRequest.Error.WRONG_ENGINE);
        extras.put(PREFIX + "ENGINE", "majiro");
        extras.put(PREFIX + "PROTOCOL_VERSION", 2);
        rejects(extras, MajiroLaunchRequest.Error.UPDATE_REQUIRED);
        extras.put(PREFIX + "PROTOCOL_VERSION", "1");
        rejects(extras, MajiroLaunchRequest.Error.INVALID_VERSION);
        extras.put(PREFIX + "PROTOCOL_VERSION", 0);
        rejects(extras, MajiroLaunchRequest.Error.INVALID_VERSION);
        extras.remove(PREFIX + "PROTOCOL_VERSION");
        rejects(extras, MajiroLaunchRequest.Error.INVALID_VERSION);

        Map<String, Object> legacy = new HashMap<>(Map.of(
                LEGACY_PREFIX + "GAME_DIR", DIRECTORY,
                LEGACY_PREFIX + "LANGUAGE", "ja",
                LEGACY_PREFIX + "PROFILE", "auto",
                LEGACY_PREFIX + "GAME_KEY", "legacy-key"));
        legacy.put(LEGACY_PREFIX + "TITLE", "ignored");
        legacy.put(PREFIX + "FUTURE_FIELD", 1);
        request = parse(legacy, warnings);
        equal(DIRECTORY, request.gameDir);
        equal("ja", request.legacyLanguage);
        equal("auto", request.legacyProfile);
        equal("legacy-key", request.legacyKey);
        equal("{}", request.settingsJson);

        legacy.put(LEGACY_PREFIX + "GAME_KEY", 42);
        equal("", parse(legacy, warnings).legacyKey);
        legacy.remove(LEGACY_PREFIX + "GAME_KEY");
        equal(null, parse(legacy, warnings).legacyKey);

        String running = MajiroRunningGame.fingerprint(DIRECTORY, "mjo-af5a92930e06", "", "{\"textSpeed\":1}");
        equal(MajiroRunningGame.Action.START, MajiroRunningGame.decide(false, running, running));
        equal(MajiroRunningGame.Action.RESUME, MajiroRunningGame.decide(true, running, running));
        equal(MajiroRunningGame.Action.RESTART, MajiroRunningGame.decide(true, null, running));
        for (String changed : new String[] {
                MajiroRunningGame.fingerprint(DIRECTORY + "2", "mjo-af5a92930e06", "", "{\"textSpeed\":1}"),
                MajiroRunningGame.fingerprint(DIRECTORY, "other", "", "{\"textSpeed\":1}"),
                MajiroRunningGame.fingerprint(DIRECTORY, "mjo-af5a92930e06", "ja", "{\"textSpeed\":1}"),
                MajiroRunningGame.fingerprint(DIRECTORY, "mjo-af5a92930e06", "", "{\"textSpeed\":2}")}) {
            equal(MajiroRunningGame.Action.RESTART, MajiroRunningGame.decide(true, running, changed));
        }
        System.out.println("MajiroLaunchRequestTest: complete, partial, invalid, legacy and relaunch cases passed");
    }

    private static MajiroLaunchRequest parse(Map<String, Object> extras, List<String> warnings) {
        return MajiroLaunchRequest.parse(extras::get, extras::containsKey, warnings::add);
    }

    private static void rejects(Map<String, Object> extras, MajiroLaunchRequest.Error expected) {
        try {
            parse(extras, new ArrayList<>());
            throw new AssertionError("Expected " + expected);
        } catch (MajiroLaunchRequest.InvalidRequest error) {
            equal(expected, error.reason);
        }
    }

    private static String repeat(char c, int count) {
        StringBuilder text = new StringBuilder(count);
        for (int i = 0; i < count; i++) text.append(c);
        return text.toString();
    }

    private static void equal(Object expected, Object actual) {
        if (!java.util.Objects.equals(expected, actual)) {
            throw new AssertionError("Expected " + expected + ", got " + actual);
        }
    }
}

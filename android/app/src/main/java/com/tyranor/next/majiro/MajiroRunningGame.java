package com.tyranor.next.majiro;

/** How a launch request relates to the game process that may still be running. */
public final class MajiroRunningGame {
    private MajiroRunningGame() {}

    public enum Action {
        /** No game process: start one, discarding any task record left by a dead process. */
        START,
        /** The same request again: bring the running game to the front. */
        RESUME,
        /** Directory, language or settings changed: end the game process, then start. */
        RESTART
    }

    /** The values the game process only reads while starting. NUL cannot occur in any of them. */
    public static String fingerprint(String gameDir, String profile, String legacyLanguage, String settingsJson) {
        return String.join("\0", gameDir, profile, legacyLanguage, settingsJson);
    }

    /** {@code running} is the fingerprint of the last start, or null if it is unknown. */
    public static Action decide(boolean processAlive, String running, String requested) {
        if (!processAlive) return Action.START;
        return requested.equals(running) ? Action.RESUME : Action.RESTART;
    }
}

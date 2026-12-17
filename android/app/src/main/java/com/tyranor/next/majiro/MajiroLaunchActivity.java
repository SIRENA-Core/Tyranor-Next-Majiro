package com.tyranor.next.majiro;

import android.app.Activity;
import android.app.ActivityManager;
import android.app.AlertDialog;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.os.Environment;
import android.os.Handler;
import android.os.Looper;
import android.provider.Settings;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.MessageDigest;
import java.util.Locale;

/** The only public entry point. Game data stays in the directory provided by TYN. */
public final class MajiroLaunchActivity extends Activity {
    private static final String TAG = "TYN-Majiro";
    private static final String RUN_ACTION = "com.tyranor.next.majiro.action.RUN";
    private boolean requestedPermission;
    @Override public void onCreate(Bundle state) { super.onCreate(state); launch(); }
    @Override public void onResume() { super.onResume(); if (requestedPermission) { requestedPermission=false; launch(); } }
    private void launch() {
        Context ui = this;
        String gameName = "";
        try {
            Bundle extras = getIntent().getExtras();
            if (extras == null) extras = new Bundle();
            Object locale = extras.get(MajiroLaunchRequest.PREFIX + "LOCALE");
            ui = MajiroHostUi.localized(this, locale instanceof String ? (String) locale : "");
            if (!RUN_ACTION.equals(getIntent().getAction())) {
                throw new IllegalArgumentException(ui.getString(R.string.launch_from_tyn));
            }
            MajiroLaunchRequest request = MajiroLaunchRequest.parse(extras::get, extras::containsKey,
                    message -> android.util.Log.w(TAG, message));
            gameName = request.gameName;
            if (!request.gameId.isEmpty()) {
                android.util.Log.d(TAG, "TYN game ID hash=" + Integer.toHexString(request.gameId.hashCode()));
            }
            File root = new File(request.gameDir).getCanonicalFile();
            String path=root.getPath();
            if (!path.startsWith("/storage/") || (path + "/").contains("/Android/data/")
                    || (path + "/").contains("/Android/obb/")) {
                throw new IllegalArgumentException(ui.getString(R.string.shared_storage_required));
            }
            if (!Environment.isExternalStorageManager()) {
                AlertDialog.Builder dialog = new AlertDialog.Builder(ui).setMessage(R.string.storage_permission)
                        .setPositiveButton(R.string.open_settings,(d,w)->{
                    requestedPermission=true;
                    startActivity(new Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:"+getPackageName())));
                }).setNegativeButton(android.R.string.cancel,(d,w)->finish());
                if (!gameName.isEmpty()) dialog.setTitle(gameName);
                dialog.show();
                return;
            }
            if (!root.isDirectory() || !hasMajiroData(root)) {
                throw new IllegalArgumentException(ui.getString(R.string.unreadable_directory));
            }
            // Fail in the launcher's normal error UI rather than crashing NativeActivity.
            System.loadLibrary("c++_shared");
            System.loadLibrary("majiro");
            // An absent, empty, or "auto" PROFILE is derived from the top-level archives so a
            // game keeps the same GAME_KEY without configuration. An explicit profile is only
            // checked for its shape: the native layer decides what it can read.
            String profile=MajiroProfile.resolve(request.legacyProfile,root);
            byte[] digest=MessageDigest.getInstance("SHA-256").digest((profile+"\0"+path).getBytes(StandardCharsets.UTF_8));
            StringBuilder key=new StringBuilder(); for(int i=0;i<12;i++) key.append(String.format(Locale.ROOT,"%02x",digest[i]&255));
            if(request.legacyKey!=null && !request.legacyKey.equals(key.toString())) {
                throw new IllegalArgumentException(ui.getString(R.string.key_mismatch));
            }
            File save;
            try {
                save = MajiroSaveDir.resolveAndPrepare(root, MajiroSaveDir.DEFAULT_DIR_NAME);
            } catch (MajiroSaveDir.SaveDirException e) {
                int msgRes;
                switch (e.kind) {
                    case NOT_WRITABLE:
                        msgRes = R.string.save_dir_unwritable;
                        break;
                    case SYMLINK_ESCAPE:
                        msgRes = R.string.save_dir_escape;
                        break;
                    default:
                        msgRes = R.string.save_dir_failed;
                        break;
                }
                throw new IllegalStateException(ui.getString(msgRes), e);
            }
            File legacyDir = new File(getFilesDir(), "games/" + key + "/userdata");
            File markerFile = new File(getFilesDir(), "games/" + key + "/" + MajiroSaveDir.MIGRATION_MARKER);
            MajiroSaveDir.MigrationResult migration =
                    MajiroSaveDir.migrateLegacyIfNeeded(legacyDir, markerFile, save);
            if (migration.failed > 0) {
                android.util.Log.e(TAG, "legacy save migration partially failed: copied=" + migration.copied
                        + " skipped=" + migration.skipped
                        + " failed=" + migration.failed);
                throw new IllegalStateException(ui.getString(R.string.save_migration_failed));
            }
            if (migration.copied > 0) {
                android.util.Log.i(TAG, "legacy save migration: copied=" + migration.copied
                        + " skipped=" + migration.skipped
                        + " marker=" + migration.markerWritten);
            }
            File sidecarDir = new File(getFilesDir(), "save-text-sidecars");
            File scFont = ensureBundledFont(ui, "fonts/NotoSansSC-Regular.ttf", "NotoSansSC-Regular-v1.ttf");
            File jpFont = ensureBundledFont(ui, "fonts/NotoSansJP-Regular.ttf", "NotoSansJP-Regular-v1.ttf");
            Intent game=new Intent(this,MajiroActivity.class);
            game.putExtra("gameDir",path); game.putExtra("saveDir",save.getPath());
            game.putExtra("sidecarDir",sidecarDir.getPath());
            game.putExtra("gameProfile",profile);
            game.putExtra("language",request.legacyLanguage);
            game.putExtra("settingsJson",request.settingsJson);
            game.putExtra("hostLocale",request.locale);
            game.putExtra("fontPath",scFont.getPath());
            game.putExtra("jpFontPath",jpFont.getPath());
            startGame(game, MajiroRunningGame.fingerprint(
                    path, profile, request.legacyLanguage, request.settingsJson));
        } catch(Exception | LinkageError e) {
            android.util.Log.e(TAG, "启动请求失败", e);
            String message = e instanceof MajiroLaunchRequest.InvalidRequest
                    ? ui.getString(MajiroHostUi.message(((MajiroLaunchRequest.InvalidRequest) e).reason))
                    : e.getMessage();
            if (!gameName.isEmpty()) message = gameName + "\n\n" + message;
            new AlertDialog.Builder(ui).setTitle(R.string.launch_failed).setMessage(message)
                    .setPositiveButton(R.string.return_to_tyn,(d,w)->finish())
                    .setOnCancelListener(d->finish()).show();
        }
    }

    /**
     * 将 APK 内置字体解压到宿主私有目录（按版本号文件名校验，覆盖升级新增字体时自动补装）。
     */
    private File ensureBundledFont(Context ui, String assetPath, String targetName)
            throws java.io.IOException {
        File target = new File(getFilesDir(), targetName);
        if (target.isFile() && target.length() > 0) {
            return target;
        }
        File temporary = new File(getFilesDir(), targetName + ".tmp");
        try (java.io.InputStream in = getAssets().open(assetPath);
             java.io.OutputStream out = new java.io.FileOutputStream(temporary)) {
            byte[] buffer = new byte[16384];
            int count;
            while ((count = in.read(buffer)) != -1) {
                out.write(buffer, 0, count);
            }
        }
        if (target.exists() && !target.delete()) {
            temporary.delete();
            throw new java.io.IOException(ui.getString(R.string.font_install_failed));
        }
        if (!temporary.renameTo(target)) {
            temporary.delete();
            throw new java.io.IOException(ui.getString(R.string.font_install_failed));
        }
        return target;
    }

    /** A Majiro game directory holds a readable top-level .arc file or start.mjo. */
    static boolean hasMajiroData(File root) {
        File[] entries = root.listFiles();
        if (entries == null) return false;
        for (File entry : entries) {
            if (entry == null || !entry.isFile() || !entry.canRead()) continue;
            String lower = entry.getName().toLowerCase(Locale.ROOT);
            if (lower.endsWith(".arc") || lower.equals("start.mjo")) return true;
        }
        return false;
    }

    /**
     * The game process reads its parameters only while starting, so a changed request needs a new
     * process. Saves and settings are written as they change.
     */
    private void startGame(Intent game, String fingerprint) {
        File record = new File(getFilesDir(), "running-launch");
        int pid = gamePid();
        MajiroRunningGame.Action action = MajiroRunningGame.decide(pid != 0, read(record), fingerprint);
        android.util.Log.i(TAG, "launch action=" + action);
        if (action == MajiroRunningGame.Action.RESUME) {
            // MajiroActivity is singleTask: this only brings its task forward.
            startActivity(game.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            finish();
            return;
        }
        try {
            Files.write(record.toPath(), fingerprint.getBytes(StandardCharsets.UTF_8));
        } catch (java.io.IOException e) {
            // The next launch cannot compare and restarts the game, which is the safe direction.
            android.util.Log.w(TAG, "无法记录本次启动参数", e);
            record.delete();
        }
        // A task left by a dead process would otherwise be recreated with its old extras.
        game.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TASK);
        if (action == MajiroRunningGame.Action.RESTART) android.os.Process.killProcess(pid);
        startWhenGone(game, pid, 100);
    }

    /** Starting before the system has noticed the death could hand the intent to the old process. */
    private void startWhenGone(Intent game, int pid, int attempts) {
        if (isFinishing() || isDestroyed()) return;
        if (pid != 0 && attempts > 0 && gamePid() == pid) {
            new Handler(Looper.getMainLooper()).postDelayed(() -> startWhenGone(game, pid, attempts - 1), 30);
            return;
        }
        startActivity(game);
        finish();
    }

    private int gamePid() {
        java.util.List<ActivityManager.RunningAppProcessInfo> processes =
                ((ActivityManager) getSystemService(ACTIVITY_SERVICE)).getRunningAppProcesses();
        if (processes != null) {
            for (ActivityManager.RunningAppProcessInfo process : processes) {
                if ((getPackageName() + ":game").equals(process.processName)) return process.pid;
            }
        }
        return 0;
    }

    private static String read(File file) {
        try {
            return new String(Files.readAllBytes(file.toPath()), StandardCharsets.UTF_8);
        } catch (java.io.IOException e) {
            return null;
        }
    }
}

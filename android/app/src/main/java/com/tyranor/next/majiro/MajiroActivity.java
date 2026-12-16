package com.tyranor.next.majiro;

import android.app.NativeActivity;
import android.app.AlertDialog;
import android.content.Context;
import android.os.Bundle;
import android.view.WindowManager;

public final class MajiroActivity extends NativeActivity {
    // Read by the native thread after NativeActivity.onCreate starts it.
    public String gameDir, saveDir, language, fontPath, gameProfile, settingsJson;
    private Context hostUi;
    private volatile int back;
    @Override public void onCreate(Bundle state) {
        gameDir=getIntent().getStringExtra("gameDir"); saveDir=getIntent().getStringExtra("saveDir");
        language=getIntent().getStringExtra("language"); if(language==null) language="auto";
        fontPath=getIntent().getStringExtra("fontPath");
        gameProfile=getIntent().getStringExtra("gameProfile"); if(gameProfile==null) gameProfile="auto";
        settingsJson=getIntent().getStringExtra("settingsJson"); if(settingsJson==null) settingsJson="{}";
        hostUi=MajiroHostUi.localized(this, getIntent().getStringExtra("hostLocale"));
        System.loadLibrary("c++_shared");
        getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        super.onCreate(state);
    }
    private static native void nativeOnBack();
    private void notifyNativeBack() {
        try {
            nativeOnBack();
        } catch (UnsatisfiedLinkError ignored) {
            // Native library not loaded yet; consumeBack() will still drain when ready.
        }
    }
    @Override public void onBackPressed() { back=1; notifyNativeBack(); }
    @Override public boolean dispatchKeyEvent(android.view.KeyEvent event) {
        if (event.getKeyCode()==android.view.KeyEvent.KEYCODE_BACK || event.getKeyCode()==android.view.KeyEvent.KEYCODE_MENU) {
            if (event.getAction()==android.view.KeyEvent.ACTION_UP) { back=1; notifyNativeBack(); }
            return true;
        }
        return super.dispatchKeyEvent(event);
    }
    public synchronized int consumeBack() {int value=back; back=0; return value;}
    public String formatSaveTime(long millis) {
        return new java.text.SimpleDateFormat("yy/MM/dd HH:mm:ss", java.util.Locale.ROOT)
                .format(new java.util.Date(millis));
    }
    public void showError(String message) {
        runOnUiThread(() -> {
            if (isFinishing() || isDestroyed()) return;
            new AlertDialog.Builder(hostUi)
                    .setTitle(R.string.engine_error)
                    .setMessage(message)
                    .setPositiveButton(R.string.return_to_tyn, (d, w) -> finish())
                    .setOnCancelListener(d -> finish())
                    .show();
        });
    }
    @Override protected void onDestroy() {super.onDestroy(); android.os.Process.killProcess(android.os.Process.myPid());}
}

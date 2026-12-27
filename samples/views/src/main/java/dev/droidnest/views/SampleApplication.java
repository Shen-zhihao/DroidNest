package dev.droidnest.views;

import android.app.Application;

public final class SampleApplication extends Application {
    @Override
    public void onCreate() {
        super.onCreate();
        getSharedPreferences("startup", MODE_PRIVATE)
            .edit()
            .putString("package", getPackageName())
            .putBoolean("ready", true)
            .apply();
    }
}

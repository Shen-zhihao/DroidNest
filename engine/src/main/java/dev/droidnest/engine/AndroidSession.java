package dev.droidnest.engine;

import android.app.Activity;
import org.robolectric.android.controller.ActivityController;
import android.app.Application;
import android.content.ContentProvider;
import android.content.pm.PackageManager;
import java.util.Arrays;
import java.util.Comparator;
import androidx.test.runner.lifecycle.ApplicationLifecycleMonitorRegistry;
import androidx.test.runner.lifecycle.ApplicationStage;
import androidx.test.runner.lifecycle.ApplicationLifecycleCallback;
import net.dongliu.apk.parser.ApkFile;
import org.junit.Test;
import org.junit.runner.JUnitCore;
import org.junit.runner.RunWith;
import org.junit.runners.model.InitializationError;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.shadows.ShadowLooper;
import org.robolectric.annotation.Config;
import org.robolectric.annotation.GraphicsMode;
import org.robolectric.annotation.LooperMode;
import org.robolectric.annotation.experimental.LazyApplication;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.TimeUnit;
import java.util.Properties;

@RunWith(AndroidSession.Runner.class)
@Config(sdk = 35, shadows = {WindowActivity.class, VideoTexture.class, VideoTexture.Output.class,
        VideoTexture.Stream.class, VideoCodec.class}, qualifiers = "zh-rCN-w400dp-h760dp-normal-notlong-port-mdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@LooperMode(LooperMode.Mode.PAUSED)
@LazyApplication(LazyApplication.LazyLoad.ON)
public class AndroidSession {
    public static final class Runner extends RobolectricTestRunner {
        public Runner(Class<?> type) throws InitializationError {
            super(type);
        }

        @Override
        protected Properties getBuildSystemApiProperties() {
            Properties config = new Properties();
            config.setProperty("android_resource_apk", archive().toUri().toString());
            config.setProperty("android_merged_manifest", Path.of("manifest.xml").toUri().toString());
            return config;
        }
    }

    public static String start(Path apk, String application, String launcher) throws Exception {
        return start(apk, application, launcher, AndroidSession.class);
    }

    protected void onActivity(FramePump pump) throws Exception {}

    protected static String start(Path apk, String application, String launcher,
                                  Class<? extends AndroidSession> session) throws Exception {
        try (ApkFile file = new ApkFile(apk.toFile())) {
            Files.writeString(Path.of("manifest.xml"), file.getManifestXml());
        }
        System.setProperty("droidnest.apk", apk.toString());
        System.setProperty("droidnest.application", application);
        System.setProperty("droidnest.launcher", launcher);
        System.clearProperty("droidnest.startup");
        var result = JUnitCore.runClasses(session);
        if (!result.wasSuccessful() || result.getRunCount() != 1) {
            for (var failure : result.getFailures()) failure.getException().printStackTrace();
            throw new IllegalStateException("Android session did not complete");
        }
        return System.getProperty("droidnest.startup");
    }

    private static Path archive() {
        return Path.of(System.getProperty("droidnest.apk"));
    }

    private int providers;
    private boolean created;
    private final ApplicationLifecycleCallback callback = this::lifecycle;

    private void lifecycle(Application app, ApplicationStage stage) {
        if (stage == ApplicationStage.CREATED) {
            created = true;
            return;
        }
        if (stage != ApplicationStage.PRE_ON_CREATE) return;
        try {
            var info = app.getPackageManager().getPackageInfo(app.getPackageName(),
                    PackageManager.GET_PROVIDERS | PackageManager.GET_META_DATA);
            if (info.providers == null) return;
            String process = app.getApplicationInfo().processName;
            if (process == null) process = app.getPackageName();
            Arrays.sort(info.providers, Comparator.comparingInt(provider -> -provider.initOrder));
            for (var provider : info.providers) {
                if (!provider.enabled || (provider.processName != null && !process.equals(provider.processName))) {
                    continue;
                }
                var type = Class.forName(provider.name).asSubclass(ContentProvider.class);
                Robolectric.buildContentProvider(type).create(provider);
                providers++;
            }
        } catch (Exception failure) {
            // The monitor catches RuntimeException in listeners. Provider failure
            // must stop initialization before calling Application.onCreate.
            throw new LinkageError("provider startup failed", failure);
        }
    }

    private void requireTranslatedClass(Class<?> type) throws Exception {
        var resource = type.getResource("/" + type.getName().replace('.', '/') + ".class");
        if (resource == null || !(resource.openConnection() instanceof java.net.JarURLConnection jar)
                || !Files.isSameFile(Path.of(jar.getJarFileURL().toURI()), Path.of("application.jar"))) {
            throw new LinkageError("class outside converted APK: " + type.getName());
        }
    }

    @Test
    public void session() throws Exception {
        org.robolectric.shadows.ShadowChoreographer.setPaused(true);
        org.robolectric.shadows.ShadowChoreographer.setFrameDelay(java.time.Duration.ofMillis(16));
        if (Boolean.getBoolean("droidnest.sessionKeys")) SessionKeys.install();
        VideoCodec.install();
        GuestBridge.open(archive());
        try {
            ApplicationLifecycleMonitorRegistry.getInstance().addLifecycleCallback(callback);
            Application app = RuntimeEnvironment.getApplication();
            if (!created || !app.getClass().getName().equals(System.getProperty("droidnest.application"))) {
                throw new IllegalStateException("Application " + app.getClass().getName() + " created=" + created + " providers=" + providers + " JNI=" + GuestBridge.calls());
            }
            requireTranslatedClass(app.getClass());
            requireTranslatedClass(Class.forName("app.airhand.android.core.Native", false, app.getClassLoader()));
            if (providers != 2 || !GuestBridge.loggedInitialization()) {
                throw new IllegalStateException("Application startup evidence incomplete");
            }
            String label = app.getString(app.getApplicationInfo().labelRes);
            String status = app.getClass().getName() + " providers=" + providers
                    + " guestCalls=" + GuestBridge.calls() + " logWrites=" + GuestBridge.logWrites()
                    + " label=" + label;
            var launcher = Class.forName(System.getProperty("droidnest.launcher")).asSubclass(Activity.class);
            requireTranslatedClass(launcher);
            var activity = Robolectric.buildActivity(launcher).setup();
            FramePump pump = null;
            try {
                ShadowLooper.idleMainLooper(500, TimeUnit.MILLISECONDS);
                if (activity.get().isFinishing() || activity.get().isDestroyed()) {
                    throw new IllegalStateException("launcher finished before display");
                }
                System.setProperty("droidnest.startup", status + " activity=" + launcher.getName());
                pump = new FramePump(activity);
                onActivity(pump);
            } finally {
                if (pump != null) pump.close();
                else activity.pause().stop().destroy();
            }
        } finally {
            GuestBridge.close();
        }
    }
}

package dev.droidnest.engine;

import android.app.Activity;
import org.robolectric.annotation.Implementation;
import org.robolectric.annotation.Implements;
import org.robolectric.shadows.ShadowActivity;

// Recreate at a frame boundary. Re-entering the paused looper from a
// Choreographer callback leaves the replacement decor unattached.
@Implements(Activity.class)
public final class WindowActivity extends ShadowActivity {
    private boolean recreateRequested;

    @Override
    @Implementation
    protected void recreate() {
        recreateRequested = true;
    }

    boolean recreateRequested() { return recreateRequested; }
}

package dev.droidnest.engine;

import android.app.Activity;
import org.robolectric.android.controller.ActivityController;
import java.io.BufferedReader;
import java.io.DataOutputStream;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;

// The parent asks for one frame at a time. stdout is reserved for binary
// packets. Guest diagnostics must not become part of the frame stream.
public final class SessionMain extends AndroidSession {
    public static void main(String[] args) {
        System.setProperty("droidnest.sessionKeys", "true");
        System.setOut(System.err);
        try {
            start(Path.of(args[0]), args[1], args[2], SessionMain.class);
        } catch (Throwable failure) {
            failure.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }

    @Override
    protected void onActivity(FramePump pump) throws Exception {
        var output = new DataOutputStream(new FileOutputStream(FileDescriptor.out));
        var input = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        int sequence = 0;
        int elapsed = 1800;
        while (true) {
            byte[] png = pump.frame(elapsed);
            if (sequence == 0 && !pump.hasLoginControls()) {
                throw new IllegalStateException("expected interactive login page");
            }
            output.writeInt(++sequence);
            output.writeInt(GuestBridge.calls());
            output.writeInt(png.length);
            output.write(png);
            output.flush();
            String line = input.readLine();
            if (line == null || line.equals("stop")) return;
            String[] command = line.split(" ");
            if (command.length == 3 && command[0].equals("tap")) {
                pump.tap(Integer.parseInt(command[1]), Integer.parseInt(command[2]));
                elapsed = 400;
            } else if (command.length == 2 && command[0].equals("key")) {
                pump.key(command[1]);
                elapsed = command[1].equals("escape") ? 450 : 220;
            } else if (line.equals("refresh")) {
                elapsed = Boolean.getBoolean("droidnest.relay") ? 100 : 500;
            } else {
                throw new IllegalArgumentException("invalid frame request");
            }
        }
    }
}

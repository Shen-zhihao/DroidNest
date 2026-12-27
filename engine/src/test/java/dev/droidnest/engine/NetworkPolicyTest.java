package dev.droidnest.engine;

import java.io.IOException;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.net.URL;
import javax.net.ssl.HttpsURLConnection;

// Exercise sandbox policy without contacting an application service.
public final class NetworkPolicyTest {
    public static void main(String[] args) throws Exception {
        for (int port : new int[]{21897, 443}) {
            try (var socket = new Socket()) {
                socket.connect(new InetSocketAddress("127.0.0.1", port), 1500);
                throw new AssertionError("unexpected loopback listener");
            } catch (IOException blocked) {
                boolean denied = blocked.getMessage().contains("permitted")
                        || blocked.getMessage().contains("denied");
                if (port == 443 && args[0].equals("web")) {
                    if (denied || !blocked.getMessage().contains("refused")) throw blocked;
                } else if (!denied) throw blocked;
            }
        }
        if (args[0].equals("web")) {
            URL url = java.net.URI.create("https://repo.maven.apache.org/maven2/org/robolectric/robolectric/4.16.1/robolectric-4.16.1.pom").toURL();
            var request = (HttpsURLConnection)url.openConnection();
            request.setRequestMethod("HEAD");
            request.setConnectTimeout(8000);
            request.setReadTimeout(8000);
            request.setInstanceFollowRedirects(false);
            try {
                if (request.getResponseCode() != 200) throw new AssertionError(request.getResponseCode());
            } finally {
                request.disconnect();
            }
        }
        System.out.println("network policy verified: " + args[0]);
    }
}

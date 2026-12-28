package dev.droidnest.engine;

import java.net.URI;
import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardOpenOption;
import java.util.zip.ZipFile;
import javax.net.ssl.HttpsURLConnection;

// Standalone test-only process. No guest classes are loaded and the only
// outbound operation is one public GET with no body, redirects or cookies.
public final class ChallengeProbe {
    public static void main(String[] args) throws Exception {
        try (var zip = new ZipFile(args[0])) {
            var dex = ByteBuffer.wrap(zip.getInputStream(zip.getEntry("classes.dex")).readAllBytes())
                    .order(ByteOrder.LITTLE_ENDIAN);
            String endpoint = RelayControllerTest.literal(dex, 10892);
            if (!endpoint.matches("[A-Za-z0-9.-]+:4433")) throw new AssertionError("unexpected endpoint");
            String host = endpoint.substring(0, endpoint.indexOf(':'));
            var uri = new URI("https", host, "/api/device-identity/nonce", null);
            var request = (HttpsURLConnection) uri.toURL().openConnection();
            request.setInstanceFollowRedirects(false);
            request.setConnectTimeout(5000);
            request.setReadTimeout(5000);
            request.setUseCaches(false);
            try {
                if (request.getResponseCode() != 200) throw new AssertionError("challenge rejected");
                try (var input = request.getInputStream()) {
                    byte[] response = input.readNBytes(2049);
                    if (response.length > 2048) throw new AssertionError("oversized challenge");
                    Files.write(Path.of("challenge.json"), response, StandardOpenOption.CREATE_NEW);
                }
            } finally {
                request.disconnect();
            }
        }
    }
}

package dev.droidnest.engine;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.net.URLConnection;
import java.net.URLStreamHandler;
import java.nio.charset.StandardCharsets;
import java.nio.file.Path;
import java.math.BigInteger;
import java.security.AlgorithmParameters;
import java.security.KeyFactory;
import java.security.Signature;
import java.security.cert.Certificate;
import java.security.spec.ECGenParameterSpec;
import java.security.spec.ECParameterSpec;
import java.security.spec.ECPoint;
import java.security.spec.ECPublicKeySpec;
import java.util.Base64;
import javax.net.ssl.HttpsURLConnection;
import org.json.JSONObject;

// Test classpath only. The optional live challenge is a fixed GET with no
// credentials. The form submission always remains in this process.
public final class LoginRequestTest extends AndroidSession {
    private volatile String challenge = "x".repeat(96);
    private boolean live;
    private static final String PHONE = "1".repeat(11);
    private static final String CODE = "2".repeat(6);
    private volatile int challenges;
    private volatile int submissions;
    private volatile boolean signed;

    public static void main(String[] args) throws Exception {
        System.setProperty("droidnest.sessionKeys", "true");
        try {
            start(Path.of(args[0]), "app.airhand.android.AirhandApp",
                    "app.airhand.android.ui.MainActivity", LoginRequestTest.class);
        } catch (Throwable failure) {
            failure.printStackTrace();
            System.exit(1);
        }
        System.exit(0);
    }

    @Override
    protected void onActivity(FramePump pump) throws Exception {
        live = Boolean.getBoolean("droidnest.liveChallenge");
        if (live) {
            Path reply = Path.of("challenge.json");
            try {
                challenge = new JSONObject(java.nio.file.Files.readString(reply)).getString("challenge");
                if (!challenge.matches("[A-Za-z0-9_-]{96}")) throw new AssertionError("invalid challenge");
            } catch (org.json.JSONException malformed) {
                throw new AssertionError("bad challenge response");
            } finally {
                java.nio.file.Files.deleteIfExists(reply);
            }
        }
        URL.setURLStreamHandlerFactory(protocol -> "https".equals(protocol) ? new URLStreamHandler() {
            protected URLConnection openConnection(URL url) { return new OfflineConnection(url); }
        } : null);
        pump.frame(2000);
        if (!pump.hasLoginControls()) throw new AssertionError("missing form");
        enter(pump, 330, PHONE);
        enter(pump, 411, CODE);
        pump.tap(200, 535);
        for (int i = 0; i < 40 && submissions == 0; i++) {
            pump.frame(100);
            Thread.sleep(30);
        }
        pump.frame(500);
        if (challenges != 1 || submissions != 1 || !signed) {
            throw new AssertionError("expected one signed submission, challenges=" + challenges
                    + " submissions=" + submissions);
        }
        System.out.println("login: verified original form signature, live challenge=" + live
                + ", local fixture returned 401");
    }

    private static void enter(FramePump pump, int y, String text) {
        pump.tap(106, y);
        pump.frame(200);
        for (char digit : text.toCharArray()) {
            pump.key(String.valueOf(digit));
            pump.frame(100);
        }
    }

    private boolean verify(String device, byte[] point, byte[] signature) throws Exception {
        if (point.length != 65 || point[0] != 4) return false;
        var curve = AlgorithmParameters.getInstance("EC", "SunEC");
        curve.init(new ECGenParameterSpec("secp256r1"));
        var coordinates = new ECPoint(new BigInteger(1, point, 1, 32), new BigInteger(1, point, 33, 32));
        var spec = new ECPublicKeySpec(coordinates, curve.getParameterSpec(ECParameterSpec.class));
        var verifier = Signature.getInstance("SHA256withECDSA", "SunEC");
        verifier.initVerify(KeyFactory.getInstance("EC", "SunEC").generatePublic(spec));
        String payload = String.join("\n", "likedesk/installation/v1", "login", device, PHONE, challenge);
        byte[] message = payload.getBytes(StandardCharsets.UTF_8);
        verifier.update(message);
        if (!verifier.verify(signature)) return false;
        message[message.length - 1] ^= 1;
        verifier.update(message);
        return !verifier.verify(signature);
    }

    private final class OfflineConnection extends HttpsURLConnection {
        private final ByteArrayOutputStream payload = new ByteArrayOutputStream();
        OfflineConnection(URL url) { super(url); }
        public void connect() {}
        public void disconnect() {}
        public boolean usingProxy() { return false; }
        public String getCipherSuite() { throw new UnsupportedOperationException(); }
        public Certificate[] getLocalCertificates() { return null; }
        public Certificate[] getServerCertificates() { throw new UnsupportedOperationException(); }
        public OutputStream getOutputStream() { return payload; }

        public int getResponseCode() {
            if (responseCode != -1) return responseCode;
            if (getInstanceFollowRedirects()) throw new AssertionError("redirects enabled");
            if (method.equals("GET") && url.getPath().endsWith("/api/device-identity/nonce")) {
                challenges++;
                return responseCode = HttpURLConnection.HTTP_OK;
            }
            if (method.equals("POST") && url.getPath().endsWith("/api/auth/login")) {
                try {
                    var body = new JSONObject(payload.toString(StandardCharsets.UTF_8));
                    var proof = body.getJSONObject("installation");
                    var decoder = Base64.getUrlDecoder();
                    signed = PHONE.equals(body.getString("phone")) && CODE.equals(body.getString("code"))
                            && !body.getString("device_id").isBlank()
                            && challenge.equals(proof.getString("challenge"))
                            && verify(body.getString("device_id"), decoder.decode(proof.getString("key")),
                                    decoder.decode(proof.getString("signature")));
                } catch (Exception malformed) {
                    signed = false;
                }
                submissions++;
                return responseCode = HttpURLConnection.HTTP_UNAUTHORIZED;
            }
            throw new AssertionError("unexpected offline request");
        }

        public InputStream getInputStream() {
            if (getResponseCode() != HTTP_OK) throw new AssertionError("unexpected response");
            String json = "{\"challenge\":\"" + challenge + "\"}";
            return new ByteArrayInputStream(json.getBytes(StandardCharsets.UTF_8));
        }

        public InputStream getErrorStream() {
            return new ByteArrayInputStream("{}".getBytes(StandardCharsets.UTF_8));
        }
    }
}

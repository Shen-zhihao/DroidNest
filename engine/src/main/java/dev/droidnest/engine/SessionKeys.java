package dev.droidnest.engine;

import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.net.UnixDomainSocketAddress;
import java.nio.channels.Channels;
import java.nio.channels.SocketChannel;
import java.io.IOException;
import java.io.InputStream;
import java.io.NotSerializableException;
import java.io.OutputStream;
import java.nio.ByteBuffer;
import java.security.InvalidAlgorithmParameterException;
import java.security.Key;
import java.security.KeyStore;
import java.security.KeyStoreException;
import java.security.KeyStoreSpi;
import java.security.Provider;
import java.security.ProviderException;
import java.security.SecureRandom;
import java.security.Security;
import java.security.cert.Certificate;
import java.security.spec.AlgorithmParameterSpec;
import java.util.Arrays;
import java.util.Collections;
import java.util.Date;
import java.util.Enumeration;
import java.util.HashMap;
import java.util.Map;
import javax.crypto.KeyGeneratorSpi;
import javax.crypto.SecretKey;

// A single worker owns these non-exportable handles. The other end of the
// socket and the backing keys are destroyed with the runtime session.
public final class SessionKeys extends Provider {
    private static DataInputStream input;
    private static DataOutputStream output;
    private static final Map<String, SessionKey> handles = new HashMap<>();

    private SessionKeys() {
        super("AndroidKeyStore", "1.0", "DroidNest session-only key handles");
        put("KeyStore.AndroidKeyStore", Store.class.getName());
        put("KeyGenerator.AES", Generator.class.getName());
        put("Cipher.AES/GCM/NoPadding", SessionCipher.class.getName());
        put("Cipher.AES/GCM/NoPadding SupportedKeyClasses", Handle.class.getName());
        put("KeyPairGenerator.EC", SessionSigning.Generator.class.getName());
        put("Signature.SHA256withECDSA", SessionSigning.class.getName());
        put("Signature.SHA256withECDSA SupportedKeyClasses", SessionSigning.SigningKey.class.getName());
    }

    public static void install() {
        if (Security.getProvider("AndroidKeyStore") != null) {
            throw new IllegalStateException("an AndroidKeyStore provider already exists");
        }
        try {
            var socket = SocketChannel.open(UnixDomainSocketAddress.of(
                    java.nio.file.Path.of(System.getProperty("java.io.tmpdir"), "dn.sock")));
            input = new DataInputStream(Channels.newInputStream(socket));
            output = new DataOutputStream(Channels.newOutputStream(socket));
        } catch (IOException error) {
            throw new ProviderException("session key channel unavailable", error);
        }
        // Do not change the default AES key generator for unrelated host code.
        Security.addProvider(new SessionKeys());
    }

    abstract static class SessionKey implements Key {
        final int id;
        final long created = System.currentTimeMillis();
        SessionKey(int id) { this.id = id; }
        public String getFormat() { return null; }
        public byte[] getEncoded() { return null; }
        protected final Object writeReplace() throws NotSerializableException {
            throw new NotSerializableException("session key");
        }
    }

    static final class Handle extends SessionKey implements SecretKey {
        Handle(int id) { super(id); }
        public String getAlgorithm() { return "AES"; }
    }

    static synchronized byte[] exchange(int operation, int id, byte[] iv, byte[] aad, byte[] body) {
        if (iv.length != 12 || aad.length > 1024 || body.length > (operation == 4 ? 65552 : 65536)) {
            throw new ProviderException("record outside session limits");
        }
        try {
            output.writeByte(operation);
            output.writeInt(id);
            output.writeInt(aad.length);
            output.writeInt(body.length);
            output.write(iv);
            output.write(aad);
            output.write(body);
            output.flush();
            int size = input.readInt();
            if (size == -1 && operation == 4) return null;
            int expected = switch (operation) {
                case 1 -> 4;
                case 2 -> 12;
                case 3 -> body.length + 16;
                case 4 -> body.length - 16;
                case 5, 6 -> 0;
                case 7 -> 4 + 65; // handle + uncompressed P-256 point
                case 8 -> size >= 8 && size <= 72 ? size : -1; // DER signature
                default -> throw new ProviderException("unknown key operation");
            };
            if (size < 0 || size != expected) throw new ProviderException("key operation rejected");
            byte[] result = new byte[size];
            input.readFully(result);
            return result;
        } catch (IOException error) {
            throw new ProviderException("session key service unavailable", error);
        }
    }

    private static void delete(String alias) {
        SessionKey old = handles.remove(alias);
        if (old != null) exchange(5, old.id, new byte[12], new byte[0], new byte[0]);
    }

    static void replace(String alias, SessionKey key) {
        synchronized (handles) {
            delete(alias);
            handles.put(alias, key);
        }
    }

    static boolean supportedPolicy(KeyGenParameterSpec requested) {
        return (requested.getKeySize() == -1 || requested.getKeySize() == 256)
                && !requested.isUserAuthenticationRequired() && !requested.isStrongBoxBacked()
                && !requested.isUserConfirmationRequired() && !requested.isUserPresenceRequired()
                && !requested.isUnlockedDeviceRequired() && requested.getAttestationChallenge() == null
                && requested.getKeyValidityStart() == null && requested.getKeyValidityForOriginationEnd() == null
                && requested.getKeyValidityForConsumptionEnd() == null && requested.getMaxUsageCount() == -1;
    }

    public static final class Generator extends KeyGeneratorSpi {
        private String alias;
        protected void engineInit(SecureRandom random) { throw new UnsupportedOperationException(); }
        protected void engineInit(int size, SecureRandom random) { throw new UnsupportedOperationException(); }
        protected void engineInit(AlgorithmParameterSpec spec, SecureRandom random)
                throws InvalidAlgorithmParameterException {
            alias = null;
            if (!(spec instanceof KeyGenParameterSpec requested)
                    || requested.getPurposes() != (KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                    || !Arrays.equals(requested.getBlockModes(), new String[]{"GCM"})
                    || !Arrays.equals(requested.getEncryptionPaddings(), new String[]{"NoPadding"})
                    || !supportedPolicy(requested)
                    || !requested.isRandomizedEncryptionRequired()) {
                throw new InvalidAlgorithmParameterException("unsupported session key policy");
            }
            alias = requested.getKeystoreAlias();
        }

        protected SecretKey engineGenerateKey() {
            if (alias == null) throw new IllegalStateException("missing key policy");
            synchronized (handles) {
                int id = ByteBuffer.wrap(exchange(1, 0, new byte[12], new byte[0], new byte[0])).getInt();
                Handle key = new Handle(id);
                replace(alias, key);
                return key;
            }
        }
    }

    public static final class Store extends KeyStoreSpi {
        public void engineLoad(InputStream source, char[] password) throws IOException {
            if (source != null || password != null) throw new IOException("cannot import a key store");
        }
        public void engineStore(OutputStream out, char[] password) throws IOException {
            throw new IOException("cannot export a session key store");
        }
        public Key engineGetKey(String alias, char[] password) {
            if (password != null) throw new UnsupportedOperationException();
            synchronized (handles) { return handles.get(alias); }
        }
        public void engineDeleteEntry(String alias) { synchronized (handles) { delete(alias); } }
        public KeyStore.Entry engineGetEntry(String alias, KeyStore.ProtectionParameter protection)
                throws KeyStoreException {
            if (protection != null) throw new KeyStoreException("unsupported key protection");
            synchronized (handles) {
                SessionKey entry = handles.get(alias);
                if (entry == null) return null;
                if (entry instanceof SessionSigning.SigningKey signing) {
                    return new KeyStore.PrivateKeyEntry(signing, new Certificate[]{signing.certificate});
                }
                return new KeyStore.SecretKeyEntry((Handle) entry);
            }
        }
        public boolean engineIsKeyEntry(String alias) { return engineContainsAlias(alias); }
        public boolean engineContainsAlias(String alias) { synchronized (handles) { return handles.containsKey(alias); } }
        public int engineSize() { synchronized (handles) { return handles.size(); } }
        public Enumeration<String> engineAliases() {
            synchronized (handles) { return Collections.enumeration(java.util.List.copyOf(handles.keySet())); }
        }
        public Date engineGetCreationDate(String alias) {
            SessionKey key = (SessionKey) engineGetKey(alias, null);
            return key == null ? null : new Date(key.created);
        }
        public Certificate engineGetCertificate(String alias) {
            return engineGetKey(alias, null) instanceof SessionSigning.SigningKey key ? key.certificate : null;
        }
        public Certificate[] engineGetCertificateChain(String alias) {
            Certificate certificate = engineGetCertificate(alias);
            return certificate == null ? null : new Certificate[]{certificate};
        }
        public boolean engineIsCertificateEntry(String alias) { return false; }
        public String engineGetCertificateAlias(Certificate certificate) {
            synchronized (handles) {
                for (var entry : handles.entrySet()) {
                    if (entry.getValue() instanceof SessionSigning.SigningKey key
                            && key.certificate.equals(certificate)) return entry.getKey();
                }
                return null;
            }
        }
        public void engineSetCertificateEntry(String alias, Certificate value) throws KeyStoreException {
            throw new KeyStoreException("imports disabled");
        }
        public void engineSetKeyEntry(String alias, Key key, char[] password, Certificate[] chain)
                throws KeyStoreException { throw new KeyStoreException("imports disabled"); }
        public void engineSetKeyEntry(String alias, byte[] key, Certificate[] chain)
                throws KeyStoreException { throw new KeyStoreException("imports disabled"); }
    }
}

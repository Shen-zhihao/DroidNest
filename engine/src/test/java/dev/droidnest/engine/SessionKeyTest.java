package dev.droidnest.engine;

import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;

import org.junit.Test;
import org.junit.runner.JUnitCore;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.annotation.Config;

import java.nio.charset.StandardCharsets;
import java.security.KeyStore;
import java.security.KeyPairGenerator;
import java.security.Signature;
import java.security.ProviderException;
import java.security.interfaces.ECPublicKey;
import java.security.spec.ECGenParameterSpec;
import java.util.Arrays;
import javax.crypto.AEADBadTagException;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.spec.GCMParameterSpec;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35)
public final class SessionKeyTest {
    public static void main(String[] ignored) {
        var result = JUnitCore.runClasses(SessionKeyTest.class);
        if (result.getRunCount() != 1 || !result.wasSuccessful()) {
            for (var failure : result.getFailures()) failure.getException().printStackTrace(System.out);
            System.exit(1);
        }
        System.out.println("session key: AES, EC signing, entry lookup and removal verified");
        System.exit(0);
    }

    @Test
    public void sessionKeys() throws Exception {
        SessionKeys.install();
        String provider = "AndroidKeyStore";
        String alias = "fixture";
        KeyStore store = KeyStore.getInstance(provider);
        store.load(null);
        if (store.containsAlias(alias)) throw new AssertionError("unexpected persisted handle");
        KeyGenerator generator = KeyGenerator.getInstance("AES", provider);
        generator.init(new KeyGenParameterSpec.Builder(alias,
                KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).build());
        var key = generator.generateKey();
        if (key.getEncoded() != null || key.getFormat() != null) throw new AssertionError("exportable key");
        byte[] value = "synthetic test data".getBytes(StandardCharsets.UTF_8);
        byte[] aad = "context".getBytes(StandardCharsets.UTF_8);
        Cipher write = Cipher.getInstance("AES/GCM/NoPadding");
        for (int i = 0; i < 64; i++) write.init(Cipher.ENCRYPT_MODE, key);
        byte[] iv = write.getIV();
        write.updateAAD(aad);
        byte[] encrypted = write.doFinal(value);
        if (iv.length != 12 || encrypted.length != value.length + 16) throw new AssertionError();
        for (boolean correct : new boolean[]{true, false}) {
            Cipher read = Cipher.getInstance("AES/GCM/NoPadding");
            read.init(Cipher.DECRYPT_MODE, store.getKey(alias, null), new GCMParameterSpec(128, iv));
            read.updateAAD(correct ? aad : new byte[]{1});
            try {
                byte[] decoded = read.doFinal(encrypted);
                if (!correct || !Arrays.equals(decoded, value)) throw new AssertionError("bad plaintext");
            } catch (AEADBadTagException rejected) {
                if (correct) throw rejected;
            }
        }
        store.deleteEntry(alias);
        if (store.getKey(alias, null) != null) throw new AssertionError("live key after removal");
        verifySigning(store, provider, alias);
    }

    private static void verifySigning(KeyStore store, String provider, String alias) throws Exception {
        var generator = KeyPairGenerator.getInstance("EC", provider);
        generator.initialize(new KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN)
                .setAlgorithmParameterSpec(new ECGenParameterSpec("secp256r1"))
                .setDigests(KeyProperties.DIGEST_SHA256).build());
        var pair = generator.generateKeyPair();
        KeyStore reopened = KeyStore.getInstance(provider);
        reopened.load(null);
        var entry = (KeyStore.PrivateKeyEntry) reopened.getEntry(alias, null);
        if (entry.getPrivateKey().getEncoded() != null
                || !(pair.getPublic() instanceof ECPublicKey pub)
                || !pub.equals(entry.getCertificate().getPublicKey())) {
            throw new AssertionError("invalid signing entry");
        }
        entry.getCertificate().verify(pub);
        var signature = Signature.getInstance("SHA256withECDSA");
        signature.initSign(entry.getPrivateKey());
        byte[] message = "session test".getBytes(StandardCharsets.UTF_8);
        signature.update(message);
        byte[] proof = signature.sign();
        var verifier = Signature.getInstance("SHA256withECDSA", "SunEC");
        verifier.initVerify(pub);
        verifier.update(message);
        if (!verifier.verify(proof)) throw new AssertionError("signature verification failed");
        verifier.update((byte) 1);
        if (verifier.verify(proof)) throw new AssertionError("wrong message verified");
        store.deleteEntry(alias);
        if (reopened.containsAlias(alias)) throw new AssertionError("deleted entry retained");
        try {
            signature.update(message);
            signature.sign();
            throw new AssertionError("deleted handle signed");
        } catch (ProviderException expected) {
            if (expected.getCause() != null) throw expected;
        }
        // A broken broker must not pass the revoked-handle check.
        var replacement = generator.generateKeyPair();
        signature.initSign(replacement.getPrivate());
        signature.update(message);
        byte[] replacementProof = signature.sign();
        verifier.initVerify(replacement.getPublic());
        verifier.update(message);
        if (!verifier.verify(replacementProof)) throw new AssertionError("replacement key failed");
        verifier.initVerify(pub);
        verifier.update(message);
        if (verifier.verify(replacementProof)) throw new AssertionError("old key reused");
        store.deleteEntry(alias);
    }
}

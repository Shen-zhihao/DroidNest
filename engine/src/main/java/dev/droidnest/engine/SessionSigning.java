package dev.droidnest.engine;

import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.nio.ByteBuffer;
import java.security.GeneralSecurityException;
import java.security.InvalidAlgorithmParameterException;
import java.security.InvalidKeyException;
import java.security.KeyFactory;
import java.security.KeyPair;
import java.security.KeyPairGeneratorSpi;
import java.security.PrivateKey;
import java.security.ProviderException;
import java.security.PublicKey;
import java.security.SecureRandom;
import java.security.SignatureException;
import java.security.SignatureSpi;
import java.security.cert.Certificate;
import java.security.cert.CertificateFactory;
import java.security.spec.AlgorithmParameterSpec;
import java.security.spec.ECGenParameterSpec;
import java.security.spec.X509EncodedKeySpec;
import java.util.Arrays;
import org.bouncycastle.asn1.DERBitString;
import org.bouncycastle.asn1.DERSequence;
import org.bouncycastle.asn1.x500.X500Name;
import org.bouncycastle.asn1.x509.AlgorithmIdentifier;
import org.bouncycastle.asn1.x509.SubjectPublicKeyInfo;
import org.bouncycastle.asn1.x509.Time;
import org.bouncycastle.asn1.x509.V3TBSCertificateGenerator;
import org.bouncycastle.asn1.x9.X9ObjectIdentifiers;

// Only the broker signs. A self-signed certificate lets Android callers read
// the public key from PrivateKeyEntry. It provides no hardware attestation.
public final class SessionSigning extends SignatureSpi {
    static final class SigningKey extends SessionKeys.SessionKey implements PrivateKey {
        final Certificate certificate;
        SigningKey(int id, Certificate certificate) {
            super(id);
            this.certificate = certificate;
        }
        public String getAlgorithm() { return "EC"; }
    }

    public static final class Generator extends KeyPairGeneratorSpi {
        private KeyGenParameterSpec spec;

        public void initialize(int size, SecureRandom random) {
            throw new UnsupportedOperationException("requires a key policy");
        }

        public void initialize(AlgorithmParameterSpec params, SecureRandom random)
                throws InvalidAlgorithmParameterException {
            spec = null;
            if (!(params instanceof KeyGenParameterSpec requested)
                    || requested.getPurposes() != KeyProperties.PURPOSE_SIGN
                    || !(requested.getAlgorithmParameterSpec() instanceof ECGenParameterSpec curve)
                    || !curve.getName().equals("secp256r1")
                    || !requested.isDigestsSpecified()
                    || !Arrays.equals(requested.getDigests(), new String[]{KeyProperties.DIGEST_SHA256})
                    || !SessionKeys.supportedPolicy(requested)) {
                throw new InvalidAlgorithmParameterException("unsupported signing policy");
            }
            spec = requested;
        }

        public KeyPair generateKeyPair() {
            if (spec == null) throw new IllegalStateException("missing key policy");
            byte[] reply = SessionKeys.exchange(7, 0, new byte[12], new byte[0], new byte[0]);
            int id = ByteBuffer.wrap(reply).getInt();
            try {
                var info = new SubjectPublicKeyInfo(new AlgorithmIdentifier(
                        X9ObjectIdentifiers.id_ecPublicKey, X9ObjectIdentifiers.prime256v1),
                        Arrays.copyOfRange(reply, 4, reply.length));
                var pub = KeyFactory.getInstance("EC", "SunEC")
                        .generatePublic(new X509EncodedKeySpec(info.getEncoded()));
                var key = new SigningKey(id, certificate(id, info));
                SessionKeys.replace(spec.getKeystoreAlias(), key);
                return new KeyPair(pub, key);
            } catch (GeneralSecurityException | IOException | RuntimeException failure) {
                SessionKeys.exchange(5, id, new byte[12], new byte[0], new byte[0]);
                throw new ProviderException("signing entry creation failed", failure);
            }
        }

        private Certificate certificate(int id, SubjectPublicKeyInfo info)
                throws IOException, GeneralSecurityException {
            var builder = new V3TBSCertificateGenerator();
            var subject = X500Name.getInstance(spec.getCertificateSubject().getEncoded());
            var algorithm = new AlgorithmIdentifier(X9ObjectIdentifiers.ecdsa_with_SHA256);
            builder.setSerialNumber(new org.bouncycastle.asn1.ASN1Integer(spec.getCertificateSerialNumber()));
            builder.setIssuer(subject);
            builder.setSubject(subject);
            builder.setStartDate(new Time(spec.getCertificateNotBefore()));
            builder.setEndDate(new Time(spec.getCertificateNotAfter()));
            builder.setSubjectPublicKeyInfo(info);
            builder.setSignature(algorithm);
            var body = builder.generateTBSCertificate();
            var signature = new DERBitString(sign(id, body.getEncoded("DER")));
            var encoded = new DERSequence(new org.bouncycastle.asn1.ASN1Encodable[]{
                    body, algorithm, signature}).getEncoded("DER");
            return CertificateFactory.getInstance("X.509")
                    .generateCertificate(new ByteArrayInputStream(encoded));
        }
    }

    private SigningKey key;
    private final ByteArrayOutputStream message = new ByteArrayOutputStream();

    private static byte[] sign(int id, byte[] bytes) {
        return SessionKeys.exchange(8, id, new byte[12], new byte[0], bytes);
    }

    protected void engineInitSign(PrivateKey supplied) throws InvalidKeyException {
        message.reset();
        key = null;
        if (!(supplied instanceof SigningKey signing)) throw new InvalidKeyException("wrong key");
        key = signing;
    }

    protected void engineInitVerify(PublicKey key) throws InvalidKeyException {
        throw new InvalidKeyException("signing only");
    }

    protected void engineUpdate(byte value) throws SignatureException {
        checkSize(1);
        message.write(value);
    }

    protected void engineUpdate(byte[] bytes, int offset, int length) throws SignatureException {
        checkSize(length);
        message.write(bytes, offset, length);
    }

    private void checkSize(int length) throws SignatureException {
        if (key == null || length < 0 || length > 65536 - message.size()) {
            key = null;
            message.reset();
            throw new SignatureException("invalid signing request");
        }
    }

    protected byte[] engineSign() throws SignatureException {
        checkSize(0);
        try {
            return sign(key.id, message.toByteArray());
        } finally {
            message.reset();
        }
    }

    protected boolean engineVerify(byte[] signature) { throw new UnsupportedOperationException(); }
    @Deprecated protected Object engineGetParameter(String name) { throw new UnsupportedOperationException(); }
    @Deprecated protected void engineSetParameter(String name, Object value) { throw new UnsupportedOperationException(); }
}

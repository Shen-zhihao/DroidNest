package dev.droidnest.engine;

import java.security.AlgorithmParameters;
import java.security.GeneralSecurityException;
import java.security.InvalidAlgorithmParameterException;
import java.security.InvalidKeyException;
import java.security.Key;
import java.security.ProviderException;
import java.security.SecureRandom;
import java.security.spec.AlgorithmParameterSpec;
import java.util.Arrays;
import javax.crypto.AEADBadTagException;
import javax.crypto.Cipher;
import javax.crypto.CipherSpi;
import javax.crypto.ShortBufferException;
import javax.crypto.spec.GCMParameterSpec;

// The verified application only needs single-part AES/GCM with explicit AAD.
public final class SessionCipher extends CipherSpi {
    private static final java.lang.ref.Cleaner cleaner = java.lang.ref.Cleaner.create();
    private java.lang.ref.Cleaner.Cleanable reserved;
    private record Reservation(int id, byte[] iv) implements Runnable {
        public void run() { SessionKeys.exchange(6, id, iv, new byte[0], new byte[0]); }
    }

    private SessionKeys.Handle key;
    private byte[] iv;
    private byte[] aad;
    private boolean encrypt;

    protected void engineSetMode(String mode) {
        if (!mode.equalsIgnoreCase("GCM")) throw new UnsupportedOperationException();
    }
    protected void engineSetPadding(String padding) {
        if (!padding.equalsIgnoreCase("NoPadding")) throw new UnsupportedOperationException();
    }
    protected int engineGetBlockSize() { return 16; }
    protected int engineGetOutputSize(int length) { return encrypt ? Math.addExact(length, 16) : Math.max(length - 16, 0); }
    protected byte[] engineGetIV() { return iv == null ? null : iv.clone(); }
    protected AlgorithmParameters engineGetParameters() {
        if (iv == null) return null;
        try {
            var parameters = AlgorithmParameters.getInstance("GCM");
            parameters.init(new GCMParameterSpec(128, iv));
            return parameters;
        } catch (GeneralSecurityException error) {
            throw new ProviderException(error);
        }
    }
    protected void engineInit(int mode, Key supplied, SecureRandom random) throws InvalidKeyException {
        try {
            engineInit(mode, supplied, (AlgorithmParameterSpec) null, random);
        } catch (InvalidAlgorithmParameterException error) {
            throw new InvalidKeyException(error);
        }
    }
    protected void engineInit(int mode, Key supplied, AlgorithmParameters params, SecureRandom random)
            throws InvalidKeyException, InvalidAlgorithmParameterException {
        try {
            engineInit(mode, supplied, params == null ? null : params.getParameterSpec(GCMParameterSpec.class), random);
        } catch (java.security.spec.InvalidParameterSpecException error) {
            throw new InvalidAlgorithmParameterException(error);
        }
    }
    protected void engineInit(int mode, Key supplied, AlgorithmParameterSpec params, SecureRandom random)
            throws InvalidKeyException, InvalidAlgorithmParameterException {
        if (reserved != null) {
            reserved.clean();
            reserved = null;
        }
        key = null;
        aad = new byte[0];
        if (!(supplied instanceof SessionKeys.Handle handle)) throw new InvalidKeyException();
        encrypt = mode == Cipher.ENCRYPT_MODE;
        if (encrypt && params == null) {
            iv = SessionKeys.exchange(2, handle.id, new byte[12], aad, aad);
            reserved = cleaner.register(this, new Reservation(handle.id, iv));
        } else if (mode == Cipher.DECRYPT_MODE && params instanceof GCMParameterSpec gcm
                && gcm.getTLen() == 128 && gcm.getIV().length == 12) {
            iv = gcm.getIV();
        } else {
            throw new InvalidAlgorithmParameterException("unsupported cipher parameters");
        }
        key = handle;
    }
    protected void engineUpdateAAD(byte[] bytes, int offset, int length) {
        java.util.Objects.checkFromIndexSize(offset, length, bytes.length);
        if (length > 1024 - aad.length) throw new ProviderException("AAD too large");
        int previous = aad.length;
        aad = Arrays.copyOf(aad, previous + length);
        System.arraycopy(bytes, offset, aad, previous, length);
    }
    protected byte[] engineUpdate(byte[] in, int offset, int length) { throw new UnsupportedOperationException(); }
    protected int engineUpdate(byte[] in, int offset, int length, byte[] out, int start) {
        throw new UnsupportedOperationException();
    }
    protected byte[] engineDoFinal(byte[] in, int offset, int length) throws AEADBadTagException {
        if (key == null) throw new IllegalStateException("cipher requires initialization");
        if (in == null && length == 0) in = new byte[0];
        java.util.Objects.checkFromIndexSize(offset, length, in.length);
        if (length > (encrypt ? 65536 : 65552)) throw new ProviderException("record too large");
        int handle = key.id;
        key = null;
        byte[] result = SessionKeys.exchange(encrypt ? 3 : 4, handle, iv, aad,
                Arrays.copyOfRange(in, offset, offset + length));
        if (reserved != null) {
            reserved.clean();
            reserved = null;
        }
        if (result == null) throw new AEADBadTagException();
        return result;
    }
    protected int engineDoFinal(byte[] in, int offset, int length, byte[] out, int start)
            throws ShortBufferException, AEADBadTagException {
        if (start < 0 || start > out.length - engineGetOutputSize(length)) throw new ShortBufferException();
        byte[] result = engineDoFinal(in, offset, length);
        System.arraycopy(result, 0, out, start, result.length);
        return result.length;
    }
}

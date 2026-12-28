package app.harnex.mobile.net;

import com.jcraft.jsch.KeyPairGenEdDSA;
import com.jcraft.jsch.SignatureEdDSA;
import java.io.ByteArrayOutputStream;
import java.security.MessageDigest;
import java.security.SecureRandom;
import net.i2p.crypto.eddsa.EdDSAEngine;
import net.i2p.crypto.eddsa.EdDSAPrivateKey;
import net.i2p.crypto.eddsa.EdDSAPublicKey;
import net.i2p.crypto.eddsa.spec.EdDSANamedCurveTable;
import net.i2p.crypto.eddsa.spec.EdDSAParameterSpec;
import net.i2p.crypto.eddsa.spec.EdDSAPrivateKeySpec;
import net.i2p.crypto.eddsa.spec.EdDSAPublicKeySpec;

/** Ed25519 keys, which Android does not bring along for SSH. */
public final class Ed25519 {
    private static final EdDSAParameterSpec CURVE = EdDSANamedCurveTable.getByName(EdDSANamedCurveTable.ED_25519);

    static byte[] publicOf(byte[] seed) { return new EdDSAPrivateKeySpec(seed, CURVE).getA().toByteArray(); }

    static byte[] sign(byte[] seed, byte[] data) throws Exception {
        EdDSAEngine engine = new EdDSAEngine(MessageDigest.getInstance(CURVE.getHashAlgorithm()));
        engine.initSign(new EdDSAPrivateKey(new EdDSAPrivateKeySpec(seed, CURVE)));
        return engine.signOneShot(data);
    }

    /** For JSch: checks the server, and signs with a key file of the person. */
    public static final class Check implements SignatureEdDSA {
        private byte[] open, seed;
        private final ByteArrayOutputStream data = new ByteArrayOutputStream();
        @Override public void init() { data.reset(); }
        @Override public void setPubKey(byte[] key) { open = key; }
        @Override public void setPrvKey(byte[] key) { seed = java.util.Arrays.copyOf(key, 32); }
        @Override public void update(byte[] more) { data.write(more, 0, more.length); }
        @Override public byte[] sign() throws Exception { return Ed25519.sign(seed, data.toByteArray()); }
        @Override public boolean verify(byte[] signature) throws Exception {
            byte[] raw = signature;
            // It can come with its name in front.
            if (raw.length > 68) { Blob blob = new Blob(raw); blob.next(); raw = blob.next(); }
            EdDSAEngine engine = new EdDSAEngine(MessageDigest.getInstance(CURVE.getHashAlgorithm()));
            engine.initVerify(new EdDSAPublicKey(new EdDSAPublicKeySpec(open, CURVE)));
            return raw.length == 64 && engine.verifyOneShot(data.toByteArray(), raw);
        }
    }

    public static final class Make implements KeyPairGenEdDSA {
        private byte[] seed;
        @Override public void init(String name, int size) { seed = new byte[32]; new SecureRandom().nextBytes(seed); }
        @Override public void init(String name, byte[] key) { seed = java.util.Arrays.copyOf(key, 32); }
        @Override public byte[] getPub() { return publicOf(seed); }
        @Override public byte[] getPrv() { return seed; }
    }
}

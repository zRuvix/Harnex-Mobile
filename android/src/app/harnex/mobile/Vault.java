package app.harnex.mobile;

import android.content.Context;
import android.content.SharedPreferences;
import android.security.keystore.KeyGenParameterSpec;
import android.security.keystore.KeyProperties;
import android.util.Base64;
import app.harnex.mobile.net.Keys;
import app.harnex.mobile.net.Setup;
import app.harnex.mobile.net.Spot;
import com.jcraft.jsch.Identity;
import java.nio.charset.StandardCharsets;
import java.security.KeyPair;
import java.security.KeyPairGenerator;
import java.security.KeyStore;
import java.security.PrivateKey;
import java.security.interfaces.ECPublicKey;
import java.security.spec.ECGenParameterSpec;
import java.util.ArrayList;
import java.util.List;
import javax.crypto.Cipher;
import javax.crypto.KeyGenerator;
import javax.crypto.SecretKey;
import javax.crypto.spec.GCMParameterSpec;
import org.json.JSONArray;
import org.json.JSONObject;

/**
 * What must stay on this phone. The keys are made inside Android's keystore and never leave it, and
 * the list of servers is locked with another key from there.
 */
final class Vault {
    private static final String STORE = "AndroidKeyStore", LOCK = "harnex-lock";
    private final SharedPreferences kept;
    Vault(Context context) { kept = context.getSharedPreferences("vault", Context.MODE_PRIVATE); }

    synchronized List<Spot> load() {
        List<Spot> spots = new ArrayList<>();
        String text = kept.getString("spots", null);
        if (text == null) return spots;
        try {
            byte[] all = Base64.decode(text, Base64.NO_WRAP);
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.DECRYPT_MODE, lock(), new GCMParameterSpec(128, all, 0, 12));
            JSONArray list = new JSONArray(new String(cipher.doFinal(all, 12, all.length - 12), StandardCharsets.UTF_8));
            for (int i = 0; i < list.length(); i++) spots.add(Spot.of(list.getJSONObject(i)));
        } catch (Exception why) {
            // Android threw the key away, like after the phone's data came from another phone. Pairing again is all that helps.
            android.util.Log.w("Harnex", "The saved servers cannot be opened", why);
        }
        return spots;
    }

    synchronized void save(List<Spot> spots) {
        try {
            JSONArray list = new JSONArray();
            for (Spot spot : spots) list.put(spot.json());
            Cipher cipher = Cipher.getInstance("AES/GCM/NoPadding");
            cipher.init(Cipher.ENCRYPT_MODE, lock());
            byte[] iv = cipher.getIV(), body = cipher.doFinal(list.toString().getBytes(StandardCharsets.UTF_8)), all = new byte[iv.length + body.length];
            System.arraycopy(iv, 0, all, 0, iv.length);
            System.arraycopy(body, 0, all, iv.length, body.length);
            kept.edit().putString("spots", Base64.encodeToString(all, Base64.NO_WRAP)).apply();
        } catch (Exception why) { throw new IllegalStateException("The phone's keystore does not work", why); }
    }

    private SecretKey lock() throws Exception {
        KeyStore store = KeyStore.getInstance(STORE);
        store.load(null);
        SecretKey key = (SecretKey) store.getKey(LOCK, null);
        if (key != null) return key;
        KeyGenerator make = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, STORE);
        make.init(new KeyGenParameterSpec.Builder(LOCK, KeyProperties.PURPOSE_ENCRYPT | KeyProperties.PURPOSE_DECRYPT).setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).setKeySize(256).build());
        return make.generateKey();
    }

    static Setup.Made make(String alias) throws Exception {
        KeyPairGenerator make = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, STORE);
        make.initialize(new KeyGenParameterSpec.Builder(alias, KeyProperties.PURPOSE_SIGN).setAlgorithmParameterSpec(new ECGenParameterSpec("secp256r1")).setDigests(KeyProperties.DIGEST_SHA256).build());
        KeyPair pair = make.generateKeyPair();
        return new Setup.Made(pair.getPrivate(), (ECPublicKey) pair.getPublic());
    }

    static Identity key(String alias) {
        try {
            KeyStore store = KeyStore.getInstance(STORE);
            store.load(null);
            PrivateKey key = (PrivateKey) store.getKey(alias, null);
            if (key == null) return null;
            return Keys.lasting(key, (ECPublicKey) store.getCertificate(alias).getPublicKey());
        } catch (Exception why) { return null; }
    }

    static void drop(String alias) {
        try { KeyStore store = KeyStore.getInstance(STORE); store.load(null); store.deleteEntry(alias); } catch (Exception why) { /* It is not there. */ }
    }
}

package app.harnex.mobile.net;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/** One server, as the phone remembers it. */
public final class Spot {
    public String id = "", name = "", user = "", device = "", token = "";
    public String[] hosts = {};
    public int ssh = 22, port = 7420, keyKind;
    /** The fingerprint of the server's own key. Nobody else can answer in its place. */
    public String key = "";
    /** Which of the addresses worked last. */
    public String good = "";
    /** Under which name the phone's key for it is in the keystore, and who this phone was there before it was paired again. */
    public String alias = "", before = "";
    /** Up to when the news from it are known. The server's clock. */
    public long heard;

    public String host() { return good.isEmpty() && hosts.length > 0 ? hosts[0] : good; }

    public JSONObject json() {
        try {
            return new JSONObject().put("id", id).put("name", name).put("user", user).put("device", device).put("token", token).put("hosts", new JSONArray(java.util.Arrays.asList(hosts))).put("ssh", ssh).put("port", port).put("keyKind", keyKind).put("key", key).put("good", good).put("alias", alias).put("before", before).put("heard", heard);
        } catch (JSONException why) { throw new IllegalStateException(why); }
    }
    public static Spot of(JSONObject json) {
        Spot spot = new Spot();
        spot.id = json.optString("id"); spot.name = json.optString("name"); spot.user = json.optString("user"); spot.device = json.optString("device"); spot.token = json.optString("token");
        JSONArray hosts = json.optJSONArray("hosts");
        spot.hosts = new String[hosts == null ? 0 : hosts.length()];
        for (int i = 0; i < spot.hosts.length; i++) spot.hosts[i] = hosts.optString(i);
        spot.ssh = json.optInt("ssh", 22); spot.port = json.optInt("port", 7420); spot.keyKind = json.optInt("keyKind"); spot.key = json.optString("key"); spot.good = json.optString("good");
        spot.alias = json.optString("alias"); spot.before = json.optString("before"); spot.heard = json.optLong("heard");
        return spot;
    }
}

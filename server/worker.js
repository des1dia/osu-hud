// The replay box of osu! HUD: a Cloudflare Worker with a KV namespace bound as REPLAYS.
// A HUD puts an encrypted replay here, the HUD of a friend takes it. The key is only in the chat message,
// so this server cannot read what it keeps. Nothing is logged.
const DAYS = 14;
const LIMIT = (2 << 20) + 64;
const MARK = [0x4f, 0x48, 0x55, 0x44, 1]; // "OHUD", version 1
const ID = /^\/r\/([0-9a-f]{32})$/;

// Per address and minute: [from, count]. Every copy of the worker has its own list, so this only slows spam down.
const seen = new Map();
function busy(ip, most) {
  const now = Date.now();
  if (seen.size > 5000) seen.clear();
  const s = seen.get(ip);
  if (!s || now - s[0] > 60000) {
    seen.set(ip, [now, 1]);
    return false;
  }
  return ++s[1] > most;
}
const say = (status, text) => new Response(text + "\n", { status, headers: { "content-type": "text/plain; charset=utf-8", "cache-control": "no-store" } });
async function hash(text) {
  const b = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  return [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, "0")).join("");
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (!env.REPLAYS) return say(500, "No storage. In the settings of this worker add a KV namespace binding with the name REPLAYS.");
    if (url.pathname === "/" && request.method === "GET") return say(200, "osu! HUD replay box. It works.");
    const id = ID.exec(url.pathname)?.[1];
    if (!id) return say(404, "not found");
    const ip = request.headers.get("cf-connecting-ip") || "?";
    try {
      switch (request.method) {
        case "GET": {
          if (busy("g" + ip, 120)) return say(429, "too often");
          const b = await env.REPLAYS.get(id, "stream");
          return b ? new Response(b, { headers: { "content-type": "application/octet-stream", "cache-control": "no-store" } }) : say(404, "not found");
        }
        case "PUT": {
          if (Number(request.headers.get("content-length") || 0) > LIMIT) return say(413, "too large");
          // Read it all before any answer: an early one would break the upload, and the HUD would not see the reason.
          const b = new Uint8Array(await request.arrayBuffer());
          if (b.length > LIMIT) return say(413, "too large");
          if (busy("p" + ip, 10)) return say(429, "too often");
          const key = request.headers.get("x-key") || "";
          if (!/^[0-9a-f]{64}$/.test(key)) return say(400, "no key");
          if (b.length < 64 || MARK.some((x, i) => b[i] !== x)) return say(400, "not a replay of osu! HUD");
          // No look at what is there before: KV would remember "nothing here" for a minute, and the friend would get that answer.
          await env.REPLAYS.put(id, b, { expirationTtl: DAYS * 86400, metadata: { key: await hash(key) } });
          return say(201, "ok");
        }
        case "DELETE": {
          if (busy("p" + ip, 10)) return say(429, "too often");
          const { value, metadata } = await env.REPLAYS.getWithMetadata(id, "stream");
          if (!value) return say(200, "ok");
          await value.cancel();
          if (metadata?.key !== (await hash(request.headers.get("x-key") || ""))) return say(403, "wrong key");
          await env.REPLAYS.delete(id);
          return say(200, "ok");
        }
        default:
          return say(405, "no");
      }
    } catch (e) {
      // The daily limit of the free plan is one of the reasons. The HUD then sends the replay directly.
      return say(503, "storage is not available");
    }
  },
};

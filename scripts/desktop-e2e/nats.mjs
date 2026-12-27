/* Publishes on the hub stack's NATS as its real-time loader does (core protocol over TCP, fire-and-forget). */
import net from "node:net";

const NATS = process.env.E2E_NATS ?? "127.0.0.1:25422";

export async function natsPublish(messages) {
  const [host, port] = NATS.split(":");
  await new Promise((resolve, reject) => {
    const s = net.connect(Number(port), host, () => {
      let out = 'CONNECT {"verbose":false,"pedantic":false}\r\n';
      for (const [subject, payload] of messages) out += `PUB ${subject} ${Buffer.byteLength(payload)}\r\n${payload}\r\n`;
      s.write(out + "PING\r\n");
    });
    s.on("data", (d) => d.toString().includes("PONG") && (s.end(), resolve()));
    s.on("error", reject);
    setTimeout(() => reject(new Error("nats: no PONG")), 5000);
  });
}

/** NSE:RELIANCE's live trade, minute bar and best bid/ask (the hub's Dhan id 2885), around `price`. */
export function relianceTick(price, now = Date.now()) {
  const minute = Math.floor(now / 60000) * 60000;
  const p = (x) => Math.round(x * 20) / 20;
  return [
    ["mdh.rt.dhan.2885.trade", JSON.stringify({ p: p(price), s: 10, t: now })],
    ["mdh.rt.dhan.2885.bar", JSON.stringify({ o: p(price - 1), h: p(price + 1), l: p(price - 1.5), c: p(price), v: 35, closed: false, t: minute })],
    ["mdh.rt.dhan.2885.quote", JSON.stringify({ bp: p(price - 0.4), bs: 200, ap: p(price + 0.4), as: 150, t: now })],
  ];
}

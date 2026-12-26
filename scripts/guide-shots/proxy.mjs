/*
 * The web server's public origin (https://app.e2e.test) for a real browser: a TLS front with a throwaway self-signed
 * certificate that relays requests and WebSocket upgrades to the server's local address, as the hub's Cloudflare
 * tunnel does. The browser maps the host here with --host-resolver-rules and ignores the certificate.
 */
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import https from "node:https";
import net from "node:net";
import path from "node:path";

export function startProxy({ listen, target, dir, host = "app.e2e.test" }) {
  const key = path.join(dir, "proxy-key.pem");
  const cert = path.join(dir, "proxy-cert.pem");
  if (!fs.existsSync(cert)) {
    execFileSync("openssl", ["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", key, "-out", cert, "-days", "2", "-subj", `/CN=${host}`], { stdio: "ignore" });
  }
  const [th, tp] = target.split(":");
  const srv = https.createServer({ key: fs.readFileSync(key), cert: fs.readFileSync(cert) }, (req, res) => {
    const up = http.request({ host: th, port: Number(tp), method: req.method, path: req.url, headers: req.headers }, (r) => {
      res.writeHead(r.statusCode, r.headers);
      r.pipe(res);
    });
    up.on("error", () => {
      res.writeHead(502);
      res.end();
    });
    req.pipe(up);
  });
  srv.on("upgrade", (req, sock, head) => {
    const up = net.connect(Number(tp), th, () => {
      let h = `${req.method} ${req.url} HTTP/1.1\r\n`;
      for (let i = 0; i < req.rawHeaders.length; i += 2) h += `${req.rawHeaders[i]}: ${req.rawHeaders[i + 1]}\r\n`;
      up.write(`${h}\r\n`);
      if (head?.length) up.write(head);
      up.pipe(sock);
      sock.pipe(up);
    });
    up.on("error", () => sock.destroy());
    sock.on("error", () => up.destroy());
  });
  const [lh, lp] = listen.split(":");
  return new Promise((resolve) => srv.listen(Number(lp), lh, () => resolve(srv)));
}

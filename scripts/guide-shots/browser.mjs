/* A Chromium on the guide environment of env.mjs: the public origin mapped to the TLS front, the session cookie set,
 * one profile kept in $GUIDE_WORK/profile so the app's saved state carries from one screen to the next. */
import fs from "node:fs";
import { createRequire } from "node:module";
import path from "node:path";

const require = createRequire(import.meta.url);

export async function openApp({ work, width = 1456, height = 900, scale = 1, theme = "dark", channel = process.env.GUIDE_CHROME_CHANNEL ?? "chrome", session = "session.json", profile = "profile" }) {
  const { chromium } = require(process.env.GUIDE_PLAYWRIGHT ?? "playwright");
  const s = JSON.parse(fs.readFileSync(path.join(work, session), "utf8"));
  const context = await chromium.launchPersistentContext(path.join(work, profile), {
    channel: channel || undefined,
    args: [`--host-resolver-rules=MAP app.e2e.test 127.0.0.1:${s.proxyPort}`, "--ignore-certificate-errors", "--lang=en-GB"],
    viewport: { width, height },
    deviceScaleFactor: scale,
    ignoreHTTPSErrors: true,
    colorScheme: theme,
    locale: "en-GB",
    timezoneId: "Asia/Kolkata",
  });
  await context.addCookies([{ name: s.cookie.name, value: s.cookie.value, domain: "app.e2e.test", path: "/", secure: true, httpOnly: true, sameSite: "Lax" }]);
  const page = context.pages()[0] ?? (await context.newPage());
  return { browser: context, context, page, origin: s.origin };
}

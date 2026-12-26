// The community settings of a release build (specs/hub-sign-in.md REQ-HSI-010): with community on, the build must
// point it at the owner's hub (`<hub>/community`), never at upstream's server. Run by the release workflows before the
// frontend is built:
//
//   node scripts/check-community-env.mjs        exits 1, naming the problem, when the environment is not fit
//
// Community is on when VITE_COMMUNITY_ENABLED is set and not `0` (unset is off, REQ-UPS-015).
import { fileURLToPath } from "node:url";

/** Why `env` may not be built into a release, or null. */
export function communityEnvProblem(env) {
  const enabled = (env.VITE_COMMUNITY_ENABLED ?? "").trim();
  if (enabled === "" || enabled === "0") return null;
  const url = (env.VITE_COMMUNITY_URL ?? "").trim().replace(/\/+$/, "");
  if (url === "") return "VITE_COMMUNITY_ENABLED is on but VITE_COMMUNITY_URL is unset: set it to <hub>/community, or VITE_COMMUNITY_ENABLED=0";
  if (/opentrader\.markets/i.test(url)) return `VITE_COMMUNITY_URL ${url} is an upstream server: set it to <hub>/community`;
  if (!/^https:\/\/[^/]+\/community$/.test(url)) return `VITE_COMMUNITY_URL ${url} is not <hub>/community (https)`;
  return null;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  const problem = communityEnvProblem(process.env);
  if (problem) {
    console.error(`::error::${problem}`);
    process.exit(1);
  }
  console.log(`community: ${(process.env.VITE_COMMUNITY_ENABLED ?? "") === "" || process.env.VITE_COMMUNITY_ENABLED === "0" ? "off" : process.env.VITE_COMMUNITY_URL}`);
}

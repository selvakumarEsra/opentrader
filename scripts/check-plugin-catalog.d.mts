// Types of scripts/check-plugin-catalog.mjs for the tests (src/release/__tests__).
export const RELEASES: string;
export function minisignProblem(bytes: Uint8Array, signature: string, pubkey: string): string | null;
export type CatalogEntry = { id?: string; version?: string; platforms?: string[]; url?: string; sha256?: string; signature?: string };
export function catalogProblems(
  catalog: { plugins?: CatalogEntry[] } | null | undefined,
  pubkey: string,
  packageOf?: (entry: CatalogEntry) => Uint8Array | null,
): string[];
export function releaseKey(tauriConf: unknown): string;

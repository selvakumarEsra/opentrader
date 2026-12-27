/*
 * A community picture (a post's or a reply's, REQ-COMC-001.A4). Anonymous reads are off on the hub, so the desktop
 * fetches it with the member's token and shows it from memory; the website and the browser version load its address,
 * which carries their cookie. Nothing is shown until it is in, nor when it can't load.
 */
import { Show, createResource, onCleanup } from "solid-js";
import { fetchImage } from "../data/community/api";

export function AuthImage(props: { path: string; alt: string; class?: string; loading?: "lazy" | "eager"; onClick?: () => void }) {
  let revoke: (() => void) | null = null;
  const release = () => {
    revoke?.();
    revoke = null;
  };
  const [src] = createResource(
    () => props.path,
    async (path) => {
      release();
      const img = await fetchImage(path);
      revoke = img?.revoke ?? null;
      return img?.src ?? null;
    },
  );
  onCleanup(release);
  return (
    <Show when={src()}>
      <img class={props.class} src={src()!} alt={props.alt} loading={props.loading ?? "lazy"} onClick={() => props.onClick?.()} />
    </Show>
  );
}

/*
 * The live replies of a post thread (post-thread.ts) when the reader goes from one post to another in the same view:
 * the website's post page and the app's panel keep their thread while the post's id changes.
 *
 * The browser build of Solid is used (the node one runs no effects), and a WebSocket that records what is opened.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

/** The website's room is signed in by its cookie (no token); a refusal (4401) is counted. */
const room = vi.hoisted(() => ({ cookie: false, signedOut: 0 }));

// @ts-expect-error The browser build has no types of its own.
vi.mock("solid-js", async () => await import("../../../node_modules/solid-js/dist/solid.js"));
vi.mock("../../data/community/api", () => ({
  // The desktop's room (REQ-COMC-007): the hub's address and the session's token for the first message.
  liveRoom: async (id: string) => ({ url: `wss://hub.example/community/posts/${id}/live`, token: room.cookie ? null : "mdh_live_token" }),
  ROOM_SIGNED_OUT: 4401,
  roomSignedOut: () => void room.signedOut++,
  api: {
    // REQ-COMC-009.A1: the server's counts after a thumb down on a reply the reader had thumbed up
    useful: async (_id: string, on: boolean, reason: string) => ({ useful_count: 4, flag_count: 2, my_useful: false, my_down: on && reason === "down" }),
    post: async (id: string) => ({
      post: { id, comment_count: 1, own: false, community: { id: "c:general" } },
      comments: [{ id: "c1", body: "a reply", useful_count: 5, flag_count: 1, my_useful: true, my_down: false, own: false }],
      ratings: { reasons: {}, mine: [] },
      is_mod: false,
    }),
  },
}));
vi.mock("../../data/community/session", () => ({ me: () => ({ user: { name: "Asha" } }) }));
vi.mock("../parts", () => ({ errorText: (e: unknown) => String(e) }));

import { createRoot, createSignal } from "solid-js";
import { createPostThread } from "../post-thread";

class FakeSocket {
  static all: FakeSocket[] = [];
  open = true;
  onmessage: ((e: { data: string }) => void) | null = null;
  onclose: ((e?: { code?: number }) => void) | null = null;
  onopen: (() => void) | null = null;
  sent: string[] = [];
  constructor(public url: string) {
    FakeSocket.all.push(this);
    setTimeout(() => this.open && this.onopen?.(), 0);
  }
  send(m: string): void {
    this.sent.push(m);
  }
  /** As a browser's: the close event comes after the call returns. */
  close(): void {
    if (!this.open) return;
    this.open = false;
    setTimeout(() => this.onclose?.(), 0);
  }
  get post(): string {
    return /\/posts\/([^/]+)\/live$/.exec(this.url)![1];
  }
}

const openPosts = () => FakeSocket.all.filter((s) => s.open).map((s) => s.post);

beforeEach(() => {
  room.cookie = false;
  room.signedOut = 0;
  FakeSocket.all = [];
  vi.useFakeTimers();
  vi.stubGlobal("WebSocket", FakeSocket);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

function thread(first: string) {
  let setId!: (id: string) => void;
  let t!: ReturnType<typeof createPostThread>;
  const dispose = createRoot((d) => {
    const [id, set] = createSignal(first);
    setId = set;
    t = createPostThread({ id, onNeedSignIn: () => {} });
    return d;
  });
  return { setId, t, dispose };
}

describe("live replies after going to another post", () => {
  it("the thread listens to its post", async () => {
    const { dispose } = thread("aaa");
    await vi.advanceTimersByTimeAsync(10);
    expect(openPosts()).toEqual(["aaa"]);
    dispose();
  });

  it("stays on the new post's room", async () => {
    const { setId, dispose } = thread("aaa");
    await vi.advanceTimersByTimeAsync(10);
    setId("bbb");
    await vi.advanceTimersByTimeAsync(10);
    expect(openPosts()).toEqual(["bbb"]);
    // Two seconds later the first post's closed socket "reconnects" and closes the new post's.
    await vi.advanceTimersByTimeAsync(3000);
    expect(openPosts()).toEqual(["bbb"]);
    dispose();
  });

  it("a reply to the post left behind is not added to the post shown", async () => {
    const { setId, t, dispose } = thread("aaa");
    await vi.advanceTimersByTimeAsync(10);
    setId("bbb");
    await vi.advanceTimersByTimeAsync(3000);
    const before = t.comments.list.length;
    // Whatever room is listened to now: only post bbb's replies belong in this thread.
    for (const s of FakeSocket.all.filter((x) => x.open && x.post === "aaa")) {
      s.onmessage?.({ data: JSON.stringify({ type: "comment", comment: { id: "c-of-aaa", body: "a reply to the other post" } }) });
    }
    expect(t.comments.list.length).toBe(before);
    dispose();
  });

  it("a lost connection comes back to the post shown", async () => {
    const { setId, dispose } = thread("aaa");
    await vi.advanceTimersByTimeAsync(10);
    setId("bbb");
    await vi.advanceTimersByTimeAsync(10);
    // Lost, not closed by the page.
    FakeSocket.all.find((x) => x.open)!.close();
    await vi.advanceTimersByTimeAsync(100);
    expect(openPosts()).toEqual([]);
    await vi.advanceTimersByTimeAsync(2000);
    expect(openPosts()).toEqual(["bbb"]);
    dispose();
  });

  it("another post opened while the connection is lost is the only one listened to", async () => {
    const { setId, dispose } = thread("aaa");
    await vi.advanceTimersByTimeAsync(10);
    FakeSocket.all[0].close();
    await vi.advanceTimersByTimeAsync(100);
    setId("bbb");
    await vi.advanceTimersByTimeAsync(5000);
    expect(openPosts()).toEqual(["bbb"]);
    expect(FakeSocket.all.length).toBe(2);
    dispose();
  });

  it("leaving the page after three posts leaves no socket open", async () => {
    const { setId, dispose } = thread("aaa");
    await vi.advanceTimersByTimeAsync(10);
    setId("bbb");
    await vi.advanceTimersByTimeAsync(10);
    setId("ccc");
    await vi.advanceTimersByTimeAsync(10);
    dispose();
    await vi.advanceTimersByTimeAsync(5 * 60_000);
    expect(openPosts()).toEqual([]);
  });

  // specs/hub-community.md REQ-COMC-007.A2
  it("the room's first message is the auth message with the access token", async () => {
    const { dispose } = thread("aaa");
    await vi.advanceTimersByTimeAsync(10);
    expect(FakeSocket.all[0].url).toBe("wss://hub.example/community/posts/aaa/live");
    expect(FakeSocket.all[0].sent).toEqual([JSON.stringify({ type: "auth", token: "mdh_live_token" })]);
    dispose();
  });

  // REQ-COMC-007.A1: A's socket is closed, and a reply posted to A afterwards is not in B's thread
  it("going from A to B closes A's room", async () => {
    const { setId, t, dispose } = thread("aaa");
    await vi.advanceTimersByTimeAsync(10);
    const a = FakeSocket.all[0];
    setId("bbb");
    await vi.advanceTimersByTimeAsync(10);
    expect(a.open).toBe(false);
    a.onmessage?.({ data: JSON.stringify({ type: "comment", comment: { id: "late", body: "to A" } }) });
    expect(t.comments.list.some((c) => c.id === "late")).toBe(false);
    dispose();
  });

  // REQ-COMC-009.A1
  it("a thumb down on a reply the reader thumbed up shows the server's counts", async () => {
    const { t, dispose } = thread("aaa");
    await vi.advanceTimersByTimeAsync(10);
    const c = t.comments.list.find((x) => x.id === "c1")!;
    await t.useful(c, "down");
    expect(t.comments.list.find((x) => x.id === "c1")).toMatchObject({ useful_count: 4, flag_count: 2, my_useful: false, my_down: true });
    dispose();
  });

  // REQ-COMC-007 on the website: signed in at the handshake, nothing sent; 4401 at once shows the sign-in prompt
  it("the website's room sends nothing, and a 4401 close signs the reader out without coming back", async () => {
    room.cookie = true;
    const { dispose } = thread("aaa");
    await vi.advanceTimersByTimeAsync(10);
    const s = FakeSocket.all[0];
    expect(s.sent).toEqual([]);
    s.onmessage?.({ data: JSON.stringify({ type: "comment", comment: { id: "c-live", body: "hi" } }) });
    s.open = false;
    s.onclose?.({ code: 4401 });
    expect(room.signedOut).toBe(1);
    await vi.advanceTimersByTimeAsync(120_000);
    expect(FakeSocket.all.length).toBe(1);
    dispose();
  });
});

// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { NoticeProvider } from "mirafuwa-ui";
import { I18nProvider } from "../i18n";
import { ensurePack } from "../mirafuwa/i18n/packs";
import { CommunityPage } from "./CommunityPage";

const invoke = vi.hoisted(() => vi.fn());
const listeners = vi.hoisted(() => new Map<string, (event: { payload: unknown }) => void>());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, cb: (event: { payload: unknown }) => void) => {
    listeners.set(name, cb);
    return () => { listeners.delete(name); };
  },
}));
vi.mock("../components/ExtrasDialog", () => ({
  ExtrasPanel: () => <div data-testid="extras-panel">ExtrasPanel</div>,
}));

const guest = { signedIn: false, authorId: null, displayName: null, email: null, offline: false };
const signedIn = { signedIn: true, authorId: "publisher", displayName: "Test publisher", email: "publisher@example.test", offline: false };
const accountUrl = "https://account.example.test/";
let host: HTMLDivElement;
let root: Root;

beforeEach(async () => {
  listeners.clear();
  Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
  Object.assign(window, { __TAURI_INTERNALS__: {} });
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockReturnValue({
    x: 0,
    y: 64,
    left: 0,
    top: 64,
    right: 1000,
    bottom: 664,
    width: 1000,
    height: 600,
    toJSON: () => ({}),
  });
  localStorage.setItem("mirafuwa.ui.locale", "en-US");
  await ensurePack("en-US");
  invoke.mockReset().mockImplementation(async (command: string) => {
    if (command === "community_links") return { enabled: true, accountUrl };
    if (command === "community_account_status" || command === "community_account_sign_out") return guest;
    if (command === "community_account_sign_in") return signedIn;
    if (command === "community_webview_sync") return { visible: true, url: "https://www.mirafuwa.com/" };
    return {};
  });
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.restoreAllMocks();
  localStorage.removeItem("mirafuwa.ui.locale");
  Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
});

function labelOf(node: Element) {
  const copy = node.cloneNode(true) as Element;
  copy.querySelectorAll("[aria-hidden]").forEach((part) => part.remove());
  return copy.textContent?.trim();
}

function button(label: string, scope: HTMLElement = host) {
  const result = [...scope.querySelectorAll("button")].find((node) => labelOf(node) === label);
  if (!result) throw new Error("Missing button " + label);
  return result;
}

it("switches between Community embedded webview and Download models and handles sign in/out", async () => {
  await act(async () =>
    root.render(
      <I18nProvider>
        <NoticeProvider>
          <CommunityPage />
        </NoticeProvider>
      </I18nProvider>,
    ),
  );

  expect(invoke).toHaveBeenCalledWith(
    "community_webview_sync",
    expect.objectContaining({ visible: true }),
  );

  const backBtn = host.querySelector<HTMLButtonElement>('button[aria-label="Back"]');
  expect(backBtn).not.toBeNull();
  await act(async () => backBtn!.click());
  expect(invoke).toHaveBeenCalledWith("community_webview_back");

  await act(async () => button("Sign in").click());
  expect(invoke).toHaveBeenCalledWith("community_account_sign_in");
  expect(button("Test publisher")).toBeDefined();

  await act(async () => button("Download model").click());
  expect(host.querySelector('[data-testid="extras-panel"]')).not.toBeNull();
  expect(invoke).toHaveBeenCalledWith(
    "community_webview_sync",
    expect.objectContaining({ visible: false }),
  );

  await act(async () => button("Community").click());
  await act(async () => button("Test publisher").click());
  expect(button("Manage account", document.body)).toBeDefined();
  await act(async () => button("Sign out", document.body).click());
  expect(invoke).toHaveBeenCalledWith("community_account_sign_out");
  expect(button("Sign in")).toBeDefined();
  const syncCalls = invoke.mock.calls.filter(([cmd]) => cmd === "community_webview_sync");
  expect(syncCalls[syncCalls.length - 1][1]).toMatchObject({
    visible: true,
    forceReload: true,
    signOut: true,
  });
});

it("delegates embedded community-request-sign-in to desktop sign-in and hands off to next", async () => {
  await act(async () =>
    root.render(
      <I18nProvider>
        <NoticeProvider>
          <CommunityPage />
        </NoticeProvider>
      </I18nProvider>,
    ),
  );

  const handler = listeners.get("community-request-sign-in");
  expect(handler).toBeDefined();
  await act(async () => {
    handler!({ payload: { next: "/w/new?fromHost=1" } });
  });

  expect(invoke).toHaveBeenCalledWith("community_account_sign_in");
  const syncCalls = invoke.mock.calls.filter(([cmd]) => cmd === "community_webview_sync");
  expect(syncCalls[syncCalls.length - 1][1]).toMatchObject({
    visible: true,
    forceReload: true,
    path: "/w/new?fromHost=1",
    signOut: false,
  });
});

it("hides the child webview while a host overlay is open", async () => {
  await act(async () =>
    root.render(
      <I18nProvider>
        <NoticeProvider>
          <CommunityPage overlayOpen />
        </NoticeProvider>
      </I18nProvider>,
    ),
  );

  expect(invoke).toHaveBeenCalledWith(
    "community_webview_sync",
    expect.objectContaining({ visible: false }),
  );
  const shown = invoke.mock.calls.some(
    ([cmd, payload]) => cmd === "community_webview_sync" && (payload as { visible?: boolean })?.visible === true,
  );
  expect(shown).toBe(false);
});

it("hides the child webview when the account dropdown opens even during opacity-0 enter animation", async () => {
  const realGetComputedStyle = window.getComputedStyle.bind(window);
  vi.spyOn(window, "getComputedStyle").mockImplementation((el: Element, pseudo?: string | null) => {
    const base = realGetComputedStyle(el, pseudo);
    if ((el as HTMLElement).getAttribute?.("role") === "menu") {
      return new Proxy(base, {
        get(target, prop) {
          if (prop === "opacity") return "0";
          return Reflect.get(target, prop);
        },
      });
    }
    return base;
  });

  await act(async () =>
    root.render(
      <I18nProvider>
        <NoticeProvider>
          <CommunityPage />
        </NoticeProvider>
      </I18nProvider>,
    ),
  );

  await act(async () => button("Sign in").click());
  invoke.mockClear();

  await act(async () => button("Test publisher").click());

  const syncCalls = invoke.mock.calls.filter(([cmd]) => cmd === "community_webview_sync");
  expect(syncCalls.length).toBeGreaterThan(0);
  expect(syncCalls[syncCalls.length - 1][1]).toMatchObject({ visible: false });
});

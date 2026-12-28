// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { NoticeProvider } from "mirafuwa-ui";
import { I18nProvider } from "../i18n";
import { ensurePack } from "../mirafuwa/i18n/packs";
import { CommunityPage } from "./CommunityPage";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("../components/ExtrasDialog", () => ({
  ExtrasPanel: () => <div data-testid="extras-panel">ExtrasPanel</div>,
}));

const guest = { signedIn: false, authorId: null, displayName: null, email: null, offline: false };
const signedIn = { signedIn: true, authorId: "publisher", displayName: "Test publisher", email: "publisher@example.test", offline: false };
const accountUrl = "https://account.example.test/";
let host: HTMLDivElement;
let root: Root;

beforeEach(async () => {
  Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
  Object.assign(window, { __TAURI_INTERNALS__: {} });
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

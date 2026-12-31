// @vitest-environment happy-dom
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { NoticeProvider, Notices } from "mirafuwa-ui";
import { I18nProvider } from "../i18n";
import { ensurePack } from "../mirafuwa/i18n/packs";
import { useCommunityUnread } from "./useCommunityUnread";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

let host: HTMLDivElement;
let root: Root;

function Harness({ activePage, onOpenInbox }: { activePage: string; onOpenInbox: () => void }) {
  const unread = useCommunityUnread({ activePage, onOpenInbox });
  return (
    <div>
      <span data-testid="total">{unread.total}</span>
      <button type="button" onClick={() => void unread.refresh()}>refresh</button>
    </div>
  );
}

beforeEach(async () => {
  vi.useFakeTimers();
  Object.assign(globalThis, { IS_REACT_ACT_ENVIRONMENT: true });
  Object.assign(window, { __TAURI_INTERNALS__: {} });
  localStorage.setItem("mirafuwa.ui.locale", "en-US");
  await ensurePack("en-US");
  invoke.mockReset();
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
  vi.restoreAllMocks();
  localStorage.removeItem("mirafuwa.ui.locale");
  Reflect.deleteProperty(window, "__TAURI_INTERNALS__");
});

it("records baseline without toasting on launch, then notifies when unread increases off community tab", async () => {
  let count = 2;
  invoke.mockImplementation(async (command: string) => {
    if (command === "community_unread_count") {
      return { total: count, reply: count, mention: 0, like: 0, system: 0, signedIn: true };
    }
    return {};
  });
  const onOpenInbox = vi.fn();

  await act(async () =>
    root.render(
      <I18nProvider>
        <NoticeProvider>
          <Harness activePage="home" onOpenInbox={onOpenInbox} />
          <Notices />
        </NoticeProvider>
      </I18nProvider>,
    ),
  );

  await act(async () => {
    await vi.advanceTimersByTimeAsync(3_100);
  });
  expect(host.querySelector('[data-testid="total"]')?.textContent).toBe("2");
  expect(document.body.textContent).not.toContain("New community notifications");

  count = 4;
  await act(async () => {
    host.querySelector("button")!.click();
    await Promise.resolve();
  });
  expect(host.querySelector('[data-testid="total"]')?.textContent).toBe("4");
  expect(document.body.textContent).toContain("New community notifications");

  const noticeText = [...document.body.querySelectorAll("*")].find(
    (el) => el.childElementCount === 0 && el.textContent === "New community notifications",
  ) as HTMLElement | undefined;
  expect(noticeText).toBeDefined();
  await act(async () => {
    noticeText!.click();
  });
  expect(onOpenInbox).toHaveBeenCalledTimes(1);
});

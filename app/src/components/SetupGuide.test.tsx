// @vitest-environment happy-dom
import { act } from "react";
import { createRoot } from "react-dom/client";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { t } from "../i18n/t";
import { SetupGuide } from "./SetupGuide";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

let root: ReturnType<typeof createRoot>;
let container: HTMLDivElement;

beforeEach(() => {
  vi.useFakeTimers();
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  invoke.mockReset();
  invoke.mockResolvedValue({});
  container = document.createElement("div");
  document.body.appendChild(container);
  root = createRoot(container);
});

afterEach(() => {
  act(() => root.unmount());
  container.remove();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

async function openGuide() {
  const minimize = vi.fn();
  await act(async () => {
    root.render(
      <SetupGuide
        open
        step="runtime"
        onStep={() => {}}
        onMinimize={minimize}
        onFinish={() => {}}
        onNavigate={() => {}}
        onOpenProvision={() => {}}
      />,
    );
  });
  return minimize;
}

it("shows the guide steps directly without any QQ feedback notice intercept", async () => {
  const minimize = await openGuide();
  expect(document.body.textContent).toContain(t("guide.runtime.title"));
  const guide = document.querySelector('[role="dialog"]');
  expect(guide?.querySelector("img")).toBeNull();
  act(() => {
    guide?.parentElement?.dispatchEvent(new Event("pointerdown", { bubbles: true }));
  });
  expect(minimize).toHaveBeenCalledOnce();
});

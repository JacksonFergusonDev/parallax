// The main window against the browser mock, started with its flags. The mock
// reads them once, so each set of flags needs its own test file.
import { createElement, act } from "react";
import { createRoot } from "react-dom/client";
import "./testing";

export async function renderApp(flags = "") {
  window.history.replaceState(null, "", `/?${flags}`);
  const { installMockBackend } = await import("../dev/mockBackend");
  const { default: App } = await import("../App");
  installMockBackend();
  const host = document.body.appendChild(document.createElement("div"));
  await act(async () => createRoot(host).render(createElement(App)));
}

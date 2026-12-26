import React from "react";
import ReactDOM from "react-dom/client";
import { isTauri } from "@tauri-apps/api/core";
import App from "./App";
import { BookWarpFilter } from "./components/BookWarpFilter";

async function start() {
  // VITE_MOCK builds the mock into a production bundle, so `just bench-ui` can
  // time React as it ships. Release builds leave it unset and drop the mock.
  const mocked = import.meta.env.DEV || import.meta.env.VITE_MOCK === "1";
  if (mocked && !isTauri()) {
    const { installMockBackend } = await import("./dev/mockBackend");
    installMockBackend();
  }
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <BookWarpFilter />
      <App />
    </React.StrictMode>,
  );
}

start();

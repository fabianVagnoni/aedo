import React from "react";
import ReactDOM from "react-dom/client";
import { listen } from "@tauri-apps/api/event";
import VoiceNoteCard from "./VoiceNoteCard";
import {
  applyTheme,
  getStoredTheme,
  syncThemeFromSettings,
} from "@/lib/utils/theme";
import type { Theme } from "@/bindings";
import "@/i18n";
import "@/App.css";
import "./voiceNote.css";

// Its own webview, like the overlay: last-known theme before render (shared
// localStorage) to avoid a flash, reconcile with the persisted setting, then
// follow live changes.
applyTheme(getStoredTheme());
syncThemeFromSettings();
listen<Theme>("theme-changed", (event) => applyTheme(event.payload));

// The card floats over other apps, so a stray right-click must not open the
// webview's default menu (Reload, Save as, Print, ...). Kept in dev for Inspect.
if (import.meta.env.PROD) {
  window.addEventListener("contextmenu", (e) => e.preventDefault());
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <VoiceNoteCard />
  </React.StrictMode>,
);

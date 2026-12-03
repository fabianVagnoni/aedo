import React, { useCallback, useEffect, useLayoutEffect, useRef } from "react";
import { useTranslation } from "react-i18next";
import { listen } from "@tauri-apps/api/event";
import { create } from "zustand";
import SecureInputWarning from "../SecureInputWarning";
import { DebugSettings, ModelsSettings } from "../settings";
import { ErrorBoundary } from "../ErrorBoundary";
import { FileDropOverlay } from "../FileDropOverlay";
import { SECTIONS_CONFIG, type SidebarSection } from "../Sidebar";
import { WhatsNewGate } from "../whats-new";
import ModelSelector from "../model-selector";
import NoticeChip from "../footer/NoticeChip";
import TranscriptionStatus from "../footer/TranscriptionStatus";
import type { OnboardingStep } from "../onboarding/onboardingStore";
import { useSettings } from "@/hooks/useSettings";
import { Home } from "../home/Home";
import { NavGroup, NavRow, PanelPage } from "./PanelPage";

/** A page of the panel: Home, the settings list, or one section of it. */
export type PanelView = "home" | "settings" | SidebarSection;

interface PanelNav {
  /** Pages opened from Home, the current one last; empty on Home. */
  stack: PanelView[];
  open: (view: PanelView) => void;
  back: () => void;
  /** Straight to one page from Home, as the tray menu does. */
  jump: (view: PanelView) => void;
}

export const usePanelNav = create<PanelNav>((set) => ({
  stack: [],
  open: (view) => set((s) => ({ stack: [...s.stack, view] })),
  back: () => set((s) => ({ stack: s.stack.slice(0, -1) })),
  jump: (view) => set({ stack: [view] }),
}));

interface PanelAppProps {
  onPreviewOnboarding: (step: OnboardingStep) => void;
  onRunOnboarding: () => void;
  onRunModelMigration: () => void;
}

/** The tray panel once set up: pages with a back arrow, as Mullvad's. */
export const PanelApp: React.FC<PanelAppProps> = (debug) => {
  const { t } = useTranslation();
  const { settings } = useSettings();
  const { stack, open, back, jump } = usePanelNav();
  const view: PanelView = stack[stack.length - 1] ?? "home";
  const showHistory = useCallback(() => jump("history"), [jump]);

  // The tray menu's "Settings…".
  useEffect(() => {
    const off = listen("panel-open-settings", () => jump("settings"));
    return () => {
      off.then((f) => f());
    };
  }, [jump]);

  // Each page opens at its top.
  const scroll = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    scroll.current?.scrollTo({ top: 0 });
  }, [view]);

  const sections = (Object.keys(SECTIONS_CONFIG) as SidebarSection[]).filter(
    (id) => SECTIONS_CONFIG[id].enabled(settings),
  );

  let page: React.ReactNode;
  if (view === "home") {
    page = (
      <Home
        onSettings={() => open("settings")}
        onModels={() => open("models")}
        footer={<PanelFooter onShowHistory={showHistory} />}
      />
    );
  } else if (view === "settings") {
    page = (
      <PanelPage title={t("home.settings")} onBack={back} scrollRef={scroll}>
        <SecureInputWarning />
        <NavGroup>
          {sections.map((id) => {
            const { icon: Icon, labelKey } = SECTIONS_CONFIG[id];
            return (
              <NavRow
                key={id}
                icon={<Icon width={18} height={18} />}
                label={t(labelKey)}
                onClick={() => open(id)}
              />
            );
          })}
        </NavGroup>
      </PanelPage>
    );
  } else {
    const content =
      view === "models" ? (
        <ModelsSettings onChangeLanguages={() => open("general")} />
      ) : view === "debug" ? (
        <DebugSettings
          onPreviewOnboarding={debug.onPreviewOnboarding}
          onRunOnboarding={debug.onRunOnboarding}
          onRunModelMigration={debug.onRunModelMigration}
        />
      ) : (
        React.createElement(
          SECTIONS_CONFIG[view].component ?? SECTIONS_CONFIG.general.component,
        )
      );
    page = (
      <PanelPage
        title={t(SECTIONS_CONFIG[view].labelKey)}
        onBack={back}
        scrollRef={scroll}
        // Models fills the panel: its table scrolls, not the page.
        fill={view === "models"}
      >
        {content}
      </PanelPage>
    );
  }

  return (
    <>
      <ErrorBoundary context="What's New">
        <WhatsNewGate />
      </ErrorBoundary>
      {page}
      <FileDropOverlay onDropped={showHistory} />
    </>
  );
};

/** The landing page's foot: the model in use, background work, notices. */
const PanelFooter: React.FC<{ onShowHistory: () => void }> = ({
  onShowHistory,
}) => (
  <div className="flex h-[36px] flex-none items-center justify-between gap-3 border-t border-line px-[12px] text-xs text-ink-2">
    <div className="flex min-w-0 items-center gap-3">
      <ModelSelector />
      <TranscriptionStatus onShowHistory={onShowHistory} />
    </div>
    <NoticeChip />
  </div>
);

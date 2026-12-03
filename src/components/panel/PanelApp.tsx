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
import { Home } from "../home/Home";
import { SlidersHorizontal, Wrench } from "lucide-react";
import { NavGroup, NavRow, PanelPage } from "./PanelPage";
import { GeneralPage } from "./GeneralPage";
import { AdvancedPage, INHERITED_LABELS } from "./AdvancedPage";

/**
 * A page of the panel: Home, Settings, its General and Advanced, or one of
 * Handy's sections under Advanced.
 */
export type PanelView =
  | "home"
  | "settings"
  | "settingsGeneral"
  | "settingsAdvanced"
  | SidebarSection;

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

  let page: React.ReactNode;
  if (view === "home") {
    page = (
      <Home
        onSettings={() => open("settings")}
        onModels={() => open("models")}
        footer={(withModel) => (
          <PanelFooter onShowHistory={showHistory} withModel={withModel} />
        )}
      />
    );
  } else if (view === "settings") {
    page = (
      <PanelPage title={t("home.settings")} onBack={back} scrollRef={scroll}>
        <SecureInputWarning />
        <NavGroup>
          <NavRow
            icon={<SlidersHorizontal width={18} height={18} />}
            label={t("sidebar.general")}
            detail={t("settings.panel.generalDetail")}
            onClick={() => open("settingsGeneral")}
          />
          <NavRow
            icon={<Wrench width={18} height={18} />}
            label={t("sidebar.advanced")}
            detail={t("settings.panel.advancedDetail")}
            onClick={() => open("settingsAdvanced")}
          />
        </NavGroup>
      </PanelPage>
    );
  } else if (view === "settingsGeneral") {
    page = (
      <PanelPage title={t("sidebar.general")} onBack={back} scrollRef={scroll}>
        <GeneralPage />
      </PanelPage>
    );
  } else if (view === "settingsAdvanced") {
    page = (
      <PanelPage title={t("sidebar.advanced")} onBack={back} scrollRef={scroll}>
        <AdvancedPage onOpen={open} />
      </PanelPage>
    );
  } else {
    const content =
      view === "models" ? (
        <ModelsSettings onChangeLanguages={() => open("settingsGeneral")} />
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
        title={t(INHERITED_LABELS[view] ?? SECTIONS_CONFIG[view].labelKey)}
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
const PanelFooter: React.FC<{
  onShowHistory: () => void;
  withModel: boolean;
}> = ({ onShowHistory, withModel }) => (
  <div
    className={`flex h-[36px] flex-none items-center justify-between gap-3 px-[12px] text-xs text-ink-2 ${withModel ? "border-t border-line" : ""}`}
  >
    <div className="flex min-w-0 items-center gap-3">
      {withModel && <ModelSelector />}
      <TranscriptionStatus onShowHistory={onShowHistory} />
    </div>
    <NoticeChip />
  </div>
);

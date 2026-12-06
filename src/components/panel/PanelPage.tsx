import React from "react";
import { useTranslation } from "react-i18next";
import { ChevronLeft, ChevronRight } from "lucide-react";

interface PanelPageProps {
  /** The page's name; the wordmark or anything else on the landing page. */
  title: React.ReactNode;
  /** Back to the page this one opened from; none on the landing page. */
  onBack?: () => void;
  /** Top right: the landing page's gear. */
  action?: React.ReactNode;
  /** Under the scrolling content, pinned to the panel's bottom. */
  footer?: React.ReactNode;
  /** Pages that scroll themselves (a table) take the full height instead. */
  fill?: boolean;
  scrollRef?: React.Ref<HTMLDivElement>;
  children: React.ReactNode;
}

/** A page of the tray panel: a top bar with a back arrow, then content. */
export const PanelPage: React.FC<PanelPageProps> = ({
  title,
  onBack,
  action,
  footer,
  fill = false,
  scrollRef,
  children,
}) => {
  const { t } = useTranslation();
  return (
    <div className="flex h-screen w-full flex-col overflow-hidden bg-background text-text select-none cursor-default">
      <header className="flex h-[48px] flex-none items-center gap-[2px] border-b border-line ps-[8px] pe-[8px]">
        {onBack ? (
          <button
            type="button"
            onClick={onBack}
            aria-label={t("panel.back")}
            title={t("panel.back")}
            className="grid size-[34px] flex-none cursor-pointer place-items-center rounded-lg text-ink-2 hover:bg-wash hover:text-text focus:outline-none focus-visible:ring-2 focus-visible:ring-logo-primary"
          >
            <ChevronLeft size={20} className="rtl:-scale-x-100" />
          </button>
        ) : (
          <span className="w-[8px]" />
        )}
        <h1 className="m-0 min-w-0 flex-1 truncate text-[15px] font-semibold">
          {title}
        </h1>
        {action}
      </header>
      <div
        ref={scrollRef}
        className={`min-h-0 flex-1 ${fill ? "flex flex-col overflow-hidden" : "overflow-y-auto"}`}
      >
        <div
          className={`flex flex-col gap-4 px-[12px] py-[12px] ${fill ? "min-h-0 flex-1" : ""}`}
        >
          {children}
        </div>
      </div>
      {footer}
    </div>
  );
};

/** A row that opens another page, as in Mullvad's settings. */
export const NavRow: React.FC<{
  icon?: React.ReactNode;
  label: string;
  /** Under the label, quieter. */
  detail?: string;
  /** Inside a SettingsGroup, whose rows are inset 16px, not NavGroup's 14. */
  inset?: boolean;
  onClick: () => void;
}> = ({ icon, label, detail, inset = false, onClick }) => (
  <button
    type="button"
    onClick={onClick}
    className={`flex min-h-[48px] w-full cursor-pointer items-center gap-[12px] ${inset ? "px-4" : "px-[14px]"} py-[8px] text-start hover:bg-wash focus:outline-none focus-visible:bg-wash`}
  >
    {icon && <span className="flex-none text-ink-2">{icon}</span>}
    <span className="min-w-0 flex-1">
      <span className="block text-sm font-medium">{label}</span>
      {detail && (
        <span className="block truncate text-xs text-ink-3">{detail}</span>
      )}
    </span>
    <ChevronRight size={16} className="flex-none text-ink-3 rtl:-scale-x-100" />
  </button>
);

/** Rows in one rounded box, as SettingsGroup draws settings. */
export const NavGroup: React.FC<{ children: React.ReactNode }> = ({
  children,
}) => (
  <div className="overflow-hidden rounded-lg border border-line bg-background divide-y divide-line">
    {children}
  </div>
);

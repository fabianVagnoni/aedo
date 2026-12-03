import React from "react";
import { useTranslation } from "react-i18next";
import { AudioLines, Cog } from "lucide-react";
import { useSettings } from "@/hooks/useSettings";
import { SECTIONS_CONFIG, type SidebarSection } from "../Sidebar";
import { NavGroup, NavRow } from "./PanelPage";

/** Handy's sections, in the order Advanced lists them. */
const INHERITED: SidebarSection[] = [
  "general",
  "advanced",
  "models",
  "postprocessing",
  "history",
  "debug",
  "about",
];

/** Their names here: Handy's General and Advanced need new ones. */
export const INHERITED_LABELS: Partial<Record<SidebarSection, string>> = {
  general: "settings.panel.inheritedGeneral",
  advanced: "settings.panel.inheritedAdvanced",
};
const ICONS: Partial<Record<SidebarSection, React.ReactNode>> = {
  general: <AudioLines width={18} height={18} />,
  advanced: <Cog width={18} height={18} />,
};

/** Every setting Handy has, in its own sections. */
export const AdvancedPage: React.FC<{
  onOpen: (section: SidebarSection) => void;
}> = ({ onOpen }) => {
  const { t } = useTranslation();
  const { settings } = useSettings();
  return (
    <NavGroup>
      {INHERITED.filter((id) => SECTIONS_CONFIG[id].enabled(settings)).map(
        (id) => {
          const { icon: Icon, labelKey } = SECTIONS_CONFIG[id];
          return (
            <NavRow
              key={id}
              icon={ICONS[id] ?? <Icon width={18} height={18} />}
              label={t(INHERITED_LABELS[id] ?? labelKey)}
              onClick={() => onOpen(id)}
            />
          );
        },
      )}
    </NavGroup>
  );
};

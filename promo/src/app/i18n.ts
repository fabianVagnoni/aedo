// Takes the place of the app's src/i18n/index.ts, which finds its languages
// with Vite's import.meta.glob. Same words, from the app's own files.
import i18n from "i18next";
import { initReactI18next } from "react-i18next";
import en from "../../../src/i18n/locales/en/translation.json";
import es from "../../../src/i18n/locales/es/translation.json";

i18n.use(initReactI18next).init({
  resources: { en: { translation: en }, es: { translation: es } },
  lng: "en",
  fallbackLng: "en",
  interpolation: { escapeValue: false },
  react: { useSuspense: false },
});

/** The films set the language themselves (AppCard, AppPill). */
export const syncLanguageFromSettings = async (): Promise<void> => {};

export default i18n;

// How Remotion bundles the app's own code. Used by the CLI (remotion.config.ts)
// and by the scripts that render through @remotion/renderer.
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { enableTailwind } from "@remotion/tailwind-v4";

const here = dirname(fileURLToPath(import.meta.url));

export const webpackOverride = (config) => {
  const withTailwind = enableTailwind(config);
  return {
    ...withTailwind,
    resolve: {
      ...withTailwind.resolve,
      alias: {
        ...withTailwind.resolve?.alias,
        // One React: files under ../src would otherwise load the app's copy.
        react: join(here, "node_modules/react"),
        "react-dom": join(here, "node_modules/react-dom"),
        // The app's own i18n finds its languages with Vite's import.meta.glob.
        "@/i18n$": join(here, "src/app/i18n.ts"),
        "@": join(here, "../src"),
      },
    },
  };
};

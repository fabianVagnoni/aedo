import { Config } from "@remotion/cli/config";
import { webpackOverride } from "./webpack-override.mjs";

// PNG frames: flat colour and small text, which JPEG smears.
Config.setVideoImageFormat("png");
// The HD standard, written into the file. Without it players guess, and the
// terracotta comes out orange.
Config.setColorSpace("bt709");
Config.setEntryPoint("src/index.ts");
Config.overrideWebpackConfig(webpackOverride);

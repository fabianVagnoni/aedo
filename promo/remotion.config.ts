import { Config } from "@remotion/cli/config";
import { webpackOverride } from "./webpack-override.mjs";

// PNG frames: flat colour and small text, which JPEG smears.
Config.setVideoImageFormat("png");
Config.setEntryPoint("src/index.ts");
Config.overrideWebpackConfig(webpackOverride);

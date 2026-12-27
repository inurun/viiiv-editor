import babel from "@rolldown/plugin-babel";
import { reactCompilerPreset } from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

export default defineConfig({
  define: { __DEV__: "true" },
  plugins: [babel({ presets: [reactCompilerPreset()] })],
  resolve: {
    alias: {
      "react-native": fileURLToPath(new URL("test/react-native.tsx", import.meta.url)),
    },
  },
});

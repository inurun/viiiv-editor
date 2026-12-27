import babel from "@rolldown/plugin-babel";
import { reactCompilerPreset } from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

const stub = (file: string) => fileURLToPath(new URL(`test/${file}`, import.meta.url));

export default defineConfig({
  define: { __DEV__: "true" },
  plugins: [babel({ presets: [reactCompilerPreset()] })],
  resolve: {
    alias: [
      { find: "react-native", replacement: stub("react-native.tsx") },
      { find: /^expo-.*$/, replacement: stub("expo.ts") },
    ],
  },
});

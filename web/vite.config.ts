import preact from "@preact/preset-vite";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [preact()],
  build: {
    target: "es2020",
    // Plain names, so rebuilding replaces files instead of piling up new ones.
    rollupOptions: { output: { entryFileNames: "assets/app.js", assetFileNames: "assets/[name][extname]" } },
  },
  server: {
    // `npm run dev` serves the page; the Rust server on 1717 does the rest.
    proxy: { "/ws": { target: "ws://localhost:1717", ws: true }, "/api": "http://localhost:1717" },
  },
});

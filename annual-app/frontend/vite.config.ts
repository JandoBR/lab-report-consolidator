import { existsSync } from "node:fs";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

if (!existsSync(new URL("./node_modules", import.meta.url))) {
  throw new Error(
    "Falta annual-app/frontend/node_modules: ejecuta `ln -s ../../frontend/node_modules annual-app/frontend/node_modules` (o `mklink /D` en Windows)",
  );
}

// Corre dentro del WebView de Tauri. Reutiliza los componentes base de la app
// principal (`../../frontend/src`); las dependencias son las mismas.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  resolve: { dedupe: ["react", "react-dom"] },
  server: {
    host: "127.0.0.1",
    port: 1421,
    strictPort: true,
    fs: { allow: ["../.."] },
  },
  build: { target: "esnext", outDir: "dist" },
});

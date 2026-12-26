import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

declare const process: { env: Record<string, string | undefined> };

// Em desenvolvimento, a API roda no servidor Rust (NOVA_BIND_ADDR, padrão 127.0.0.1:8080).
// O proxy mantém tudo na mesma origem, como em produção (sem CORS).
const api = process.env.NOVA_API_URL ?? "http://127.0.0.1:8080";

export default defineConfig({
  plugins: [react()],
  server: {
    port: 5173,
    proxy: { "/api": api, "/health": api },
  },
  build: {
    outDir: "dist",
    sourcemap: false,
    assetsDir: "assets",
  },
});

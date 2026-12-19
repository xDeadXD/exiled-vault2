import fs from "node:fs";
import { resolve } from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

const host = process.env.TAURI_DEV_HOST;
const DEV_UA =
  "ExileVaultII/1.1.4 (https://github.com/exilevault/exile-vault-2; dev-preview)";

const DEV_STASH_REF_FILES: Record<string, string> = {
  abyss: "20261207195726_1.jpg",
  currency: "20261207195705_1.jpg",
  socketables: "v1_0_socketables_runes.jpg",
  "socketables:runes": "v1_0_socketables_runes.jpg",
  "socketables:kalguuran_runes": "v1_0_socketables_kalguuran_runes.jpg",
  "socketables:soul_cores": "v1_0_socketables_soul_cores.jpg",
  "socketables:idols": "20261207195716_1.jpg",
  "socketables:ancient_augments": "20261207195718_1.jpg",
  essence: "20261207195710_1.jpg",
  breach: "20261207195731_1.jpg",
  "breach:catalysts": "20261207195731_1.jpg",
  delirium: "20261207195728_1.jpg",
  ritual: "20261207195722_1.jpg",
  fragments: "20261207195707_1.jpg",
  "fragments:fragments": "20261207195707_1.jpg",
  "fragments:tablets": "empty-examples/20261207195952_1.jpg",
  "fragments:trials": "empty-examples/20261207195954_1.jpg",
  expedition: "v1_0_expedition.jpg",
};

/** Dev-only read-only backdrop + sample items + in-memory trade2 static data cache (prevents GGG spam on reloads). */
function devStashRefBackdropPlugin(): Plugin {
  const staticMemCache = new Map<string, { fetchedAt: number; body: Buffer }>();
  const STATIC_TTL_MS = 24 * 60 * 60 * 1000;

  return {
    name: "ev-dev-stash-ref-backdrop",
    configureServer(server) {
      server.middlewares.use("/ev-dev-stash-ref", (req, res, next) => {
        const rawUrl = req.url ?? "";
        const [rawPath, rawQuery] = rawUrl.split("?");
        const key = rawPath.replace(/^\/+/, "").toLowerCase();
        const sub = rawQuery
          ? (new URLSearchParams(rawQuery).get("sub") ?? "").trim().toLowerCase()
          : "";
        const fileName =
          (sub ? DEV_STASH_REF_FILES[`${key}:${sub}`] : undefined) ?? DEV_STASH_REF_FILES[key];
        if (!fileName) {
          next();
          return;
        }
        const fullPath = resolve(__dirname, "references", "stash-tabs", fileName);
        if (!fs.existsSync(fullPath)) {
          res.statusCode = 404;
          res.end("Not found");
          return;
        }
        const bytes = fs.readFileSync(fullPath);
        const isJpeg = bytes.length >= 3 && bytes[0] === 0xff && bytes[1] === 0xd8;
        res.setHeader("Content-Type", isJpeg ? "image/jpeg" : "image/png");
        res.setHeader("Cache-Control", "no-cache");
        res.end(bytes);
      });

      server.middlewares.use("/ev-dev-sample-items", (_req, res) => {
        const fullPath = resolve(__dirname, "references", "sample_items", "Samples.txt");
        if (!fs.existsSync(fullPath)) {
          res.statusCode = 404;
          res.end("");
          return;
        }
        res.setHeader("Content-Type", "text/plain; charset=utf-8");
        res.setHeader("Cache-Control", "no-cache");
        res.end(fs.readFileSync(fullPath));
      });

      server.middlewares.use("/ev-dev-trade-static", async (req, res, next) => {
        const key = (req.url ?? "").replace(/^\/+/, "").split("?")[0].toLowerCase();
        if (key !== "stats" && key !== "items" && key !== "filters") {
          next();
          return;
        }
        const cached = staticMemCache.get(key);
        if (cached && Date.now() - cached.fetchedAt < STATIC_TTL_MS) {
          res.setHeader("Content-Type", "application/json; charset=utf-8");
          res.setHeader("X-ExileVault-DevCache", "HIT");
          res.end(cached.body);
          return;
        }
        try {
          const upstream = await fetch(`https://www.pathofexile.com/api/trade2/data/${key}`, {
            headers: { "User-Agent": DEV_UA, Accept: "application/json" },
          });
          if (!upstream.ok) {
            res.statusCode = upstream.status;
            res.end(await upstream.text());
            return;
          }
          const buf = Buffer.from(await upstream.arrayBuffer());
          staticMemCache.set(key, { fetchedAt: Date.now(), body: buf });
          res.setHeader("Content-Type", "application/json; charset=utf-8");
          res.setHeader("X-ExileVault-DevCache", "MISS");
          res.end(buf);
        } catch (err) {
          res.statusCode = 502;
          res.end(String(err));
        }
      });
    },
  };
}

export default defineConfig({
  plugins: [react(), tailwindcss(), devStashRefBackdropPlugin()],
  resolve: {
    alias: {
      "@": resolve(__dirname, "src"),
    },
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
    // Dev-only read-only proxy so standalone Vite browser QA sees 100% live poe.ninja
    // data and real poe2db/poecdn artwork without CORS errors (Tauri desktop uses Rust).
    proxy: {
      "/ev-proxy/ninja-assets": {
        target: "https://assets.poe.ninja",
        changeOrigin: true,
        rewrite: (path) => path.replace(/^\/ev-proxy\/ninja-assets/, ""),
        headers: { "User-Agent": DEV_UA },
      },
      "/ev-proxy/poe-ninja": {
        target: "https://poe.ninja",
        changeOrigin: true,
        rewrite: (path) => path.replace(/^\/ev-proxy\/poe-ninja/, ""),
        headers: { "User-Agent": DEV_UA },
      },
      "/ev-proxy/poe2-trade": {
        target: "https://www.pathofexile.com",
        changeOrigin: true,
        rewrite: (path) => path.replace(/^\/ev-proxy\/poe2-trade/, ""),
        headers: { "User-Agent": DEV_UA },
      },
      "/ev-proxy/poecdn": {
        target: "https://web.poecdn.com",
        changeOrigin: true,
        rewrite: (path) => path.replace(/^\/ev-proxy\/poecdn/, ""),
        headers: { "User-Agent": DEV_UA },
      },
      "/ev-proxy/poe2db": {
        target: "https://cdn.poe2db.tw",
        changeOrigin: true,
        rewrite: (path) => path.replace(/^\/ev-proxy\/poe2db/, ""),
        headers: { "User-Agent": DEV_UA },
      },
      "/ev-proxy/poe2scout": {
        target: "https://api.poe2scout.com",
        changeOrigin: true,
        rewrite: (path) => path.replace(/^\/ev-proxy\/poe2scout/, ""),
        headers: { "User-Agent": DEV_UA },
      },
    },
  },
  build: {
    target: ["es2021", "chrome105", "safari13"],
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes("/node_modules/zrender/")) return "zrender";
          if (id.includes("/node_modules/echarts/")) return "echarts";
          if (id.includes("/node_modules/")) return "vendor";
          if (id.includes("/data/") && id.endsWith(".json")) return "game-data";
        },
      },
      input: {
        main: resolve(__dirname, "index.html"),
        hud: resolve(__dirname, "hud.html"),
      },
    },
  },
});

import fs from "node:fs";
import { resolve } from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

const host = process.env.TAURI_DEV_HOST;
const APP_VERSION: string = (() => {
  try {
    const pkg = JSON.parse(fs.readFileSync(resolve(__dirname, "package.json"), "utf8")) as {
      version?: string;
    };
    return typeof pkg.version === "string" && pkg.version.trim() ? pkg.version.trim() : "1.1.6";
  } catch {
    return "1.1.6";
  }
})();
const DEV_UA = `ExileVaultII/${APP_VERSION} (https://github.com/xDeadXD/exiled-vault2; contact: github.com/xDeadXD/exiled-vault2/issues; dev-preview)`;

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

// Closed verified locale origin table for browser-dev preview transport.
// Only verified global Trade2 search origins (`en`, `de`, `ja`, `ko`) are enabled for live search/fetch;
// static data may also fetch verified static-feed locales (`fr`, `es`, `pt-br`, `ru`, `th`) without cookies.
const DEV_TRADE_STATIC_ORIGINS: Record<string, string> = {
  en: "https://www.pathofexile.com",
  de: "https://de.pathofexile.com",
  fr: "https://fr.pathofexile.com",
  es: "https://es.pathofexile.com",
  "pt-br": "https://br.pathofexile.com",
  ru: "https://ru.pathofexile.com",
  ja: "https://jp.pathofexile.com",
  th: "https://th.pathofexile.com",
  ko: "https://poe.kakaogames.com",
};

const DEV_TRADE_SEARCH_ORIGINS: Record<string, string> = {
  en: "https://www.pathofexile.com",
  de: "https://de.pathofexile.com",
  ja: "https://jp.pathofexile.com",
  ko: "https://poe.kakaogames.com",
};

interface DevRateScope {
  nextAllowedAt: number;
}

/** Dev-only read-only backdrop + sample items + constrained, rate-limited, cookie-stripping Trade2 transport. */
function devStashRefBackdropPlugin(): Plugin {
  const staticMemCache = new Map<string, { fetchedAt: number; body: Buffer }>();
  const staticInFlight = new Map<string, Promise<{ status: number; body: Buffer }>>();
  const rateScopes = new Map<string, DevRateScope>();
  const STATIC_TTL_MS = 24 * 60 * 60 * 1000;

  const checkRateBudget = (scope: string): number => {
    const entry = rateScopes.get(scope);
    if (!entry) return 0;
    const remMs = entry.nextAllowedAt - Date.now();
    return remMs > 0 ? Math.ceil(remMs / 1000) : 0;
  };

  const recordSend = (scope: string, minSpacingMs = 350) => {
    const cur = rateScopes.get(scope)?.nextAllowedAt ?? 0;
    rateScopes.set(scope, { nextAllowedAt: Math.max(cur, Date.now() + minSpacingMs) });
  };

  const updateRateFromHeaders = (scope: string, headers: Headers) => {
    let until = rateScopes.get(scope)?.nextAllowedAt ?? Date.now();
    const retryAfterRaw = headers.get("retry-after");
    if (retryAfterRaw) {
      const secs = Number.parseInt(retryAfterRaw.trim(), 10);
      if (Number.isFinite(secs) && secs > 0) {
        until = Math.max(until, Date.now() + (secs + 1) * 1000);
      }
    }
    const rulesRaw = headers.get("x-rate-limit-rules");
    if (rulesRaw) {
      for (const rule of rulesRaw.split(",").map((r) => r.trim().toLowerCase()).filter(Boolean)) {
        const limitStr = headers.get(`x-rate-limit-${rule}`) ?? "";
        const stateStr = headers.get(`x-rate-limit-${rule}-state`) ?? "";
        const limParts = limitStr.split(",").map((s) => s.trim());
        const stParts = stateStr.split(",").map((s) => s.trim());
        for (let i = 0; i < limParts.length; i++) {
          const [maxHits, periodSecs] = limParts[i].split(":").map(Number);
          const [curHits, , activePenalty] = (stParts[i] ?? "").split(":").map(Number);
          if (Number.isFinite(activePenalty) && activePenalty > 0) {
            until = Math.max(until, Date.now() + (activePenalty + 1) * 1000);
          } else if (
            Number.isFinite(maxHits) &&
            Number.isFinite(curHits) &&
            Number.isFinite(periodSecs) &&
            periodSecs > 0 &&
            periodSecs < 3600 &&
            curHits >= Math.max(1, maxHits - 1)
          ) {
            until = Math.max(until, Date.now() + Math.min(periodSecs, 60) * 1000);
          }
        }
      }
    }
    rateScopes.set(scope, { nextAllowedAt: until });
  };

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
        const rawUrl = req.url ?? "";
        const [rawPath, rawQuery] = rawUrl.split("?");
        const key = rawPath.replace(/^\/+/, "").toLowerCase();
        if (key !== "stats" && key !== "items" && key !== "filters") {
          next();
          return;
        }
        const params = new URLSearchParams(rawQuery ?? "");
        const reqLocale = (params.get("locale") ?? "en").trim().toLowerCase();
        const force = params.get("force") === "1";
        const origin = DEV_TRADE_STATIC_ORIGINS[reqLocale];
        if (!origin) {
          res.statusCode = 400;
          res.end(`Unsupported locale '${reqLocale}'`);
          return;
        }
        const cacheKey = `${reqLocale}:${key}`;
        const cached = staticMemCache.get(cacheKey);
        if (!force && cached && Date.now() - cached.fetchedAt < STATIC_TTL_MS) {
          res.setHeader("Content-Type", "application/json; charset=utf-8");
          res.setHeader("X-ExileVault-DevCache", "HIT");
          res.end(cached.body);
          return;
        }
        let flight = staticInFlight.get(cacheKey);
        if (!flight) {
          const waitMs = Math.max(0, (rateScopes.get("trade2:static")?.nextAllowedAt ?? 0) - Date.now());
          if (waitMs > 2500) {
            const waitSecs = Math.ceil(waitMs / 1000);
            res.statusCode = 429;
            res.setHeader("Retry-After", String(waitSecs));
            res.end(JSON.stringify({ error: { message: `Trade is busy — ready in ${waitSecs}s` } }));
            return;
          }
          recordSend("trade2:static", 350);
          flight = (async () => {
            if (waitMs > 0) {
              await new Promise((r) => setTimeout(r, waitMs));
            }
            const upstream = await fetch(`${origin}/api/trade2/data/${key}`, {
              headers: { "User-Agent": DEV_UA, Accept: "application/json" },
              redirect: "manual",
            });
            updateRateFromHeaders("trade2:static", upstream.headers);
            if (upstream.status >= 300 && upstream.status < 400) {
              return {
                status: 502,
                body: Buffer.from("Blocked cross-origin redirect on static feed."),
              };
            }
            const buf = Buffer.from(await upstream.arrayBuffer());
            if (upstream.ok) {
              staticMemCache.set(cacheKey, { fetchedAt: Date.now(), body: buf });
            }
            return { status: upstream.status, body: buf };
          })().finally(() => {
            staticInFlight.delete(cacheKey);
          });
          staticInFlight.set(cacheKey, flight);
        }
        try {
          const outcome = await flight;
          res.statusCode = outcome.status;
          res.setHeader("Content-Type", "application/json; charset=utf-8");
          res.setHeader("X-ExileVault-DevCache", "MISS");
          res.end(outcome.body);
        } catch (err) {
          res.statusCode = 502;
          res.end(String(err));
        }
      });

      // Constrained, cookie-stripping, redirect-blocking, rate-limited Trade2 dev transport.
      // Replaces any open reverse proxy: only approved search/fetch paths on verified global origins.
      server.middlewares.use("/ev-proxy/poe2-trade", async (req, res) => {
        const rawUrl = req.url ?? "";
        const [rawPath, rawQuery] = rawUrl.split("?");
        const params = new URLSearchParams(rawQuery ?? "");
        const headerLocale =
          typeof req.headers["x-exilevault-locale"] === "string"
            ? req.headers["x-exilevault-locale"]
            : "";
        const reqLocale = (params.get("locale") ?? headerLocale ?? "en").trim().toLowerCase() || "en";
        params.delete("locale");

        const origin = DEV_TRADE_SEARCH_ORIGINS[reqLocale];
        if (!origin) {
          res.statusCode = 400;
          res.end(JSON.stringify({ error: { message: `Trade search is not enabled for locale '${reqLocale}'.` } }));
          return;
        }
        if (!rawPath || rawPath.includes("..") || rawPath.includes("\\")) {
          res.statusCode = 403;
          res.end("Blocked malformed path");
          return;
        }

        const method = (req.method ?? "GET").toUpperCase();
        const isSearch =
          method === "POST" && /^\/api\/trade2\/search\/poe2\/[^/?#]+$/.test(rawPath);
        const isFetch =
          method === "GET" && /^\/api\/trade2\/fetch\/[A-Za-z0-9,_ -]+$/.test(rawPath);
        if (!isSearch && !isFetch) {
          res.statusCode = 403;
          res.end("Blocked unapproved Trade2 path or method");
          return;
        }

        const scope = isSearch ? "trade2:search" : "trade2:fetch";
        const waitSecs = checkRateBudget(scope);
        if (waitSecs > 0) {
          res.statusCode = 429;
          res.setHeader("Retry-After", String(waitSecs));
          res.setHeader("Content-Type", "application/json; charset=utf-8");
          res.end(JSON.stringify({ error: { message: `Trade is busy — ready in ${waitSecs}s` } }));
          return;
        }

        let bodyText: string | undefined;
        if (isSearch) {
          const chunks: Buffer[] = [];
          let totalBytes = 0;
          for await (const chunk of req) {
            const buf = Buffer.isBuffer(chunk) ? chunk : Buffer.from(chunk);
            totalBytes += buf.length;
            if (totalBytes > 256 * 1024) {
              res.statusCode = 413;
              res.end("Request body too large");
              return;
            }
            chunks.push(buf);
          }
          bodyText = Buffer.concat(chunks).toString("utf8");
        }

        const cleanQuery = params.toString();
        const upstreamUrl = `${origin}${rawPath}${cleanQuery ? `?${cleanQuery}` : ""}`;
        recordSend(scope, 400);
        try {
          // Strictly omit all Cookie, Authorization, and account headers on dev transport
          const upstream = await fetch(upstreamUrl, {
            method,
            headers: isSearch
              ? {
                  "User-Agent": DEV_UA,
                  Accept: "application/json",
                  "Content-Type": "application/json",
                }
              : {
                  "User-Agent": DEV_UA,
                  Accept: "application/json",
                },
            body: bodyText,
            redirect: "manual",
          });
          updateRateFromHeaders(scope, upstream.headers);
          if (upstream.status >= 300 && upstream.status < 400) {
            res.statusCode = 502;
            res.end(JSON.stringify({ error: { message: "Blocked cross-origin redirect." } }));
            return;
          }
          const retryAfter = upstream.headers.get("retry-after");
          if (retryAfter) {
            res.setHeader("Retry-After", retryAfter);
          }
          res.statusCode = upstream.status;
          res.setHeader("Content-Type", "application/json; charset=utf-8");
          res.end(Buffer.from(await upstream.arrayBuffer()));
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
          if (
            id.includes("/src/lib/priceCheck.ts") ||
            id.includes("/src/lib/clipboardParser.ts") ||
            id.includes("/src/lib/clipboardLocales.ts") ||
            id.includes("/src/lib/modScorer.ts")
          ) {
            return "price-check-engine";
          }
        },
      },
      input: {
        main: resolve(__dirname, "index.html"),
        hud: resolve(__dirname, "hud.html"),
      },
    },
  },
});

import { isTauriRuntime } from "@/lib/tauri";

const ALLOWED_ICON_PREFIXES = [
  "https://ddragon.leagueoflegends.com/",
  "https://game.gtimg.cn/",
];

/**
 * Rewrite allowlisted League CDN icon URLs (`ddragon.leagueoflegends.com` / `game.gtimg.cn`)
 * to the local disk-cached Tauri custom URI scheme (`http://lkicon.localhost/img?u=...`)
 * when running inside Tauri, eliminating opening-15s remote HTTPS icon storms over LoL.
 */
export function cachedIconUrl(rawUrl?: string | null): string {
  if (!rawUrl) return "";
  if (!isTauriRuntime()) return rawUrl;
  if (rawUrl.startsWith("http://lkicon.localhost/")) return rawUrl;
  for (const prefix of ALLOWED_ICON_PREFIXES) {
    if (rawUrl.startsWith(prefix)) {
      return `http://lkicon.localhost/img?u=${encodeURIComponent(rawUrl)}`;
    }
  }
  return rawUrl;
}

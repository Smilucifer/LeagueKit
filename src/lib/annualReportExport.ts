import { safeInvoke } from "@/lib/tauri";
import annualReportCss from "@/styles/annualReport.css?raw";

export type AnnualExportPreset = "essence" | "full" | "card";

const ESSENCE_SECTION_IDS = new Set([
  "ar-p01",
  "ar-p03",
  "ar-p05",
  "ar-p06",
  "ar-p07",
  "ar-p08",
  "ar-p10",
  "ar-p13",
]);

function extractOriginalImageUrl(src: string): string | null {
  if (!src || src.startsWith("data:")) return null;
  if (src.startsWith("http://lkicon.localhost/img")) {
    try {
      const parsed = new URL(src);
      return parsed.searchParams.get("u");
    } catch {
      return null;
    }
  }
  if (
    src.startsWith("https://ddragon.leagueoflegends.com/") ||
    src.startsWith("https://game.gtimg.cn/")
  ) {
    return src;
  }
  return null;
}

function utf8ToBase64(input: string): string {
  const bytes = new TextEncoder().encode(input);
  const chunkSize = 0x8000;
  const parts: string[] = [];
  for (let i = 0; i < bytes.length; i += chunkSize) {
    const slice = bytes.subarray(i, i + chunkSize);
    let bin = "";
    for (let j = 0; j < slice.length; j++) {
      bin += String.fromCharCode(slice[j]);
    }
    parts.push(bin);
  }
  return btoa(parts.join(""));
}

function loadSvgToPngBase64(svgMarkup: string, width: number, height: number, scale: number): Promise<string> {
  return new Promise((resolve, reject) => {
    // Must use data:image/svg+xml;base64 instead of blob: URL — Chromium/WebView2 taints
    // <canvas> when drawing a blob: SVG containing <foreignObject>.
    const dataUrlSvg = `data:image/svg+xml;base64,${utf8ToBase64(svgMarkup)}`;
    const img = new Image();
    img.onload = () => {
      try {
        const canvas = document.createElement("canvas");
        canvas.width = Math.round(width * scale);
        canvas.height = Math.round(height * scale);
        const ctx = canvas.getContext("2d");
        if (!ctx) {
          reject(new Error("Canvas 2D context unavailable"));
          return;
        }
        ctx.scale(scale, scale);
        ctx.drawImage(img, 0, 0, width, height);
        const dataUrl = canvas.toDataURL("image/png");
        resolve(dataUrl);
      } catch (err) {
        reject(err);
      }
    };
    img.onerror = () => {
      reject(new Error("Failed to rasterize section SVG"));
    };
    img.src = dataUrlSvg;
  });
}

async function renderSectionToPngBase64(
  section: HTMLElement,
  dataUriMap: Record<string, string>,
  scale: number
): Promise<string> {
  const rect = section.getBoundingClientRect();
  // Lock export width to canonical 430px and ceil height to prevent 1px seams under 125%/150% DPI scaling
  const width = 430;
  const height = Math.max(1, Math.ceil(rect.height));

  const clone = section.cloneNode(true) as HTMLElement;

  // Replace live <canvas> elements (e.g. Fermat spiral) with crisp PNG <img> snapshots
  const origCanvases = Array.from(section.querySelectorAll("canvas"));
  const cloneCanvases = Array.from(clone.querySelectorAll("canvas"));
  origCanvases.forEach((origC, idx) => {
    const targetC = cloneCanvases[idx];
    if (!targetC) return;
    try {
      const img = document.createElement("img");
      img.src = origC.toDataURL("image/png");
      img.style.width = origC.style.width || `${origC.clientWidth}px`;
      img.style.height = origC.style.height || `${origC.clientHeight}px`;
      img.style.display = "block";
      img.style.margin = "0 auto";
      targetC.replaceWith(img);
    } catch {
      // Ignore tainted canvas
    }
  });

  // Inline every <img> src with Rust-cached data: URI so SVG foreignObject never fails CORS
  const cloneImgs = Array.from(clone.querySelectorAll("img"));
  for (const img of cloneImgs) {
    img.removeAttribute("srcset");
    const rawAttr = img.getAttribute("data-orig-url") || img.getAttribute("src") || "";
    const origUrl = extractOriginalImageUrl(rawAttr) || extractOriginalImageUrl(img.src);
    if (origUrl && dataUriMap[origUrl]) {
      img.setAttribute("src", dataUriMap[origUrl]);
    } else if (!img.getAttribute("src")?.startsWith("data:")) {
      // Prevent broken external requests inside foreignObject
      img.removeAttribute("src");
      img.style.opacity = "0";
    }
  }

  const wrapper = document.createElement("div");
  wrapper.setAttribute("xmlns", "http://www.w3.org/1999/xhtml");
  wrapper.className = "lk-annual-poster";
  wrapper.style.width = `${width}px`;
  wrapper.style.margin = "0";
  wrapper.appendChild(clone);

  const serializer = new XMLSerializer();
  const xhtml = serializer.serializeToString(wrapper);
  const safeCss = annualReportCss.replace(/]]>/g, "]]]]><![CDATA[>");

  const svgMarkup = `<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}">
  <style><![CDATA[${safeCss}]]></style>
  <foreignObject x="0" y="0" width="${width}" height="${height}">${xhtml}</foreignObject>
</svg>`;

  return loadSvgToPngBase64(svgMarkup, width, height, scale);
}

/**
 * Render selected annual report screens independently at 2x scale (avoiding WebView2's 16,384px
 * single-canvas limit) and stitch them vertically into a crisp lossless PNG via Rust `image` crate.
 */
export async function exportAnnualReportSlices(
  posterEl: HTMLElement,
  preset: AnnualExportPreset,
  filename: string,
  onProgress?: (current: number, total: number) => void
): Promise<string> {
  const allSections = Array.from(posterEl.querySelectorAll<HTMLElement>("section[data-ar-screen]"));
  const targetSections = allSections.filter((sec) => {
    const id = sec.getAttribute("data-ar-screen") || "";
    if (preset === "card") return id === "ar-p13";
    if (preset === "essence") return ESSENCE_SECTION_IDS.has(id);
    return true;
  });

  if (targetSections.length === 0) {
    throw new Error("未找到可导出的报告页面");
  }

  // Collect all unique allowlisted remote URLs from target sections and resolve via Rust icon_cache
  const urlSet = new Set<string>();
  for (const sec of targetSections) {
    for (const img of Array.from(sec.querySelectorAll("img"))) {
      const raw = img.getAttribute("data-orig-url") || img.getAttribute("src") || "";
      const extracted = extractOriginalImageUrl(raw) || extractOriginalImageUrl(img.src);
      if (extracted) urlSet.add(extracted);
    }
  }

  const dataUriMap =
    (await safeInvoke<Record<string, string>>("resolve_report_images_data_uri", {
      urls: Array.from(urlSet),
    })) ?? {};

  const slices: string[] = [];
  for (let i = 0; i < targetSections.length; i++) {
    onProgress?.(i + 1, targetSections.length);
    const pngBase64 = await renderSectionToPngBase64(targetSections[i], dataUriMap, 2);
    slices.push(pngBase64);
  }

  const savedPath = await safeInvoke<string>("export_annual_report_png", {
    slicesBase64: slices,
    filename,
  });

  if (!savedPath) {
    throw new Error("仅在 LeagueKit 桌面客户端中支持保存 PNG 文件");
  }
  return savedPath;
}

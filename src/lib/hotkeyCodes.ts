/** LoL core combat/UI keys that should trigger a gentle warning if bound bare without modifiers. */
export const LOL_HIGH_FREQ_KEYS = new Set<string>([
  "Q",
  "W",
  "E",
  "R",
  "D",
  "F",
  "B",
  "P",
  "Tab",
  "1",
  "2",
  "3",
  "4",
]);

/** Translate a physical `KeyboardEvent.code` into the canonical LeagueKit hotkey token. */
export function mapKeyboardCodeToToken(code: string): string | null {
  if (/^F([1-9]|1[0-2])$/.test(code)) return code;
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (/^Numpad[0-9]$/.test(code)) return code;
  switch (code) {
    case "Backquote":
      return "`";
    case "Minus":
      return "-";
    case "Equal":
      return "=";
    case "BracketLeft":
      return "[";
    case "BracketRight":
      return "]";
    case "Backslash":
      return "\\";
    case "Semicolon":
      return ";";
    case "Quote":
      return "'";
    case "Comma":
      return ",";
    case "Period":
      return ".";
    case "Slash":
      return "/";
    case "Space":
      return "Space";
    case "Tab":
      return "Tab";
    case "Insert":
      return "Insert";
    case "Delete":
      return "Delete";
    case "Home":
      return "Home";
    case "End":
      return "End";
    case "PageUp":
      return "PageUp";
    case "PageDown":
      return "PageDown";
    case "ArrowUp":
      return "Up";
    case "ArrowDown":
      return "Down";
    case "ArrowLeft":
      return "Left";
    case "ArrowRight":
      return "Right";
    case "NumpadAdd":
    case "NumpadSubtract":
    case "NumpadMultiply":
    case "NumpadDivide":
    case "NumpadDecimal":
      return code;
    default:
      return null;
  }
}

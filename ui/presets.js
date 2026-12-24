// Each one is a few changes to the standard design.
const PRESETS = [
  { name: "Midnight", d: {} },
  { name: "Minimal", d: { background: { kind: "color", color: "#101114" }, accent: "#ffffff", text: "#d9dce2", text_on: "#101114", panel_solid: 0, select: "line", round: 4, title: "", menu: { x: 50, y: 36, w: 30 }, timer: "bar", hint: false } },
  { name: "Arch", d: { background: { kind: "gradient", color: "#0f3b57", color2: "#07131c", angle: 180 }, accent: "#1793d1", panel: "#04101a", title: "Arch Linux", select: "fill" } },
  { name: "Sunset", d: { background: { kind: "gradient", color: "#f0814a", color2: "#4a1c58", angle: 180 }, accent: "#ffb454", text: "#fff6ee", text_on: "#3b1330", panel: "#2a0f33", panel_solid: 55, round: 20, title: "Good to see you" } },
  { name: "Forest", d: { background: { kind: "gradient", color: "#21493a", color2: "#0c1b17", angle: 200 }, accent: "#7bc77e", text: "#eaf5ea", text_on: "#0c1b17", panel: "#0a1613", select: "outline", title: "" , menu: { x: 26, y: 26, w: 38 }, timer: "circle", timer_at: { x: 78, y: 42, w: 20 } } },
  { name: "Terminal", d: { background: { kind: "color", color: "#050805" }, accent: "#39d353", text: "#7ee787", text_on: "#050805", font: "Noto Sans Mono", panel_solid: 0, round: 2, icons: false, select: "outline", title: "boot:", title_size: 34, title_at: { x: 25, y: 20 }, menu: { x: 38, y: 27, w: 44 }, timer: "bar", timer_at: { x: 38, y: 84, w: 44 }, hint: true } },
  { name: "Paper", d: { background: { kind: "color", color: "#ece7dc" }, accent: "#d9593d", text: "#2a2a2e", text_on: "#ffffff", panel: "#ffffff", panel_solid: 70, round: 8, select: "line", title: "What shall we start?", title_size: 44 } },
  { name: "Big buttons", d: { background: { kind: "gradient", color: "#232a3d", color2: "#11141f", angle: 145 }, accent: "#ff5d73", row: 92, size: 34, gap: 14, round: 24, panel_solid: 0, title: "", menu: { x: 50, y: 12, w: 52 }, timer_at: { x: 50, y: 88, w: 52 } } },
];
const SWATCHES = ["#4f9cf9", "#1793d1", "#2bb8a4", "#39b54a", "#f0c23c", "#f28c38", "#e5484d", "#e0569b", "#9b6bf2", "#ffffff"];

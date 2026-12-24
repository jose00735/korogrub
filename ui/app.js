"use strict";
const $ = s => document.querySelector(s);
const copy = x => JSON.parse(JSON.stringify(x));
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
/** h("div.a.b", {onclick, title}, ...children) */
function h(what, props, ...kids) {
  const [tag, ...cls] = what.split(".");
  const e = document.createElement(tag || "div");
  if (cls.length) e.className = cls.join(" ");
  for (const k in props || {}) k.startsWith("on") ? e.addEventListener(k.slice(2), props[k]) : k === "style" ? e.setAttribute("style", props[k]) : k in e ? e[k] = props[k] : e.setAttribute(k, props[k]);
  for (const c of kids.flat(9)) if (c != null && c !== false) e.append(c);
  return e;
}
/** Small signs are drawn: the font does not have them. */
const SIGNS = {
  grip: '<g fill="C"><circle cx="5" cy="3" r="1.4"/><circle cx="11" cy="3" r="1.4"/><circle cx="5" cy="8" r="1.4"/><circle cx="11" cy="8" r="1.4"/><circle cx="5" cy="13" r="1.4"/><circle cx="11" cy="13" r="1.4"/></g>',
  down: '<path d="M3 6l5 5 5-5" fill="none" stroke="C" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>',
  star: '<path d="M8 1.5l2 4.3 4.7.6-3.5 3.200.9 4.700L8 12l-4.100 2.300.9-4.700L1.300 6.400l4.700-.6z" fill="F" stroke="C" stroke-width="1.300" stroke-linejoin="round"/>',
  dot: '<circle cx="8" cy="8" r="5.500" fill="none" stroke="C" stroke-width="1.500"/><circle cx="8" cy="8" r="3" fill="F"/>',
  plus: '<path d="M8 2v12M2 8h12" stroke="C" stroke-width="1.800" stroke-linecap="round"/>',
};
const sign = (n, c = "#a0a7b4", f = "none") => h("img.sign", { alt: "", src: "data:image/svg+xml," + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" width="32" height="32" viewBox="0 0 16 16">${SIGNS[n].replace(/"C"/g, `"${c}"`).replace(/"F"/g, `"${f}"`)}</svg>`) });
const url = (path, args = {}) => path + "?" + Object.entries(args).map(([k, v]) => k + "=" + encodeURIComponent(typeof v === "string" ? v : JSON.stringify(v))).join("&");
async function ask(path, args) {
  const r = await fetch(url(path, args));
  if (!r.ok) throw new Error(await r.text());
  return r;
}
const json = async (path, args) => (await ask(path, args)).json();

let I, S, base;           // what the computer has; what the user wants; what it was
let past = [], future = [];
let section = "menu", mode = "easy", tab = "look", open = null;
let view = { selected: null, inside: null, left: null, turn: 0 }, last = null, testing = false;

/** The looks that take turns: chosen here, or by the menu's own lines. */
const turns = () => S.look.kind === "rotate" ? S.look.looks : S.look.kind === "original" && I.turns.length > 1 ? I.turns : null;
/** Which of them comes at the next start. */
const nextTurn = () => S.look.kind === "rotate" && same(S.look, base.look) ? I.next % S.look.looks.length : 0;
/** The look that is shown now, in any state. */
const shown = s => s.look.kind === "rotate" ? s.look.looks[view.turn % s.look.looks.length] : s.look;
const setShown = (s, look) => { if (s.look.kind === "rotate") s.look.looks[view.turn % s.look.looks.length] = look; else s.look = look; };
const D = () => shown(S).kind === "design" ? shown(S).design : null;
const full = d => ({ ...copy(I.design), ...copy(d), background: { ...I.design.background, ...d.background }, menu: { ...I.design.menu, ...d.menu }, title_at: { ...I.design.title_at, ...d.title_at }, timer_at: { ...I.design.timer_at, ...d.timer_at } });

// ---- changes ----
let grouping = null;
/** Every change goes through here. Changes with the same `group` in a row are one step of Undo. */
function change(fn, { group = null, draw = true, quick = false } = {}) {
  const was = JSON.stringify(S);
  fn(S);
  if (was !== JSON.stringify(S)) {
    if (!group || group !== grouping) { past.push(was); if (past.length > 200) past.shift(); }
    grouping = group; future = [];
  }
  after(draw, quick);
}
function after(draw, quick) {
  if (draw) panel();
  buttons(); preview(quick);
}
function step(from, to) {
  if (!from.length) return;
  to.push(JSON.stringify(S)); S = JSON.parse(from.pop()); grouping = null; view.inside = null;
  after(true);
}
function buttons() {
  for (const b of document.querySelectorAll("#mode button")) b.classList.toggle("on", b.dataset.mode === mode);
  for (const b of document.querySelectorAll("#section button")) b.classList.toggle("on", b.dataset.section === section);
  if (section === "start") return START.buttons();
  $("#undo").disabled = !past.length || testing; $("#redo").disabled = !future.length || testing;
  $("#apply").disabled = same(S, base) || testing;
  $("#try").textContent = testing ? "End the test" : "Test in real GRUB";
}

// ---- preview ----
let busy = false, again = null;
/** While something is dragged a 4K screen is drawn at half its size: everything is in proportion. */
function quickSize() {
  const m = last && last.h > 1200 ? `${Math.round(last.w / 2)}x${Math.round(last.h / 2)}` : undefined;
  return D() ? m : undefined;
}
async function preview(quick) {
  if (testing || section !== "menu" || !S) return;
  if (busy) { again = { quick }; return; }
  busy = true;
  try {
    const w = Math.round($("#stage").clientWidth * (window.devicePixelRatio || 1)) || 960;
    const size = quick ? quickSize() : undefined;
    const r = await ask("preview", { q: { state: S, selected: view.selected, inside: view.inside, turn: view.turn, left: view.left ?? (S.timeout > 0 && view.inside == null ? S.timeout : null), w: Math.min(w, 1920), size } });
    const info = JSON.parse(r.headers.get("x-korogrub"));
    await show(await r.blob());
    if (section !== "menu") { busy = false; return; }
    if (!size) last = info;
    fit(info); hands(info); notes(info.notes);
    $("#size").textContent = size ? $("#size").textContent : `${info.w} × ${info.h}`;
  } catch (e) { notes([], e.message); }
  busy = false;
  if (again) { const a = again; again = null; preview(a.quick); }
}
function show(blob) {
  return new Promise(done => {
    const src = URL.createObjectURL(blob), old = $("#screen").src;
    const i = new Image();
    i.onload = i.onerror = () => { $("#screen").src = src; if (old.startsWith("blob:")) setTimeout(() => URL.revokeObjectURL(old), 400); done(); };
    i.src = src;
  });
}
let shape = 16 / 9;
function fit(info) {
  if (info) shape = info.w / info.h;
  const r = $("#room").getBoundingClientRect(), pad = 9;
  const w = Math.min(r.width - 2 * pad, (r.height - 2 * pad) * shape), st = $("#stage").style;
  st.width = w + "px"; st.height = w / shape + "px"; st.left = (r.width - w) / 2 + "px"; st.top = (r.height - w / shape) / 2 + "px";
}
function notes(list, bad) {
  const n = $("#notes"); n.textContent = "";
  if (bad) n.append(h("div.note.bad", {}, bad));
  if (I && I.lost) n.append(h("div.note.with", {}, h("span.grow", {}, "grub-mkconfig ran without Korogrub, so your order and names of the entries are gone."), h("button", { onclick: () => finish("Arrange the entries again") }, "Bring them back")));
  for (const t of list || []) n.append(h("div.note", {}, t));
}
/** The parts of the picture that can be taken hold of. */
let holding = false;
function hands(info) {
  if (holding) return;
  const box = $("#hands"); box.textContent = "";
  const pos = p => `left:${p.x / info.w * 100}%;top:${p.y / info.h * 100}%;width:${p.w / info.w * 100}%;height:${p.h / info.h * 100}%`;
  if (D() && !view.inside) for (const p of info.places) {
    const what = p.id === "menu" ? ["menu", "Menu"] : p.id === "title" ? ["title_at", "Title"] : p.id === "__timeout__" ? ["timer_at", "Countdown"] : null;
    if (what) { const e = h("div.hand", { style: pos(p) }, h("b", {}, what[1])); e.addEventListener("mousedown", ev => take(ev, e, what[0], info)); box.append(e); }
  }
  for (const p of info.places.filter(p => p.kind === "item")) {
    const e = h("div.item", { style: pos(p) });
    e.addEventListener("mousedown", ev => { const m = box.querySelector(".hand"); if (D() && !view.inside && m) take(ev, m, "menu", info, () => choose(+p.id)); else choose(+p.id); });
    e.addEventListener("dblclick", () => enter(+p.id));
    box.append(e);
  }
}
function take(ev, e, name, info, click) {
  ev.preventDefault(); $("#stage").focus();
  const st = $("#stage").getBoundingClientRect(), from = { ...D()[name] }, x = ev.clientX, y = ev.clientY;
  const left = parseFloat(e.style.left), top = parseFloat(e.style.top);
  let moved = false, guide = null;
  drag(m => {
    let dx = (m.clientX - x) / st.width * 100, dy = (m.clientY - y) / st.height * 100;
    if (!moved && Math.abs(m.clientX - x) + Math.abs(m.clientY - y) < 5) return;
    if (!moved) { moved = holding = true; e.classList.add("on"); }
    // The middle attracts.
    const mid = Math.abs(from.x + dx - 50) < 1.2;
    if (mid) dx = 50 - from.x;
    if (mid && !guide) $("#stage").append(guide = h("div.guide")); else if (!mid && guide) { guide.remove(); guide = null; }
    const nx = Math.max(0, Math.min(100, from.x + dx)), ny = Math.max(0, Math.min(95, from.y + dy));
    e.style.left = left + nx - from.x + "%"; e.style.top = top + ny - from.y + "%";
    change(s => { Object.assign(shown(s).design[name], { x: Math.round(nx * 10) / 10, y: Math.round(ny * 10) / 10 }); }, { group: "move" + x + y, draw: false, quick: true });
  }, () => { if (guide) guide.remove(); holding = false; grouping = null; if (moved) after(true); else if (click) click(); });
}
function drag(move, end) {
  const up = e => { removeEventListener("mousemove", move); removeEventListener("mouseup", up); end && end(e); };
  addEventListener("mousemove", move); addEventListener("mouseup", up);
}
const visible = () => S.entries.filter(e => !e.hidden);
function choose(n) { view.selected = n; stop(); preview(); }
/** Enter on an entry: a submenu opens. */
function enter(n) {
  if (view.inside != null) return;
  const e = visible()[n];
  if (e && e.submenu) { view = { ...view, selected: 0, inside: n, left: null }; preview(); hint(); }
}
function hint() { $("#hint").textContent = testing ? "This is the real GRUB in an emulator. Use the arrow keys and Enter; nothing on your computer is started." : view.inside != null ? "Inside a submenu. Esc goes back." : D() ? "Drag the menu, the title or the countdown to move them." : ""; }

let timer = null;
function stop() { clearInterval(timer); timer = null; view.left = null; $("#play").textContent = "Play countdown"; }
$("#play").onclick = () => {
  if (timer) { stop(); preview(); return; }
  if (S.timeout <= 0) return notes(["There is no countdown to play: choose some seconds under Start."]);
  view.left = S.timeout; view.inside = null; $("#play").textContent = "Stop countdown"; preview();
  timer = setInterval(() => { if (--view.left < 0) stop(); preview(); }, 1000);
};

// ---- the real GRUB ----
$("#try").onclick = async () => {
  if (section === "start") return START.test();
  if (testing) return endTest();
  if (I.emulator) return dialog("The emulator is not installed", [h("p", {}, "To start the real GRUB in a window, Korogrub needs QEMU. Install it with this command and try again:"), h("code", {}, I.emulator)], [["Close"]]);
  stop(); testing = true; view.inside = null; $("#hands").textContent = ""; notes([]); buttons(); hint(); $("#play").disabled = true;
  $("#badge").hidden = false; $("#badge").textContent = "Starting the real GRUB…"; $("#stage").focus();
  try {
    await json("test/start", { q: { state: S, turn: view.turn } });
    $("#badge").textContent = "Real GRUB";
    while (testing) {
      const r = await ask("test/frame", { w: String(Math.min(1920, Math.round($("#stage").clientWidth * (window.devicePixelRatio || 1)))) });
      if (testing) await show(await r.blob());
      await new Promise(f => setTimeout(f, 90));
    }
  } catch (e) { if (testing) { await endTest(); notes([], e.message); } }
};
async function endTest() {
  testing = false; $("#badge").hidden = true; $("#play").disabled = false; buttons(); hint();
  await ask("test/stop").catch(() => {}); preview();
}

// ---- controls ----
const row = (name, ...c) => h("div.row", {}, h("label", {}, name), ...c);
const group = (name, ...c) => h("div.group", {}, name ? h("h2", { style: "margin:0" }, name) : null, ...c);
function slide(name, get, set, min, max, unit = "", by = 1) {
  const u = h("u"), b = h("b"), val = h("span.val"), s = h("div.slide", {}, h("i"), u, b);
  const put = () => { const v = get(), p = Math.max(0, Math.min(100, (v - min) / (max - min) * 100)); u.style.width = b.style.left = p + "%"; val.textContent = Math.round(v * 10) / 10 + unit; };
  s.addEventListener("mousedown", ev => {
    ev.preventDefault();
    const r = s.getBoundingClientRect(), g = "slide" + name + Date.now();
    const go = e => { const v = min + Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)) * (max - min); change(st => set(st, Math.round(v / by) * by), { group: g, draw: false, quick: true }); put(); };
    go(ev); drag(go, () => { grouping = null; preview(); });
  });
  put();
  return row(name, s, val);
}
const toggle = (name, on, set) => h("div.row.long", {}, h("label", {}, name), h("span.grow"), h("button.sw" + (on ? ".on" : ""), { "aria-label": name, onclick: () => change(s => set(s, !on)) }));
const seg = (now, list, set) => h("div.seg.grow", {}, list.map(([v, t]) => h("button" + (v === now ? ".on" : ""), { onclick: () => change(s => set(s, v)) }, t)));
function text(value, set, props = {}) {
  const g = "text" + Math.random();
  return h("input", { value, spellcheck: false, ...props, oninput: e => change(s => set(s, e.target.value), { group: g, draw: false }) });
}
/** A button that opens something below it. */
const fold = (id, button, body) => [button(() => { open = open === id ? null : id; panel(); }), open === id ? body() : null];

const hex = (r, g, b) => "#" + [r, g, b].map(v => Math.round(v).toString(16).padStart(2, "0")).join("");
function hsv(c) {
  const n = parseInt(c.slice(1, 7), 16) || 0, r = (n >> 16) / 255, g = (n >> 8 & 255) / 255, b = (n & 255) / 255, m = Math.max(r, g, b), d = m - Math.min(r, g, b);
  const hue = !d ? 0 : m === r ? ((g - b) / d + 6) % 6 : m === g ? (b - r) / d + 2 : (r - g) / d + 4;
  return [hue / 6, m ? d / m : 0, m];
}
function rgb(hue, s, v) {
  const f = n => { const k = (n + hue * 6) % 6; return (v - v * s * Math.max(0, Math.min(k, 4 - k, 1))) * 255; };
  return hex(f(5), f(3), f(1));
}
function ink(name, get, set) {
  const id = "ink" + name;
  const [b, body] = fold(id, click => row(name, h("span.grow"), h("button.ink", { onclick: click }, h("i", { style: "background:" + get() }), get())), () => {
    let [hu, sa, va] = hsv(get());
    const dot = h("b"), sv = h("div.sv", {}, dot), knob = h("b"), hue = h("div.hue", {}, knob);
    const field = h("input", { value: get(), spellcheck: false, style: "width:110px", oninput: e => { if (/^#[0-9a-f]{6}$/i.test(e.target.value)) { [hu, sa, va] = hsv(e.target.value); put(e.target.value, false); } } });
    const paint = () => { sv.style.background = `linear-gradient(transparent,#000),linear-gradient(90deg,#fff,${rgb(hu, 1, 1)})`; dot.style.left = sa * 100 + "%"; dot.style.top = (1 - va) * 100 + "%"; knob.style.left = hu * 100 + "%"; };
    const g = "ink" + Date.now();
    const put = (c, write = true, quick = false) => { change(s => set(s, c), { group: g, draw: false, quick }); paint(); if (write) field.value = c; const i = $("#panel ." + id); if (i) i.style.background = c; };
    const grab = (e, fn) => e.addEventListener("mousedown", ev => { ev.preventDefault(); const r = e.getBoundingClientRect(); const go = m => { fn(Math.max(0, Math.min(1, (m.clientX - r.left) / r.width)), Math.max(0, Math.min(1, (m.clientY - r.top) / r.height))); put(rgb(hu, sa, va), true, true); }; go(ev); drag(go, () => preview()); });
    grab(sv, (x, y) => { sa = x; va = 1 - y; }); grab(hue, x => { hu = Math.min(x, .9999); });
    paint();
    return h("div.pop", {}, sv, hue, h("div.chips", {}, field, SWATCHES.slice(0, 6).map(c => h("button.chip", { style: "background:" + c, "aria-label": c, onclick: () => { [hu, sa, va] = hsv(c); put(c); } }))));
  });
  b.querySelector("i").classList.add(id);
  return [b, body];
}
function drop(name, now, list, set, search) {
  return fold("drop" + name, click => row(name, h("button.drop", { onclick: click }, (list.find(o => o[0] === now) || [0, now || "—"])[1]), sign("down")), () => {
    const items = h("div.list");
    const fill = f => { items.textContent = ""; for (const [v, t] of list.filter(o => o[1].toLowerCase().includes(f)).slice(0, 300)) items.append(h("button" + (v === now ? ".on" : ""), { onclick: () => { open = null; change(s => set(s, v)); } }, t)); };
    fill("");
    return h("div.pop", {}, search ? h("input", { placeholder: "Search", oninput: e => fill(e.target.value.toLowerCase()) }) : null, items);
  });
}

// ---- small pictures, one after another ----
const thumbs = new Map(); let queue = Promise.resolve();
function thumb(look, img) {
  const small = look.kind === "design" ? "960x540" : "1920x1080";
  const entries = S.entries.map(e => ({ ...e, title: e.title }));
  const key = JSON.stringify([look, entries.map(e => [e.title, e.hidden])]);
  if (thumbs.has(key)) { img.src = thumbs.get(key); return; }
  queue = queue.then(async () => {
    if (!img.isConnected) return;
    try {
      const r = await ask("preview", { q: { state: { ...S, look, gfxmode: small }, w: 240 } });
      const src = URL.createObjectURL(await r.blob()); thumbs.set(key, src); img.src = src;
    } catch (e) { img.remove(); }
  });
}
function lookButton(name, look, on, pick, number) {
  const img = h("img", { alt: "" });
  const b = h("button.look" + (on ? ".on" : ""), { title: name, onclick: pick }, h("div.pic", {}, img, number ? h("b.number", {}, String(number)) : null), h("span", {}, name));
  thumb(look, img);
  return b;
}

// ---- panels ----
const TABS = { easy: [["look", "Look"], ["entries", "Entries"], ["start", "Start"], ["backups", "Backups"]],
  advanced: [["look", "Look"], ["design", "Design"], ["entries", "Entries"], ["start", "Start"], ["system", "System"], ["files", "Files"], ["backups", "Backups"]] };
function panel() {
  if (section === "start") return START.panel();
  turnBar();
  const p = $("#panel"), top = p.scrollTop, t = $("#tabs");
  if (!TABS[mode].some(x => x[0] === tab)) tab = "look";
  t.textContent = "";
  for (const [id, name] of TABS[mode]) t.append(h("button" + (id === tab ? ".on" : ""), { onclick: () => { tab = id; open = null; panel(); p.scrollTop = 0; } }, name));
  p.textContent = "";
  p.append(...PANELS[tab]().flat(9).filter(Boolean));
  p.scrollTop = top; hint();
}
function setDesign(d) {
  // Its own picks for the entries survive another look.
  const chosen = D() ? D().chosen : {};
  return { kind: "design", design: { ...full(d), chosen } };
}
const themeName = t => t.own ? "Made here" : t.name.replace(/[-_]/g, " ");

function basics() {
  const d = D(); if (!d) return null;
  const b = d.background, set = (k, v) => s => { shown(s).design.background[k] = v; };
  return [
    group("Background",
      seg(b.kind, [["color", "Colour"], ["gradient", "Gradient"], ["image", "Picture"]], (s, v) => { shown(s).design.background.kind = v; }),
      b.kind !== "image" ? [ink(b.kind === "color" ? "Colour" : "From", () => D().background.color, (s, v) => set("color", v)(s)), b.kind === "gradient" ? [ink("To", () => D().background.color2, (s, v) => set("color2", v)(s)), slide("Direction", () => D().background.angle, (s, v) => set("angle", v)(s), 0, 360, "°", 5)] : null]
      : [h("div.walls", {}, I.wallpapers.slice(0, mode === "easy" ? 12 : 40).map(w => { const i = h("img", { alt: "" }); wall(w, i); return h("button" + (picked[w] && picked[w] === b.image ? ".on" : ""), { title: w.split("/").pop(), onclick: () => useWall(w) }, i); })),
        h("button", { onclick: pickImage }, "Choose a picture…"),
        slide("Blur", () => D().background.blur, (s, v) => set("blur", v)(s), 0, 60),
        slide("Darken", () => D().background.dim, (s, v) => set("dim", v)(s), 0, 90, "%")]),
    group("Colour", h("div.chips", {}, SWATCHES.map(c => h("button.chip" + (d.accent === c ? ".on" : ""), { style: "background:" + c, "aria-label": c, onclick: () => change(s => { shown(s).design.accent = c; }) }))),
      ink("Highlight", () => D().accent, (s, v) => { shown(s).design.accent = v; }), ink("Text", () => D().text, (s, v) => { shown(s).design.text = v; })),
    group("Title", text(d.title, (s, v) => { shown(s).design.title = v; }, { placeholder: "No title", maxLength: 80 })),
  ];
}
const picked = {};
/** The first picture is darkened, so that the names stay readable. */
const usePicture = (b, image) => Object.assign(b, { kind: "image", image, dim: b.image || b.dim ? b.dim : 35 });
const wallCache = new Map();
function wall(path, img) {
  if (wallCache.has(path)) { img.src = wallCache.get(path); return; }
  queue = queue.then(async () => { if (!img.isConnected) return; try { const s = URL.createObjectURL(await (await ask("thumb", { path, w: "160" })).blob()); wallCache.set(path, s); img.src = s; } catch (e) { img.remove(); } });
}
async function useWall(w) {
  try { const r = await json("keep", { path: w }); picked[w] = r.path; change(s => { usePicture(shown(s).design.background, r.path); }); } catch (e) { notes([], e.message); }
}
async function pickImage() {
  try { const r = await json("pick", { kind: "image" }); if (r) change(s => { usePicture(shown(s).design.background, r.path); }); } catch (e) { notes([], e.message); }
}
async function pickTheme() {
  try { const r = await json("pick", { kind: "theme" }); if (r) { I.themes = r.themes; thumbs.clear(); pickLook({ kind: "theme", path: r.path }); } } catch (e) { notes([], e.message); }
}

// ---- looks that take turns ----
const lookName = l => l.kind === "design" ? l.design.name || "Your design" : l.kind === "theme" ? l.path.split("/").pop().replace(/[-_]/g, " ") : l.kind === "plain" ? "Text menu" : "As it is now";
function turnBar() {
  const box = $("#turns"), t = turns(); box.textContent = ""; box.hidden = !t;
  if (!t) return;
  const first = nextTurn(), order = t.map((_, k) => (first + k) % t.length), at = view.turn % t.length;
  box.append(h("span", {}, "Changes at every start:"), ...order.map((n, k) => [k ? h("span.arrow", {}, "›") : null, h("button.turn" + (n === at ? ".on" : ""), { title: "Show this one", onclick: () => { view.turn = n; view.inside = null; panel(); preview(); } }, (k === 0 ? "Next: " : "") + lookName(t[n]))]).flat().filter(Boolean), h("span.arrow", {}, "› and again"));
}
/** From one look to several, or back. */
function takeTurns(on) {
  change(s => {
    if (on) { const l = shown(s); s.look = { kind: "rotate", looks: l.kind === "design" || l.kind === "theme" ? [copy(l)] : [{ kind: "design", design: { ...full(PRESETS[0].d), name: PRESETS[0].name } }] }; view.turn = 0; }
    else { s.look = copy(turns()[view.turn % turns().length]); view.turn = 0; }
  });
}
const sameLook = (a, b) => a.kind === b.kind && (a.kind === "design" ? (a.design.name || "") === (b.design.name || "") : same(a, b));
/** A card was clicked: this look, or in or out of the looks that take turns. */
function pickLook(look) {
  change(s => {
    const t = turns();
    if (!t) { s.look = look; return; }
    const list = copy(t), at = list.findIndex(l => sameLook(l, look));
    if (at < 0) { list.push(look); view.turn = list.length - 1; }
    else if (list.length > 1) { list.splice(at, 1); view.turn = Math.min(view.turn, list.length - 1); }
    s.look = { kind: "rotate", looks: list };
  });
}

const PANELS = {
  look() {
    const now = base.look, plain = { kind: "plain", normal: "", highlight: "" }, many = turns();
    const nowOwn = now.kind !== "plain" && now.kind !== "rotate" && !(now.kind === "original" && many && S.look.kind === "original");
    const place = l => many ? many.findIndex(x => sameLook(x, l)) : -1;
    const card = (name, l) => { const n = place(l); return lookButton(name, l, many ? n >= 0 : !same(S.look, now) && sameLook(S.look, l) || S.look.kind === "theme" && same(S.look, l), () => pickLook(l), n >= 0 ? n + 1 : 0); };
    return [
      group("At each start",
        h("div.seg", {}, [[false, "Always the same look"], [true, "A different look"]].map(([v, t]) => h("button" + (v === !!many ? ".on" : ""), { onclick: () => { if (v !== !!many) takeTurns(v); } }, t))),
        many ? h("p.dim.small", {}, S.look.kind === "original" ? "Your grub.cfg already does this by itself. " : "", `${many.length} ${many.length === 1 ? "look takes" : "looks take"} turns, in the order of the numbers. Click a look to add it or take it out.`) : null),
      h("div.looks", {},
        nowOwn || now.kind === "rotate" || (now.kind === "original" && S.look.kind !== "original") ? lookButton(I.turns.length > 1 ? `As it is now (${I.turns.length} looks)` : "As it is now", now, same(S.look, now), () => change(s => { s.look = copy(now); view.turn = 0; })) : null,
        PRESETS.map(p => card(p.name, { kind: "design", design: { ...full(p.d), name: p.name, chosen: D() ? D().chosen : {} } })),
        // A design that is no longer like the one it began with is still in the list by its name.
        I.themes.filter(t => !t.own).map(t => card(themeName(t), { kind: "theme", path: t.path })),
        many ? null : lookButton("Text only", plain, S.look.kind === "plain", () => change(s => { s.look = now.kind === "plain" ? copy(now) : plain; })),
        h("button.look", { onclick: pickTheme }, h("div.pic", {}, h("div", {}, sign("plus"))), h("span", {}, "Add a theme…"))),
      many && D() ? h("h2", { style: "margin:0" }, "Change “" + lookName(shown(S)) + "”") : null,
      S.look.kind === "plain" && mode === "advanced" ? plainColours() : null,
      basics(),
    ];
  },
  design() {
    const d = D();
    if (!d) return [h("p.dim", {}, "These settings belong to Korogrub's own designs. Choose one under Look, and then every part of it can be changed here."), h("button", { onclick: () => { change(s => { setShown(s, setDesign(PRESETS[0].d)); shown(s).design.name = PRESETS[0].name; }); } }, "Start with " + PRESETS[0].name)];
    const num = (name, k, a, b, unit, by) => slide(name, () => D()[k], (s, v) => { shown(s).design[k] = v; }, a, b, unit, by);
    const spot = (name, k, f, a, b) => slide(name, () => D()[k][f], (s, v) => { shown(s).design[k][f] = v; }, a, b, "%", .5);
    const pics = d.pictures === "yes" || d.pictures === "auto" && (I.secure || !I.generated);
    return [
      group("Text", drop("Font", d.font, I.fonts.map(f => [f, f]), (s, v) => { shown(s).design.font = v; }, true), num("Size", "size", 10, 60), toggle("Bold", d.bold, (s, v) => { shown(s).design.bold = v; }),
        ink("Text", () => D().text, (s, v) => { shown(s).design.text = v; }), pics ? null : ink("Chosen entry", () => D().text_on, (s, v) => { shown(s).design.text_on = v; })),
      group("Entries", num("Height", "row", 30, 140), num("Distance", "gap", 0, 40), num("Round corners", "round", 0, 50),
        row("Chosen entry", seg(d.select, [["fill", "Filled"], ["outline", "Outline"], ["line", "Line"]], (s, v) => { shown(s).design.select = v; })),
        ink("Highlight", () => D().accent, (s, v) => { shown(s).design.accent = v; }), toggle("Icons", d.icons, (s, v) => { shown(s).design.icons = v; })),
      group("Menu", spot("Middle", "menu", "x", 0, 100), spot("Top", "menu", "y", 0, 90), spot("Width", "menu", "w", 12, 100), ink("Panel", () => D().panel, (s, v) => { shown(s).design.panel = v; }), num("Panel strength", "panel_solid", 0, 100, "%"), num("Margin", "pad", 0, 60)),
      group("Title", text(d.title, (s, v) => { shown(s).design.title = v; }, { placeholder: "No title", maxLength: 80 }), num("Size", "title_size", 16, 160), spot("Middle", "title_at", "x", 0, 100), spot("Top", "title_at", "y", 0, 95)),
      group("Countdown", seg(d.timer, [["bar", "Bar"], ["circle", "Circle"], ["text", "Text"], ["none", "None"]], (s, v) => { shown(s).design.timer = v; if (v === "circle") shown(s).design.timer_at.y = Math.min(shown(s).design.timer_at.y, 82); }),
        d.timer === "text" ? [text(d.timer_text, (s, v) => { shown(s).design.timer_text = v; }), h("p.dim.small", {}, "%d becomes the seconds that are left." + (I.secure ? " With Secure Boot it appears in GRUB's own small font." : ""))] : null,
        d.timer !== "none" ? [spot("Middle", "timer_at", "x", 0, 100), spot("Top", "timer_at", "y", 0, 97), d.timer === "bar" ? spot("Width", "timer_at", "w", 5, 100) : null] : null),
      group("Other", toggle("Help line at the bottom", d.hint, (s, v) => { shown(s).design.hint = v; }),
        row("Names as pictures", seg(d.pictures, [["auto", "Automatic"], ["yes", "Always"], ["no", "Never"]], (s, v) => { shown(s).design.pictures = v; })),
        h("p.dim.small", {}, "Pictures look smoother, and Secure Boot only allows them. With fonts, entries that appear later also have a name.")),
    ];
  },
  entries() {
    const list = h("div.entries");
    S.entries.forEach((e, i) => { list.append(entry(e, i, list)); if (open === "icon" + e.key) list.append(iconPicker(e)); if (e.submenu && open === "sub" + e.key) list.append(...e.children.map((c, j) => child(c, i, j))); if (open === "code" + e.key && e.custom != null) list.append(code(e, i)); });
    const add = (title, custom, cls) => () => { open = null; change(s => { s.entries.push({ key: "korogrub-custom-" + Date.now().toString(36), title, hidden: false, submenu: false, classes: cls ? [cls] : [], custom, children: [] }); }); };
    const has = w => S.entries.some(e => e.custom === w || e.title.toLowerCase().includes(w));
    return [
      h("p.dim.small", {}, "Drag to change the order. Click a name to change it."),
      list,
      fold("add", click => h("button", { onclick: click }, "Add an entry…"), () => h("div.pop", {}, h("div.list", {},
        h("button", { onclick: add("Restart", "  reboot", "restart") }, "Restart"), h("button", { onclick: add("Shut down", "  halt", "shutdown") }, "Shut down"),
        I.efi ? h("button", { onclick: add("BIOS settings", "  fwsetup", "efi") }, "BIOS settings") : null,
        I.efi && !has("windows") ? h("button", { onclick: add("Windows", "  insmod part_gpt\n  insmod fat\n  insmod chain\n  search --no-floppy --file --set=root /EFI/Microsoft/Boot/bootmgfw.efi\n  chainloader /EFI/Microsoft/Boot/bootmgfw.efi", "windows") }, "Windows") : null,
        mode === "advanced" ? h("button", { onclick: add("My entry", "  echo 'Write the commands here'\n  sleep 2", "") }, "Your own commands") : null))),
      I.generated && !I.prober ? h("p.dim.small", {}, "To find Windows and other systems by itself, GRUB needs the package os-prober.") : null,
    ];
  },
  start() {
    const s = S, secs = [0, 1, 2, 3, 5, 8, 10, 15, 20, 30, 45, 60, 120, 300], put = v => change(st => { st.timeout = v; });
    const near = d => { if (s.timeout < 0) return put(d > 0 ? -1 : 300); const l = d > 0 ? secs.find(x => x > s.timeout) : [...secs].reverse().find(x => x < s.timeout); put(l == null ? (d > 0 ? -1 : 0) : l); };
    const options = [["saved", "The one used last time"], ...visible().flatMap(e => [[esc(e.key), e.title], ...(mode === "advanced" && e.submenu ? e.children.filter(c => !c.hidden).map(c => [esc(e.key) + ">" + esc(c.key), e.title + "  ›  " + c.title]) : [])])];
    return [
      group("How long the menu waits", h("div.step", {}, h("button", { onclick: () => near(-1), "aria-label": "Less" }, "−"), h("b", {}, s.timeout < 0 ? "For ever" : s.timeout === 0 ? "Not at all" : s.timeout + (s.timeout === 1 ? " second" : " seconds")), h("button", { onclick: () => near(1), "aria-label": "More" }, "+"))),
      group("What starts by itself", h("div.list", { style: "max-height:none" }, options.map(([v, t]) => h("button" + (v === s.default ? ".on" : ""), { title: t, onclick: () => change(st => { st.default = v; }) }, sign("dot", v === s.default ? "#f0a63c" : "#6c7483", v === s.default ? "#f0a63c" : "none"), t)))),
      mode === "advanced" ? group("While it waits", seg(s.style, [["menu", "Show menu"], ["countdown", "Only seconds"], ["hidden", "Nothing"]], (st, v) => { st.style = v; }), h("p.dim.small", {}, "Without the menu, Esc makes it appear.")) : toggle("Show the menu while it waits", s.style === "menu", (st, v) => { st.style = v ? "menu" : "hidden"; }),
      mode === "advanced" ? group("Screen", drop("Resolution", s.gfxmode, [["auto", `Automatic (${I.screen})`], ...I.modes.map(m => [m + ",auto", m.replace("x", " × ")]), ...(I.modes.some(m => m + ",auto" === s.gfxmode) || s.gfxmode === "auto" ? [] : [[s.gfxmode, s.gfxmode]])], (st, v) => { st.gfxmode = v; }), h("p.dim.small", {}, "If the screen does not have this resolution when the computer starts, GRUB chooses another one.")) : null,
    ];
  },
  system() {
    const out = [group("This computer", h("p.dim.small", {}, `GRUB ${I.version} · ${I.efi ? "UEFI" : "BIOS"} · Secure Boot ${I.secure ? "on" : "off"} · screen ${I.screen}`),
      h("p.dim.small", {}, I.generated ? "The menu is made by grub-mkconfig from /etc/default/grub. Korogrub changes that file, runs it, and arranges the entries afterwards." : "The menu is written by hand in /boot/grub/grub.cfg. Korogrub keeps your lines and never runs grub-mkconfig. Its settings are one block at the end of the file."))];
    if (!I.generated) return out;
    const v = I.defaults, off = k => v[k] === "true" || v[k] === "y";
    const put = async (key, value) => { const r = await json("defaults", { q: { state: S, key, value } }); I.defaults = r.values; change(s => { s.defaults = r.text; }); };
    const line = (k, name) => h("div.group", {}, h("span.dim.small", {}, name), h("input", { value: v[k] || "", spellcheck: false, onchange: e => put(k, e.target.value) }));
    out.push(group("Linux", line("GRUB_CMDLINE_LINUX_DEFAULT", "Kernel parameters, for a normal start"), line("GRUB_CMDLINE_LINUX", "Kernel parameters, always")),
      group("Entries grub-mkconfig makes",
        h("div.row.long", {}, h("label", {}, "Look for Windows and others"), h("span.grow"), h("button.sw" + (v.GRUB_DISABLE_OS_PROBER === "false" ? ".on" : ""), { "aria-label": "Look for other systems", onclick: () => put("GRUB_DISABLE_OS_PROBER", v.GRUB_DISABLE_OS_PROBER === "false" ? "true" : "false") })),
        v.GRUB_DISABLE_OS_PROBER === "false" && !I.prober ? h("p.dim.small", {}, "Install the package os-prober for this.") : null,
        h("div.row.long", {}, h("label", {}, "Older kernels in a submenu"), h("span.grow"), h("button.sw" + (off("GRUB_DISABLE_SUBMENU") ? "" : ".on"), { "aria-label": "Submenu", onclick: () => put("GRUB_DISABLE_SUBMENU", off("GRUB_DISABLE_SUBMENU") ? null : "y") })),
        h("div.row.long", {}, h("label", {}, "Recovery entries"), h("span.grow"), h("button.sw" + (off("GRUB_DISABLE_RECOVERY") ? "" : ".on"), { "aria-label": "Recovery", onclick: () => put("GRUB_DISABLE_RECOVERY", off("GRUB_DISABLE_RECOVERY") ? null : "true") })),
        h("p.dim.small", {}, "These appear in the menu after Apply.")));
    return out;
  },
  files() {
    const box = h("div.group"), edit = h("div.group");
    json("files", { q: { state: S } }).then(r => {
      for (const f of r.files) box.append(h("h2", { style: "margin:0" }, "What changes in /" + f.path), diff(f.old, f.new));
      if (r.theme) box.append(h("h2", { style: "margin:0" }, "theme.txt"), h("div.diff", {}, r.theme));
    }).catch(e => box.append(h("div.note.bad", {}, e.message)));
    if (!I.generated) {
      const area = h("textarea", { value: S.cfg != null ? S.cfg : I.cfg, spellcheck: false }), msg = h("div");
      edit.append(h("h2", { style: "margin:0" }, "grub.cfg, by hand"), area, msg, h("button", { onclick: async () => {
        try {
          // Settings made outside the text stay as they are.
          const n = await json("state", { cfg: area.value });
          change(s => { const keep = s.look; Object.assign(s, n); if (keep.kind === "design" || keep.kind === "theme") s.look = keep; });
        } catch (e) { msg.textContent = ""; msg.append(h("div.note.bad", {}, e.message)); }
      } }, "Use this text"));
    }
    return [box, edit];
  },
  backups() {
    if (!I.backups.length) return [h("p.dim", {}, "Before every change Korogrub keeps a copy of GRUB's files, and you can go back to any of them here. There are none yet.")];
    return [h("p.dim.small", {}, "Each one is how GRUB was before that change."), h("div", {}, I.backups.map((b, i) => h("div.backup", {}, h("div.grow", {}, h("div", {}, new Date(b.time * 1000).toLocaleString()), h("div.dim.small", {}, (i === I.backups.length - 1 ? "The original. " : "") + "Before: " + b.note)), h("button", { onclick: () => goBack(b) }, "Go back"))))];
  },
};
const esc = k => k.replace(/>/g, ">>");
function plainColours() {
  const names = ["black", "blue", "green", "cyan", "red", "magenta", "brown", "light-gray", "dark-gray", "light-blue", "light-green", "light-cyan", "light-red", "light-magenta", "yellow", "white"].map(n => [n, n]);
  const part = (k, i, or) => ((S.look[k] || or).split("/"))[i];
  const put = (k, i, or) => (s, v) => { const p = (s.look[k] || or).split("/"); p[i] = v; s.look[k] = p.join("/"); };
  const line = (name, k, i, or) => drop(name, part(k, i, or), names, put(k, i, or));
  return group("Colours", line("Text", "normal", 0, "light-gray/black"), line("Behind it", "normal", 1, "light-gray/black"), line("Chosen text", "highlight", 0, "black/light-gray"), line("Chosen behind", "highlight", 1, "black/light-gray"));
}
const iconUrl = (n, c = "#eceef2") => url("icon", { name: n, color: c });
function guess(e) {
  const t = ` ${e.title} ${e.key} ${e.classes.join(" ")} `.toLowerCase(), has = (...l) => l.some(w => t.includes(w));
  return e.submenu ? "folder" : has("windows") ? "windows" : has("shut down", "shutdown", "power off", "halt", "poweroff") ? "off" : has("restart", "reboot") ? "restart" : has("firmware", "bios", "uefi", "setup", "settings") ? "settings" : has("memtest", "memory") ? "memory" : has("fallback", "safe", "recovery", "rescue") ? "safe" : has("game", "steam", "console") ? "game" : has("usb") ? "usb" : has("arch") ? "arch" : has("linux", "ubuntu", "debian", "fedora", "suse", "gnu") ? "linux" : "disk";
}
function entry(e, i, list) {
  const d = D(), key = esc(e.key), def = S.default === key || S.default.startsWith(key + ">");
  const box = h("div.entry" + (e.hidden ? ".off" : ""), {},
    h("div.grip", { title: "Drag to move", onmousedown: ev => { ev.preventDefault(); move(ev, i, box, list); } }, sign("grip")),
    d && d.icons ? h("button.pic", { title: "Icon", onclick: () => { open = open === "icon" + e.key ? null : "icon" + e.key; panel(); } }, h("img", { src: iconUrl(d.chosen[e.key] || guess(e)), alt: "" })) : null,
    text(e.title, (s, v) => { s.entries[i].title = v || " "; }, { maxLength: 200 }),
    e.submenu ? h("button", { title: "What is inside", onclick: () => { open = open === "sub" + e.key ? null : "sub" + e.key; panel(); } }, sign("down")) : null,
    e.custom != null && mode === "advanced" ? h("button", { onclick: () => { open = open === "code" + e.key ? null : "code" + e.key; panel(); } }, "Edit") : null,
    def || !e.hidden ? h("button.def" + (def ? ".on" : ""), { title: "Starts by itself", onclick: () => change(s => { s.default = key; }) }, sign("star", def ? "#201503" : "#a0a7b4", def ? "#201503" : "none")) : null,
    h("button", { onclick: () => change(s => { if (e.custom != null) s.entries.splice(i, 1); else s.entries[i].hidden = !e.hidden; if (def && (e.custom != null || !e.hidden)) { const f = s.entries.find(x => !x.hidden); if (f) s.default = esc(f.key); } view.selected = null; view.inside = null; }) }, e.custom != null ? "Remove" : e.hidden ? "Show" : "Hide"));
  return box;
}
function child(c, i, j) {
  return h("div.entry.under" + (c.hidden ? ".off" : ""), {}, text(c.title, (s, v) => { s.entries[i].children[j].title = v || " "; }, { maxLength: 200 }), h("button", { onclick: () => change(s => { s.entries[i].children[j].hidden = !c.hidden; }) }, c.hidden ? "Show" : "Hide"));
}
const code = (e, i) => { const a = h("textarea", { value: e.custom, style: "height:130px", spellcheck: false, onchange: ev => change(s => { s.entries[i].custom = ev.target.value; }, { draw: false }) }); return h("div.pop", {}, h("span.dim.small", {}, "GRUB runs these commands when the entry is chosen."), a); };
function iconPicker(e) {
  const now = D().chosen[e.key] || guess(e);
  return h("div.pop", {}, h("div.icons", {}, I.icons.map(n => h("button" + (n === now ? ".on" : ""), { title: n, onclick: () => { open = null; change(s => { shown(s).design.chosen[e.key] = n; }); } }, h("img", { src: iconUrl(n), alt: n })))));
}
function move(ev, i, box, list) {
  const rows = [...list.children].filter(x => x.classList.contains("entry") && !x.classList.contains("under")), rects = rows.map(r => r.getBoundingClientRect());
  let to = i; box.classList.add("move");
  drag(m => {
    const y = m.clientY - ev.clientY, mid = rects[i].top + rects[i].height / 2 + y;
    box.style.transform = `translateY(${y}px)`;
    to = rects.filter((r, n) => n !== i && r.top + r.height / 2 < mid).length;
    rows.forEach((r, n) => { if (n !== i) r.style.transform = n > i && n <= to ? `translateY(${-rects[i].height - 6}px)` : n < i && n >= to ? `translateY(${rects[i].height + 6}px)` : ""; });
  }, () => { if (to !== i) change(s => { const [x] = s.entries.splice(i, 1); s.entries.splice(to, 0, x); view.selected = null; }); else panel(); });
}
function diff(a, b) {
  const x = a.split("\n"), y = b.split("\n"), out = h("div.diff");
  if (a === b) { out.append("Nothing."); return out; }
  // Longest common lines; the files are short once the equal start and end are gone.
  let s = 0, e = 0;
  while (s < x.length && s < y.length && x[s] === y[s]) s++;
  while (e < x.length - s && e < y.length - s && x[x.length - 1 - e] === y[y.length - 1 - e]) e++;
  const p = x.slice(s, x.length - e), q = y.slice(s, y.length - e);
  if (p.length * q.length > 1e6) { p.forEach(l => out.append(h("del", {}, "− " + l))); q.forEach(l => out.append(h("ins", {}, "+ " + l))); return out; }
  const t = Array.from({ length: p.length + 1 }, () => new Uint16Array(q.length + 1));
  for (let i = p.length - 1; i >= 0; i--) for (let j = q.length - 1; j >= 0; j--) t[i][j] = p[i] === q[j] ? t[i + 1][j + 1] + 1 : Math.max(t[i + 1][j], t[i][j + 1]);
  for (let i = 0, j = 0, gap = false; i < p.length || j < q.length;) {
    if (i < p.length && j < q.length && p[i] === q[j]) { if (!gap) out.append(h("div.dim", {}, "…")); gap = true; i++; j++; continue; }
    gap = false;
    if (j >= q.length || i < p.length && t[i + 1][j] >= t[i][j + 1]) out.append(h("del", {}, "− " + p[i++])); else out.append(h("ins", {}, "+ " + q[j++]));
  }
  return out;
}

// ---- applying ----
function dialog(title, body, ends) {
  if (section === "start") START.pause(true);
  const box = $("#box"); box.textContent = "";
  box.append(h("h2", {}, title), ...[body].flat(), h("div.end", {}, ends.map(([t, fn, main]) => h("button" + (main ? ".main" : ""), { onclick: () => { $("#veil").hidden = true; if (section === "start") START.place(); fn && fn(); } }, t))));
  $("#veil").hidden = false;
}
/** The changes in words. */
function summary() {
  const out = [], name = k => { const p = k.split(/(?<!>)>(?!>)/).map(x => x.replace(/>>/g, ">")); const e = S.entries.find(x => x.key === p[0]); return e ? e.title : k; };
  if (!same(S.look, base.look)) out.push(S.look.kind === "rotate" ? "A different look at every start: " + S.look.looks.map(lookName).join(", ") : S.look.kind === "design" ? "New look" + (D().name ? ": " + D().name : "") : S.look.kind === "theme" ? "Theme " + S.look.path.split("/").pop() : S.look.kind === "plain" ? "Text menu" : "The look from your own file");
  if (S.timeout !== base.timeout) out.push(S.timeout < 0 ? "The menu waits for ever" : `The menu waits ${S.timeout} s`);
  if (S.style !== base.style) out.push(S.style === "menu" ? "The menu is shown while it waits" : "The menu is hidden while it waits");
  if (S.default !== base.default) out.push(S.default === "saved" ? "The entry used last starts by itself" : `“${name(S.default)}” starts by itself`);
  if (S.gfxmode !== base.gfxmode) out.push("Resolution " + S.gfxmode);
  const old = new Map(base.entries.map(e => [e.key, e]));
  for (const e of S.entries) { const o = old.get(e.key); if (!o) out.push(`New entry “${e.title}”`); else { if (o.title !== e.title) out.push(`“${o.title}” is now “${e.title}”`); if (o.hidden !== e.hidden) out.push(`“${e.title}” is ${e.hidden ? "hidden" : "shown again"}`); if (!same(o.children, e.children)) out.push(`Changes inside “${e.title}”`); if (o.custom !== e.custom) out.push(`New commands for “${e.title}”`); } }
  for (const e of base.entries) if (!S.entries.some(x => x.key === e.key)) out.push(`“${e.title}” is removed`);
  if (!same(S.entries.map(e => e.key).filter(k => old.has(k)), base.entries.map(e => e.key).filter(k => S.entries.some(e => e.key === k)))) out.push("New order of the entries");
  if (S.cfg != null) out.push("Your changes to the text of grub.cfg");
  if (S.defaults != null) out.push("Your changes to /etc/default/grub");
  return out;
}
$("#apply").onclick = () => {
  if (section === "start") return START.apply();
  const l = summary();
  dialog("Apply these changes?", [h("ul", {}, l.map(t => h("li", {}, t))), h("p.dim.small", {}, "Korogrub keeps a copy of the present menu first. You can go back to it under Backups.")], [["Cancel"], ["Apply", () => finish(l.join(", ")), true]]);
};
async function work(title, fn, done, use = load) {
  dialog(title, [h("p.dim", {}, "This takes a few seconds. You may be asked for your password.")], []);
  try { use(await fn()); dialog(done, [], [["Good", null, true]]); }
  catch (e) { dialog("Nothing was changed", [h("p", { style: "white-space:pre-wrap" }, e.message)], [["Close", null, true]]); }
}
const finish = note => work("Changing GRUB…", () => json("apply", { q: { state: S, note: note.slice(0, 300) } }), "Done. You will see it the next time the computer starts.");
const goBack = b => dialog("Go back?", [h("p", {}, "GRUB's files become what they were on " + new Date(b.time * 1000).toLocaleString() + ". The present ones are kept as a backup too.")], [["Cancel"], ["Go back", () => work("Going back…", () => json("restore", { id: b.id }), "Done. The old menu is back."), true]]);

function load(i) {
  I = i;
  if (I.locked) return locked();
  I.turns ||= [];
  S = copy(I.state); base = copy(I.state); past = []; future = []; grouping = null; open = null; view = { selected: null, inside: null, left: null, turn: 0 };
  $("#veil").hidden = true; thumbs.clear();
  panel(); buttons(); preview();
}
function locked() {
  dialog("Your menu is protected", [h("p", {}, "On this computer only the administrator can read GRUB's menu. Korogrub needs your password to show it. Nothing is changed.")], [["Continue", async () => { try { load(await json("unlock")); } catch (e) { dialog("The menu cannot be read", [h("p", {}, e.message)], [["Try again", locked, true]]); } }, true]]);
}

$("#undo").onclick = () => section === "start" ? START.step(-1) : step(past, future);
$("#redo").onclick = () => section === "start" ? START.step(1) : step(future, past);
function go(to) {
  if (to === section || testing) return;
  section = to; open = null; stop();
  for (const id of ["#screen", "#hands", "#bar"]) $(id).hidden = to === "start";
  $("#reel").hidden = to !== "start"; $("#turns").hidden = true; notes([]);
  if (to === "start") START.enter(); else { START.leave(); panel(); buttons(); preview(); }
}
$("#section").onclick = e => { const s = e.target.dataset.section; if (s) go(s); };
$("#mode").onclick = e => { const m = e.target.dataset.mode; if (m) { mode = m; panel(); buttons(); } };
addEventListener("resize", () => { fit(); if (section === "start") return START.place(); clearTimeout(window.again); window.again = setTimeout(() => preview(), 200); });
addEventListener("keydown", e => {
  const typing = /INPUT|TEXTAREA/.test(document.activeElement.tagName);
  if (section === "start") return START.key(e, typing);
  if (testing && !typing) { e.preventDefault(); ask("test/key", { key: e.key }).catch(() => {}); return; }
  if (e.ctrlKey && !typing && /^[zy]$/i.test(e.key)) { e.preventDefault(); e.shiftKey || e.key.toLowerCase() === "y" ? step(future, past) : step(past, future); return; }
  if (!$("#veil").hidden || document.activeElement !== $("#stage") || !last) return;
  const n = view.inside != null ? visible()[view.inside].children.filter(c => !c.hidden).length : visible().length, at = view.selected == null ? last.selected : view.selected;
  if (e.key === "ArrowDown") choose(Math.min(n - 1, at + 1)); else if (e.key === "ArrowUp") choose(Math.max(0, at - 1)); else if (e.key === "Enter") enter(at);
  else if (e.key === "Escape" && view.inside != null) { view = { ...view, selected: view.inside, inside: null, left: null }; preview(); hint(); } else return;
  e.preventDefault();
});
json("info").then(load).catch(e => { dialog("Korogrub cannot start", [h("p", {}, e.message)], [["Try again", () => location.reload(), true]]); });

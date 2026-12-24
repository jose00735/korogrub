"use strict";
/** Everything after GRUB: the start-up intros and Plymouth. Its pictures are drawn over #stage by the program itself. */
const START = (() => {
  let I, P, base, past = [], future = [], grouping = null, tab = "intros", open = null, sel = null;
  let what = "clip", at = 0, length = 0, playing = false, real = false, poll = null, whole = false, loop = 0, told = "";
  const clip = n => P.plan.clips.find(c => c.name === n);
  const facts = c => (I.clips[c.name] && I.clips[c.name].facts) || { length: 0 };
  const file = c => c.source || (I.clips[c.name] && I.clips[c.name].file);
  const lengthOf = c => Math.max(.05, (c.cut.to > 0 ? Math.min(c.cut.to, facts(c).length) : facts(c).length) - c.cut.from);
  const on = () => P.plan.clips.filter(c => c.on);
  const total = () => on().reduce((a, c) => a + lengthOf(c), 0);
  const secs = t => { t = Math.max(0, t); return `${Math.floor(t / 60)}:${(t % 60).toFixed(1).padStart(4, "0")}`; };
  const changed = () => !same(P, base);

  function change(fn, { group = null, draw = true, still = null } = {}) {
    const was = JSON.stringify(P);
    fn(P);
    if (was !== JSON.stringify(P)) { if (!group || group !== grouping) { past.push(was); if (past.length > 200) past.shift(); } grouping = group; future = []; }
    if (draw) panel();
    buttons(); reel();
    if (still !== null) { what = "clip"; at = still; showStill(); }
  }
  function step(dir) {
    const [from, to] = dir < 0 ? [past, future] : [future, past];
    if (!from.length || real) return;
    to.push(JSON.stringify(P)); P = JSON.parse(from.pop()); grouping = null; if (!clip(sel)) sel = null;
    pause(); panel(); buttons(); showStill();
  }
  function buttons() {
    $("#undo").disabled = !past.length || real; $("#redo").disabled = !future.length || real; $("#apply").disabled = !I || !changed() || real;
    $("#try").textContent = real ? "End the test" : "Test the real start"; $("#try").disabled = !I;
  }

  // ---- what plays ----
  /** The intros of the next start. */
  function coming() {
    if (!P.on) return [];
    const list = on();
    if (P.plan.mode === "row") return list;
    if (P.plan.mode === "one") return list.filter(c => c.name === P.plan.one);
    const now = I.last.name, n = list.findIndex(c => c.name === now);
    const next = P.plan.mode === "order" ? list[(n + 1) % Math.max(1, list.length)] : list.find(c => c.name === I.next) || list[0];
    return next ? [next] : [];
  }
  const black = () => I.last.shown || 5;
  function parts() {
    const of = c => ({ file: file(c), cut: c.cut });
    if (what === "clip") { const c = clip(sel); return c ? [of(c)] : []; }
    return [{ black: black() }, ...coming().map(of)];
  }
  function spot() {
    const r = $("#stage").getBoundingClientRect(), d = window.devicePixelRatio || 1;
    return { x: r.left * d, y: r.top * d, w: r.width * d, h: r.height * d };
  }
  let before = "";
  /** Tells the program where the picture is. Anything that changes the height of what is around it has to call this. */
  function place() {
    if (section !== "start" || !$("#veil").hidden) { before = ""; return ask("film/place", { w: "0" }).catch(() => {}); }
    if (!whole) fit();
    const s = spot(), now = JSON.stringify(s);
    if (now === before) return Promise.resolve();
    before = now; return ask("film/place", { x: String(s.x), y: String(s.y), w: String(s.w), h: String(s.h) }).catch(() => {});
  }
  function request() {
    const s = spot(), most = whole ? 2560 : 1920, k = Math.min(1, most / s.w);
    return { parts: parts(), sound: P.sound && !quiet, volume: P.volume / 100, from: at, w: Math.round(s.w * k), h: Math.round(s.h * k) };
  }
  let stillBusy = false, stillAgain = false, quiet = false;
  async function showStill() {
    if (playing || real) return;
    if (stillBusy) { stillAgain = true; return; }
    if (!parts().length) { ask("film/clear").catch(() => {}); length = 0; reel(); return; }
    stillBusy = true;
    try { const t = await json("film/still", { q: request() }); length = t.length; told = ""; } catch (e) { told = e.message; }
    stillBusy = false; reel();
    if (stillAgain) { stillAgain = false; showStill(); }
  }
  async function play() {
    if (real) return;
    if (playing) return pause();
    if (!parts().length) return;
    if (at >= length - .1) at = 0;
    playing = true; told = "";
    try { length = (await json("film/play", { q: request() })).length; } catch (e) { playing = false; told = e.message; }
    reel(); watch();
  }
  function watch() {
    clearInterval(poll);
    poll = setInterval(async () => {
      const t = await json("film/where").catch(() => null);
      if (!t || !(playing || real)) return;
      at = t.at; length = t.length;
      if (!t.playing) { clearInterval(poll); playing = false; told = t.note; if (real) { real = false; buttons(); told ||= "The login screen comes now."; } if (whole) full(false); reel(); } else clock();
    }, 90);
  }
  function pause(veiled) {
    clearInterval(poll);
    if (playing || real) { ask("film/pause").catch(() => {}); playing = false; if (real) { real = false; buttons(); } if (whole) full(false); reel(); }
    if (veiled) { before = ""; ask("film/place", { w: "0" }).catch(() => {}); }
  }
  function full(yes) {
    whole = yes; document.body.classList.toggle("whole", yes);
    ask("film/whole", { on: yes ? "1" : "0" }).catch(() => {});
    setTimeout(place, 60); setTimeout(place, 400);
  }
  async function fullPlay() { at = 0; pause(); full(true); setTimeout(play, 500); }

  /** The controls below the picture. */
  let clock = () => {};
  function reel() {
    const box = $("#reel"); box.textContent = "";
    if (!I || !I.there) return;
    const u = h("u"), b = h("b"), time = h("span.time"), s = h("div.slide", {}, h("i"), u, b);
    clock = () => { const p = length ? Math.min(100, at / length * 100) : 0; u.style.width = b.style.left = p + "%"; time.textContent = `${secs(at)} / ${secs(length)}`; };
    s.addEventListener("mousedown", ev => {
      if (real || !length) return; ev.preventDefault(); const was = playing; pause();
      const go = e => { const r = s.getBoundingClientRect(); at = Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)) * length; clock(); showStill(); };
      const c = $("#reel .slide") || s; go({ clientX: ev.clientX }); drag(go, () => { if (was) play(); }); void c;
    });
    clock(); setTimeout(place, 0);
    const seg = h("div.seg", {}, [["clip", "This intro"], ["start", "The whole start"]].map(([v, t]) => h("button" + (v === what ? ".on" : ""), { onclick: () => { pause(); what = v; at = 0; reel(); showStill(); } }, t)));
    box.append(h("div.line", {}, h("button", { disabled: real || !parts().length, onclick: play }, playing ? "Pause" : "Play"), s, time, h("button.quiet", { disabled: real || !parts().length, onclick: fullPlay }, "Full screen")),
      h("div.line", {}, real ? h("span.dim", {}, "This is the real thing: your Linux, your player and your Plymouth, in an emulator.") : seg, h("span.dim.grow", {}, told || (real ? "" : what === "start" ? `${black().toFixed(1)} s black while Linux starts the screen, as measured at your last start. Then ${coming().map(c => c.title).join(", ") || "Plymouth"}.` : clip(sel) ? clip(sel).title : ""))));
  }
  async function test(only) {
    if (real) return pause();
    if (I.emulator) return dialog("The emulator is not installed", [h("p", {}, "To test the real start Korogrub needs QEMU. Install it with this command:"), h("code", {}, I.emulator)], [["Close"]]);
    pause();
    const c = coming(), target = typeof only === "string" ? only : tab === "plymouth" || !c.length ? "" : P.plan.mode === "row" ? "korogrub-row" : what === "clip" && clip(sel) ? sel : c[0].name;
    const end = progress("Preparing the real start…");
    try { await json("start/test", { q: P, what: target }); end(); real = true; at = 0; told = ""; $("#veil").hidden = true; await place(); buttons(); reel(); watch(); }
    catch (e) { end(); dialog("The test did not work", [h("p", { style: "white-space:pre-wrap" }, e.message)], [["Close", null, true]]); }
  }
  /** A box that says what is being done. */
  function progress(title) {
    const text = h("p.dim", {}, " "), bar = h("i");
    dialog(title, [text, h("div.meter", {}, bar)], []);
    const t = setInterval(async () => { const w = await json("start/work").catch(() => null); if (w && w.what) { text.textContent = w.what + (w.part ? ` (${Math.round(w.part * 100)} %)` : "…"); bar.style.width = w.part * 100 + "%"; } }, 250);
    return () => clearInterval(t);
  }

  // ---- panels ----
  const TABS = { easy: [["intros", "Intros"], ["sound", "Sound"], ["backups", "Backups"]], advanced: [["intros", "Intros"], ["sound", "Sound"], ["plymouth", "Plymouth"], ["details", "Details"], ["backups", "Backups"]] };
  function panel() {
    const p = $("#panel"), top = p.scrollTop, t = $("#tabs");
    if (!I) { p.textContent = ""; t.textContent = ""; return; }
    if (!TABS[mode].some(x => x[0] === tab)) tab = "intros";
    t.textContent = "";
    for (const [id, name] of TABS[mode]) t.append(h("button" + (id === tab ? ".on" : ""), { onclick: () => { tab = id; open = null; panel(); p.scrollTop = 0; } }, name));
    p.textContent = ""; p.append(...PANELS[tab]().flat(9).filter(Boolean)); p.scrollTop = top;
    messages();
  }
  function messages() {
    setTimeout(place, 0);
    const n = $("#notes"); n.textContent = "";
    if (I.missing) n.append(h("div.note.bad", {}, "Videos cannot be shown or changed without this: " + I.missing));
    if (I.there && P.on && I.rescue && I.rescue.hidden) n.append(h("div.note.with", {}, h("span.grow", {}, `If an intro ever leaves the screen black, the boot menu entry “${I.rescue.title}” starts Linux without it. That entry is hidden now.`), h("button", { onclick: showRescue }, "Show it again")));
    if (P.old && P.on && I.there) n.append(h("div.note.with", {}, h("span.grow", {}, "The Xbox intro from before is still switched on. It tries to play after this one" + (I.last.oldFailed ? " and failed at your last start." : ".")), h("button", { onclick: () => change(s => { s.old = false; }) }, "Switch it off")));
  }
  function showRescue() {
    go("menu");
    window.change(s => { const e = s.entries.find(x => x.key === I.rescue.key); if (e) e.hidden = false; });
    notes([`“${I.rescue.title}” is in the menu again. Press Apply to save it.`]);
  }
  function slider(name, get, set, min, max, unit, by, still) {
    const u = h("u"), b = h("b"), val = h("span.val"), s = h("div.slide", {}, h("i"), u, b);
    const put = () => { const v = get(), p = Math.max(0, Math.min(100, (v - min) / (max - min) * 100)); u.style.width = b.style.left = p + "%"; val.textContent = (by < 1 ? v.toFixed(1) : Math.round(v)) + unit; };
    s.addEventListener("mousedown", ev => {
      ev.preventDefault(); pause(); const r = s.getBoundingClientRect(), g = "s" + name + Date.now();
      const go = e => { const v = Math.round((min + Math.max(0, Math.min(1, (e.clientX - r.left) / r.width)) * (max - min)) / by) * by; change(p => set(p, Math.round(v * 100) / 100), { group: g, draw: false, still: still ? still() : null }); put(); };
      go(ev); drag(go, () => { grouping = null; panel(); });
    });
    put(); return row(name, s, val);
  }
  const seg = (now, list, set) => h("div.seg.grow", {}, list.map(([v, t]) => h("button" + (v === now ? ".on" : ""), { onclick: () => set(v) }, t)));
  const choice = (yes, title, text, pick) => h("button.choice" + (yes ? ".on" : ""), { onclick: pick }, sign("dot", yes ? "#f0a63c" : "#6c7483", yes ? "#f0a63c" : "none"), h("div", {}, h("b", {}, title), h("span", {}, text)));

  function select(n) { pause(); sel = sel === n && open === "edit" ? sel : n; open = "edit"; what = "clip"; at = lengthOf(clip(n)) * .4; panel(); showStill(); }
  const PANELS = {
    intros() {
      if (!I.there) return [h("p", {}, "The start-up intros of Koroarch are not installed on this computer."), h("p.dim.small", {}, "They play a video with sound while Linux starts. Without them you can still choose the Plymouth theme under Advanced.")];
      const m = P.plan.mode, set = v => () => { change(s => { s.plan.mode = v; if (v === "one" && !on().some(c => c.name === s.plan.one) && on()[0]) s.plan.one = on()[0].name; }); pause(); what = "start"; at = 0; reel(); showStill(); };
      const list = h("div.entries");
      P.plan.clips.forEach((c, i) => list.append(card(c, i, list)));
      const n = on().length;
      return [
        h("div.row.long", {}, h("label", { style: "color:var(--ink);font-weight:600;font-size:15px" }, "Play an intro when Linux starts"), h("span.grow"), h("button.sw" + (P.on ? ".on" : ""), { "aria-label": "Intros", onclick: () => change(s => { s.on = !s.on; }) })),
        P.on ? group("What plays", choice(m === "one", "Always the same one", "The one with the star.", set("one")),
          choice(m === "random" || m === "order", "A different one at each start", m === "order" ? "One per start, in the order of the list." : "One per start, at random. Every intro comes once before any repeats.", m === "order" ? set("order") : set("random")),
          m === "random" || m === "order" ? h("div", { style: "margin-left:26px" }, seg(m, [["random", "At random"], ["order", "In my order"]], v => set(v)())) : null,
          choice(m === "row", "Several, one after another", n > 1 ? `All ${n} at every start, in the order of the list: ${Math.round(total())} seconds before the login screen.` : "All that are switched on, at every start, in the order of the list.", set("row")),
          m === "row" && total() > I.longest ? h("div.note.bad", {}, `Together they are too long: ${I.longest} seconds is the most.`) : null) : null,
        group("Your intros", h("p.dim.small", {}, "Click one to see it and change it. Drag to change the order."), list, h("button", { onclick: addVideo }, "Add a video…")),
      ];
    },
    sound() {
      const said = (I.last.said || []).filter(t => t.startsWith("sound: card"));
      return [
        h("div.row.long", {}, h("label", {}, "Intros have sound"), h("span.grow"), h("button.sw" + (P.sound ? ".on" : ""), { "aria-label": "Sound", onclick: () => change(s => { s.sound = !s.sound; }) })),
        P.sound ? [slider("Volume", () => P.volume, (s, v) => { s.volume = v; }, 0, 100, "%", 1),
          h("p.dim.small", {}, "At the real start your speakers' own volume is at its highest and only this one counts. Here your desktop's volume comes on top, so set that to 100 % to compare."),
          mode === "advanced" ? [slider("Wait for the card", () => P.wait, (s, v) => { s.wait = v; }, 0, 8, " s", .5), h("p.dim.small", {}, "The first picture stands still until a sound card is ready, but no longer than this. USB speakers need more time.")] : null] : null,
        said.length ? group("Where it played at your last start", said.map(t => { const m = /card (\d+),(\d+) (\S+)(?: \((.+?),)?/.exec(t); return h("p.dim.small", {}, m ? `Card ${m[1]}, output ${m[2]}: ${m[4] || m[3]}` : t); })) : null,
      ];
    },
    plymouth() {
      return [
        h("p.dim.small", {}, I.there && P.on ? "Plymouth draws the start-up picture when no intro can play, and what you see at shutdown. While your intros work it stays in the background." : "Plymouth draws the picture you see while Linux starts and shuts down."),
        h("div.group", {}, I.themes.map(t => choice(t.name === P.theme, t.title || t.name, t.about, () => change(s => { s.theme = t.name; })))),
        h("div.buttons", {}, h("button", { onclick: () => test("") }, "Test the chosen one"), h("button", { onclick: addTheme }, "Add a theme…"), h("button", { onclick: () => editTheme(P.theme) }, "Edit its files…")),
      ];
    },
    details() {
      const l = I.last, r = Object.fromEntries((l.result || "").split(" ").map(x => x.split("="))), t = (a, b) => h("div.row", {}, h("label", { style: "width:190px" }, a), h("span", {}, b));
      return [
        group("Your last start", l.name ? [t("Intro", (clip(l.name) || { title: l.name }).title), l.shown ? t("First picture", l.shown.toFixed(1) + " s after Linux began") : null, r.shown ? t("Pictures shown", `${r.shown}, ${r.dropped} left out, ${r.late} late`) : null, r.outputs ? t("Sound outputs", r.outputs) : null, l.end ? t("Finished", l.end.toFixed(1) + " s after Linux began") : null] : h("p.dim", {}, "No intro played at the last start."), I.next && P.plan.mode !== "row" ? t("Chosen for the next start", (clip(I.next) || { title: I.next }).title) : null),
        I.oldThere ? group("The Xbox intro from before", h("div.row.long", {}, h("label", {}, "xbox-intro-video.service"), h("span.grow"), h("button.sw" + (P.old ? ".on" : ""), { "aria-label": "Older Xbox intro", onclick: () => change(s => { s.old = !s.old; }) })), h("p.dim.small", {}, "It plays a silent video after the login programs begin to load, and starts the keyboard's light show with it. It cannot use the screen while an intro plays.")) : null,
        group("What the player said", h("div.diff", {}, (l.said || []).join("\n") || "Nothing.")),
      ];
    },
    backups() {
      if (!I.backups.length) return [h("p.dim", {}, "Before every change Korogrub keeps your intros, their settings and the Plymouth theme. You can go back to any of them here. There are none yet.")];
      return [h("p.dim.small", {}, "Each one is how the start-up was before that change."), h("div", {}, I.backups.map((b, i) => h("div.backup", {}, h("div.grow", {}, h("div", {}, new Date(b.time * 1000).toLocaleString()), h("div.dim.small", {}, (i === I.backups.length - 1 ? "The original. " : "") + "Before: " + b.note)), h("button", { onclick: () => goBack(b) }, "Go back"))))];
    },
  };
  const thumbs = new Map(); let queue = Promise.resolve();
  function thumb(c, img) {
    const f = file(c), t = (c.cut.from + lengthOf(c) * .4).toFixed(1), key = f + t;
    if (thumbs.has(key)) { img.src = thumbs.get(key); return; }
    queue = queue.then(async () => { if (!img.isConnected) return; try { const u = URL.createObjectURL(await (await ask("start/thumb", { file: f, t })).blob()); thumbs.set(key, u); img.src = u; } catch (e) { /* stays black */ } });
  }
  function card(c, i, list) {
    const m = P.plan.mode, img = h("img.film", { alt: "", onclick: () => select(c.name) }), edited = !same(c.cut, { from: 0, to: 0, fade_in: 0, fade_out: 0, volume: 1, sound: "own" });
    const place = c.on ? on().indexOf(c) + 1 : 0;
    const box = h("div.clip" + (c.on ? "" : ".off") + (sel === c.name && open === "edit" ? ".sel" : ""), {}, h("div.head", {},
      h("div.grip", { title: "Drag to move", onmousedown: ev => { ev.preventDefault(); move(ev, i, box, list); } }, sign("grip")),
      (m === "order" || m === "row") && P.on ? h("span.place", {}, place ? String(place) : "") : null, img,
      h("div.names", {}, h("input", { value: c.title, spellcheck: false, maxLength: 60, oninput: e => change(s => { s.plan.clips[i].title = e.target.value || c.name; }, { group: "t" + c.name, draw: false }) }), h("div", { onclick: () => select(c.name) }, `${lengthOf(c).toFixed(1)} s${edited ? ", changed" : ""}${c.name === I.next && m !== "row" && P.on && !changed() ? ", next" : ""}${c.name === I.last.name ? ", played last" : ""}`)),
      m === "one" && P.on && c.on ? h("button.def.quiet", { title: "Always this one", onclick: () => change(s => { s.plan.one = c.name; }) }, sign("star", c.name === P.plan.one ? "#f0a63c" : "#a0a7b4", c.name === P.plan.one ? "#f0a63c" : "none")) : null,
      h("button.sw" + (c.on ? ".on" : ""), { "aria-label": "Use " + c.title, onclick: () => change(s => { s.plan.clips[i].on = !c.on; if (c.name === s.plan.one && c.on === false) { const f = on()[0]; if (f) s.plan.one = f.name; } }) })));
    thumb(c, img);
    if (sel === c.name && open === "edit") box.append(edit(c, i));
    return box;
  }
  function edit(c, i) {
    const f = facts(c), cut = s => s.plan.clips[i].cut, end = () => clip(c.name).cut.to || f.length, L = () => lengthOf(clip(c.name));
    const other = !["own", "none"].includes(c.cut.sound);
    return h("div.edit", {},
      slider("Starts at", () => clip(c.name).cut.from, (s, v) => { cut(s).from = Math.min(v, end() - .5); }, 0, f.length, " s", .1, () => 0),
      slider("Ends at", end, (s, v) => { cut(s).to = v >= f.length - .05 ? 0 : Math.max(v, cut(s).from + .5); }, 0, f.length, " s", .1, () => L() - .05),
      slider("Fade in", () => clip(c.name).cut.fade_in, (s, v) => { cut(s).fade_in = v; }, 0, 5, " s", .1),
      slider("Fade out", () => clip(c.name).cut.fade_out, (s, v) => { cut(s).fade_out = v; }, 0, 5, " s", .1),
      row("Sound", seg(other ? "other" : c.cut.sound, [["own", "Its own"], ["none", "None"], ["other", "Another…"]], v => v === "other" ? addSound(i) : change(s => { cut(s).sound = v; }))),
      other ? h("p.dim.small", {}, "Plays " + c.cut.sound.split("/").pop()) : null,
      c.cut.sound !== "none" ? slider("Loudness", () => clip(c.name).cut.volume * 100, (s, v) => { cut(s).volume = v / 100; }, 0, 200, "%", 5) : null,
      h("p.dim.small", {}, `${f.w} × ${f.h}, ${Math.round(f.fps)} pictures a second${f.audio ? "" : ", no sound of its own"}. The original is kept.`),
      h("div.buttons", {}, h("button", { onclick: () => { at = 0; what = "clip"; pause(); play(); } }, "Play it"),
        !changed() && c.on && P.on && P.plan.mode === "random" && c.name !== I.next ? h("button", { onclick: () => work("Choosing the next intro…", () => json("start/next", { name: c.name }), `${c.title} plays at the next start.`, load) }, "Play at the next start") : null,
        h("button", { onclick: () => change(s => { s.plan.clips[i].cut = { from: 0, to: 0, fade_in: 0, fade_out: 0, volume: 1, sound: "own" }; }, { still: 0 }) }, "Undo its changes"),
        h("button", { onclick: () => { pause(); sel = null; open = null; change(s => { s.plan.clips.splice(i, 1); if (s.plan.one === c.name && s.plan.clips[0]) s.plan.one = s.plan.clips[0].name; }); showStill(); } }, "Remove")));
  }
  function move(ev, i, box, list) {
    const rows = [...list.children], rects = rows.map(r => r.getBoundingClientRect()); let to = i; box.classList.add("move");
    drag(m => {
      const y = m.clientY - ev.clientY, mid = rects[i].top + rects[i].height / 2 + y;
      box.style.transform = `translateY(${y}px)`;
      to = rects.filter((r, n) => n !== i && r.top + r.height / 2 < mid).length;
      rows.forEach((r, n) => { if (n !== i) r.style.transform = n > i && n <= to ? `translateY(${-rects[i].height - 6}px)` : n < i && n >= to ? `translateY(${rects[i].height + 6}px)` : ""; });
    }, () => { if (to !== i) change(s => { const [x] = s.plan.clips.splice(i, 1); s.plan.clips.splice(to, 0, x); }); else panel(); });
  }
  const oops = e => { const n = $("#notes"); n.prepend(h("div.note.bad", {}, e.message)); };
  async function addVideo() {
    pause();
    try {
      const r = await json("start/pick", { kind: "video" }); if (!r) return;
      let name = r.name; for (let n = 2; clip(name) || I.clips[name]; n++) name = `${r.name}-${n}`;
      I.clips[name] = { file: r.file, facts: r.facts };
      change(s => { s.plan.clips.push({ name, title: r.title.slice(0, 60), on: true, cut: { from: 0, to: 0, fade_in: 0, fade_out: 0, volume: 1, sound: r.facts.audio ? "own" : "none" }, source: r.file }); });
      select(name);
    } catch (e) { oops(e); }
  }
  async function addSound(i) { pause(); try { const r = await json("start/pick", { kind: "sound" }); if (r) change(s => { s.plan.clips[i].cut.sound = r.file; }); } catch (e) { oops(e); } }
  async function addTheme() { try { const r = await json("start/pick", { kind: "theme" }); if (r) { I.themes = r.themes; change(s => { s.theme = r.name; }); } } catch (e) { oops(e); } }
  async function editTheme(name) {
    try {
      const t = await json("start/theme", { name }); if (!t.files.length) return oops(new Error("This theme has no text files."));
      let f = t.files.find(x => x.name.endsWith(".script")) || t.files[0];
      const area = h("textarea", { value: f.text, spellcheck: false, style: "height:46vh" }), said = h("div"), names = h("div.seg");
      const draw = () => { names.textContent = ""; for (const x of t.files) names.append(h("button" + (x === f ? ".on" : ""), { onclick: () => { f.text = area.value; f = x; area.value = x.text; draw(); } }, x.name)); };
      draw();
      const save = async then => { try { f.text = area.value; let r; for (const x of t.files) r = await json("start/theme-save", { name, file: x.name, text: x.text }); I.themes = r.themes; $("#veil").hidden = true; place(); if (P.theme !== r.name) change(s => { s.theme = r.name; }); else { base = { ...base, theme: base.theme === r.name ? "" : base.theme }; panel(); buttons(); } then && then(); } catch (e) { said.textContent = ""; said.append(h("div.note.bad", {}, e.message)); } };
      dialog("Edit “" + name + "”", [name.startsWith("korogrub-") ? null : h("p.dim.small", {}, "Your changes go into a copy, because updates would replace this one."), names, area, h("p.dim.small", {}, "Its pictures are in " + t.folder), said, h("div.buttons", {}, h("button", { onclick: () => save(() => test("")) }, "Save and test"), h("button.main", { onclick: () => save() }, "Save"))].filter(Boolean), [["Cancel"]]);
      $("#box").style.width = "760px";
    } catch (e) { oops(e); }
  }

  // ---- applying ----
  function summary() {
    const out = [], p = P.plan, b = base.plan, names = on().map(c => c.title).join(", ");
    if (P.on !== base.on) out.push(P.on ? "Intros are switched on" : "Intros are switched off");
    if (p.mode !== b.mode || p.mode === "one" && p.one !== b.one) out.push({ one: `Always “${(clip(p.one) || {}).title}”`, random: "A different intro at each start, at random", order: "A different intro at each start: " + names, row: "All in a row at every start: " + names }[p.mode]);
    else if ((p.mode === "order" || p.mode === "row") && !same(on().map(c => c.name), b.clips.filter(c => c.on).map(c => c.name))) out.push("New order: " + names);
    for (const c of p.clips) { const o = b.clips.find(x => x.name === c.name); if (!o) out.push(`New intro “${c.title}”`); else { if (o.title !== c.title) out.push(`“${o.title}” is now “${c.title}”`); if (o.on !== c.on) out.push(`“${c.title}” is ${c.on ? "used again" : "not used"}`); if (!same(o.cut, c.cut)) out.push(`“${c.title}” is cut or sounds differently`); } }
    for (const c of b.clips) if (!clip(c.name)) out.push(`“${c.title}” is removed`);
    if (P.sound !== base.sound) out.push(P.sound ? "Sound on" : "Sound off"); if (P.volume !== base.volume) out.push(`Volume ${P.volume} %`); if (P.wait !== base.wait) out.push(`Waits ${P.wait} s for the sound card`);
    if (P.theme !== base.theme) out.push("Plymouth theme " + P.theme); if (P.old !== base.old) out.push(P.old ? "The older Xbox intro is switched on" : "The older Xbox intro is switched off");
    return out.length ? out : ["New order of the list"];
  }
  function apply() {
    const l = summary();
    dialog("Apply these changes?", [h("ul", {}, l.map(t => h("li", {}, t))), h("p.dim.small", {}, "Korogrub keeps a copy first, and then makes the files that start Linux again if they have to change. That takes about a minute, and longer when videos have to be made. If anything fails, the old ones are put back.")], [["Cancel"], ["Apply", async () => {
      const end = progress("Changing the start-up…");
      try { const r = await json("start/apply", { q: P, note: l.join(", ").slice(0, 300) }); end(); load(r); dialog("Done. You will see it at the next start.", [], [["Good", null, true]]); }
      catch (e) { end(); dialog("Nothing was changed", [h("p", { style: "white-space:pre-wrap" }, e.message)], [["Close", null, true]]); }
    }, true]]);
  }
  const goBack = b => dialog("Go back?", [h("p", {}, "Your intros and their settings become what they were on " + new Date(b.time * 1000).toLocaleString() + ". The present ones are kept as a backup too.")], [["Cancel"], ["Go back", async () => {
    const end = progress("Going back…");
    try { const r = await json("start/restore", { id: b.id }); end(); load(r); dialog("Done. The old start-up is back.", [], [["Good", null, true]]); } catch (e) { end(); dialog("Nothing was changed", [h("p", { style: "white-space:pre-wrap" }, e.message)], [["Close", null, true]]); }
  }, true]]);

  function load(i) {
    I = i; P = copy(I.start); base = copy(I.start); past = []; future = []; grouping = null; $("#veil").hidden = true;
    if (!clip(sel)) sel = (coming()[0] || P.plan.clips[0] || {}).name || null;
    at = sel ? lengthOf(clip(sel)) * .4 : 0; what = "clip";
    if (section !== "start") return;
    panel(); buttons(); place(); reel(); showStill();
  }
  async function enter() {
    shape = 16 / 9; fit(); window.buttons(); panel();
    try { if (I) { panel(); buttons(); place(); reel(); showStill(); } else load(await json("start/info")); } catch (e) { oops(e); }
  }
  function leave() { pause(true); }
  function key(e, typing) {
    if (e.key === "Escape" && whole) { pause(); full(false); e.preventDefault(); return; }
    if (typing || !$("#veil").hidden) return;
    if (e.key === " ") { e.preventDefault(); play(); }
    else if (e.ctrlKey && /^[zy]$/i.test(e.key)) { e.preventDefault(); step(e.shiftKey || e.key.toLowerCase() === "y" ? 1 : -1); }
  }
  return { panel, buttons, step, apply, test, enter, leave, place, pause, key, state: () => ({ P, I, at, length, playing, real, told, what, sel }), select, change, play, full: fullPlay };
})();

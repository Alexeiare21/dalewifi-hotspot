"use strict";
const invoke = window.__TAURI__.core.invoke;
const $ = (s) => document.querySelector(s);
const $$ = (s) => [...document.querySelectorAll(s)];
const ICON = { wifi: "wifi", ethernet: "cable", vpn: "vpn", mobile: "mobile", bluetooth: "bt", hotspot: "pc", virtual: "pc" };

/* `saved` es lo que usa el hotspot; `cfg` y `edits` son el borrador que se aplica con Guardar. */
let cfg, saved, st, busy = false, storing = false, localError = null, saveError = "", savedAt = 0;
const edits = new Map();
/** Bytes por segundo del último minuto, por dirección física. El total usa las claves "down" y "up". */
const history = new Map();
/** Con el hotspot en marcha, la pestaña enseña el QR; los ajustes se abren aparte. */
let editing = false;

/** Crea un elemento. El texto entra siempre como texto, nunca como HTML: los nombres vienen de otros dispositivos. */
function el(tag, props = {}, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
    else if (k in e) e[k] = v;
    else e.setAttribute(k, v);
  }
  e.append(...kids.filter((k) => k != null));
  return e;
}
function icon(name) {
  const ns = "http://www.w3.org/2000/svg", s = document.createElementNS(ns, "svg"), u = document.createElementNS(ns, "use");
  s.setAttribute("class", "i"); u.setAttribute("href", `#i-${name}`); s.append(u);
  return s;
}
const num = (n, d) => n.toLocaleString("es", { maximumFractionDigits: d });
function size(b) {
  const u = ["B", "KB", "MB", "GB", "TB"]; let i = 0;
  while (b >= 1000 && i < 4) { b /= 1000; i++; }
  return `${num(b, i > 1 ? 1 : 0)} ${u[i]}`;
}
const rate = (b) => { const k = (b * 8) / 1000; return k >= 1000 ? `${num(k / 1000, 1)} Mbps` : `${num(k, 0)} kbps`; };
const count = (n, one, many) => `${n} ${n === 1 ? one : many}`;
function clock(s) {
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60);
  return h ? `${h} h ${m} min` : m ? `${m} min` : "menos de 1 min";
}
function ago(t) {
  const d = Date.now() / 1000 - t, f = new Intl.RelativeTimeFormat("es", { numeric: "auto" });
  return d < 3600 ? f.format(-Math.round(d / 60), "minute") : d < 86400 ? f.format(-Math.round(d / 3600), "hour") : f.format(-Math.round(d / 86400), "day");
}
/** Evita rehacer una zona si no cambió, para no perder el foco ni lo que se está escribiendo. */
function redraw(node, key, make) {
  const k = JSON.stringify(key);
  if (node.dataset.k === k) return;
  node.dataset.k = k;
  const focus = node.contains(document.activeElement) && document.activeElement.id;
  node.replaceChildren(...[make()].flat());
  if (focus) document.getElementById(focus)?.focus({ preventScroll: true });
}

/* Ajustes */
const SECTION = { combine: "combine", combine_port: "combine", members: "combine", dns: "prefs", dns_custom: "prefs", custom_range: "prefs", subnet: "prefs", metered: "prefs", autostart: "prefs", start_on_launch: "prefs", prevent_sleep: "prefs", wifi_full_power: "prefs", pause_offline: "prefs", notify: "prefs", theme: "prefs" };
/** Textos que cambian fuera de Windows. */
const LINUX = {
  "Mostrar avisos de Windows": "Mostrar avisos en el escritorio",
  "Abrir con Windows": "Abrir al iniciar sesión",
  "Como Windows": "Como el sistema",
  "La lista de adaptadores de Windows, para ver qué está conectado.": "Los ajustes de red del escritorio, para ver qué está conectado.",
};
let linux = false;
const NAMES = { hotspot: "Hotspot", devices: "Dispositivos", combine: "Combinar", prefs: "Preferencias" };
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
/** Secciones con cambios sin guardar. */
function pending() {
  const s = new Set();
  for (const k in cfg) if (k !== "devices" && !same(cfg[k], saved[k])) s.add(SECTION[k] || "hotspot");
  if (edits.size) s.add("devices");
  return s;
}
/** Escribe los avisos bajo cada campo y devuelve el primero que impide guardar. */
function check() {
  const n = new TextEncoder().encode(cfg.ssid).length, p = cfg.password, port = cfg.combine_port;
  const wifi = cfg.mode === "hotspot", ip = /^(25[0-5]|2[0-4]\d|1?\d?\d)(\.(25[0-5]|2[0-4]\d|1?\d?\d)){3}$/;
  const list = [
    ["hotspot", "#ssid", "#ssid-hint", wifi && (n === 0 ? "Escribe un nombre." : n > 32 && `Demasiado largo: ${n} de 32 bytes. Cada emoji ocupa 4.`), st?.band && !linux ? `La PC usa la banda de ${st.band}; el hotspot suele compartirla.` : ""],
    ["hotspot", "#password", "#pass-hint", wifi && (p.length < 8 ? `Faltan ${8 - p.length} para el mínimo de 8 caracteres.` : p.length > 63 ? "Máximo 63 caracteres." : /[^ -~]/.test(p) && "Usa letras sin tilde, números y símbolos.")],
    ["combine", "#port", "#port-hint", !(port >= 1024 && port <= 65535) && "Elige un puerto entre 1024 y 65535."],
    ["prefs", "#dns-custom", "#dns-hint", cfg.dns === "custom" && !cfg.dns_custom.split(/[ ,;]+/).some((x) => ip.test(x)) && "Escribe al menos una dirección, por ejemplo 1.1.1.1."],
    ["prefs", "#subnet", "#range-hint", cfg.custom_range && !ip.test(`${cfg.subnet}.1`) && "Escribe tres números, por ejemplo 192.168.50."],
  ];
  for (const [, input, hint, msg, idle] of list) {
    $(input).setAttribute("aria-invalid", !!msg);
    if ($(hint).textContent !== (msg || idle || "")) $(hint).textContent = msg || idle || "";
    $(hint).classList.toggle("bad", !!msg);
  }
  return list.find((x) => x[3]);
}
/** Guarda todo el borrador de una vez. Si algo no vale, lleva al campo y no aplica nada. */
async function save() {
  if (storing) return false;
  if (!pending().size) return true;
  const bad = check();
  if (bad) { editing = true; drawLive(); select($(`#t-${bad[0]}`)); $(bad[1]).focus(); return false; }
  for (const mac of edits.keys()) {
    const field = badDevice(settings(mac));
    if (field) { select($("#t-devices")); openDevice(mac); $(field)?.focus(); return false; }
  }
  const config = structuredClone({ ...cfg, devices: {} }), sent = new Map(edits);
  storing = true; drawSave();
  try {
    await invoke("save", { config, devices: Object.fromEntries([...sent.keys()].map((m) => [m, settings(m)])) });
    saved = await invoke("config");
    // Lo que se haya tocado mientras se guardaba sigue pendiente.
    for (const [m, e] of sent) if (edits.get(m) === e) edits.delete(m);
    saveError = ""; savedAt = Date.now();
  } catch (e) { saveError = String(e); }
  storing = false;
  await refresh();
  return !saveError;
}
function discard() {
  cfg = structuredClone(saved); edits.clear(); saveError = "";
  reveal(false);
  delete $("#dev-page").dataset.k;
  fill(); draw();
  $("[role=tab][aria-selected=true]").focus({ preventScroll: true });
}
function drawSave() {
  const p = pending(), done = !p.size && Date.now() - savedAt < 2500;
  if (!p.size) saveError = "";
  for (const k in NAMES) $(`#t-${k}`).classList.toggle("dirty", p.has(k));
  const bar = $("#savebar"), msg = saveError || (p.size ? `Sin guardar: ${[...p].map((k) => NAMES[k]).join(", ")}` : st.needs_restart ? "Guardado. Reinicia el hotspot para aplicarlo." : "Cambios guardados");
  if ($("#save-msg").textContent !== msg) $("#save-msg").textContent = msg;
  $("#save-msg").classList.toggle("bad", !!saveError);
  bar.hidden = !p.size && !done; bar.classList.toggle("done", done);
  document.body.classList.toggle("dirty", p.size > 0);
  $("#save").hidden = $("#discard").hidden = done;
  $("#save").disabled = $("#discard").disabled = storing || busy;
  $("#save").textContent = storing ? "Guardando…" : "Guardar";
}
function fill() {
  for (const i of $$("[data-key]")) {
    if (i.type === "checkbox") i.checked = cfg[i.dataset.key]; else i.value = cfg[i.dataset.key];
  }
  $$("[name=mode]").forEach((r) => (r.checked = r.value === cfg.mode));
  layout();
}
function layout() {
  $$("[data-mode]").forEach((e) => (e.hidden = e.dataset.mode !== cfg.mode));
  $("#dns-custom").hidden = cfg.dns !== "custom";
  $("#range").hidden = !cfg.custom_range;
  const dark = cfg.theme === "dark" || (cfg.theme === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
  check();
}

/* Dibujo */
/** Sin esto, WebView2 solo admite texto en las opciones. */
const RICH = CSS.supports("appearance", "base-select");
/** Lista de redes con icono, modelo y estado. Cada una: valor, nombre, icono, modelo, estado, clase del estado, desactivada. */
function networks(select, list, value) {
  if (RICH ? select.matches(":open") : select === document.activeElement) return;
  redraw(select, list, () => [
    RICH ? el("button", { type: "button" }, el("selectedcontent")) : null,
    ...list.map(([v, name, i, desc, state, kind, disabled]) => {
      if (!RICH) return el("option", { value: v, disabled: !!disabled }, state ? `${name}, ${state.toLowerCase()}` : name);
      return el("option", { value: v, disabled: !!disabled, className: kind || "" }, icon(i),
        // Los espacios separan las partes para los lectores de pantalla.
        el("span", { className: "who" }, el("span", { className: "name" }, name), " ", desc ? el("small", {}, desc) : null), " ",
        state ? el("span", { className: `tag ${kind}` }, state) : null);
    }),
  ].filter(Boolean));
  if (select.value !== value) select.value = value;
}
function draw() {
  const on = st.state === "running", paused = st.state === "paused", vpn = st.protected ? st.egress : null, base = st.carrier || (vpn ? null : st.egress);
  const n = st.clients.length, titles = { stopped: "Hotspot detenido", starting: "Iniciando", stopping: "Deteniendo", paused: "Hotspot en pausa" };
  $("#title").textContent = titles[st.state] || st.ssid || "Router por cable";
  $("#subtitle").textContent = paused ? "Se reanudará al volver internet" : on ? `Activo hace ${clock(st.uptime)}` : st.egress ? `La PC sale por ${st.egress.name}` : "La PC no tiene internet";
  $("#speed").hidden = !on;
  $("#speed").replaceChildren(`↓ ${rate(st.down_rate)} `, el("br"), `↑ ${rate(st.up_rate)}`);

  const shared = st.sharing, stops = [];
  if (base) stops.push([ICON[base.kind], base.name, on]);
  if (vpn) stops.push(["vpn", vpn.name, on]);
  else if (st.cut) stops.push(["off", "Sin VPN", false, true]);
  if (!st.egress || !shared) stops.splice(0, 9, ["off", shared ? "Sin internet" : "No compartido", false]);
  stops.push(["pc", "Esta PC", on], ["mobile", count(n, "dispositivo", "dispositivos"), on && n > 0]);
  redraw($("#route"), stops, () => stops.map(([i, t, live, broken]) =>
    el("li", { className: broken ? "broken" : live ? "on" : "" }, el("div", { className: "dot" }, icon(i)), el("span", { title: t }, t))));

  const notes = [];
  if (!st.elevated) notes.push(["", "Para compartir internet, abre la app como administrador."]);
  if (localError || st.error) notes.push(["bad", localError || st.error]);
  if (on && st.cut && saved.allow_internet) notes.push(["", "Internet cortado: la VPN no está activa. Volverá al activarla."]);
  st.warnings.forEach((w) => notes.push(["", w]));
  if (st.needs_restart) notes.push(["", "Los cambios guardados se aplican al reiniciar el hotspot.", "Reiniciar"]);
  redraw($("#notices"), notes, () => notes.map(([c, t, b]) =>
    el("div", { className: `notice ${c}` }, el("span", {}, t), b ? el("button", { onclick: () => power("restart") }, b) : null)));

  const state = (a) => !a.up ? ["Desconectada", "off"] : !a.internet ? ["Sin internet", "off"] : a.id === st.egress?.id ? ["En uso", "live"] : ["Conectada", "live"];
  const order = (a) => (a.up ? 0 : 2) + (a.internet ? 0 : 1);
  const src = [["auto", "Automático", st.egress ? ICON[st.egress.kind] : "off", st.egress ? `Ahora, ${st.egress.name}` : "La PC no tiene internet", "", st.egress ? "live" : "off"],
    ...[...st.adapters].sort((a, b) => order(a) - order(b)).map((a) => [a.id, a.name, ICON[a.kind], a.desc, ...state(a), !a.up]),
    ["none", "No compartir internet", "off"]];
  if (!src.some(([v]) => v === cfg.source)) src.push([cfg.source, "Red no encontrada", "off", "", "Desconectada", "off", true]);
  networks($("#source"), src, cfg.source);
  $("#source-hint").textContent = cfg.source === "auto" ? "Sigue a la conexión que use la PC, incluida la VPN." : cfg.source === "none" ? "Los dispositivos se ven entre sí y con la PC, sin internet." : "Mientras el hotspot esté activo, la PC también saldrá por esta red.";

  const box = $("#vpn");
  box.hidden = cfg.source === "none";
  box.classList.toggle("on", !!vpn); box.classList.toggle("cut", st.cut);
  $("#vpn-title").textContent = vpn ? `Se comparte la VPN ${vpn.name}` : st.cut ? "Internet cortado: no hay VPN" : "No hay ninguna VPN activa";
  $("#vpn-text").textContent = vpn ? "Los dispositivos la usan sin instalar nada." : "Actívala en WireGuard u otra app y el hotspot la usará al momento.";

  const wired = st.adapters.filter((a) => ["ethernet", "mobile"].includes(a.kind));
  networks($("#wired"), [["", "Elige un adaptador", "cable"], ...wired.map((a) => [a.id, a.name, ICON[a.kind], a.desc, ...(a.up ? ["Conectado", "live"] : ["Sin cable", "off"])])], cfg.wired_adapter);
  check();
  $("#ads").textContent = on && saved.adblock ? count(st.ads_blocked, "bloqueado", "bloqueados") : "";
  $("#list-info").textContent = `Lista de anuncios: ${num(st.ad_list, 0)} dominios`;

  drawDevices(on, paused); drawLive(); drawCombine(on); drawSave();

  const b = $("#power");
  b.disabled = busy || storing || st.state === "starting" || st.state === "stopping";
  b.classList.toggle("stop", on || paused);
  b.textContent = { running: "Detener hotspot", paused: "Detener hotspot", starting: "Iniciando…", stopping: "Deteniendo…" }[st.state] || (pending().size ? "Guardar e iniciar" : "Iniciar hotspot");
}

/* Dispositivos */
let openMac = null, page = null, devError = "";
const kbps = (k) => k >= 1000 ? `${num(k / 1000, 2)} Mbps` : `${k} kbps`;
/** Lo que ya está aplicado en un dispositivo, y eso mismo con los cambios sin guardar. */
const stored = (mac) => { const d = { name: "", blocked: false, limited: false, limit_down: 0, limit_up: 0, priority: false, isolated: false, ...saved.devices[mac] }; d.fixed_ip ||= ""; return d; };
const settings = (mac) => ({ ...stored(mac), ...edits.get(mac) });
const badLimit = (k) => k !== 0 && !(k >= 64 && k <= 1e6);
const badIp = (ip) => ip !== "" && !/^\d{1,3}(\.\d{1,3}){3}$/.test(ip);
/** Campo de un dispositivo que impide guardar. */
const badDevice = (d) => d.limited && badLimit(d.limit_down) ? "#a-down" : d.limited && badLimit(d.limit_up) ? "#a-up" : badIp(d.fixed_ip) ? "#d-ip" : null;
const LIMITS = {
  down: { title: "Bajada", start: 5000, list: [[1000, "Web, correo y redes sociales"], [10000, "Vídeo en HD"]] },
  up: { title: "Subida", start: 1000, list: [[200, "Mensajes y navegación"], [2000, "Fotos y videollamadas"]] },
};
/** Apunta un cambio en el borrador; si vuelve a lo guardado, deja de contar. */
function editDevice(mac, change) {
  const base = stored(mac), e = { ...edits.get(mac), ...change };
  for (const k in e) if (e[k] === base[k]) delete e[k];
  if (Object.keys(e).length) edits.set(mac, e); else edits.delete(mac);
  draw();
}
/** Bloquear y olvidar son acciones: actúan al momento, sin tocar el borrador. */
async function deviceAction(cmd, args) {
  try { await invoke(cmd, args); devError = ""; } catch (e) { devError = String(e); }
  saved = await invoke("config");
  await refresh();
  return !devError;
}
function openDevice(mac) {
  const from = openMac;
  openMac = mac; devError = "";
  draw();
  if (mac) { if (!twoPanes.matches) $("main").scrollTop = 0; page?.back.focus({ preventScroll: true }); }
  else $(`[data-mac="${from}"]`)?.focus();
}
const twoPanes = matchMedia("(min-width: 1200px)");

function limitGroup(mac, dir) {
  const o = LIMITS[dir], key = `limit_${dir}`;
  const amount = el("input", { id: `a-${dir}`, type: "number", min: 1, max: 1000, step: "any", "aria-label": `${o.title}, cantidad` });
  const unit = el("select", { "aria-label": `${o.title}, unidad` }, el("option", { value: 1000 }, "Mbps"), el("option", { value: 1 }, "kbps"));
  const hint = el("p", { className: "hint bad" });
  const row = el("div", { className: "custom" }, el("div", { className: "row" }, amount, unit), hint);
  let custom = false;
  const show = (k) => { const m = k >= 1000; unit.value = m ? 1000 : 1; amount.value = m ? k / 1000 : k; };
  // Vacío no es "sin límite": -1 lo marca como dato por corregir.
  const send = () => editDevice(mac, { [key]: Math.round(amount.value * unit.value) || -1 });
  amount.addEventListener("input", send); unit.addEventListener("change", send);
  const pick = (v) => {
    custom = v === "x";
    if (!custom) return editDevice(mac, { [key]: v });
    show(Math.max(settings(mac)[key], 0) || o.start); send();
  };
  const radios = [[0, "Sin límite"], ...o.list.map(([k, t]) => [k, kbps(k), t]), ["x", "Personalizada"]].map(([v, t, sub]) => {
    const input = el("input", { type: "radio", name: `l-${dir}`, onchange: () => pick(v) });
    return { v, input, node: el("label", { className: "option" }, input, el("span", {}, t, sub ? el("small", {}, sub) : null)) };
  });
  return {
    node: el("fieldset", { className: "limit" }, el("legend", {}, o.title), ...radios.map((r) => r.node), row),
    sync(d) {
      const k = d[key], listed = k === 0 || o.list.some(([v]) => v === k), on = custom || !listed ? "x" : k;
      radios.forEach((r) => (r.input.checked = r.v === on));
      row.hidden = on !== "x";
      hint.textContent = badLimit(k) ? "Entre 64 kbps y 1000 Mbps." : "";
      if (!row.contains(document.activeElement) && k > 0) show(k);
    },
  };
}
function toggle(title, hint, change) {
  const input = el("input", { type: "checkbox", onchange: () => change(input.checked) });
  return { input, node: el("label", { className: "switch" }, input, el("span", {}, title, el("small", {}, hint))) };
}
function devicePage(mac, live) {
  const set = (c) => editDevice(mac, c);
  const back = el("button", { type: "button", className: "back", title: "Volver a la lista de dispositivos", onclick: () => openDevice(null) }, icon("back"), "Atrás");
  const title = el("h2", {}), sub = el("p", { className: "meta" }), facts = el("dl", { className: "facts card" }), error = el("p", { className: "notice bad", role: "alert" });
  const s = sparkline(1);
  const limit = toggle("Limitar velocidad", "", (on) => { const d = stored(mac); set(!on || d.limit_down || d.limit_up ? { limited: on, limit_down: d.limit_down, limit_up: d.limit_up } : { limited: on, limit_down: 10000, limit_up: 2000 }); });
  const down = limitGroup(mac, "down"), up = limitGroup(mac, "up"), groups = el("div", { className: "limits" }, down.node, up.node);
  const priority = toggle("Alta prioridad", "Cuando use internet, los demás le ceden paso.", (on) => set({ priority: on }));
  const isolated = toggle("Aislar de esta PC", linux ? "Conserva internet, pero no abre nada de esta PC ni de los demás equipos de tu red." : "Conserva internet, pero no abre carpetas ni programas de esta PC. Sí puede ver otros equipos de tu red.", (on) => set({ isolated: on }));
  const name = el("input", { id: "d-name", maxLength: 40, autocomplete: "off", spellcheck: false, oninput: () => set({ name: name.value }) });
  const ip = el("input", { id: "d-ip", autocomplete: "off", spellcheck: false, "aria-describedby": "d-ip-hint", oninput: () => set({ fixed_ip: ip.value.trim() }) });
  const ipHint = el("p", { className: "hint bad", id: "d-ip-hint" });
  const act = async (b, job) => { b.disabled = true; try { await job(); } finally { b.disabled = false; } };
  const block = el("button", { type: "button", onclick: () => act(block, () => { const d = stored(mac); return deviceAction("update_device", { mac, device: { ...d, blocked: !d.blocked } }); }) });
  const forget = live ? null : el("button", { type: "button", onclick: () => act(forget, async () => { if (await deviceAction("forget_device", { mac })) { edits.delete(mac); openDevice(null); } }) }, "Olvidar");
  const nodes = [
    el("div", { className: "sub-head" }, back, el("div", {}, title, sub)), error,
    live ? s : null, facts,
    el("div", { className: "group" }, limit.node, groups), el("div", { className: "group" }, priority.node, isolated.node),
    el("div", { className: "group" }, el("div", { className: "field" }, el("label", { htmlFor: "d-name" }, "Nombre"), name), el("div", { className: "field" }, el("label", { htmlFor: "d-ip" }, "IP fija"), ip, ipHint)),
    el("div", { className: "row between" }, block, forget),
  ].filter(Boolean);
  return {
    back, nodes,
    sync(d) {
      const c = settings(mac), blocked = stored(mac).blocked;
      title.textContent = title.title = d.name;
      sub.textContent = blocked ? "Bloqueado: sin internet ni acceso a la PC" : live ? "Conectado" : "Desconectado";
      sub.classList.toggle("bad", blocked);
      error.textContent = devError; error.hidden = !devError;
      const when = (t) => new Date(t * 1000).toLocaleString("es", { day: "numeric", month: "short", hour: "2-digit", minute: "2-digit" });
      const list = [];
      if (live && st.per_device) list.push(["Bajada", rate(d.down_rate)], ["Subida", rate(d.up_rate)]);
      list.push(["Uso total", `${size(d.down + d.up)}, ↓ ${size(d.down)} ↑ ${size(d.up)}`]);
      list.push(live ? ["Conectado desde", `${when(d.since)}, hace ${clock(Date.now() / 1000 - d.since)}`] : ["Visto", when(d.last_seen)]);
      if (d.ip) list.push(["Dirección IP", d.ip + (d.fixed ? ", fija" : "")]);
      list.push(["Dirección MAC", mac + (d.private_mac ? ", privada: puede cambiar si olvida la red" : "")]);
      if (facts.childElementCount !== list.length * 2) facts.replaceChildren(...list.flatMap(() => [el("dt"), el("dd")]));
      list.forEach(([a, b], i) => { facts.children[2 * i].textContent = a; if (facts.children[2 * i + 1].textContent !== b) facts.children[2 * i + 1].textContent = b; });
      if (live) s.show(mac);
      limit.input.checked = c.limited; groups.hidden = !c.limited;
      limit.node.querySelector("small").textContent = live && !st.per_device ? "No se puede medir el tráfico en esta PC, así que el límite no actuará." : "Al pasarse, la conexión del dispositivo se pausa por instantes.";
      down.sync(c); up.sync(c);
      priority.input.checked = c.priority; isolated.input.checked = c.isolated;
      if (name !== document.activeElement) name.value = c.name;
      name.placeholder = d.hostname || d.name;
      if (ip !== document.activeElement) ip.value = c.fixed_ip;
      ipHint.textContent = badIp(c.fixed_ip) ? "Escribe una dirección como 192.168.137.50." : "";
      ip.setAttribute("aria-invalid", !!ipHint.textContent);
      ip.placeholder = d.ip || "Automática";
      block.textContent = blocked ? "Desbloquear" : "Bloquear"; block.className = blocked ? "" : "danger";
    },
  };
}
function deviceRow(d) {
  const c = stored(d.mac), tags = [];
  if (edits.has(d.mac)) tags.push(["Sin guardar", "warn"]);
  if (d.blocked) tags.push(["Bloqueado", "bad"]);
  if (c.limited) tags.push([`Límite ${[c.limit_down && `↓ ${kbps(c.limit_down)}`, c.limit_up && `↑ ${kbps(c.limit_up)}`].filter(Boolean).join(" ")}`]);
  if (c.priority) tags.push(["Prioridad"]);
  if (c.isolated) tags.push(["Aislado"]);
  const row = el("button", { type: "button", className: "dev", id: `dev-${d.mac}`, onclick: () => openDevice(d.mac) }, icon(d.blocked ? "off" : /pc|desktop|laptop|port[aá]til/i.test(d.name) ? "pc" : "mobile"),
    el("span", { className: "who" }, el("span", { className: "name" }, d.name), el("span", { className: "meta" }),
      tags.length ? el("span", { className: "tags" }, ...tags.map(([t, k]) => el("span", { className: `tag ${k || ""}` }, t))) : null),
    sparkline(1), el("span", { className: "rate" }));
  row.dataset.mac = d.mac;
  row.classList.toggle("blocked", d.blocked);
  if (d.mac === openMac) row.setAttribute("aria-current", "true");
  return row;
}
function rows(box, list, empty) {
  redraw(box, list.map((d) => { const c = stored(d.mac); return [d.mac, d.name, d.blocked, d.mac === openMac, edits.has(d.mac), c.limited, c.limit_down, c.limit_up, c.priority, c.isolated]; }), () => list.length ? list.map(deviceRow) : empty());
}
function drawDevices(on, paused) {
  $("#t-devices").textContent = on && st.clients.length ? `Dispositivos (${st.clients.length})` : "Dispositivos";
  rows($("#clients"), st.clients, () => el("div", { className: "empty" }, el("strong", {}, on ? "Esperando el primer dispositivo" : paused ? "El hotspot está en pausa" : "El hotspot está detenido"), paused ? "Los dispositivos podrán volver cuando la PC tenga internet." : on ? "Escanea el código QR de la pestaña Hotspot o busca la red en tu teléfono." : "Inícialo para que se conecten tus dispositivos."));
  st.clients.forEach((d, i) => {
    const row = $("#clients").children[i];
    row.querySelector(".meta").textContent = `${d.ip}${st.per_device ? `, ${size(d.down + d.up)} usados` : ""}`;
    row.classList.toggle("measured", st.per_device);
    row.querySelector(".spark").show(d.mac);
    if (st.per_device) row.querySelector(".rate").replaceChildren(`↓ ${rate(d.down_rate)}`, el("br"), `↑ ${rate(d.up_rate)}`);
  });
  $("#prev-title").hidden = !st.previous.length;
  rows($("#previous"), st.previous, () => []);
  st.previous.forEach((d, i) => { $("#previous").children[i].querySelector(".meta").textContent = `${ago(d.last_seen)}, ${size(d.down + d.up)} usados`; });

  const live = st.clients.find((d) => d.mac === openMac), d = live || st.previous.find((d) => d.mac === openMac), box = $("#dev-page");
  if (!d) { openMac = null; page = null; }
  $("#p-devices").classList.toggle("open", !!d); box.hidden = !d;
  if (!d) { box.replaceChildren(); delete box.dataset.k; return; }
  redraw(box, [d.mac, !!live], () => (page = devicePage(d.mac, !!live)).nodes);
  page.sync(d);
}
/** Líneas del último minuto con la misma escala. Devuelve el máximo de cada una. */
function sparkline(n) {
  const ns = "http://www.w3.org/2000/svg", svg = document.createElementNS(ns, "svg");
  svg.setAttribute("class", "spark"); svg.setAttribute("viewBox", "0 0 59 36"); svg.setAttribute("preserveAspectRatio", "none"); svg.setAttribute("aria-hidden", "true");
  const lines = Array.from({ length: n }, () => { const l = document.createElementNS(ns, "polyline"); l.setAttribute("vector-effect", "non-scaling-stroke"); return l; });
  svg.append(...lines);
  svg.show = (...keys) => {
    const all = keys.map((k) => history.get(k) || []), max = Math.max(1e4, ...all.flat());
    all.forEach((h, i) => lines[i].setAttribute("points", h.map((v, x) => `${60 - h.length + x},${(34 - (v / max) * 32).toFixed(1)}`).join(" ")));
    return all.map((h) => Math.max(0, ...h));
  };
  return svg;
}
/** Apunta una muestra por segundo. Tras un hueco, como con la ventana oculta, empieza de cero. */
let sampled = 0;
function sample() {
  const now = Date.now();
  if (st.state !== "running" || now - sampled > 5000) history.clear();
  sampled = now;
  if (st.state !== "running") return;
  const add = (k, v) => history.set(k, [...(history.get(k) || []).slice(-59), v]);
  add("down", st.down_rate); add("up", st.up_rate);
  st.clients.forEach((d) => add(d.mac, d.down_rate));
}

const chart = sparkline(2);
$("#chart").append(chart);
let qrFor = "", showPass = false, wasOn = false;
function drawLive() {
  const on = st.state === "running", wifi = on && !!st.ssid;
  // Si arranca solo, como al volver internet, no quita de delante unos ajustes a medio cambiar.
  if (on && !wasOn && !busy) editing = pending().has("hotspot") || $("#setup").contains(document.activeElement);
  wasOn = on;
  if (!on) { editing = false; showPass = false; }
  $("#live").hidden = !on || editing;
  $("#setup").hidden = on && !editing;
  $("#setup-head").hidden = !on;
  $("#join").hidden = $("#channel-row").hidden = !wifi;
  if (!wifi && $("#qr-big").open) $("#qr-big").close();
  if (!on) return;
  const [down, up] = chart.show("down", "up");
  $("#peak").textContent = `Máximo ↓ ${rate(down)} ↑ ${rate(up)}`;
  $("#channel").textContent = st.channel ? `${st.channel} (${st.band})${linux ? "" : ", el de la Wi‑Fi de esta PC"}` : linux ? "Automático" : "Lo elige Windows";
  $("#ads-row").hidden = !saved.adblock;
  $("#live-ads").textContent = num(st.ads_blocked, 0);
  $("#live-facts").hidden = !wifi && !saved.adblock;
  if (!wifi) return;
  $("#live-ssid").textContent = $("#qr-big p").textContent = st.ssid;
  $("#live-pass").textContent = showPass ? st.password : "••••••••";
  $("#live-reveal").textContent = showPass ? "Ocultar" : "Mostrar";
  $("#live-reveal").setAttribute("aria-label", showPass ? "Ocultar la contraseña" : "Mostrar la contraseña");
  $("#live-reveal").setAttribute("aria-pressed", showPass);
  drawQr();
}
async function drawQr() {
  const key = `${st.ssid}\n${st.password}`;
  if (key === qrFor) return;
  qrFor = key;
  try {
    const src = `data:image/svg+xml,${encodeURIComponent(await invoke("qr"))}`;
    $("#qr img").src = $("#qr-big img").src = src;
  } catch { qrFor = ""; }
}
function edit(open) {
  editing = open; drawLive();
  $("main").scrollTop = 0;
  $(open ? "#setup-back" : "#edit").focus({ preventScroll: true });
}
$("#edit").addEventListener("click", () => edit(true));
$("#setup-back").addEventListener("click", () => edit(false));
$("#live-reveal").addEventListener("click", () => { showPass = !showPass; drawLive(); });
$("#qr").addEventListener("click", () => $("#qr-big").showModal());
/** Vuelve a marcar una red en su sitio, para que quitarla y ponerla no cuente como cambio. */
function restore(id) {
  const old = saved.members.find((m) => m.id === id) || { id, weight: 1 }, now = [...cfg.members, old], at = (m) => { const i = saved.members.findIndex((s) => s.id === m.id); return i < 0 ? 1e3 : i; };
  return now.sort((a, b) => at(a) - at(b));
}
function drawCombine(on) {
  const list = st.adapters.filter((a) => a.kind !== "vpn");
  redraw($("#links"), [list.map((a) => [a.id, a.up, a.internet]), cfg.members], () => list.length ? list.map((a) => {
    const m = cfg.members.find((m) => m.id === a.id);
    const set = (weight) => { cfg.members = weight && m ? cfg.members.map((x) => x.id === a.id ? { ...x, weight } : x) : weight ? restore(a.id) : cfg.members.filter((x) => x.id !== a.id); draw(); };
    return el("div", { className: "link" },
      el("label", { className: "switch" }, el("input", { type: "checkbox", id: `m-${a.id}`, checked: !!m, onchange: (e) => set(e.target.checked ? 1 : 0) }), el("span", {}, a.name, el("small", { id: `l-${a.id}` }))),
      m ? el("select", { id: `w-${a.id}`, "aria-label": `Parte del tráfico para ${a.name}`, onchange: (e) => set(+e.target.value) }, ...[[1, "Normal"], [2, "Doble"], [3, "Triple"], [5, "Preferida"]].map(([v, t]) => el("option", { value: v, selected: v === m.weight }, t))) : null);
  }) : el("p", {}, "No hay redes disponibles."));
  list.forEach((a) => {
    const p = st.proxy.find((p) => p.id === a.id), out = document.getElementById(`l-${a.id}`);
    if (out) out.textContent = !a.up ? "Desconectada" : !a.internet ? "Sin salida a internet" : !p || !saved.combine ? "Lista" : !p.healthy ? "Con fallos, en pausa" : `${count(p.conns, "conexión", "conexiones")}, ${size(p.bytes)}`;
  });
  const how = !saved.combine ? [["Apagado", "Activa «Combinar conexiones» y guarda para ver las direcciones."]] : st.proxy_error ? [["Error", st.proxy_error]] : [["En esta PC", `127.0.0.1:${saved.combine_port}, SOCKS5 o HTTP`], ["En el hotspot", on ? `${st.gateway}:${saved.combine_port}, en el proxy de la red Wi-Fi` : "Inicia el hotspot para ver la dirección"]];
  redraw($("#howto"), how, () => how.flatMap(([a, b]) => [el("dt", {}, a), el("dd", {}, b)]));
}

/* Acciones */
async function refresh() { st = await invoke("status"); draw(); }
async function power(cmd) {
  if (busy) return;
  busy = true; localError = null;
  try {
    if (cmd !== "stop" && !(await save())) return;
    const job = invoke(cmd);
    setTimeout(refresh, 80);
    await job;
    // Al ponerse en marcha, el QR queda a la vista sin tener que buscarlo.
    if (cmd !== "stop") { editing = false; select($("#t-hotspot")); }
  } catch { /* El motivo llega en status.error */ }
  finally { busy = false; await refresh(); }
}
function select(tab) {
  $$("[role=tab]").forEach((t) => {
    const on = t === tab;
    t.setAttribute("aria-selected", on); t.tabIndex = on ? 0 : -1;
    document.getElementById(t.getAttribute("aria-controls")).hidden = !on;
  });
  $("main").scrollTop = 0;
}

/** Sale del submenú abierto. */
function goBack() {
  if (editing && !$("#p-hotspot").hidden) edit(false);
  else if (openMac && !$("#p-devices").hidden) openDevice(null);
}
document.addEventListener("keydown", (e) => {
  // Escape cierra primero lo que esté abierto encima.
  if ($("#qr-big").open || (e.key === "Escape" && $("#emojis").matches(":popover-open"))) return;
  if ((e.key === "Escape" && !e.target.closest("select")) || (e.altKey && e.key === "ArrowLeft")) { goBack(); return; }
  if (e.ctrlKey && e.key.toLowerCase() === "s") { e.preventDefault(); save(); }
  if (e.key === "Enter" && e.target.matches("main input:not([type=checkbox], [type=radio])")) save();
});
$("#save").addEventListener("click", save);
$("#discard").addEventListener("click", discard);

$("nav").addEventListener("click", (e) => { const t = e.target.closest("[role=tab]"); if (t) select(t); });
$("nav").addEventListener("keydown", (e) => {
  const d = { ArrowRight: 1, ArrowLeft: -1 }[e.key]; if (!d) return;
  const t = $$("[role=tab]"), n = t[(t.indexOf(document.activeElement) + d + t.length) % t.length];
  select(n); n.focus();
});
$("main").addEventListener("input", (e) => {
  const k = e.target.dataset.key;
  if (!k || e.target.type === "checkbox" || e.target.tagName === "SELECT") return;
  cfg[k] = e.target.type === "number" ? Math.trunc(+e.target.value) : e.target.value;
  draw();
});
$("main").addEventListener("change", (e) => {
  const t = e.target;
  if (t.name === "mode") cfg.mode = t.value;
  else if (t.id === "source") cfg.source = t.value;
  else if (t.id === "wired") cfg.wired_adapter = t.value;
  else if (t.dataset.key && t.type === "checkbox") cfg[t.dataset.key] = t.checked;
  else if (t.dataset.key && t.tagName === "SELECT") cfg[t.dataset.key] = t.value;
  else return;
  layout(); draw();
});
function reveal(show) {
  $("#password").type = show ? "text" : "password";
  $("#reveal").textContent = show ? "Ocultar" : "Mostrar"; $("#reveal").setAttribute("aria-pressed", show);
}
$("#reveal").addEventListener("click", () => reveal($("#password").type === "password"));
$("#generate").addEventListener("click", async () => {
  cfg.password = $("#password").value = await invoke("new_password");
  reveal(true); draw();
});
async function help(button, cmd, done) {
  button.disabled = true;
  let msg, bad = false;
  try { msg = done(await invoke(cmd)); } catch (e) { msg = String(e); bad = true; }
  $("#help-msg").textContent = msg; $("#help-msg").classList.toggle("bad", bad);
  button.disabled = false;
}
$("#open-network").addEventListener("click", (e) => help(e.target, "open_network", () => ""));
$("#diagnostic").addEventListener("click", (e) => help(e.target, "diagnostic", (path) => `Guardado en ${path}`));
$("#emojis").append(...["😀", "🏠", "🚀", "🔥", "⚡", "🌴", "🎮", "🎵", "☕", "🐱", "🌙", "💙"].map((c) => el("button", { type: "button", onclick: () => { cfg.ssid += c; $("#ssid").value = cfg.ssid; $("#emojis").hidePopover(); draw(); } }, c)));
$("#update-ads").addEventListener("click", async (e) => {
  const b = e.target; b.disabled = true; b.textContent = "Descargando…";
  try { await invoke("update_ads"); localError = null; } catch (x) { localError = String(x); }
  b.disabled = false; b.textContent = "Actualizar lista"; refresh();
});
$("#power").addEventListener("click", () => power(["running", "paused"].includes(st.state) ? "stop" : "start"));
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", layout);

/** En Linux los ajustes los tiene el servicio; si no responde, se dice por qué y se vuelve a intentar. */
async function load() {
  for (;;) {
    try { return await invoke("config"); } catch (e) {
      $("#notices").replaceChildren(el("div", { className: "notice bad" }, el("span", {}, String(e))));
      await new Promise((r) => setTimeout(r, 2000));
    }
  }
}
(async () => {
  linux = await invoke("system") === "linux";
  if (linux) {
    $$(".os").forEach((n) => { n.textContent = LINUX[n.textContent] || n.textContent; });
    $("#band-field").hidden = false;
  }
  saved = await load();
  cfg = structuredClone(saved);
  fill();
  invoke("version").then((v) => { $("#version").textContent = `DaleWifi Hotspot ${v}`; });
  await refresh();
  setInterval(async () => {
    if (document.hidden) return;
    st = await invoke("status");
    sample(); draw();
  }, 1000);
})();

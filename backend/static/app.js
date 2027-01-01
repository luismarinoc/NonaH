const app = document.querySelector("#app");

// How long a closed table lasted, e.g. "1 h 15 min" or "12 min".
function lasted(minutes) {
  if (minutes === null || minutes === undefined) return "";
  const value = Math.max(0, Number(minutes) || 0);
  if (value < 60) return value + " min";
  const rest = value % 60;
  return Math.floor(value / 60) + " h" + (rest ? " " + rest + " min" : "");
}

function serviceLabel(service) {
  return service === "takeaway" ? "Para llevar" : "Comer en el local";
}

// One Spanish name per table action, shared by the day log and the history.
const ACTION_LABELS = {
  "bill.open": "Abrió mesa",
  "bill.line_add": "Agregó",
  "bill.send": "Envió a cocina",
  "bill.line_remove": "Sacó",
  "bill.line_quantity": "Cambió cantidad",
  "bill.line_note": "Corrigió",
  "bill.service": "Cambió servicio",
  "bill.close": "Cerró",
  "bill.cancel": "Anuló",
  "bill.reopen": "Reabrió",
  "bill.operation": "Agregó Nº",
};

// The record keeps "Round 2 · 3 lines"; people read it in Spanish.
const eventDetail = (event) => {
  const sent = event.action === "bill.send" && /^Round (\d+) · (\d+) lines$/.exec(event.detail || "");
  if (!sent) return event.detail || "";
  const products = sent[2] + (sent[2] === "1" ? " producto" : " productos");
  return sent[1] === "1" ? products : sent[1] + "ª vuelta · " + products;
};

async function api(method, path, body) {
  const response = await fetch(path, {
    method,
    credentials: "include",
    headers: {
      "content-type": "application/json",
      "x-nonah-request": "1",
    },
    body: body ? JSON.stringify(body) : undefined,
  });
  const data = await response.json().catch(() => ({}));
  if (!response.ok) {
    const raw = data.error?.message || "No se pudo completar";
    const known = {
      "Company was not created": "Esa empresa ya existe.",
      "Branch was not created": "Esa sucursal ya existe.",
      "Product was not created": "Ese producto ya existe.",
      "Username is not available": "Ese usuario ya existe.",
      "Timezone is not valid": "Esa zona horaria no existe.",
      "Code is required and must be 20 characters or fewer": "Escribí el código de la sucursal (hasta 20 letras).",
      "Address must be 120 characters or fewer": "La dirección puede tener hasta 120 letras.",
      "Phone must be 30 characters or fewer": "El teléfono puede tener hasta 30 caracteres.",
      "Esa sucursal ya existe": "Ya hay otra sucursal con ese código.",
      "Only listed ingredients can be removed": "Solo se puede quitar un ingrediente de la lista.",
      "Each ingredient must be 40 characters or fewer, without |": "Cada ingrediente puede tener hasta 40 letras y sin el signo |.",
      "A product takes up to 30 ingredients": "Un producto puede tener hasta 30 ingredientes.",
      "Description must be 300 characters or fewer": "La descripción puede tener hasta 300 letras.",
      "Family must be 40 characters or fewer": "La categoría puede tener hasta 40 letras y sin el signo |.",
      "Category name is required": "Escribí el nombre de la categoría.",
      "Category already exists": "Esa categoría ya existe.",
      "Category still has products": "Todavía tiene productos. Cambialos de categoría antes de eliminarla.",
      "Name is required": "Escribí el nombre del producto.",
      "Name must be 80 characters or fewer": "El nombre puede tener hasta 80 letras.",
      "Ask an administrator to reopen this bill": "Pasaron más de 10 minutos. Pedile al administrador que la reabra.",
      "That number is not stored": "Ese número no se guarda. Escribí solo el número de operación de la máquina.",
      "This bill already has an operation number": "Esta mesa ya tiene número de operación.",
      "Close or cancel its open tables first": "Esa sucursal tiene mesas abiertas. Cerralas o cancelalas antes de eliminarla.",
      "The branch of this bill was deleted": "La sucursal de esta cuenta fue eliminada, así que no se puede reabrir.",
      "Password is too short": "La clave es muy corta: usá al menos 12 caracteres.",
      "Write the operation number": "Escribí el número de operación.",
      "That operation number is already used by another table": "Ese número de operación ya está usado en otra mesa. Revisalo en el comprobante.",
    };
    const error = new Error(known[raw] || raw);
    error.code = data.error?.code;
    if (error.code === "SESSION_REVOKED" && !path.startsWith("/api/v1/auth/")) {
      loginScreen("Tu sesión se cerró en este equipo, probablemente porque este usuario entró en otro. Entrá de nuevo.");
    }
    throw error;
  }
  return data;
}

// Placeholder blocks that hold a screen's shape while its figures load.
function skeletons(box, count) {
  box.replaceChildren();
  const grid = document.createElement("div");
  grid.className = "branch-grid";
  grid.setAttribute("aria-hidden", "true");
  for (let index = 0; index < count; index++) {
    const block = document.createElement("div");
    block.className = "skeleton";
    grid.append(block);
  }
  box.append(grid);
}

// An empty list says what it is waiting for, never just "Ninguna".
function emptyHint(status) {
  if (status === "open") return "Ninguna mesa abierta. Tocá Atender mesas para abrir una.";
  if (status === "closed") return "Todavía no se cerró ninguna cuenta hoy.";
  return "Ninguna mesa anulada hoy. Mejor así.";
}

function money(amount) {
  return new Intl.NumberFormat("es-CL", { style: "currency", currency: "CLP", maximumFractionDigits: 0 }).format(amount);
}

// The same wait the kitchen reads on a comanda: minutes up to an hour, hours
// after. The stopwatch beside it says the seconds; this says what it means.
function waitLabel(minutes) {
  const value = Number(minutes) || 0;
  if (value < 1) return "recién llegó";
  if (value < 60) return value + " min";
  const rest = value % 60;
  return Math.floor(value / 60) + " h" + (rest ? " " + rest + " min" : "");
}

// One running stopwatch belongs to the visible screen, never to each table.
let stopElapsed = null;
function formatElapsed(value) {
  const total = Math.max(0, Math.floor(Number(value) || 0));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  const clock = String(minutes).padStart(2, "0") + ":" + String(seconds).padStart(2, "0");
  return hours ? hours + ":" + clock : clock;
}

function watchElapsed(host, elapsedRows) {
  if (stopElapsed) stopElapsed();
  let interval = null;
  const update = () => {
    if (!host.isConnected) {
      stop();
      return;
    }
    for (const { element, baseSeconds, receivedAt, prefix } of elapsedRows) {
      element.textContent = prefix + formatElapsed(baseSeconds + Math.floor((performance.now() - receivedAt) / 1000));
    }
  };
  const visibility = () => {
    if (document.hidden || !host.isConnected) {
      clearInterval(interval);
      interval = null;
      if (!host.isConnected) stop();
    } else {
      update();
      if (elapsedRows.length && interval === null) interval = setInterval(update, 1000);
    }
  };
  function stop() {
    clearInterval(interval);
    interval = null;
    document.removeEventListener("visibilitychange", visibility);
    if (stopElapsed === stop) stopElapsed = null;
  }
  stopElapsed = stop;
  document.addEventListener("visibilitychange", visibility);
  visibility();
}

function screen(title, body, options = {}) {
  if (stopElapsed) stopElapsed();
  app.replaceChildren();
  const shell = document.createElement("div");
  shell.className = options.panelClass === "selling" ? "shell selling" : "shell";
  const header = document.createElement("header");
  header.className = "top";
  const actions = document.createElement("div");
  actions.className = "top-actions";
  if (options.home) {
    const home = document.createElement("button");
    home.type = "button";
    home.className = "back";
    home.textContent = options.homeLabel || "Inicio";
    home.onclick = options.home;
    actions.append(home);
  }
  if (options.back) {
    const back = document.createElement("button");
    back.type = "button";
    back.className = "back";
    back.textContent = options.backLabel || "Volver";
    back.onclick = options.back;
    actions.append(back);
  }
  // Anyone may change their own password, from wherever they are. Without this
  // it could only be done when the app demanded it, on the first sign-in.
  if (options.back || options.home) {
    const mine = document.createElement("button");
    mine.type = "button";
    mine.className = "back";
    mine.textContent = "Mi clave";
    mine.onclick = () => passwordScreen(start);
    actions.append(mine);
  }
  if (actions.childElementCount) header.append(actions);
  // The connected branch rides in the middle of the top bar, large enough to
  // read it from the floor without looking for it.
  if (options.branch) {
    header.classList.add("has-branch");
    const branch = document.createElement("p");
    branch.className = "branch-now";
    branch.textContent = options.branch;
    header.append(branch);
  }
  const titles = document.createElement("div");
  titles.className = "top-titles";
  if (options.eyebrow) {
    const eye = document.createElement("p");
    eye.className = "eyebrow";
    eye.textContent = options.eyebrow;
    titles.append(eye);
  }
  const heading = document.createElement("h1");
  heading.textContent = title;
  titles.append(heading);
  header.append(titles);
  const panel = document.createElement("section");
  panel.className = "panel";
  if (options.panelClass) panel.classList.add(options.panelClass);
  panel.innerHTML = body;
  shell.append(header, panel);
  app.append(shell);
}

function showError(error) {
  const node = document.querySelector(".error");
  if (!node) return;
  node.classList.remove("ok");
  node.textContent = error.message;
}

function showOk(message) {
  const node = document.querySelector(".error");
  if (!node) return;
  node.classList.add("ok");
  node.textContent = message;
}

// Someone who cooks in the branch they are in belongs on the kitchen screen.
// Before choosing a branch that is only certain when every branch says so.
function kitchenUser(me, branches) {
  const here = me.context ? branches.filter((branch) => branch.branch_id === me.context.branch_id) : branches;
  return here.length > 0 && here.every((branch) => branch.role === "kitchen");
}

async function start() {
  try {
    const me = await api("GET", "/api/v1/me");
    if (me.must_change_password) return passwordScreen();
    if (me.is_platform_admin) return setupScreen();
    const branches = await api("GET", "/api/v1/me/branches");
    if (kitchenUser(me, branches)) return location.replace("/kitchen.html");
    if (!me.context) return branchScreen(branches);
    return floor(me);
  } catch {
    loginScreen();
  }
}

function loginScreen(notice) {
  screen("Entrar", `
    <form id="login" class="stack">
      <label>Usuario<input name="username" autocomplete="username" required></label>
      <label>Contraseña<input name="password" type="password" autocomplete="current-password" required></label>
      <p class="error"></p>
      <button class="primary" type="submit">Entrar</button>
    </form>`);
  if (typeof notice === "string") document.querySelector("#login .error").textContent = notice;
  document.querySelector("#login").onsubmit = async (event) => {
    event.preventDefault();
    const form = new FormData(event.target);
    try {
      await api("POST", "/api/v1/auth/login", {
        username: form.get("username"),
        password: form.get("password"),
      });
      start();
    } catch (error) {
      showError(error);
    }
  };
}

// `back` is where the person was. Without it the form belongs to the first
// sign-in, when there is nowhere to return to but the door.
function passwordScreen(back) {
  screen("Nueva contraseña", `
    <form id="password" class="stack">
      <label>Actual<input name="current_password" type="password" required></label>
      <label>Nueva<input name="new_password" type="password" minlength="12" required></label>
      <p class="error"></p>
      <button class="primary" type="submit">Guardar</button>
    </form>`, {
    back: async () => {
      if (back) return back();
      await api("POST", "/api/v1/auth/logout", {}).catch(() => {});
      loginScreen();
    },
    backLabel: "Volver",
  });
  document.querySelector("#password").onsubmit = async (event) => {
    event.preventDefault();
    const form = new FormData(event.target);
    try {
      await api("POST", "/api/v1/auth/change-password", {
        current_password: form.get("current_password"),
        new_password: form.get("new_password"),
      });
      showOk("Contraseña cambiada.");
      if (back) return back();
      start();
    } catch (error) {
      showError(error);
    }
  };
}

function setupScreen() {
  const state = { companyId: null, branchId: null, companyName: "", branchName: "", places: [] };
  enterAdmin();

  async function enterAdmin() {
    const companies = await api("GET", "/api/v1/companies");
    state.companies = [];
    for (const company of companies) {
      const branches = await api("GET", "/api/v1/companies/" + company.id + "/branches");
      state.companies.push({ company, branches });
    }
    if (state.companies.length === 1) return companyHome(state.companies[0]);
    if (state.companies.length > 1) return companiesHome();
    return newCompany();
  }

  function companiesHome() {
    screen("Empresas", `<div class="stack" id="companies"></div>`, {
      back: async () => {
        await api("POST", "/api/v1/auth/logout", {});
        loginScreen();
      },
      backLabel: "Salir",
    });
    const list = document.querySelector("#companies");
    for (const item of state.companies) {
      const button = document.createElement("button");
      button.textContent = item.company.name;
      button.onclick = () => companyHome(item);
      list.append(button);
    }
    const create = document.createElement("button");
    create.className = "back";
    create.textContent = "Nueva empresa";
    create.onclick = () => newCompany();
    list.append(create);
  }

  function companyHome(item) {
    state.companyId = item.company.id;
    state.companyName = item.company.name;
    state.places = item.branches.map((branch) => ({ company: item.company, branch }));
    screen(item.company.name, `<section class="summary" id="summary" aria-live="polite"><p class="empty">Cargando el resumen de hoy…</p></section><div class="home-menu" id="company-nav"></div>`, {
      eyebrow: "Inicio",
      panelClass: "selling",
      back: state.companies.length > 1 ? companiesHome : async () => {
        await api("POST", "/api/v1/auth/logout", {});
        loginScreen();
      },
      backLabel: state.companies.length > 1 ? "Empresas" : "Salir",
    });
    // What belongs to the whole company; each branch opens from its tile above.
    for (const [label, open] of [
      ["Carta", () => menuScreen(item)],
      ["Categorías", () => categoriesScreen(item)],
      ["Usuarios y sucursales asignadas", () => usersScreen(item)],
      ["Sucursal", () => branchesScreen(item)],
    ]) {
      const button = document.createElement("button");
      button.type = "button";
      button.textContent = label;
      button.onclick = open;
      document.querySelector("#company-nav").append(button);
    }
    renderSummary(item);
  }

  // Today across every branch: company totals, then one comparable tile per
  // branch. Tapping a tile opens that branch.
  // Shift a YYYY-MM-DD string by whole days without timezone drift.
  function shiftDay(value, days) {
    const [year, month, day] = value.split("-").map(Number);
    const date = new Date(Date.UTC(year, month - 1, day + days));
    return date.toISOString().slice(0, 10);
  }

  function dayLabel(value) {
    const [year, month, day] = value.split("-");
    return day + "-" + month + "-" + year;
  }

  async function renderSummary(item, date) {
    const box = document.querySelector("#summary");
    if (!box) return;
    const node = (tag, className, text) => {
      const element = document.createElement(tag);
      if (className) element.className = className;
      if (text !== undefined) element.textContent = text;
      return element;
    };
    // Shapes while the figures travel: a blank page reads as a broken screen.
    skeletons(box, 4);
    let data;
    try {
      data = await api("GET", "/api/v1/companies/" + item.company.id + "/summary" + (date ? "?date=" + encodeURIComponent(date) : ""));
    } catch (error) {
      // The tiles are the way into a branch: without figures, keep the names.
      const names = node("div", "stack");
      for (const branch of item.branches) {
        const button = node("button", "", branch.name);
        button.type = "button";
        button.onclick = () => localHome(item.company, branch);
        names.append(button);
      }
      box.replaceChildren(node("p", "error", error.message), names);
      return;
    }
    if (!document.body.contains(box)) return;
    box.replaceChildren();
    if (data.is_today) state.summaryToday = data.date;
    const today = state.summaryToday || data.date;
    const yesterday = shiftDay(today, -1);
    const head = node("div", "now-head");
    const title = data.is_today ? "Hoy en todas las sucursales" : (data.date === yesterday ? "Ayer en todas las sucursales" : "Ventas del " + dayLabel(data.date));
    head.append(node("h2", "", title));
    const picker = node("div", "day-picker");
    const pick = (label, value) => {
      const button = node("button", value === data.date ? "active" : "", label);
      button.type = "button";
      button.setAttribute("aria-pressed", value === data.date ? "true" : "false");
      button.onclick = () => renderSummary(item, value === today ? undefined : value);
      picker.append(button);
    };
    pick("Hoy", today);
    pick("Ayer", yesterday);
    const chooser = document.createElement("input");
    chooser.type = "date";
    chooser.max = today;
    chooser.value = data.date;
    chooser.setAttribute("aria-label", "Elegir otro día");
    chooser.onchange = () => {
      if (chooser.value) renderSummary(item, chooser.value === today ? undefined : chooser.value);
    };
    picker.append(chooser);
    const refresh = node("button", "back", "Actualizar");
    refresh.type = "button";
    refresh.onclick = () => renderSummary(item, data.is_today ? undefined : data.date);
    picker.append(refresh);
    head.append(picker);
    box.append(head);

    const totals = data.totals || {};
    const kpis = node("div", "kpis");
    const kpi = (label, value, hint, tone) => {
      const figure = node("div", "kpi " + (tone || ""));
      figure.append(node("span", "kpi-label", label), node("strong", "kpi-value", value));
      if (hint) figure.append(node("span", "kpi-hint", hint));
      return figure;
    };
    kpis.append(
      ...(data.is_today ? [kpi("En mesa ahora", money(totals.open_total || 0), (totals.open_count || 0) + " mesas abiertas", "live")] : []),
      kpi("Anuladas", String(totals.cancelled_count || 0), "no suman al total", "muted"),
    );
    box.append(kpis);

    // The three figures the owner reads first: eaten here, to go, all tables.
    const tables = (count) => count + (count === 1 ? " mesa" : " mesas");
    const split = node("div", "service-split");
    const part = (label, amount, count, tone) => {
      const figure = node("div", "split split-" + tone);
      figure.append(node("span", "kpi-label", label), node("strong", "", money(amount || 0)), node("span", "kpi-hint", tables(count || 0)));
      split.append(figure);
    };
    part("Comer en el local", totals.dine_in_total, totals.dine_in_count, "here");
    part("Para llevar", totals.takeaway_total, totals.takeaway_count, "togo");
    part("Total de mesas", totals.sold_total, totals.closed_count, "all");
    // The figures lead from the left; the branch tiles take the wide side.
    const lead = document.createElement("div");
    lead.className = "home-lead";
    const figures = document.createElement("div");
    figures.className = "stack";
    figures.append(split, kpis);
    lead.append(figures);
    box.append(lead);

    const grid = node("div", "branch-grid");
    const best = Math.max(1, ...(data.branches || []).map((row) => row.sold_total || 0));
    const company = totals.sold_total || 0;
    for (const row of data.branches || []) {
      const branch = item.branches.find((entry) => entry.id === row.branch_id);
      const tile = node("button", "branch-tile");
      tile.type = "button";
      const top = node("div", "branch-top");
      top.append(node("strong", "branch-name", row.name), node("span", "branch-sold", money(row.sold_total)));
      const bar = node("div", "branch-bar");
      const fill = node("span", "");
      fill.style.width = Math.round(((row.sold_total || 0) / best) * 100) + "%";
      bar.append(fill);
      const share = company ? Math.round(((row.sold_total || 0) / company) * 100) : 0;
      const stats = node("dl", "branch-stats");
      const stat = (label, value) => {
        stats.append(node("dt", "", label), node("dd", "", value));
      };
      stat("Parte del día", share + "%");
      stat("Cerradas", String(row.closed_count));
      if (data.is_today) stat("Abiertas", row.open_count + " · " + money(row.open_total));
      stat("Anuladas", String(row.cancelled_count));

      const trio = node("div", "branch-trio");
      const piece = (label, amount, count, tone) => {
        const figure = node("div", "trio trio-" + tone);
        figure.append(node("span", "kpi-label", label), node("strong", "", money(amount || 0)), node("small", "", tables(count || 0)));
        trio.append(figure);
      };
      piece("Local", row.dine_in_total, row.dine_in_count, "here");
      piece("Para llevar", row.takeaway_total, row.takeaway_count, "togo");
      piece("Total", row.sold_total, row.closed_count, "all");
      tile.append(top, trio, bar, stats);
      if (branch) tile.onclick = () => localHome(item.company, branch);
      grid.append(tile);
    }
    if ((data.branches || []).length === 0) grid.append(node("p", "empty", "Todavía no hay sucursales activas. Creá una desde el botón Sucursal."));
    lead.append(grid);
  }

  function goHome() {
    const item = (state.companies || []).find((entry) => entry.company.id === state.companyId);
    if (item) return companyHome(item);
    return enterAdmin();
  }

  function choosePlace() {
    screen("Elige el local", `<div class="stack" id="locals"></div>`);
    const list = document.querySelector("#locals");
    for (const place of state.places) {
      const button = document.createElement("button");
      button.textContent = place.company.name + " \u00b7 " + place.branch.name;
      button.onclick = () => localHome(place.company, place.branch);
      list.append(button);
    }
    const create = document.createElement("button");
    create.className = "back";
    create.textContent = "Nuevo local";
    create.onclick = () => newCompany();
    list.append(create);
  }

  function back(label, action) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "back";
    button.textContent = label;
    button.onclick = action;
    return button;
  }

  async function localsHome() {
    screen("Locales", `<div class="stack" id="locals"></div><p class="error"></p>`);
    const list = document.querySelector("#locals");
    const companies = await api("GET", "/api/v1/companies");
    for (const company of companies) {
      const branches = await api("GET", "/api/v1/companies/" + company.id + "/branches");
      if (branches.length === 0) {
        const empty = document.createElement("button");
        empty.textContent = company.name;
        empty.onclick = () => newBranch(company);
        list.append(empty);
      }
      for (const branch of branches) {
        const button = document.createElement("button");
        button.textContent = company.name + " \u00b7 " + branch.name;
        button.onclick = () => localHome(company, branch);
        list.append(button);
      }
    }
    const create = document.createElement("button");
    create.className = "primary";
    create.textContent = "Nuevo local";
    create.onclick = () => newCompany();
    list.append(create);
  }

  function newCompany() {
    screen("Nuevo local", `
      <form id="company" class="stack">
        <label>Empresa<input name="name" required></label>
        <button class="primary" type="submit">Continuar</button>
      </form>
      <p class="error"></p>`, { back: () => enterAdmin(), backLabel: "Volver" });
    document.querySelector("#company").onsubmit = async (event) => {
      event.preventDefault();
      try {
        const name = String(new FormData(event.target).get("name")).trim();
        const company = await api("POST", "/api/v1/companies", { code: name, name });
        newBranch({ id: company.id, name });
      } catch (error) {
        showError(error);
      }
    };
  }

  // Renaming in place: the button first takes the person to the name, then saves it.
  const renameButton = (name) => {
    const save = document.createElement("button");
    save.type = "submit";
    save.textContent = "Cambiar nombre";
    name.oninput = () => {
      save.textContent = "Guardar nombre";
    };
    return save;
  };
  const editName = (name, save) => {
    save.textContent = "Guardar nombre";
    name.focus();
    name.select();
  };

  // The API takes branch codes of up to 20 characters.
  const branchCode = (name) => [...name].slice(0, 20).join("").trim();

  function newBranch(company) {
    screen("Nueva sucursal", `
      <form id="branch" class="stack">
        <label>Nombre de la sucursal<input name="name" required></label>
        <button class="primary" type="submit">Crear sucursal</button>
      </form>
      <p class="error"></p>`, { back: () => enterAdmin(), backLabel: "Volver", eyebrow: company.name });
    document.querySelector("#branch").onsubmit = async (event) => {
      event.preventDefault();
      try {
        const name = String(new FormData(event.target).get("name")).trim();
        const branch = await api("POST", `/api/v1/companies/${company.id}/branches`, {
          code: branchCode(name),
          name,
          timezone: "America/Santiago",
        });
        localHome(company, { id: branch.id, name });
      } catch (error) {
        showError(error);
      }
    };
  }

  function localHome(company, branch) {
    state.companyId = company.id;
    state.branchId = branch.id;
    state.companyName = company.name;
    state.branchName = branch.name;
    screen(branch.name, `<nav id="local-nav"></nav><p class="error"></p>`, {
      home: goHome,
      homeLabel: "Inicio",
      eyebrow: company.name,
    });
    const nav = document.querySelector("#local-nav");
    for (const item of [
      ["Personal", () => staffScreen()],
      ["Ahora en el local", () => dayScreen()],
      ["Cocina", () => location.assign("/kitchen.html?branch=" + encodeURIComponent(state.branchId))],
      ["Ventas por período", () => periodScreen()],
      ["Insumos", () => suppliesScreen()],
    ]) {
      const button = document.createElement("button");
      button.textContent = item[0];
      button.onclick = item[1];
      nav.append(button);
    }
  }

  async function menuScreen(item) {
    screen("Carta", `
      <div class="menu-admin">
        <section class="menu-list" id="priced" aria-label="Productos por categoría"></section>
        <form id="product" class="sheet" autocomplete="off">
          <h2 id="sheet-title">Nuevo producto</h2>
          <p class="hint">Un solo menú para toda la empresa: el producto y su precio aparecen en todas las sucursales.</p>
          <label>Categoría<select name="category" required></select></label>
          <label>Nombre<input name="name" maxlength="80" required></label>
          <label>Precio<input name="amount" inputmode="numeric" pattern="[0-9]*" required placeholder="Ej. 9500"></label>
          <label>Descripción<textarea name="description" maxlength="300" rows="3" placeholder="Lo que el garzón le cuenta al cliente"></textarea></label>
          <fieldset class="ingredients">
            <legend>Ingredientes</legend>
            <div class="ingredient-add">
              <input id="ingredient-input" maxlength="40" placeholder="Ej. Tomate">
              <button type="button" id="ingredient-add">Agregar</button>
            </div>
            <p class="hint">Marcá <strong>Se puede quitar</strong> en los que el cliente puede pedir sin.</p>
            <ul class="ingredient-list" id="ingredient-list"></ul>
          </fieldset>
          <div class="sheet-actions">
            <button type="button" id="sheet-cancel" hidden>Cancelar</button>
            <button class="primary" type="submit" id="sheet-save">Guardar producto</button>
          </div>
          <p class="error"></p>
        </form>
      </div>`, { panelClass: "selling", back: () => companyHome(item), backLabel: "Volver", home: goHome, homeLabel: "Inicio", eyebrow: item.company.name });
    const form = document.querySelector("#product");
    const list = document.querySelector("#ingredient-list");
    const ingredientInput = document.querySelector("#ingredient-input");
    let ingredients = [];
    let editing = null;

    function renderIngredients() {
      list.replaceChildren();
      if (ingredients.length === 0) {
        const empty = document.createElement("li");
        empty.className = "empty";
        empty.textContent = "Sin ingredientes todavía.";
        list.append(empty);
      }
      for (const entry of ingredients) {
        const item = document.createElement("li");
        item.className = "ingredient" + (entry.removable ? " removable" : "");
        const name = document.createElement("span");
        name.textContent = entry.name;
        const toggle = document.createElement("button");
        toggle.type = "button";
        toggle.className = "toggle";
        toggle.textContent = entry.removable ? "Se puede quitar" : "Fijo";
        toggle.setAttribute("aria-pressed", entry.removable ? "true" : "false");
        toggle.onclick = () => {
          entry.removable = !entry.removable;
          renderIngredients();
        };
        const drop = document.createElement("button");
        drop.type = "button";
        drop.className = "drop";
        drop.textContent = "×";
        drop.setAttribute("aria-label", "Quitar " + entry.name + " de la lista");
        drop.onclick = () => {
          ingredients = ingredients.filter((other) => other !== entry);
          renderIngredients();
        };
        item.append(name, toggle, drop);
        list.append(item);
      }
    }
    function addIngredient() {
      const value = ingredientInput.value.trim();
      if (!value) return;
      if (!ingredients.some((entry) => entry.name.toLowerCase() === value.toLowerCase())) {
        ingredients.push({ name: value, removable: true });
      }
      ingredientInput.value = "";
      ingredientInput.focus();
      renderIngredients();
    }
    document.querySelector("#ingredient-add").onclick = addIngredient;
    ingredientInput.onkeydown = (event) => {
      if (event.key === "Enter") {
        event.preventDefault();
        addIngredient();
      }
    };
    function resetSheet() {
      editing = null;
      form.reset();
      ingredients = [];
      document.querySelector("#sheet-title").textContent = "Nuevo producto";
      document.querySelector("#sheet-save").textContent = "Guardar producto";
      document.querySelector("#sheet-cancel").hidden = true;
      renderIngredients();
    }
    function editSheet(product) {
      editing = product;
      form.elements.category.value = product.category || "Otros";
      form.elements.name.value = product.name;
      form.elements.amount.value = String(product.amount || "");
      form.elements.description.value = product.description || "";
      const removable = new Set((product.removables || []).map((value) => value.toLowerCase()));
      ingredients = (product.ingredients || []).map((name) => ({ name, removable: removable.has(name.toLowerCase()) }));
      document.querySelector("#sheet-title").textContent = "Editar " + product.name;
      document.querySelector("#sheet-save").textContent = "Guardar cambios";
      document.querySelector("#sheet-cancel").hidden = false;
      renderIngredients();
      form.scrollIntoView({ behavior: "smooth", block: "start" });
      form.elements.name.focus();
    }
    document.querySelector("#sheet-cancel").onclick = resetSheet;
    form.onsubmit = async (event) => {
      event.preventDefault();
      const data = new FormData(form);
      const amount = Number(String(data.get("amount") || "").replace(/\D/g, ""));
      const sheet = {
        name: String(data.get("name") || ""),
        category: String(data.get("category") || ""),
        description: String(data.get("description") || ""),
        ingredients: ingredients.map((entry) => entry.name),
        removables: ingredients.filter((entry) => entry.removable).map((entry) => entry.name),
      };
      try {
        let id;
        if (editing) {
          await api("POST", "/api/v1/products/" + editing.id, sheet);
          id = editing.id;
          if (amount !== editing.amount) {
            await api("POST", `/api/v1/companies/${state.companyId}/prices`, { product_id: id, amount });
          }
        } else {
          const product = await api("POST", `/api/v1/companies/${state.companyId}/products`, sheet);
          id = product.id;
          await api("POST", `/api/v1/companies/${state.companyId}/prices`, { product_id: id, amount });
        }
        resetSheet();
        await loadProducts(editSheet);
        showError({ message: "" });
      } catch (error) {
        showError(error);
      }
    };
    renderIngredients();
    const categories = await api("GET", "/api/v1/companies/" + state.companyId + "/categories");
    const names = categories.filter((category) => !category.is_default).map((category) => category.name);
    const picker = form.elements.category;
    const hint = document.createElement("option");
    hint.value = "";
    hint.disabled = true;
    hint.selected = true;
    hint.defaultSelected = true;
    hint.textContent = "Elegí una categoría";
    picker.append(hint);
    for (const name of [...names, "Otros"]) {
      const option = document.createElement("option");
      option.value = name;
      option.textContent = name;
      picker.append(option);
    }
    await loadProducts(editSheet);
  }

  async function categoriesScreen(item) {
    screen("Categorías", `
      <div class="menu-admin">
        <section class="menu-list" id="category-list" aria-label="Categorías de la carta"></section>
        <form id="new-category" class="sheet" autocomplete="off">
          <h2>Nueva categoría</h2>
          <p class="hint">Las categorías agrupan los productos de la carta en todas las sucursales.</p>
          <label>Nombre<input name="name" maxlength="40" required placeholder="Ej. Postres"></label>
          <label class="check"><input type="checkbox" name="is_extra"> Son extras de un plato</label>
          <p class="hint">Un extra no se pide solo: se agrega sobre una hamburguesa o un completo, y viaja con ella a la cocina.</p>
          <div class="sheet-actions"><button class="primary" type="submit">Agregar categoría</button></div>
          <p class="error"></p>
        </form>
      </div>`, { panelClass: "selling", back: () => companyHome(item), backLabel: "Volver", home: goHome, homeLabel: "Inicio", eyebrow: item.company.name });
    const form = document.querySelector("#new-category");
    form.onsubmit = async (event) => {
      event.preventDefault();
      try {
        await api("POST", "/api/v1/companies/" + state.companyId + "/categories", {
          name: form.elements.name.value,
          is_extra: form.elements.is_extra.checked,
        });
        form.reset();
        await loadCategories();
        showError({ message: "" });
      } catch (error) {
        showError(error);
      }
    };
    await loadCategories();
  }

  async function loadCategories() {
    const categories = await api("GET", "/api/v1/companies/" + state.companyId + "/categories");
    const box = document.querySelector("#category-list");
    box.replaceChildren();
    if (categories.length === 0) {
      const empty = document.createElement("p");
      empty.className = "empty";
      empty.textContent = "Todavía no hay categorías. Creá la primera con el campo de arriba.";
      box.append(empty);
    }
    const run = async (work) => {
      try {
        await work();
        await loadCategories();
        showError({ message: "" });
      } catch (error) {
        showError(error);
      }
    };
    for (const category of categories) {
      const row = document.createElement("form");
      row.className = "menu-row category-row";
      const info = document.createElement("div");
      const meta = document.createElement("small");
      meta.textContent = category.products + (category.products === 1 ? " producto" : " productos") + (category.needs_kitchen ? "" : " · no pasa por cocina");
      const actions = document.createElement("div");
      actions.className = "menu-actions";
      if (category.is_default) {
        const name = document.createElement("strong");
        name.textContent = category.name;
        meta.textContent += " · para lo que no tiene categoría";
        info.append(name, meta);
      } else {
        const name = document.createElement("input");
        name.value = category.name;
        name.maxLength = 40;
        name.required = true;
        name.setAttribute("aria-label", "Nombre de " + category.name);
        const save = renameButton(name);
        row.onsubmit = (event) => {
          event.preventDefault();
          if (!name.value.trim() || name.value.trim() === category.name) return editName(name, save);
          run(() => api("POST", "/api/v1/categories/" + category.id, { name: name.value }));
        };
        info.append(name, meta);
        actions.append(save);
        if (category.products === 0) {
          const remove = document.createElement("button");
          remove.type = "button";
          remove.className = "back";
          remove.textContent = "Eliminar";
          let armed = false;
          remove.onclick = () => {
            if (!armed) {
              armed = true;
              remove.textContent = "¿Seguro?";
              return;
            }
            run(() => api("POST", "/api/v1/categories/" + category.id + "/delete", {}));
          };
          actions.append(remove);
        }
      }
      row.append(info, actions);
      box.append(row);
    }
  }

  async function loadProducts(onEdit) {
    const products = await api("GET", "/api/v1/companies/" + state.companyId + "/products");
    const box = document.querySelector("#priced");
    box.replaceChildren();
    const groups = new Map();
    for (const item of products) {
      const family = item.category || "Otros";
      if (!groups.has(family)) groups.set(family, []);
      groups.get(family).push(item);
    }
    if (products.length === 0) {
      const empty = document.createElement("p");
      empty.className = "empty";
      empty.textContent = "Todavía no hay productos en la carta.";
      box.append(empty);
    }
    for (const [family, items] of groups) {
      const section = document.createElement("section");
      section.className = "family";
      const head = document.createElement("h3");
      head.textContent = family + " · " + items.length;
      section.append(head);
      for (const item of items) {
        const row = document.createElement("article");
        row.className = "menu-row";
        const info = document.createElement("div");
        const name = document.createElement("strong");
        name.textContent = item.name;
        const meta = document.createElement("small");
        const count = (item.ingredients || []).length;
        const removable = (item.removables || []).length;
        if (item.priced === false) row.classList.add("unpriced");
        meta.textContent = (item.priced === false ? "Sin precio: el garzón no lo ve" : money(item.amount)) + (count ? " · " + count + (count === 1 ? " ingrediente" : " ingredientes") + " · " + removable + (removable === 1 ? " se puede quitar" : " se pueden quitar") : " · sin ingredientes");
        info.append(name, meta);
        if (item.description) {
          const description = document.createElement("p");
          description.className = "menu-description";
          description.textContent = item.description;
          info.append(description);
        }
        const edit = document.createElement("button");
        edit.type = "button";
        edit.textContent = "Editar";
        edit.onclick = () => onEdit && onEdit(item);
        const remove = document.createElement("button");
        remove.type = "button";
        remove.className = "back";
        remove.textContent = "Eliminar";
        let armed = false;
        remove.onclick = async () => {
          if (!armed) {
            armed = true;
            remove.textContent = "¿Seguro?";
            return;
          }
          await api("POST", "/api/v1/products/" + item.id + "/disable", {});
          await loadProducts(onEdit);
        };
        const actions = document.createElement("div");
        actions.className = "menu-actions";
        actions.append(edit, remove);
        row.append(info, actions);
        section.append(row);
      }
      box.append(section);
    }
  }

  const ROLE_LABELS = { waiter: "Garzón", kitchen: "Cocina", supervisor: "Supervisor", cashier: "Caja", company_admin: "Administrador", auditor: "Auditor" };
  const ASSIGNABLE_ROLES = ["waiter", "kitchen", "supervisor"];

  // People apart from branches: every company user with the branches and
  // roles assigned to them. Assign or remove a branch per user.
  async function usersScreen(item) {
    screen("Usuarios", `
      <div class="users-admin">
        <section class="users-list" id="people" aria-label="Usuarios de la empresa"></section>
        <form id="new-person" class="sheet" autocomplete="off">
          <h2>Nuevo usuario</h2>
          <label>Usuario<input name="username" required></label>
          <label>Contraseña temporal<input name="password" type="password" minlength="12" required placeholder="Mínimo 12 caracteres"></label>
          <label>Cargo<select name="role" id="person-role"></select></label>
          <label>Primera sucursal<select name="branch_id" id="person-branch" required></select></label>
          <div class="sheet-actions"><button class="primary" type="submit">Crear usuario</button></div>
          <p class="hint">Al entrar por primera vez le va a pedir cambiar la contraseña.</p>
        </form>
      </div>
      <p class="error"></p>`, {
      panelClass: "selling",
      back: () => companyHome(item),
      backLabel: "Volver",
      home: goHome,
      homeLabel: "Inicio",
      eyebrow: item.company.name,
    });
    const roleOptions = (select) => {
      for (const role of ASSIGNABLE_ROLES) {
        const option = document.createElement("option");
        option.value = role;
        option.textContent = ROLE_LABELS[role];
        select.append(option);
      }
    };
    const branchSelect = document.querySelector("#person-branch");
    for (const branch of item.branches) {
      const option = document.createElement("option");
      option.value = branch.id;
      option.textContent = branch.name;
      branchSelect.append(option);
    }
    roleOptions(document.querySelector("#person-role"));
    document.querySelector("#new-person").onsubmit = async (event) => {
      event.preventDefault();
      const form = new FormData(event.target);
      try {
        const user = await api("POST", "/api/v1/users", { username: form.get("username"), temporary_password: form.get("password") });
        await api("POST", "/api/v1/memberships", { user_id: user.id, company_id: item.company.id, role: "member" });
        await api("POST", "/api/v1/assignments", { user_id: user.id, branch_id: form.get("branch_id"), role: form.get("role") });
        event.target.reset();
        showError({ message: "" });
        await loadPeople(item, roleOptions);
      } catch (error) {
        showError(error);
      }
    };
    await loadPeople(item, roleOptions);
  }

  async function loadPeople(item, roleOptions) {
    const box = document.querySelector("#people");
    if (!box) return;
    let people;
    try {
      people = await api("GET", "/api/v1/companies/" + item.company.id + "/users");
    } catch (error) {
      showError(error);
      return;
    }
    box.replaceChildren();
    const el = (tag, className, text) => {
      const node = document.createElement(tag);
      if (className) node.className = className;
      if (text !== undefined) node.textContent = text;
      return node;
    };
    if (people.length === 0) box.append(el("p", "empty", "Todavía no hay usuarios. Creá el primero con el formulario de la derecha."));
    for (const person of people) {
      const tile = el("article", "person");
      const head = el("div", "person-head");
      head.append(el("strong", "", person.username));
      if (person.membership === "company_admin") head.append(el("span", "service-tag", "Administrador"));
      tile.append(head);
      const current = person.role && person.role !== "mixed" ? person.role : "";
      const roleRow = el("label", "person-role");
      roleRow.append(el("span", "kpi-label", "Cargo"));
      const roleSelect = el("select");
      roleSelect.setAttribute("aria-label", "Cargo de " + person.username);
      if (!current) {
        const unknown = el("option", "", person.role === "mixed" ? "Distinto según sucursal" : "Sin cargo todavía");
        unknown.value = "";
        unknown.disabled = true;
        unknown.selected = true;
        roleSelect.append(unknown);
      }
      roleOptions(roleSelect);
      // Keep roles set elsewhere (caja, auditor, administrador) visible and selected.
      if (current && !ASSIGNABLE_ROLES.includes(current)) {
        const kept = el("option", "", ROLE_LABELS[current] || current);
        kept.value = current;
        roleSelect.prepend(kept);
      }
      if (current) roleSelect.value = current;
      const roleNote = el("small", "hint", "");
      roleSelect.onchange = async () => {
        if (!roleSelect.value) return;
        try {
          await api("POST", "/api/v1/companies/" + item.company.id + "/users/" + person.id + "/role", { role: roleSelect.value });
          await loadPeople(item, roleOptions);
          showOk(person.username + " ahora es " + (ROLE_LABELS[roleSelect.value] || roleSelect.value) + ". Tiene que volver a entrar.");
        } catch (error) {
          showError(error);
        }
      };
      roleRow.append(roleSelect, roleNote);
      tile.append(roleRow);
      tile.append(el("span", "kpi-label person-subtitle", "Sucursales"));
      const chips = el("div", "person-branches");
      if ((person.assignments || []).length === 0) chips.append(el("span", "empty", "Sin sucursal asignada: no puede vender."));
      for (const assignment of person.assignments || []) {
        const chip = el("span", "assignment");
        chip.append(el("span", "", assignment.branch_name));
        const drop = el("button", "drop", "×");
        drop.type = "button";
        drop.setAttribute("aria-label", "Quitar " + assignment.branch_name + " a " + person.username);
        let armed = false;
        drop.onclick = async () => {
          if (!armed) {
            armed = true;
            drop.textContent = "¿Quitar?";
            drop.classList.add("armed");
            return;
          }
          try {
            await api("POST", "/api/v1/assignments/" + assignment.id + "/revoke", {});
            await loadPeople(item, roleOptions);
          } catch (error) {
            showError(error);
          }
        };
        chip.append(drop);
        chips.append(chip);
      }
      tile.append(chips);
      const assigned = new Set((person.assignments || []).map((assignment) => assignment.branch_id));
      const free = item.branches.filter((branch) => !assigned.has(branch.id));
      if (free.length) {
        const assign = el("form", "assign-row");
        const branch = el("select");
        branch.setAttribute("aria-label", "Sucursal para " + person.username);
        for (const option of free) {
          const choice = el("option", "", option.name);
          choice.value = option.id;
          branch.append(choice);
        }
        const add = el("button", "", "Asignar sucursal");
        add.type = "submit";
        assign.append(branch, add);
        assign.onsubmit = async (event) => {
          event.preventDefault();
          try {
            await api("POST", "/api/v1/assignments", { user_id: person.id, branch_id: branch.value, role: current || roleSelect.value || "waiter" });
            await loadPeople(item, roleOptions);
          } catch (error) {
            showError(error);
          }
        };
        tile.append(assign);
      }
      const change = el("button", "back", "Cambiar clave");
      change.type = "button";
      change.setAttribute("aria-label", "Cambiar clave de " + person.username);
      const reset = el("form", "assign-row");
      reset.hidden = true;
      reset.autocomplete = "off";
      // Shown as it is typed: the administrator has to tell it to the person.
      const secret = el("input");
      secret.type = "text";
      secret.minLength = 12;
      secret.required = true;
      secret.autocomplete = "off";
      secret.placeholder = "Clave nueva, mínimo 12 caracteres";
      secret.setAttribute("aria-label", "Clave nueva para " + person.username);
      const keep = el("button", "", "Guardar clave");
      keep.type = "submit";
      reset.append(secret, keep);
      change.onclick = () => {
        reset.hidden = !reset.hidden;
        secret.value = "";
        if (!reset.hidden) secret.focus();
      };
      reset.onsubmit = async (event) => {
        event.preventDefault();
        try {
          await api("POST", "/api/v1/users/" + person.id + "/password", { temporary_password: secret.value });
          secret.value = "";
          reset.hidden = true;
          showOk("Clave de " + person.username + " cambiada. Al entrar le va a pedir elegir una propia.");
        } catch (error) {
          showError(error);
        }
      };
      const history = el("button", "back", "Historial");
      history.type = "button";
      history.setAttribute("aria-label", "Historial de acceso de " + person.username);
      history.onclick = () => accessScreen(item, person);
      tile.append(history, change, reset);
      // There is no way back from here, so the first tap only asks.
      const cut = el("button", "back", "Cortar acceso");
      cut.type = "button";
      cut.setAttribute("aria-label", "Cortar acceso a " + person.username);
      let sure = false;
      cut.onclick = async () => {
        if (!sure) {
          sure = true;
          cut.textContent = "¿Seguro? Cortar acceso";
          cut.setAttribute("aria-label", "Confirmar: cortar acceso a " + person.username);
          return;
        }
        try {
          await api("POST", "/api/v1/users/" + person.id + "/disable", {});
          await loadPeople(item, roleOptions);
          showOk(person.username + " ya no puede entrar.");
        } catch (error) {
          showError(error);
        }
      };
      tile.append(cut);
      box.append(tile);
    }
  }

  // When somebody entered, from where and how it ended. The device text comes
  // from the visitor, so everything is written as text.
  async function accessScreen(item, person) {
    screen("Historial de " + person.username, `
      <p class="hint">Los últimos 100 ingresos e intentos, del más nuevo al más viejo.</p>
      <div id="access" class="access-list" aria-live="polite"></div>
      <p class="error"></p>`, {
      back: () => usersScreen(item),
      backLabel: "Usuarios",
      home: goHome,
      homeLabel: "Inicio",
      eyebrow: item.company.name,
    });
    const list = document.querySelector("#access");
    let events;
    try {
      ({ events } = await api("GET", "/api/v1/companies/" + item.company.id + "/users/" + person.id + "/access"));
    } catch (error) {
      showError(error);
      return;
    }
    const kinds = { entered: "Entró", wrong_password: "Clave equivocada", locked: "Bloqueado por muchos errores", disabled: "Intentó entrar sin acceso" };
    const exits = { logout: "Salió", closed: "Sesión cerrada", expired: "Sesión vencida", open: "Sigue abierta" };
    const line = (tag, className, text) => {
      const node = document.createElement(tag);
      if (className) node.className = className;
      node.textContent = text;
      return node;
    };
    if (events.length === 0) list.append(line("p", "empty", "Todavía no hay ingresos de esta persona."));
    for (const event of events) {
      const row = document.createElement("article");
      row.className = "access-row" + (event.kind === "entered" ? "" : " refused");
      const head = document.createElement("div");
      head.className = "access-head";
      head.append(line("strong", "", kinds[event.kind] || event.kind), line("span", "", event.at));
      row.append(head);
      const origin = [event.ip && "IP " + event.ip, event.device].filter(Boolean).join(" · ");
      row.append(line("span", "hint", origin || "Sin datos de origen"));
      if (event.exit) row.append(line("span", "", exits[event.exit] + (event.exit_at ? ": " + event.exit_at : "")));
      list.append(row);
    }
  }

  const TIMEZONES = [
    ["America/Santiago", "Chile continental"],
    ["America/Punta_Arenas", "Magallanes"],
    ["Pacific/Easter", "Isla de Pascua"],
  ];

  // Branch maintenance: rename the ones there are and create new ones.
  async function branchesScreen(item) {
    screen("Sucursales", `
      <div class="menu-admin">
        <section class="menu-list" id="branch-list" aria-label="Sucursales de la empresa"></section>
        <form id="new-branch" class="sheet" autocomplete="off">
          <h2>Nueva sucursal</h2>
          <label>Nombre<input name="name" maxlength="80" required placeholder="Ej. Providencia"></label>
          <div class="sheet-actions"><button class="primary" type="submit">Crear sucursal</button></div>
          <p class="error"></p>
        </form>
      </div>`, { panelClass: "selling", back: () => companyHome(item), backLabel: "Volver", home: goHome, homeLabel: "Inicio", eyebrow: item.company.name });
    const form = document.querySelector("#new-branch");
    form.onsubmit = async (event) => {
      event.preventDefault();
      const name = form.elements.name.value.trim();
      if (!name) return;
      try {
        await api("POST", "/api/v1/companies/" + item.company.id + "/branches", { code: branchCode(name), name, timezone: "America/Santiago" });
        form.reset();
        await loadBranches(item);
        showOk("Sucursal " + name + " creada.");
      } catch (error) {
        showError(error);
      }
    };
    try {
      await loadBranches(item);
    } catch (error) {
      showError(error);
    }
  }

  async function loadBranches(item) {
    item.branches = await api("GET", "/api/v1/companies/" + item.company.id + "/branches");
    const box = document.querySelector("#branch-list");
    if (!box) return;
    box.replaceChildren();
    if (item.branches.length === 0) {
      const empty = document.createElement("p");
      empty.className = "empty";
      empty.textContent = "Todavía no hay sucursales.";
      box.append(empty);
    }
    for (const branch of item.branches) {
      const row = document.createElement("form");
      row.className = "menu-row category-row";
      const info = document.createElement("div");
      const name = document.createElement("input");
      name.value = branch.name;
      name.maxLength = 80;
      name.required = true;
      name.setAttribute("aria-label", "Nombre de " + branch.name);
      const meta = document.createElement("small");
      meta.textContent = [branch.address, branch.phone].filter(Boolean).join(" · ") || "Sin dirección ni teléfono";
      info.append(name, meta);
      const actions = document.createElement("div");
      actions.className = "menu-actions";
      const save = renameButton(name);
      const more = document.createElement("button");
      more.type = "button";
      more.className = "back";
      more.textContent = "Más datos";
      more.setAttribute("aria-label", "Más datos de " + branch.name);
      more.onclick = () => branchDataScreen(item, branch);
      row.onsubmit = async (event) => {
        event.preventDefault();
        const next = name.value.trim();
        if (!next || next === branch.name) return editName(name, save);
        // A code taken from the name follows it, so the old name can be used again.
        const code = branchCode(branch.code === branch.name || branch.code === branchCode(branch.name) ? next : branch.code);
        try {
          await api("POST", "/api/v1/branches/" + branch.id, { name: next, code, address: branch.address, phone: branch.phone, timezone: branch.timezone });
          await loadBranches(item);
          showOk(branch.name + " ahora se llama " + next + ".");
        } catch (error) {
          showError(error);
        }
      };
      const remove = document.createElement("button");
      remove.type = "button";
      remove.className = "back";
      remove.textContent = "Eliminar";
      remove.setAttribute("aria-label", "Eliminar " + branch.name);
      let sure = false;
      remove.onclick = async () => {
        if (!sure) {
          sure = true;
          remove.textContent = "¿Seguro? Eliminar";
          remove.setAttribute("aria-label", "Confirmar: eliminar " + branch.name);
          meta.textContent = "No se puede deshacer: sus ventas quedan guardadas, pero no se van a ver más acá.";
          return;
        }
        try {
          await api("POST", "/api/v1/branches/" + branch.id + "/disable", {});
          await loadBranches(item);
          showOk("Sucursal " + branch.name + " eliminada.");
        } catch (error) {
          showError(error);
        }
      };
      actions.append(save, more, remove);
      row.append(info, actions);
      box.append(row);
    }
  }

  async function branchDataScreen(item, branch) {
    const back = () => branchesScreen(item);
    screen("Datos de la sucursal", `
      <form id="branch-data" class="sheet branch-sheet" autocomplete="off">
        <label>Nombre<input name="name" maxlength="80" required></label>
        <label>Código<input name="code" maxlength="20" required></label>
        <label>Dirección<input name="address" maxlength="120" placeholder="Ej. Av. Recoleta 123"></label>
        <label>Teléfono<input name="phone" maxlength="30" inputmode="tel" placeholder="Ej. +56 9 1234 5678"></label>
        <label>Zona horaria<select name="timezone" id="branch-timezone"></select></label>
        <p class="hint">La zona horaria decide qué cuenta como “hoy” en las ventas de esta sucursal.</p>
        <label>Aviso de demora<input name="late_minutes" type="number" min="1" max="1440" step="5" required></label>
        <p class="hint">Minutos antes de marcar una mesa o una comanda como demorada, en la pantalla del garzón y en la de cocina. Normalmente 90 (una hora y media).</p>
        <div class="sheet-actions"><button type="button" id="branch-cancel">Volver</button><button class="primary" type="submit">Guardar cambios</button></div>
        <p class="error"></p>
      </form>`, { back, backLabel: "Volver", home: goHome, homeLabel: "Inicio", eyebrow: item.company.name, branch: branch.name });
    document.querySelector("#branch-cancel").onclick = back;
    const form = document.querySelector("#branch-data");
    let branches;
    try {
      branches = await api("GET", "/api/v1/companies/" + item.company.id + "/branches");
    } catch (error) {
      showError(error);
      return;
    }
    const current = branches.find((entry) => entry.id === branch.id);
    if (!current) {
      showError({ message: "No se encontró la sucursal." });
      return;
    }
    const zone = document.querySelector("#branch-timezone");
    const zones = TIMEZONES.some(([value]) => value === current.timezone) ? TIMEZONES : [[current.timezone, current.timezone], ...TIMEZONES];
    for (const [value, label] of zones) {
      const option = document.createElement("option");
      option.value = value;
      option.textContent = label + " (" + value + ")";
      zone.append(option);
    }
    form.elements.name.value = current.name || "";
    form.elements.code.value = current.code || "";
    form.elements.address.value = current.address || "";
    form.elements.phone.value = current.phone || "";
    zone.value = current.timezone;
    form.elements.late_minutes.value = current.late_minutes ?? 90;
    form.onsubmit = async (event) => {
      event.preventDefault();
      const data = new FormData(form);
      try {
        await api("POST", "/api/v1/branches/" + branch.id, {
          name: String(data.get("name") || ""),
          code: String(data.get("code") || ""),
          address: String(data.get("address") || ""),
          phone: String(data.get("phone") || ""),
          timezone: String(data.get("timezone") || ""),
          late_minutes: Number(data.get("late_minutes")),
        });
        showOk("Datos guardados.");
      } catch (error) {
        showError(error);
      }
    };
  }

  // Who works here, to look at: people are managed in Usuarios.
  async function staffScreen() {
    screen("Personal", `<div id="staff"></div><p class="error"></p>`, { back: () => localHome({ id: state.companyId, name: state.companyName }, { id: state.branchId, name: state.branchName }), backLabel: "Volver", home: goHome, homeLabel: "Inicio", eyebrow: state.companyName, branch: state.branchName });
    const list = document.querySelector("#staff");
    let staff;
    try {
      staff = await api("GET", "/api/v1/branches/" + state.branchId + "/staff");
    } catch (error) {
      showError(error);
      return;
    }
    if (staff.length === 0) {
      const empty = document.createElement("p");
      empty.className = "empty";
      empty.textContent = "Todavía no hay personal en esta sucursal.";
      list.append(empty);
    }
    for (const person of staff) {
      const row = document.createElement("p");
      row.className = "row";
      const name = document.createElement("strong");
      name.textContent = person.username;
      const role = document.createElement("span");
      role.textContent = ROLE_LABELS[person.role] || person.role;
      row.append(name, role);
      list.append(row);
    }
  }

  function suppliesScreen() {
    screen("Insumos", `
      <div class="supplies-layout">
        <section class="supply-section" aria-labelledby="stock-title">
          <div class="now-head"><h2 id="stock-title">Lo que queda en esta sucursal</h2><button type="button" class="back" id="stock-refresh">Actualizar</button></div>
          <div id="supply-stock" class="supply-list" aria-live="polite"></div>
        </section>
        <section class="supply-section" aria-labelledby="closing-title">
          <h2 id="closing-title">Conteo diario al cierre</h2>
          <p class="hint">Solo los insumos críticos. Escribí lo que viste y guardá cada uno.</p>
          <div id="supply-daily" class="supply-list"></div>
        </section>
        <section class="supply-section" aria-labelledby="weekly-title">
          <h2 id="weekly-title">Contar otro insumo</h2>
          <form id="supply-other" class="supply-form">
            <label>Insumo<select name="supply_id" required></select></label>
            <label>Lo que viste<input name="quantity" inputmode="decimal" required placeholder="Ej. 12"></label>
            <button type="submit" class="primary">Guardar conteo</button>
          </form>
        </section>
        <section class="supply-section" aria-labelledby="purchase-title">
          <h2 id="purchase-title">Registrar compra</h2>
          <form id="supply-purchase" class="supply-form">
            <label>Insumo<select name="supply_id" required></select></label>
            <label>Cantidad<input name="quantity" inputmode="decimal" required placeholder="Ej. 12"></label>
            <label>Fecha<input name="date" type="date" required></label>
            <label>Costo por unidad (opcional)<input name="unit_cost" type="number" min="0" step="1" placeholder="Pesos"></label>
            <button type="submit" class="primary">Guardar compra</button>
          </form>
        </section>
        <section class="supply-section" aria-labelledby="history-title">
          <h2 id="history-title">Historial de conteos</h2>
          <label>Elegí un insumo<select id="supply-history-pick"></select></label>
          <div id="supply-history" class="supply-list" aria-live="polite"></div>
        </section>
        <section class="supply-section" aria-labelledby="new-supply-title">
          <h2 id="new-supply-title">Nuevo insumo</h2>
          <form id="supply-new" class="supply-form">
            <label>Nombre<input name="name" maxlength="80" required placeholder="Ej. Pan de completo"></label>
            <label>Unidad de compra<input name="unit" maxlength="40" required placeholder="Ej. unidad"></label>
            <label>Tipo<select name="kind"><option value="countable">Contable</option><option value="by_hand">A mano</option></select></label>
            <label class="check"><input name="critical" type="checkbox">Crítico: contar a diario</label>
            <label id="supply-minimum-field" hidden>Mínimo<input name="minimum" inputmode="decimal" placeholder="Ej. 10"></label>
            <button type="submit" class="primary">Crear insumo</button>
          </form>
        </section>
      </div><p class="error" role="status"></p>`, {
      back: () => localHome({ id: state.companyId, name: state.companyName }, { id: state.branchId, name: state.branchName }),
      backLabel: "Volver", home: goHome, homeLabel: "Inicio", eyebrow: state.companyName,
      branch: state.branchName, panelClass: "selling",
    });
    const branchPath = "/api/v1/branches/" + state.branchId;
    const today = () => new Date().toISOString().slice(0, 10);
    const el = (tag, className, text) => {
      const node = document.createElement(tag);
      if (className) node.className = className;
      if (text !== undefined) node.textContent = text;
      return node;
    };
    const stockBox = document.querySelector("#supply-stock");
    const dailyBox = document.querySelector("#supply-daily");
    const historyBox = document.querySelector("#supply-history");
    const historyPick = document.querySelector("#supply-history-pick");
    const other = document.querySelector("#supply-other");
    const purchase = document.querySelector("#supply-purchase");
    const create = document.querySelector("#supply-new");
    const minimumField = document.querySelector("#supply-minimum-field");
    let supplies = [];

    const choices = (select, items) => {
      const selected = select.value;
      select.replaceChildren();
      for (const supply of items) {
        const option = el("option", "", supply.name);
        option.value = supply.id;
        select.append(option);
      }
      if (items.some((supply) => supply.id === selected)) select.value = selected;
    };
    const recordCount = async (supplyId, seen, button) => {
      button.disabled = true;
      try {
        // No date: the branch decides what today is. Near midnight the device
        // can already be on the next day while the branch is still on this one.
        await api("POST", "/api/v1/branches/" + state.branchId + "/counts", { supply_id: supplyId, quantity: seen.value.trim() });
        seen.value = "";
        await Promise.all([loadStock(), loadDaily(), loadHistory()]);
        showOk("Conteo guardado.");
      } catch (error) {
        showError(error);
      } finally {
        button.disabled = false;
      }
    };
    async function loadStock() {
      const rows = await Promise.all(supplies.map(async (supply) => {
        const stock = await api("GET", "/api/v1/branches/" + state.branchId + "/supplies/" + supply.id + "/stock");
        return { supply, stock };
      }));
      if (!stockBox.isConnected) return;
      stockBox.replaceChildren();
      if (!rows.length) stockBox.append(el("p", "empty", "Todavía no hay insumos. Creá el primero más abajo."));
      for (const { supply, stock } of rows) {
        const low = supply.minimum !== null && Number(stock.quantity) < Number(supply.minimum);
        const row = el("div", low ? "supply-row supply-low" : "supply-row");
        const detail = el("div", "supply-detail");
        detail.append(el("strong", "", supply.name), el("span", "", stock.quantity + " " + supply.unit));
        if (low) detail.append(el("span", "supply-warning", "Bajo el mínimo · mínimo " + supply.minimum + " " + supply.unit));
        row.append(detail);
        stockBox.append(row);
      }
    }
    async function loadDaily() {
      const critical = await api("GET", "/api/v1/branches/" + state.branchId + "/daily-count");
      if (!dailyBox.isConnected) return;
      dailyBox.replaceChildren();
      if (!critical.length) dailyBox.append(el("p", "empty", "No hay insumos críticos. Marcalos al crearlos."));
      for (const supply of critical) {
        const form = el("form", "supply-count-row");
        const detail = el("div", "supply-detail");
        detail.append(el("strong", "", supply.name), el("span", "", "Sistema: " + supply.expected_quantity + " " + supply.unit));
        const label = el("label", "", "Lo que viste");
        const seen = el("input");
        seen.inputMode = "decimal";
        seen.required = true;
        seen.setAttribute("aria-label", "Lo que viste de " + supply.name);
        label.append(seen);
        const save = el("button", "primary", "Guardar");
        save.type = "submit";
        form.append(detail, label, save);
        form.onsubmit = (event) => { event.preventDefault(); recordCount(supply.supply_id, seen, save); };
        dailyBox.append(form);
      }
    }
    async function loadHistory() {
      const id = historyPick.value;
      historyBox.replaceChildren();
      if (!id) return;
      const supply = supplies.find((entry) => entry.id === id);
      const records = await api("GET", "/api/v1/branches/" + state.branchId + "/supplies/" + supply.id + "/counts");
      if (!historyBox.isConnected || historyPick.value !== id) return;
      if (!records.length) historyBox.append(el("p", "empty", "Todavía no hay conteos de este insumo."));
      for (const record of records.slice().reverse()) {
        const row = el("div", "supply-history-row");
        row.append(el("strong", "", record.date), el("span", "", "Sistema: " + record.previous_quantity + " " + supply.unit),
          el("span", "", "Visto: " + record.counted_quantity + " " + supply.unit),
          el("span", "", "Diferencia: " + record.delta + " " + supply.unit));
        historyBox.append(row);
      }
    }
    const refresh = async () => {
      try {
        supplies = await api("GET", "/api/v1/companies/" + state.companyId + "/supplies");
        if (!stockBox.isConnected) return;
        choices(other.elements.supply_id, supplies);
        choices(purchase.elements.supply_id, supplies);
        choices(historyPick, supplies);
        purchase.elements.date.value ||= today();
        await Promise.all([loadStock(), loadDaily(), loadHistory()]);
      } catch (error) {
        showError(error);
      }
    };
    document.querySelector("#stock-refresh").onclick = refresh;
    historyPick.onchange = () => loadHistory().catch(showError);
    other.onsubmit = (event) => {
      event.preventDefault();
      recordCount(other.elements.supply_id.value, other.elements.quantity, other.querySelector("button[type=submit]"));
    };
    purchase.onsubmit = async (event) => {
      event.preventDefault();
      const button = purchase.querySelector("button[type=submit]");
      button.disabled = true;
      try {
        const cost = purchase.elements.unit_cost.value.trim();
        await api("POST", "/api/v1/branches/" + state.branchId + "/purchases", {
          supply_id: purchase.elements.supply_id.value, quantity: purchase.elements.quantity.value.trim(),
          date: purchase.elements.date.value, ...(cost ? { unit_cost: Number(cost) } : {}),
        });
        purchase.elements.quantity.value = "";
        purchase.elements.unit_cost.value = "";
        await Promise.all([loadStock(), loadDaily()]);
        showOk("Compra guardada.");
      } catch (error) {
        showError(error);
      } finally {
        button.disabled = false;
      }
    };
    create.elements.critical.onchange = () => {
      minimumField.hidden = !create.elements.critical.checked;
      create.elements.minimum.required = create.elements.critical.checked;
      if (minimumField.hidden) create.elements.minimum.value = "";
    };
    create.onsubmit = async (event) => {
      event.preventDefault();
      const button = create.querySelector("button[type=submit]");
      button.disabled = true;
      try {
        const critical = create.elements.critical.checked;
        await api("POST", "/api/v1/companies/" + state.companyId + "/supplies", {
          name: create.elements.name.value.trim(), unit: create.elements.unit.value.trim(),
          kind: create.elements.kind.value, critical,
          ...(critical ? { minimum: create.elements.minimum.value.trim() } : {}),
        });
        create.reset();
        create.elements.critical.onchange();
        await refresh();
        showOk("Insumo creado.");
      } catch (error) {
        showError(error);
      } finally {
        button.disabled = false;
      }
    };
    refresh();
  }

  function periodScreen() {
    screen("Ventas por período", `<form id="period-form" class="period-picker">
      <label>Desde<input name="from" type="date" required></label>
      <label>Hasta<input name="to" type="date" required></label>
      <button class="primary" type="submit">Ver ventas</button>
      <button id="period-export" type="button" disabled>Descargar CSV</button>
    </form><p class="error"></p><div id="period-report" class="period-report" aria-live="polite"></div>`, {
      back: () => localHome({ id: state.companyId, name: state.companyName }, { id: state.branchId, name: state.branchName }),
      backLabel: "Volver", home: goHome, homeLabel: "Inicio", eyebrow: state.companyName,
      branch: state.branchName, panelClass: "selling",
    });
    const form = document.querySelector("#period-form");
    const from = form.elements.from;
    const to = form.elements.to;
    from.type = "date";
    to.type = "date";
    const box = document.querySelector("#period-report");
    const download = document.querySelector("#period-export");
    const node = (tag, text) => {
      const element = document.createElement(tag);
      if (text !== undefined) element.textContent = text;
      return element;
    };
    const path = () => "/api/v1/branches/" + state.branchId + "/period?from=" + encodeURIComponent(from.value) + "&to=" + encodeURIComponent(to.value);
    const table = (title, headings, rows) => {
      const section = node("section");
      section.className = "period-section";
      section.append(node("h2", title));
      const grid = node("table");
      const head = node("thead");
      const labels = node("tr");
      for (const heading of headings) labels.append(node("th", heading));
      head.append(labels);
      const body = node("tbody");
      for (const row of rows) {
        const tr = node("tr");
        for (const value of row) {
          const cell = node("td");
          cell.textContent = value;
          tr.append(cell);
        }
        body.append(tr);
      }
      grid.append(head, body);
      const scroll = node("div");
      scroll.className = "period-scroll";
      scroll.append(grid);
      section.append(scroll);
      return section;
    };
    const load = async () => {
      download.disabled = true;
      try {
        const report = await api("GET", path());
        from.value = report.from;
        to.value = report.to;
        box.replaceChildren(node("p", "Total: " + money(report.total) + " · " + report.bill_count + " cuentas cerradas"));
        box.append(
          table("Por día", ["Fecha", "Cuentas", "Total"], report.by_day.map((row) => [row.date, row.bill_count, money(row.total)])),
          table("Por producto", ["Producto", "Cantidad", "Monto"], report.by_product.map((row) => [row.name, row.quantity, money(row.amount)])),
          table("Por garzón", ["Garzón", "Cuentas", "Total"], report.by_waiter.map((row) => [row.username, row.bill_count, money(row.total)])),
          table("Por servicio", ["Servicio", "Cuentas", "Total"], report.by_service.map((row) => [serviceLabel(row.service), row.bill_count, money(row.total)])),
        );
        download.disabled = false;
        showError({ message: "" });
      } catch (error) {
        box.replaceChildren();
        showError(error);
      }
    };
    form.onsubmit = (event) => { event.preventDefault(); load(); };
    form.onchange = () => { download.disabled = true; };
    download.onclick = async () => {
      try {
        const response = await fetch(path().replace("/period?", "/period/export?"), { credentials: "include" });
        if (!response.ok) {
          const error = await response.json();
          throw new Error(error.error?.message || "No se pudo descargar");
        }
        const filename = response.headers.get("content-disposition")?.match(/filename="([^"]+)"/)?.[1] || "ventas.csv";
        const url = URL.createObjectURL(await response.blob());
        const link = document.createElement("a");
        link.href = url;
        link.download = filename;
        link.click();
        URL.revokeObjectURL(url);
      } catch (error) {
        showError(error);
      }
    };
    load();
  }

  async function dayScreen(date) {
    screen("Ahora en el local", `<div id="day-box" class="now"></div><p class="error"></p>`, { back: () => localHome({ id: state.companyId, name: state.companyName }, { id: state.branchId, name: state.branchName }), backLabel: "Volver", home: goHome, homeLabel: "Inicio", eyebrow: state.companyName, branch: state.branchName, panelClass: "selling" });
    const box = document.querySelector("#day-box");
    let report;
    try {
      report = await api(
        "GET",
        "/api/v1/branches/" + state.branchId + "/day" + (date ? "?date=" + encodeURIComponent(date) : ""),
      );
    } catch (error) {
      showError(error);
      return;
    }
    if (!box.isConnected) return;
    const receivedAt = performance.now();
    const elapsedRows = [];
    // Without a date the branch answers for today and says nothing about it, so
    // the last known branch day is what names "Hoy" and "Ayer".
    if (report.date && report.is_today) state.branchToday = report.date;
    const today = state.branchToday || state.summaryToday || new Date().toISOString().slice(0, 10);
    const shown = report.date || today;
    const isToday = date ? Boolean(report.is_today) : true;
    const heading = document.querySelector("h1");
    if (heading) {
      heading.textContent = isToday
        ? "Ahora en el local"
        : (shown === shiftDay(today, -1) ? "Ayer en el local" : "Local el " + dayLabel(shown));
    }
    const el = (tag, className, text) => {
      const node = document.createElement(tag);
      if (className) node.className = className;
      if (text !== undefined) node.textContent = text;
      return node;
    };
    const bills = report.bills || [];
    const kpis = el("div", "kpis");
    const kpi = (label, value, hint, tone) => {
      const tile = el("div", "kpi " + (tone || ""));
      tile.append(el("span", "kpi-label", label), el("strong", "kpi-value", value));
      if (hint) tile.append(el("span", "kpi-hint", hint));
      return tile;
    };
    // Always first for the admin: eaten here, to go, and all tables closed today.
    const closedToday = bills.filter((bill) => bill.status === "closed");
    const sum = (list) => list.reduce((total, bill) => total + (bill.total || 0), 0);
    const tables = (count) => count + (count === 1 ? " mesa" : " mesas");
    const here = closedToday.filter((bill) => bill.service !== "takeaway");
    const toGo = closedToday.filter((bill) => bill.service === "takeaway");
    const split = el("div", "service-split");
    const part = (label, list, tone) => {
      const figure = el("div", "split split-" + tone);
      figure.append(el("span", "kpi-label", label), el("strong", "", money(sum(list))), el("span", "kpi-hint", tables(list.length)));
      split.append(figure);
    };
    part("Comer en el local", here, "here");
    part("Para llevar", toGo, "togo");
    part("Total de mesas", closedToday, "all");
    const openNow = bills.filter((bill) => bill.status === "open");
    const openToGo = openNow.filter((bill) => bill.service === "takeaway").length;
    kpis.append(
      kpi("En mesa ahora", money(report.open_total || 0), tables(report.open_count || 0) + " · " + (openNow.length - openToGo) + " local · " + openToGo + " para llevar", "live"),
      kpi("Ticket promedio", money(closedToday.length ? Math.round(sum(closedToday) / closedToday.length) : 0), "por cuenta cerrada"),
      kpi("Anuladas", String(report.cancelled_count || 0), "no suman al total", "muted"),
    );
    const refresh = el("button", "back", "Actualizar");
    refresh.type = "button";
    refresh.onclick = () => dayScreen(isToday ? undefined : shown);
    const attend = el("button", "primary", "Atender mesas");
    attend.type = "button";
    const branchName = state.branchName;
    const branchId = state.branchId;
    attend.onclick = () => floor({ branchId, branchName, onBack: () => dayScreen() });
    const actions = el("div", "now-actions");
    // Serving tables only makes sense on the live day.
    if (isToday) actions.append(attend);
    actions.append(refresh);
    // Same three controls as the company view: today, yesterday, any day.
    const picker = el("div", "day-picker");
    const pick = (label, value) => {
      const button = el("button", value === shown ? "active" : "", label);
      button.type = "button";
      button.setAttribute("aria-pressed", value === shown ? "true" : "false");
      button.onclick = () => dayScreen(value === today ? undefined : value);
      picker.append(button);
    };
    pick("Hoy", today);
    pick("Ayer", shiftDay(today, -1));
    const chooser = document.createElement("input");
    chooser.type = "date";
    chooser.max = today;
    chooser.value = shown;
    chooser.setAttribute("aria-label", "Elegir otro día");
    chooser.onchange = () => {
      if (chooser.value) dayScreen(chooser.value === today ? undefined : chooser.value);
    };
    picker.append(chooser);
    box.append(picker, split, kpis, actions);
    const groups = [
      ["open", "Mesas abiertas", "Todavía no se cierran"],
      ["closed", isToday ? "Cerradas hoy" : "Cerradas el " + dayLabel(shown), "Ya registradas como venta"],
      ["cancelled", isToday ? "Anuladas hoy" : "Anuladas el " + dayLabel(shown), "No cuentan en la venta"],
    ];
    for (const [status, title, hint] of groups) {
      const list = bills.filter((bill) => bill.status === status);
      const section = el("section", "now-group " + status);
      const head = el("div", "now-head");
      head.append(el("h2", "", title + " · " + list.length), el("span", "kpi-hint", hint));
      section.append(head);
      if (list.length === 0) section.append(el("p", "empty", emptyHint(status)));
      const grid = el("div", "now-grid");
      for (const bill of list) {
        const tile = el("article", "now-tile " + status);
        const top = el("div", "now-top");
        top.append(el("strong", "now-table", bill.table_label || "Sin mesa"), el("span", "now-total", money(bill.total)));
        const meta = el("div", "now-meta");
        meta.append(el("span", "", bill.waiter));
        if (bill.service === "takeaway" && status !== "closed") meta.append(el("span", "togo", "Para llevar"));
        meta.append(el("span", "", bill.items + (bill.items === 1 ? " producto" : " productos")));
        if (status === "open") {
          const elapsed = el("span", "");
          const prefix = "desde " + (bill.opened_at || "") + " · ";
          elapsed.textContent = prefix + formatElapsed(bill.elapsed_seconds_open_at_query);
          meta.append(elapsed);
          elapsedRows.push({ element: elapsed, baseSeconds: bill.elapsed_seconds_open_at_query, receivedAt, prefix });
        }
        if (status === "closed") {
          meta.append(el("span", "", "cerró " + (bill.closed_at || "")));
          meta.append(el("span", "", "duró " + lasted(bill.duration_minutes)));
          meta.append(el("span", bill.service === "takeaway" ? "service-tag togo-tag" : "service-tag", serviceLabel(bill.service)));
        }
        if (status === "cancelled") meta.append(el("span", "", "abierta " + (bill.opened_at || "")));
        tile.append(top, meta);
        if (status === "closed") {
          tile.append(el("span", "now-op", bill.operation_number ? "Op. " + bill.operation_number : "Sin nº de operación"));
        }
        for (const entry of bill.history || []) {
          const before = entry.operation_number ? "tenía Op. " + entry.operation_number : "sin nº de operación";
          tile.append(el("span", "now-history", "Reabierta " + (entry.reopened_at || "") + " por " + entry.reopened_by + " · " + before));
        }
        const detail = el("div", "now-detail");
        const toggle = el("button", "now-toggle", "Ver lo pedido");
        toggle.type = "button";
        toggle.setAttribute("aria-expanded", "false");
        toggle.onclick = async () => {
          if (detail.childElementCount) {
            detail.replaceChildren();
            toggle.textContent = "Ver lo pedido";
            toggle.setAttribute("aria-expanded", "false");
            return;
          }
          try {
            const full = await api("GET", "/api/v1/bills/" + bill.id);
            detail.replaceChildren();
            if ((full.lines || []).length === 0) detail.append(el("p", "empty", "Todavía no pidió nada."));
            for (const line of full.lines || []) {
              const row = el("div", "now-line");
              const what = el("span", "", line.quantity + " × " + line.name);
              if (line.note) what.append(el("small", "now-note", line.note));
              if (line.ready) what.append(el("small", "now-ready", "listo en cocina"));
              row.append(what, el("span", "price", money(line.quantity * line.unit_amount)));
              detail.append(row);
            }
            toggle.textContent = "Ocultar";
            toggle.setAttribute("aria-expanded", "true");
          } catch (error) {
            detail.replaceChildren(el("p", "error", error.message));
          }
        };
        const historyBox = el("div", "now-detail history");
        const historyButton = el("button", "now-toggle", "Historial");
        historyButton.type = "button";
        historyButton.setAttribute("aria-expanded", "false");
        historyButton.onclick = async () => {
          if (historyBox.childElementCount) {
            historyBox.replaceChildren();
            historyButton.textContent = "Historial";
            historyButton.setAttribute("aria-expanded", "false");
            return;
          }
          try {
            const record = await api("GET", "/api/v1/bills/" + bill.id + "/history");
            historyBox.replaceChildren();
            const summary = el("div", "history-summary");
            summary.append(el("span", "", "Abrió " + (record.opened_at || "") + " · " + record.waiter));
            summary.append(el("span", "", record.closed_at ? "Cerró " + record.closed_at : "Todavía abierta"));
            historyBox.append(summary);
            if ((record.events || []).length === 0) {
              historyBox.append(el("p", "empty", "Sin movimientos registrados (anteriores al registro)."));
            }
            for (const event of record.events || []) {
              const row = el("div", "history-row " + event.action.replace("bill.", ""));
              row.append(
                el("span", "history-at", event.at),
                el("strong", "", event.user),
                el("span", "", ACTION_LABELS[event.action] || event.action),
                el("span", "history-detail", eventDetail(event)),
              );
              historyBox.append(row);
            }
            historyButton.textContent = "Ocultar historial";
            historyButton.setAttribute("aria-expanded", "true");
          } catch (error) {
            historyBox.replaceChildren(el("p", "error", error.message));
          }
        };
        const tools = el("div", "now-tools");
        tools.append(toggle, historyButton);
        if (status === "open") {
          const serve = el("button", "now-serve", "Atender mesa");
          serve.type = "button";
          const branchName = state.branchName;
          const branchId = state.branchId;
          serve.onclick = () => floor({ branchId, branchName, billId: bill.id, onBack: () => dayScreen() });
          tools.prepend(serve);
        }
        tile.append(tools, detail, historyBox);
        if (status === "closed") {
          const reopen = el("button", "back", "Reabrir mesa");
          reopen.type = "button";
          let armed = false;
          reopen.onclick = async () => {
            if (!armed) {
              armed = true;
              reopen.textContent = "¿Seguro? Sale del total del día";
              return;
            }
            try {
              await api("POST", "/api/v1/bills/" + bill.id + "/reopen", {});
              await dayScreen();
            } catch (error) {
              showError(error);
            }
          };
          tile.append(reopen);
        }
        grid.append(tile);
      }
      section.append(grid);
      box.append(section);
    }
    watchElapsed(box, elapsedRows);
    // What sells most, ranked by units, with a bar for the share of each
    // product over the best seller. Only the head of the list is useful here.
    const sold = el("section", "now-group");
    const soldHead = el("div", "now-head");
    soldHead.append(el("h2", "", "Lo que más se vende"), el("span", "kpi-hint", "por unidades"));
    sold.append(soldHead);
    const ranked = [...(report.lines || [])].sort(
      (left, right) => right.quantity - left.quantity || left.name.localeCompare(right.name),
    );
    if (ranked.length === 0) sold.append(el("p", "empty", "Todavía no hay ventas cerradas"));
    const best = ranked.length ? ranked[0].quantity : 0;
    const units = ranked.reduce((sum, line) => sum + line.quantity, 0);
    for (const [index, line] of ranked.slice(0, 8).entries()) {
      const row = el("div", "rank-row");
      const head = el("div", "rank-head");
      head.append(
        el("span", "rank-place", String(index + 1)),
        el("span", "rank-name", line.name),
        el("span", "rank-units", line.quantity + " u"),
        el("span", "price", money(line.amount)),
      );
      const track = el("div", "rank-track");
      const fill = el("div", "rank-fill");
      fill.style.width = (best ? Math.round((line.quantity / best) * 100) : 0) + "%";
      track.append(fill);
      row.append(head, track);
      sold.append(row);
    }
    if (ranked.length > 8) {
      const rest = ranked.slice(8).reduce((sum, line) => sum + line.quantity, 0);
      sold.append(el("p", "kpi-hint", "y " + (ranked.length - 8) + " productos más, " + rest + " unidades"));
    }
    if (units) sold.append(el("p", "kpi-hint", "Total del día: " + units + " unidades en " + ranked.length + " productos"));
    box.append(sold);

    const moves = el("section", "now-group");
    const movesHead = el("div", "now-head");
    const dayName = isToday ? "de hoy" : (shown === shiftDay(today, -1) ? "de ayer" : "del " + dayLabel(shown));
    movesHead.append(el("h2", "", "Movimientos " + dayName), el("span", "kpi-hint", "lo más nuevo arriba"));
    moves.append(movesHead);
    box.append(moves);
    let events = [];
    try {
      events = await api("GET", "/api/v1/branches/" + state.branchId + "/events?date=" + encodeURIComponent(shown));
    } catch (error) {
      moves.append(el("p", "error", error.message));
      return;
    }
    const labels = ACTION_LABELS;
    const waiters = [...new Set(events.map((event) => event.waiter))].sort();
    const filters = el("div", "categories");
    const list = el("div", "moves");
    let chosen = "";
    const renderMoves = () => {
      filters.replaceChildren();
      for (const name of ["", ...waiters]) {
        const chip = el("button", name === chosen ? "active" : "", name || "Todos");
        chip.type = "button";
        chip.onclick = () => {
          chosen = name;
          renderMoves();
        };
        filters.append(chip);
      }
      list.replaceChildren();
      const visible = events.filter((event) => !chosen || event.waiter === chosen);
      if (visible.length === 0) list.append(el("p", "empty", isToday ? "Todavía no hay movimientos hoy." : "Ese día no hubo movimientos."));
      for (const event of visible) {
        const row = el("p", "move " + event.action.replace("bill.", ""));
        row.append(
          el("span", "move-time", (event.at || "").slice(0, 5)),
          el("strong", "move-who", event.waiter),
          el("span", "move-what", labels[event.action] || event.action),
          el("span", "move-table", event.table_label || "Sin mesa"),
          el("span", "move-detail", eventDetail(event)),
        );
        list.append(row);
      }
    };
    moves.append(filters, list);
    renderMoves();
  }
}

function branchScreen(branches) {
  screen("Sucursal", `<div class="stack" id="branches"></div>`, {
    back: async () => {
      await api("POST", "/api/v1/auth/logout", {});
      loginScreen();
    },
    backLabel: "Salir",
  });
  const list = document.querySelector("#branches");
  for (const branch of branches) {
    const button = document.createElement("button");
    button.className = "primary";
    button.textContent = branch.name;
    button.onclick = async () => {
      await api("POST", "/api/v1/me/active-branch", { branch_id: branch.branch_id });
      start();
    };
    list.append(button);
  }
}

// An icon for each menu family, matched by keyword over its free-text name.
// Accents are stripped before matching, so "Café" and "Cafe" land on the same row.
const CATEGORY_ICONS = [
  [["hamburgues", "burger"], "\u{1F354}"],
  [["completo", "hotdog", "hot dog", "vienes"], "\u{1F32D}"],
  [["papa", "frita"], "\u{1F35F}"],
  [["bebida", "refresco", "gaseosa", "jugo", "agua"], "\u{1F964}"],
  [["empanada"], "\u{1F95F}"],
  [["pizza"], "\u{1F355}"],
  [["sandwich", "sanguche", "churrasco", "barros", "lomito", "ave "], "\u{1F96A}"],
  [["ensalada", "vegetarian", "vegana"], "\u{1F957}"],
  [["postre", "torta", "kuchen", "dulce"], "\u{1F370}"],
  [["helado"], "\u{1F366}"],
  [["cafe", "infusion", "cafeteria"], "☕"],
  [["cerveza", "schop", "chop"], "\u{1F37A}"],
  [["vino", "trago", "coctel", "cocktail", "pisco", "bar"], "\u{1F377}"],
  [["carne", "parrilla", "asado", "lomo"], "\u{1F969}"],
  [["pollo", "alitas"], "\u{1F357}"],
  [["pescado", "marisco", "ceviche"], "\u{1F41F}"],
  [["sopa", "cazuela", "caldo"], "\u{1F372}"],
  [["desayuno", "huevo", "once"], "\u{1F373}"],
];

function categoryIcon(name) {
  const plain = String(name || "")
    .toLowerCase()
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "");
  for (const [keys, icon] of CATEGORY_ICONS) {
    if (keys.some((key) => plain.includes(key))) return icon;
  }
  return "\u{1F37D}️";
}

// The branch the waiter is connected to, empty when there is no context yet.
function waiterBranch(me) {
  return (me.context && me.context.branch_name) || "";
}

// Whether a product reaches the kitchen. Drinks are settled on the spot, so
// they carry no extras and no comanda.
function needsKitchen(item) {
  return !DRINK_CATEGORIES.has((item.category || "").toLowerCase());
}
const DRINK_CATEGORIES = new Set(["bebidas"]);

// A short, quiet confirmation of something that already happened. It never
// asks for a tap and never covers the controls.
let toastTimer = null;
function toast(message) {
  let node = document.querySelector("#toast");
  if (!node) {
    node = document.createElement("div");
    node.id = "toast";
    node.className = "toast";
    node.setAttribute("role", "status");
    document.body.append(node);
  }
  node.textContent = message;
  node.classList.add("on");
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => node.classList.remove("on"), 1400);
}

// Food already announced with a sound, kept while the page lives so moving
// between screens does not ring twice for the same plate.
const announced = new Set();
let audio = null;
// Browsers only allow sound after a touch, so the first one prepares it.
document.addEventListener("pointerdown", () => {
  const Audio = window.AudioContext || window.webkitAudioContext;
  if (!Audio) return;
  audio = audio || new Audio();
  if (audio.state === "suspended") audio.resume().catch(() => {});
});
function chime() {
  if (!audio || audio.state !== "running") return;
  [880, 1175].forEach((pitch, index) => {
    const start = audio.currentTime + index * 0.18;
    const tone = audio.createOscillator();
    const volume = audio.createGain();
    tone.frequency.value = pitch;
    volume.gain.setValueAtTime(0.35, start);
    volume.gain.exponentialRampToValueAtTime(0.001, start + 0.35);
    tone.connect(volume).connect(audio.destination);
    tone.start(start);
    tone.stop(start + 0.36);
  });
}

// The waiter screen. With options.branchId it runs for the admin: every open
// table of that branch (with its waiter), that branch's menu, and no Día panel.
async function floor(options = {}) {
  const adminMode = Boolean(options.branchId);
  const branchQuery = adminMode ? "?branch_id=" + encodeURIComponent(options.branchId) : "";
  const catalog = await api("GET", "/api/v1/catalog" + branchQuery);
  let bill = { status: "none", lines: [], total: 0 };
  // The line whose big controls are open, kept by id across the 5-second refresh.
  let openLine = null;
  screen("Cuenta", `
    <section class="pickup" id="pickup" aria-live="polite" hidden>
      <h2>Listo para retirar</h2>
      <ul id="pickup-list"></ul>
    </section>
    <div class="sell">
      <div class="catalog-side">
        <section class="zone tables-zone">
          <header class="zone-head"><h2>Mesas</h2><span>por orden de llegada</span></header>
          <div class="open-bills" id="open-bills"></div>
          <form class="new-table" id="new-table-form">
            <input id="table" maxlength="40" autocomplete="off" placeholder="Nombre de la mesa, ej. Mesa 5">
            <button class="primary" type="submit">Abrir mesa</button>
            <button type="button" id="new-table-cancel">Cancelar</button>
            <div class="service-pick" id="new-service" role="group" aria-label="Para comer aquí o para llevar"><button type="button" data-service="dine_in">Comer aquí</button><button type="button" data-service="takeaway">Para llevar</button></div>
          </form>
          <p class="flash" id="flash"></p>
        </section>
        <p class="menu-hint" id="menu-hint">Elegí una mesa o abrí una nueva para ver la carta.</p>
        <section class="zone menu-zone">
          <header class="zone-head"><h2>Carta</h2></header>
          <div class="categories" id="categories"></div>
          <div class="builder" id="builder"></div>
          <div class="products" id="products"></div>
        </section>
      </div>
      <section class="ticket">
        <div class="table-now" id="table-now">
          <span class="kpi-label">Mesa</span>
          <strong id="table-label">Sin mesa</strong>
        </div>
        <div class="service-pick" id="ticket-service" role="group" aria-label="Para comer aquí o para llevar"><button type="button" data-service="dine_in">Comer aquí</button><button type="button" data-service="takeaway">Para llevar</button></div>
        <div id="lines"></div>
        <div class="ticket-total">
          <span class="kpi-label">Total a pagar</span>
          <strong id="total"></strong>
        </div>
        <button id="send" type="button" disabled hidden>Enviar a cocina</button>
        <button class="primary" id="close" type="button">Cerrar cuenta</button>
        <label class="quiet-field">Nota extra<input id="line-note" maxlength="80" autocomplete="off" placeholder="Opcional"></label>
        <div class="quiet">
          <button id="cancel" type="button">Anular mesa</button>
          <button id="day" type="button">Día</button>
        </div>
        <p class="error"></p>
        <div id="day-total" class="day-panel"></div>
      </section>
    </div>
    <div class="modal" id="extras-modal" role="dialog" aria-modal="true" aria-labelledby="extras-title">
      <div class="modal-box">
        <h2 id="extras-title"></h2>
        <div class="products" id="extras-list"></div>
        <button type="button" id="extras-back">Volver</button>
      </div>
    </div>
    <div class="modal" id="close-modal" role="dialog" aria-modal="true" aria-labelledby="close-title">
      <div class="modal-box">
        <h2 id="close-title"></h2>
        <p class="total" id="close-amount"></p>
        <label>Nº de operación (opcional)<input id="operation" inputmode="numeric" maxlength="20" autocomplete="off" placeholder="El de la máquina, si lo tenés"></label>
        <p class="modal-error" id="close-error"></p>
        <div class="modal-actions" id="draft-actions" hidden>
          <button class="primary" type="button" id="close-send">Enviar a cocina</button>
          <button type="button" id="close-remove">Sacarlos de la cuenta</button>
        </div>
        <div class="modal-actions">
          <button type="button" id="close-back">Volver</button>
          <button class="primary" type="button" id="close-ok">OK, cerrar</button>
        </div>
      </div>
    </div>`, adminMode ? {
    panelClass: "selling",
    back: options.onBack,
    backLabel: "Volver",
    eyebrow: "Administrador",
    branch: options.branchName || "",
  } : {
    panelClass: "selling",
    back: async () => {
      await api("POST", "/api/v1/auth/logout", {});
      loginScreen();
    },
    backLabel: "Salir",
    eyebrow: options.username || "",
    branch: waiterBranch(options),
  });
  if (adminMode) document.querySelector("#day").hidden = true;
  const groups = new Map();
  for (const item of catalog) {
    const name = item.category || "Otros";
    if (!groups.has(name)) groups.set(name, { sort: item.category_sort ?? 99, items: [] });
    groups.get(name).items.push(item);
  }
  let categoryNames = [...groups.keys()].sort((left, right) => groups.get(left).sort - groups.get(right).sort || left.localeCompare(right));
  // An extra belongs to a plate, so it is not offered on its own in the menu:
  // it is added from the plate already on the bill.
  const extraCategories = new Set(catalog.filter((item) => item.is_extra).map((item) => item.category || "Otros"));
  categoryNames = categoryNames.filter((name) => !extraCategories.has(name));
  let selected = categoryNames[0] || "";
  const categoryBar = document.querySelector("#categories");
  function renderProducts() {
    const products = document.querySelector("#products");
    products.replaceChildren();
    for (const item of (groups.get(selected) || { items: [] }).items) {
      const button = document.createElement("button");
      const name = document.createElement("span");
      name.textContent = item.name;
      const amount = document.createElement("span");
      amount.className = "amount";
      amount.textContent = money(item.amount);
      button.append(name, amount);
      button.onclick = () => {
        if (!hasTable()) {
          askForTable();
          return;
        }
        openBuilder(item, button);
      };
      products.append(button);
    }
  }
  function splitList(value) {
    return String(value || "").split("|").map((part) => part.trim()).filter(Boolean);
  }
  function closeBuilder() {
    const builder = document.querySelector("#builder");
    if (!builder) return;
    builder.classList.remove("open");
    builder.replaceChildren();
    document.querySelectorAll(".products button.picked").forEach((node) => node.classList.remove("picked"));
    const note = document.querySelector("#line-note");
    if (note) note.value = "";
  }
  function openBuilder(item, button, editing) {
    const removables = splitList(item.removables);
    const choices = splitList(item.choices);
    // The extras this plate may carry. A plate that goes to the kitchen can be
    // completed; a drink or an extra itself cannot.
    const menuExtras = item.is_extra || !needsKitchen(item) ? [] : catalog.filter((entry) => entry.is_extra);
    const wantedExtras = new Set();
    const current = editing ? String(editing.note || "").split(",").map((part) => part.trim()).filter(Boolean) : [];
    if (!editing && removables.length === 0 && choices.length === 0 && !menuExtras.length) {
      closeBuilder();
      addProduct(item, "");
      return;
    }
    document.querySelectorAll(".products button").forEach((node) => node.classList.remove("picked"));
    if (button) button.classList.add("picked");
    const builder = document.querySelector("#builder");
    builder.classList.add("open");
    builder.replaceChildren();
    const title = document.createElement("strong");
    title.textContent = editing ? "Corregir " + item.name : item.name;
    builder.append(title);
    if (item.description) {
      const about = document.createElement("p");
      about.className = "builder-about";
      about.textContent = item.description;
      builder.append(about);
    }
    let chosen = choices.find((choice) => current.includes(choice)) || choices[0] || "";
    for (const choice of choices) {
      const chip = document.createElement("button");
      chip.type = "button";
      chip.className = "chip" + (choice === chosen ? " on" : "");
      chip.textContent = choice;
      chip.onclick = () => {
        chosen = choice;
        builder.querySelectorAll("button.chip").forEach((node) => {
          if (choices.includes(node.textContent)) node.classList.toggle("on", node.textContent === chosen);
        });
      };
      builder.append(chip);
    }
    const removed = new Set(removables.filter((ingredient) => current.includes("Sin " + ingredient)));
    const note = document.querySelector("#line-note");
    if (editing) {
      const known = new Set([...choices, ...removables.map((ingredient) => "Sin " + ingredient)]);
      note.value = current.filter((part) => !known.has(part)).join(", ");
    }
    for (const ingredient of removables) {
      const chip = document.createElement("button");
      chip.type = "button";
      chip.className = "chip" + (removed.has(ingredient) ? " on" : "");
      chip.textContent = "Sin " + ingredient;
      chip.onclick = () => {
        if (removed.has(ingredient)) removed.delete(ingredient);
        else removed.add(ingredient);
        chip.classList.toggle("on");
      };
      builder.append(chip);
    }
    // Extras read apart from the "Sin ..." chips: those take away, these add.
    if (!editing && menuExtras.length) {
      const strip = document.createElement("div");
      strip.className = "builder-extras";
      const label = document.createElement("span");
      label.className = "kpi-label";
      label.textContent = "Extras";
      strip.append(label);
      for (const extra of menuExtras) {
        const chip = document.createElement("button");
        chip.type = "button";
        chip.className = "chip extra-chip";
        chip.textContent = "+ " + extra.name;
        chip.onclick = () => {
          if (wantedExtras.has(extra)) wantedExtras.delete(extra);
          else wantedExtras.add(extra);
          chip.classList.toggle("on");
        };
        strip.append(chip);
      }
      builder.append(strip);
    }
    const add = document.createElement("button");
    add.type = "button";
    add.className = "add";
    add.textContent = editing ? "Guardar cambios" : "Agregar";
    add.onclick = async () => {
      const parts = [];
      if (chosen) parts.push(chosen);
      for (const ingredient of removables) if (removed.has(ingredient)) parts.push("Sin " + ingredient);
      const typed = note.value.trim();
      if (typed) parts.push(typed);
      if (editing) {
        closeBuilder();
        try {
          bill = await api("POST", "/api/v1/bills/" + bill.id + "/lines/" + editing.id + "/note", { note: parts.join(", ") });
          renderBill();
          await renderOpen();
          flash(item.name + " corregido.");
        } catch (error) {
          showError(error);
        }
        return;
      }
      const written = parts.join(", ");
      const chosenExtras = [...wantedExtras];
      closeBuilder();
      const plate = await addProduct(item, written);
      if (!plate) return;
      for (const extra of chosenExtras) {
        try {
          await api("POST", "/api/v1/bills/" + bill.id + "/lines", {
            product_id: extra.id,
            quantity: 1,
            parent_line_id: plate.id,
          });
        } catch (error) {
          showError(error);
          break;
        }
      }
      if (chosenExtras.length) {
        bill = await api("GET", "/api/v1/bills/" + bill.id);
        renderBill();
        await renderOpen();
      }
    };
    builder.append(add);
    if (editing) {
      const cancel = document.createElement("button");
      cancel.type = "button";
      cancel.className = "chip";
      cancel.textContent = "Cancelar";
      cancel.onclick = closeBuilder;
      builder.append(cancel);
      builder.scrollIntoView({ behavior: "smooth", block: "nearest" });
    }
  }
  // Adds one product and answers with the line it became, so an extra can hang
  // from it. Null means nothing was added.
  async function addProduct(item, note) {
    if (!hasTable()) {
      askForTable();
      return null;
    }
    try {
      await api("POST", `/api/v1/bills/${bill.id}/lines`, { product_id: item.id, quantity: 1, note });
      // A product added with one tap answers for itself, or the waiter taps
      // twice wondering whether the first one landed.
      toast("+ " + item.name);
      document.querySelector("#line-note").value = "";
      bill = await api("GET", `/api/v1/bills/${bill.id}`);
      renderBill();
      await renderOpen();
      return (bill.lines || []).find(
        (line) => line.product_id === item.id && (line.note || "") === (note || "") && !line.parent_line_id,
      ) || null;
    } catch (error) {
      showError(error);
      return null;
    }
  }
  function renderCategories() {
    categoryBar.replaceChildren();
    for (const name of categoryNames) {
      const button = document.createElement("button");
      button.type = "button";
      // Icon and name are separate text nodes: the family name is data and is
      // never interpolated into markup.
      const icon = document.createElement("span");
      icon.className = "cat-icon";
      icon.setAttribute("aria-hidden", "true");
      icon.textContent = categoryIcon(name);
      const label = document.createElement("span");
      label.className = "cat-name";
      label.textContent = name;
      button.append(icon, label);
      if (name === selected) button.className = "active";
      button.onclick = () => {
        selected = name;
        closeBuilder();
        renderCategories();
        renderProducts();
      };
      categoryBar.append(button);
    }
  }
  renderCategories();
  renderProducts();
  if (catalog.length === 0) {
    const notice = "Todavía no hay carta con precios. Pedile al administrador que cargue los productos.";
    document.querySelector("#menu-hint").textContent = notice;
    const empty = document.createElement("p");
    empty.className = "empty menu-empty";
    empty.textContent = notice;
    document.querySelector("#products").replaceChildren(empty);
  }
  // The same product can sit in several rows: what the kitchen has and what is
  // still a draft. The server reads a quantity as the total of all of them.
  function productTotal(line) {
    if (!line.needs_kitchen) return line.quantity;
    return (bill.lines || []).filter((entry) => entry.product_id === line.product_id
      && entry.unit_amount === line.unit_amount
      && entry.note === line.note
      && entry.needs_kitchen === line.needs_kitchen)
      .reduce((sum, entry) => sum + entry.quantity, 0);
  }
  const extrasModal = document.querySelector("#extras-modal");
  document.querySelector("#extras-back").onclick = () => extrasModal.classList.remove("open");
  extrasModal.onclick = (event) => {
    if (event.target === extrasModal) extrasModal.classList.remove("open");
  };

  // The extras of the menu, offered for one plate of the bill.
  function extrasFor(plate) {
    const box = document.querySelector("#extras-modal");
    const list = document.querySelector("#extras-list");
    document.querySelector("#extras-title").textContent = "Extra para " + plate.name;
    list.replaceChildren();
    for (const item of catalog.filter((entry) => entry.is_extra)) {
      const button = document.createElement("button");
      button.type = "button";
      const name = document.createElement("span");
      name.textContent = item.name;
      const amount = document.createElement("span");
      amount.className = "amount";
      amount.textContent = money(item.amount);
      button.append(name, amount);
      button.onclick = async () => {
        button.disabled = true;
        try {
          await api("POST", "/api/v1/bills/" + bill.id + "/lines", {
            product_id: item.id,
            quantity: 1,
            parent_line_id: plate.id,
          });
          bill = await api("GET", "/api/v1/bills/" + bill.id);
          box.classList.remove("open");
          renderBill();
          await renderOpen();
        } catch (error) {
          button.disabled = false;
          showError(error);
        }
      };
      list.append(button);
    }
    box.classList.add("open");
  }

  function renderBill() {
    const lines = document.querySelector("#lines");
    lines.replaceChildren();
    for (const line of bill.lines || []) {
      // Extras are drawn inside their plate, right below it.
      if (line.is_extra) continue;
      const row = document.createElement("article");
      // At rest a line is one compact row. Touching it opens the big controls
      // for that line only, so the ticket stays short while nobody edits.
      const openHere = line.id === openLine;
      row.className = openHere ? "line open" : "line";
      if (line.sent === false) row.classList.add("draft");
      row.onclick = () => {
        openLine = openHere ? null : line.id;
        renderBill();
      };
      const count = document.createElement("span");
      count.className = "line-count";
      count.textContent = "×" + line.quantity;
      const body = document.createElement("div");
      const title = document.createElement("strong");
      title.textContent = line.name + (line.ready ? " · listo" : "");
      body.append(title);
      if (line.sent === false) {
        const draft = document.createElement("small");
        draft.className = "draft-label";
        draft.textContent = "sin enviar";
        body.append(draft);
      }
      if (line.note) {
        const cuts = document.createElement("div");
        cuts.className = "cuts";
        for (const part of line.note.split(",")) {
          const chip = document.createElement("span");
          chip.textContent = part.trim();
          cuts.append(chip);
        }
        body.append(cuts);
      }
      const value = document.createElement("span");
      value.className = "price";
      value.textContent = money(line.quantity * line.unit_amount);
      const total = productTotal(line);
      const stepper = document.createElement("div");
      stepper.className = "stepper";
      // Acting on the controls must never fold the line back.
      stepper.onclick = (event) => event.stopPropagation();
      const less = document.createElement("button");
      less.type = "button";
      less.className = "less";
      less.textContent = "−";
      less.setAttribute("aria-label", "Uno menos");
      less.onclick = () => setQuantity(line, total - 1);
      const qty = document.createElement("button");
      qty.type = "button";
      qty.className = "qty";
      qty.textContent = total === line.quantity ? String(total) : total + " en total";
      qty.setAttribute("aria-label", "Escribir cantidad total");
      qty.onclick = () => {
        editingQuantity = true;
        const input = document.createElement("input");
        input.type = "number";
        input.inputMode = "numeric";
        input.min = "0";
        input.max = "99";
        input.className = "qty-input";
        input.value = String(total);
        let done = false;
        const commit = () => {
          if (done) return;
          done = true;
          editingQuantity = false;
          const wanted = Number.parseInt(input.value, 10);
          if (Number.isNaN(wanted) || wanted === total) {
            renderBill();
            return;
          }
          setQuantity(line, wanted);
        };
        input.onkeydown = (event) => {
          if (event.key === "Enter") commit();
          if (event.key === "Escape") {
            done = true;
            editingQuantity = false;
            renderBill();
          }
        };
        input.onblur = commit;
        qty.replaceWith(input);
        input.focus();
        input.select();
      };
      const more = document.createElement("button");
      more.type = "button";
      more.className = "less";
      more.textContent = "+";
      more.setAttribute("aria-label", "Uno más");
      more.onclick = () => setQuantity(line, total + 1);
      stepper.append(less, qty, more);
      const product = catalog.find((entry) => entry.id === line.product_id);
      if (product && (splitList(product.removables).length || splitList(product.choices).length)) {
        const edit = document.createElement("button");
        edit.type = "button";
        edit.className = "line-edit";
        edit.textContent = "Editar";
        edit.onclick = () => openBuilder(product, null, line);
        stepper.prepend(edit);
      }
      const head = document.createElement("div");
      head.className = "line-head";
      head.append(count, body, value);
      row.append(head);
      // What hangs from this plate, and the way to add more.
      const mine = (bill.lines || []).filter((entry) => entry.parent_line_id === line.id);
      if (mine.length) {
        const box = document.createElement("div");
        box.className = "line-extras";
        for (const extra of mine) {
          const item = document.createElement("div");
          const label = document.createElement("span");
          label.textContent = "+ " + (extra.quantity > 1 ? extra.quantity + " × " : "") + extra.name;
          const cost = document.createElement("span");
          cost.className = "price";
          cost.textContent = money(extra.quantity * extra.unit_amount);
          const drop = document.createElement("button");
          drop.type = "button";
          drop.className = "drop";
          drop.textContent = "×";
          drop.setAttribute("aria-label", "Sacar " + extra.name);
          drop.onclick = (event) => {
            event.stopPropagation();
            setQuantity(extra, 0);
          };
          item.append(label, cost);
          if (bill.status === "open") item.append(drop);
          box.append(item);
        }
        row.append(box);
      }
      if (openHere && bill.status === "open" && extraCategories.size) {
        const addExtra = document.createElement("button");
        addExtra.type = "button";
        addExtra.className = "add-extra";
        addExtra.textContent = "Agregar extra";
        addExtra.onclick = (event) => {
          event.stopPropagation();
          extrasFor(line);
        };
        row.append(addExtra);
      }
      if (openHere) row.append(stepper);
      lines.append(row);
    }
    document.querySelector("#total").textContent = money(bill.total || 0);
    const open = hasTable();
    document.querySelector("#table-label").textContent = open ? (bill.table_label || "Sin nombre") : "Sin mesa";
    document.querySelector("#table-now").classList.toggle("empty-table", !open);
    document.querySelector("#products").classList.toggle("locked", !open);
    document.querySelector(".catalog-side").classList.toggle("no-table", !open);
    ticketService.hidden = !open;
    if (open) paintService(ticketService, bill.service || "dine_in");
    const draftCount = (bill.lines || []).filter((line) => line.sent === false)
      .reduce((sum, line) => sum + line.quantity, 0);
    // The loud button is always the one the waiter can actually use. While a
    // product has not reached the kitchen, sending is the next step and closing
    // is refused anyway, so they swap places instead of competing.
    const send = document.querySelector("#send");
    const close = document.querySelector("#close");
    const pending = open && draftCount > 0;
    send.textContent = pending ? "Enviar a cocina (" + draftCount + ")" : "Enviar a cocina";
    send.disabled = !pending;
    send.hidden = !pending;
    send.classList.toggle("primary", pending);
    close.classList.toggle("primary", !pending);
    close.disabled = !open;
    document.querySelector("#cancel").disabled = !open;
    if (open && (bill.lines || []).length === 0) {
      const hint = document.createElement("p");
      hint.className = "empty";
      hint.textContent = "Mesa abierta. Tocá los productos para agregarlos.";
      lines.append(hint);
    }
    if (!open) {
      const hint = document.createElement("p");
      hint.className = "empty";
      hint.textContent = "Elegí una mesa arriba o abrí una nueva.";
      lines.append(hint);
    }
  }
  // The 5-second refresh must not wipe a quantity the waiter is typing.
  let editingQuantity = false;
  async function setQuantity(line, quantity) {
    if (!hasTable()) return;
    try {
      bill = await api("POST", "/api/v1/bills/" + bill.id + "/lines/" + line.id + "/quantity", { quantity: Math.max(0, Math.min(99, quantity)) });
      renderBill();
      await renderOpen();
    } catch (error) {
      showError(error);
      renderBill();
    }
  }
  function hasTable() {
    return Boolean(bill && bill.id && bill.status === "open");
  }
  function flash(text) {
    document.querySelector("#flash").textContent = text;
  }
  function askForTable() {
    flash("Primero elegí o abrí una mesa.");
    const strip = document.querySelector("#open-bills");
    strip.classList.remove("nudge");
    void strip.offsetWidth;
    strip.classList.add("nudge");
  }
  let newService = "dine_in";
  let suggested = "";
  let freeNames = {};
  // Fills the name in, unless the waiter already typed something else.
  function suggestName() {
    const field = document.querySelector("#table");
    if (!field) return;
    if (field.value.trim() !== suggested) return;
    suggested = freeNames[newService] || "";
    field.value = suggested;
    field.select();
  }
  function paintService(group, value) {
    for (const button of group.querySelectorAll("button")) {
      const on = button.dataset.service === value;
      button.classList.toggle("on", on);
      button.setAttribute("aria-pressed", on ? "true" : "false");
    }
  }
  const newServiceGroup = document.querySelector("#new-service");
  for (const button of newServiceGroup.querySelectorAll("button")) {
    button.onclick = () => {
      newService = button.dataset.service;
      paintService(newServiceGroup, newService);
      suggestName();
    };
  }
  const ticketService = document.querySelector("#ticket-service");
  for (const button of ticketService.querySelectorAll("button")) {
    button.onclick = async () => {
      if (!hasTable() || bill.service === button.dataset.service) return;
      try {
        bill = await api("POST", "/api/v1/bills/" + bill.id + "/service", { service: button.dataset.service });
        renderBill();
        await renderOpen();
      } catch (error) {
        showError(error);
      }
    };
  }
  function showTableForm(show) {
    const form = document.querySelector("#new-table-form");
    form.classList.toggle("open", show);
    document.querySelector(".catalog-side").classList.toggle("choosing", show);
    if (show) {
      closeBuilder();
      hideDay();
      bill = { status: "none", lines: [], total: 0 };
      renderBill();
      flash("Usá el nombre sugerido o escribí otro, y tocá Abrir mesa.");
      renderOpen().catch(showError);
      newService = "dine_in";
      paintService(newServiceGroup, newService);
      const input = document.querySelector("#table");
      input.value = "";
      suggested = "";
      freeNames = {};
      input.focus();
      // Without a suggestion the name is simply typed by hand.
      api("GET", "/api/v1/bills/suggested-names" + branchQuery)
        .then((names) => {
          freeNames = names;
          suggestName();
        })
        .catch(() => {});
    } else {
      flash("");
    }
  }
  const refreshTimer = setInterval(async () => {
    if (!document.querySelector("#table-now")) {
      clearInterval(refreshTimer);
      return;
    }
    if (!bill.id || bill.status !== "open" || editingQuantity) return;
    try {
      bill = await api("GET", "/api/v1/bills/" + bill.id);
      renderBill();
    } catch (_error) {
      /* the next tap shows the error */
    }
  }, 5000);
  const pickup = document.querySelector("#pickup");
  let pickupAsk = 0;
  async function renderPickup() {
    // The notice belongs to the waiter who serves the table.
    if (adminMode) return;
    // An answer asked before "Entregado" must not bring the plate back.
    const ask = ++pickupAsk;
    let waiting;
    try {
      waiting = await api("GET", "/api/v1/bills/ready");
    } catch (_error) {
      return;
    }
    if (ask !== pickupAsk || !pickup.isConnected) return;
    let fresh = false;
    const list = document.querySelector("#pickup-list");
    list.replaceChildren();
    for (const item of waiting) {
      for (const line of item.lines) {
        if (announced.has(line.id)) continue;
        announced.add(line.id);
        fresh = true;
      }
      const row = document.createElement("li");
      const table = document.createElement("strong");
      table.textContent = item.table_label || "Mesa";
      const what = document.createElement("span");
      // The same product with different notes is one thing to carry.
      const amounts = new Map();
      for (const line of item.lines) amounts.set(line.name, (amounts.get(line.name) || 0) + line.quantity);
      what.textContent = [...amounts].map(([name, quantity]) => quantity + " " + name).join(", ");
      const done = document.createElement("button");
      done.type = "button";
      done.textContent = "Entregado";
      done.setAttribute("aria-label", "Entregado " + table.textContent);
      done.onclick = async () => {
        done.disabled = true;
        try {
          await api("POST", "/api/v1/bills/" + item.bill_id + "/delivered", {
            line_ids: item.lines.map((line) => line.id),
          });
          // The same line can be corrected, cooked and announced again.
          for (const line of item.lines) announced.delete(line.id);
          await renderPickup();
        } catch (error) {
          done.disabled = false;
          showError(error);
        }
      };
      row.append(table, what, done);
      list.append(row);
    }
    pickup.hidden = waiting.length === 0;
    if (fresh) chime();
  }
  const pickupTimer = setInterval(() => {
    if (pickup.isConnected) renderPickup();
    else clearInterval(pickupTimer);
  }, 5000);
  renderPickup();
  let openTables = [];
  // How long is too long belongs to the branch; ninety until it says otherwise.
  let lateMinutes = 90;
  api("GET", "/api/v1/branch-settings" + branchQuery)
    .then((settings) => {
      lateMinutes = Number(settings.late_minutes) || 90;
    })
    .catch(() => {});
  async function renderOpen() {
    const tables = await api("GET", "/api/v1/bills/open" + branchQuery);
    const receivedAt = performance.now();
    const list = document.querySelector("#open-bills");
    if (!list || !list.isConnected) return;
    openTables = tables;
    const elapsedRows = [];
    list.replaceChildren();
    const add = document.createElement("button");
    add.type = "button";
    add.className = "add-table";
    add.textContent = "+ Nueva mesa";
    add.onclick = () => showTableForm(true);
    list.append(add);
    // Arrival number: the counter is 0, every other table counts 1, 2, 3...
    // in the order it arrived (the server already sends them that way).
    let arrival = 0;
    for (const item of openTables) {
      const isCounter = (item.table_label || "").trim().toLowerCase() === "mostrador";
      const number = isCounter ? 0 : ++arrival;
      const button = document.createElement("button");
      button.type = "button";
      const chipName = document.createElement("strong");
      chipName.textContent = item.table_label || "Mesa";
      const chipTotal = document.createElement("span");
      chipTotal.textContent = money(item.total);
      const chipWait = document.createElement("small");
      chipWait.textContent = waitLabel(item.minutes_open);
      const chipElapsed = document.createElement("small");
      chipElapsed.className = "elapsed";
      chipElapsed.textContent = formatElapsed(item.elapsed_seconds_open_at_query);
      elapsedRows.push({ element: chipElapsed, baseSeconds: item.elapsed_seconds_open_at_query, receivedAt, prefix: "" });
      // A table open for more than 90 minutes gets a warning band on top.
      if ((Number(item.minutes_open) || 0) >= lateMinutes) {
        button.classList.add("late");
        const late = document.createElement("span");
        late.className = "late-flag";
        late.setAttribute("role", "img");
        late.setAttribute("aria-label", "Lleva mucho tiempo abierta");
        late.title = "Lleva más de una hora y media sin cerrarse";
        button.append(late);
      }
      // Food the kitchen has not seen yet: one dot, nothing else.
      if (item.unsent) {
        const dot = document.createElement("span");
        dot.className = "unsent-dot";
        dot.setAttribute("role", "img");
        dot.setAttribute("aria-label", "Tiene productos sin enviar a la cocina");
        button.append(dot);
      }
      const badge = document.createElement("span");
      badge.className = "arrival";
      badge.textContent = String(number);
      badge.setAttribute("aria-label", isCounter ? "Mostrador" : "Llegó en el lugar " + number);
      button.prepend(badge);
      button.append(chipName, chipTotal, chipWait, chipElapsed);
      if (adminMode && item.waiter) {
        const owner = document.createElement("small");
        owner.className = "chip-owner";
        owner.textContent = "de " + item.waiter;
        button.append(owner);
      }
      if (item.service === "takeaway") {
        const togo = document.createElement("em");
        togo.className = "togo";
        togo.textContent = "Para llevar";
        button.append(togo);
      }
      if (hasTable() && item.id === bill.id) button.classList.add("active");
      button.onclick = async () => {
        try {
          closeBuilder();
          bill = await api("GET", "/api/v1/bills/" + item.id);
          showTableForm(false);
          hideDay();
          renderBill();
          await renderOpen();
        } catch (error) {
          showError(error);
        }
      };
      list.append(button);
    }
    watchElapsed(list, elapsedRows);
  }
  document.querySelector("#new-table-cancel").onclick = () => {
    showTableForm(false);
    flash("Elegí una mesa o abrí una nueva.");
  };
  document.querySelector("#new-table-form").onsubmit = async (event) => {
    event.preventDefault();
    const name = document.querySelector("#table").value.trim();
    if (!name) {
      flash("Escribí el nombre de la mesa.");
      return;
    }
    try {
      closeBuilder();
      const same = openTables.find((item) => (item.table_label || "").trim().toLowerCase() === name.toLowerCase());
      if (same) {
        bill = await api("GET", "/api/v1/bills/" + same.id);
        showTableForm(false);
        flash(name + " ya estaba abierta. Seguimos en esa mesa.");
      } else {
        const created = await api("POST", "/api/v1/bills", adminMode
          ? { table_label: name, service: newService, branch_id: options.branchId }
          : { table_label: name, service: newService });
        bill = await api("GET", "/api/v1/bills/" + created.id);
        showTableForm(false);
      }
      renderBill();
      await renderOpen();
    } catch (error) {
      showError(error);
    }
  };
  renderBill();
  await renderOpen();
  if (options.billId) {
    try {
      bill = await api("GET", "/api/v1/bills/" + options.billId);
      renderBill();
      await renderOpen();
    } catch (error) {
      showError(error);
    }
  }
  const closeModal = document.querySelector("#close-modal");
  const draftActions = document.querySelector("#draft-actions");
  async function sendDraft() {
    const result = await api("POST", `/api/v1/bills/${bill.id}/send`);
    bill = await api("GET", `/api/v1/bills/${bill.id}`);
    renderBill();
    showOk("La ronda " + result.round + " fue enviada a la cocina.");
  }
  document.querySelector("#send").onclick = async () => {
    if (!hasTable()) return;
    const send = document.querySelector("#send");
    send.disabled = true;
    try {
      await sendDraft();
    } catch (error) {
      showError(error);
      renderBill();
    }
  };
  function hideClose() {
    closeModal.classList.remove("open");
    draftActions.hidden = true;
    document.querySelector("#close-error").textContent = "";
  }
  document.querySelector("#close").onclick = () => {
    if (!bill.id || bill.status === "closed" || !hasTable()) return;
    closeBuilder();
    document.querySelector("#close-title").textContent = "¿Cerrar " + (bill.table_label || "la mesa") + "?";
    document.querySelector("#close-amount").textContent = money(bill.total || 0);
    document.querySelector("#close-error").textContent = "";
    draftActions.hidden = true;
    const operation = document.querySelector("#operation");
    operation.value = "";
    closeModal.classList.add("open");
    operation.focus();
  };
  document.querySelector("#close-back").onclick = hideClose;
  closeModal.onclick = (event) => {
    if (event.target === closeModal) hideClose();
  };
  async function closeBill() {
    const operation = document.querySelector("#operation").value.trim();
    const closed = await api("POST", `/api/v1/bills/${bill.id}/close`, {
      operation_number: operation || null,
    });
    const label = bill.table_label || "Mesa";
    hideClose();
    bill = { status: "none", lines: [], total: 0 };
    renderBill();
    const reference = closed.operation_number ? " · Op. " + closed.operation_number : " · sin Nº de operación";
    flash("Cuenta cerrada · " + label + " · " + money(closed.total) + reference + ". Elegí la siguiente mesa.");
    await renderOpen();
  }
  document.querySelector("#close-ok").onclick = async () => {
    const ok = document.querySelector("#close-ok");
    ok.disabled = true;
    try {
      await closeBill();
    } catch (error) {
      if (error.code === "UNSENT_LINES") {
        bill = await api("GET", `/api/v1/bills/${bill.id}`);
        renderBill();
        const count = (bill.lines || []).filter((line) => line.sent === false)
          .reduce((sum, line) => sum + line.quantity, 0);
        document.querySelector("#close-error").textContent = "Hay " + count + " productos que nunca llegaron a la cocina. Enviá o sacá esos productos antes de cerrar.";
        draftActions.hidden = false;
      } else {
        document.querySelector("#close-error").textContent = error.message;
      }
    } finally {
      ok.disabled = false;
    }
  };
  async function resolveDraft(action) {
    const send = document.querySelector("#close-send");
    const remove = document.querySelector("#close-remove");
    send.disabled = true;
    remove.disabled = true;
    try {
      if (action === "send") {
        await sendDraft();
      } else {
        bill = await api("GET", `/api/v1/bills/${bill.id}`);
        for (const line of bill.lines || []) {
          if (line.sent !== false) continue;
          for (let unit = 0; unit < line.quantity; unit++) {
            bill = await api("POST", `/api/v1/bills/${bill.id}/lines/remove`, {
              product_id: line.product_id, note: line.note || "",
            });
          }
        }
        renderBill();
        // Taking every draft out can leave the table with nothing on it. There
        // is no sale to close then, so leave it open and say so instead of
        // showing the empty-bill error from the API.
        if (!(bill.lines || []).length) {
          hideClose();
          await renderOpen();
          flash("La mesa quedó sin productos y sigue abierta. Si no la vas a usar, anulala.");
          return;
        }
      }
      await closeBill();
    } catch (error) {
      document.querySelector("#close-error").textContent = error.message;
    } finally {
      send.disabled = false;
      remove.disabled = false;
    }
  }
  document.querySelector("#close-send").onclick = () => resolveDraft("send");
  document.querySelector("#close-remove").onclick = () => resolveDraft("remove");
  document.querySelector("#cancel").onclick = async () => {
    if (!bill.id || bill.status !== "open") return;
    try {
      const label = bill.table_label || "Mesa";
      await api("POST", "/api/v1/bills/" + bill.id + "/cancel", {});
      bill = { status: "none", lines: [], total: 0 };
      renderBill();
      flash(label + " anulada.");
      await renderOpen();
    } catch (error) {
      showError(error);
    }
  };
  let dayOpen = false;
  function hideDay() {
    dayOpen = false;
    document.querySelector("#day-total").replaceChildren();
    document.querySelector("#day").textContent = "Día";
  }
  const node = (tag, className, text) => {
    const element = document.createElement(tag);
    if (className) element.className = className;
    if (text !== undefined) element.textContent = text;
    return element;
  };
  async function showDay() {
    const closed = await api("GET", "/api/v1/bills/today");
    dayOpen = true;
    document.querySelector("#day").textContent = "Ocultar día";
    const day = document.querySelector("#day-total");
    day.replaceChildren();
    const openTotal = openTables.reduce((sum, item) => sum + (item.total || 0), 0);
    // The waiter's own day: closed tables split by how they were served.
    const tables = (count) => count + (count === 1 ? " mesa" : " mesas");
    const sum = (list) => list.reduce((total, item) => total + (item.total || 0), 0);
    const here = closed.filter((item) => item.service !== "takeaway");
    const toGo = closed.filter((item) => item.service === "takeaway");
    const stats = node("div", "day-stats");
    const stat = (label, amount, count, tone) => {
      const box = node("div", "day-stat " + (tone || ""));
      box.append(node("span", "kpi-label", label), node("strong", "", money(amount)), node("small", "", tables(count)));
      stats.append(box);
    };
    stat("Mesas cerradas", sum(closed), closed.length, "all");
    stat("Comer en el local", sum(here), here.length);
    stat("Para llevar", sum(toGo), toGo.length, "togo-stat");
    stat("Abiertas ahora", openTotal, openTables.length);
    day.append(stats);

    day.append(node("h3", "day-title", "Tus mesas cerradas"));
    if (closed.length === 0) day.append(node("p", "empty", "Todavía no cerraste mesas hoy."));
    for (const item of closed) {
      const row = node("article", "day-bill");
      const top = node("div", "day-bill-top");
      top.append(node("strong", "", item.table_label || "Mesa"), node("span", "price", money(item.total)));
      const meta = node("small", "", "cerró " + (item.closed_at || "") + " · duró " + lasted(item.duration_minutes) + " · " + item.items + (item.items === 1 ? " producto" : " productos"));
      const kind = node("span", item.service === "takeaway" ? "service-tag togo-tag" : "service-tag", serviceLabel(item.service));
      const detail = node("div", "now-detail");
      const toggle = node("button", "now-toggle", "Ver lo pedido");
      toggle.type = "button";
      toggle.setAttribute("aria-expanded", "false");
      toggle.onclick = async () => {
        if (detail.childElementCount) {
          detail.replaceChildren();
          toggle.textContent = "Ver lo pedido";
          toggle.setAttribute("aria-expanded", "false");
          return;
        }
        try {
          const full = await api("GET", "/api/v1/bills/" + item.id);
          detail.replaceChildren();
          for (const line of full.lines || []) {
            const entry = node("div", "now-line");
            const what = node("span", "", line.quantity + " × " + line.name);
            if (line.note) what.append(node("small", "now-note", line.note));
            entry.append(what, node("span", "price", money(line.quantity * line.unit_amount)));
            detail.append(entry);
          }
          toggle.textContent = "Ocultar";
          toggle.setAttribute("aria-expanded", "true");
        } catch (error) {
          detail.replaceChildren(node("p", "modal-error", error.message));
        }
      };
      row.append(top, meta, kind, toggle, detail);
      const actions = node("div", "day-actions");
      if (item.operation_number) {
        actions.append(node("span", "now-op", "Op. " + item.operation_number));
      } else {
        const add = node("button", "", "Agregar Nº de operación");
        add.type = "button";
        add.onclick = () => {
          const form = node("form", "day-op");
          const input = document.createElement("input");
          input.inputMode = "numeric";
          input.maxLength = 20;
          input.placeholder = "Nº de operación";
          const save = node("button", "primary", "Guardar");
          save.type = "submit";
          const message = node("small", "modal-error");
          form.append(input, save, message);
          form.onsubmit = async (event) => {
            event.preventDefault();
            try {
              await api("POST", "/api/v1/bills/" + item.id + "/operation", { operation_number: input.value });
              await showDay();
            } catch (error) {
              message.textContent = error.message;
            }
          };
          actions.replaceChildren(form);
          input.focus();
        };
        actions.append(add);
      }
      if (item.can_reopen) {
        const reopen = node("button", "", "Reabrir");
        reopen.type = "button";
        let armed = false;
        reopen.onclick = async () => {
          if (!armed) {
            armed = true;
            reopen.textContent = "¿Seguro? Tocá de nuevo";
            return;
          }
          try {
            await api("POST", "/api/v1/bills/" + item.id + "/reopen", {});
            bill = await api("GET", "/api/v1/bills/" + item.id);
            hideDay();
            renderBill();
            await renderOpen();
            flash((item.table_label || "Mesa") + " reabierta. Al cerrarla, anotá el nuevo Nº de operación.");
          } catch (error) {
            showError(error);
          }
        };
        actions.append(reopen);
      } else {
        actions.append(node("small", "day-locked", "Para reabrirla, pedíselo al administrador"));
      }
      row.append(actions);
      day.append(row);
    }

  }
  document.querySelector("#day").onclick = async () => {
    if (dayOpen) {
      hideDay();
      return;
    }
    try {
      await showDay();
    } catch (error) {
      showError(error);
    }
  };
}

start();

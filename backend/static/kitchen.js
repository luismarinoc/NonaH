const statusNode = document.querySelector("#status");
const linesNode = document.querySelector("#lines");
// How long is too long belongs to the branch; ninety minutes until it says
// otherwise. A waiter already reads that very mark on a table, so the kitchen
// uses the same band and the same words.
let lateMinutes = 90;

async function loadBranchSettings() {
  try {
    const settings = await api("GET", "/api/v1/branch-settings" + scope);
    lateMinutes = Number(settings.late_minutes) || 90;
  } catch (_error) {
    // The house default is enough to keep cooking.
  }
}

// The same wait a waiter reads on a table: minutes up to an hour, hours after.
function waitLabel(minutes) {
  const value = Number(minutes) || 0;
  if (value < 1) return "recién llegó";
  if (value < 60) return value + " min";
  const rest = value % 60;
  return Math.floor(value / 60) + " h" + (rest ? " " + rest + " min" : "");
}
const zonesNode = document.querySelector("#zones");

// Forms and cancellations use #lines; the comandas live in the two zones.
function clearBoard() {
  linesNode.replaceChildren();
  document.querySelector("#room-lines").replaceChildren();
  document.querySelector("#togo-lines").replaceChildren();
  zonesNode.hidden = true;
}

// What the screen is showing. The ten second refresh must never rebuild a form
// the cook is typing into: replacing those nodes wipes the fields mid word.
let mode = "starting";

// The admin watches one branch at a time and never works the queue, so the
// branch travels in the address and the action buttons are left out.
let watching = false;
let scope = "";

async function api(method, path, body) {
  const response = await fetch(path, {
    method,
    credentials: "include",
    headers: { "content-type": "application/json", "X-Nonah-Request": "1" },
    body: body ? JSON.stringify(body) : undefined,
  });
  const data = await response.json().catch(() => ({}));
  if (!response.ok) {
    const error = new Error(data.error?.message || "No se pudo completar");
    error.status = response.status;
    throw error;
  }
  return data;
}

function loginForm() {
  if (mode === "login") return;
  mode = "login";
  clearBoard();
  const form = document.createElement("form");
  const user = document.createElement("input");
  user.name = "username";
  user.autocomplete = "username";
  user.required = true;
  user.placeholder = "Usuario";
  const password = document.createElement("input");
  password.name = "password";
  password.type = "password";
  password.required = true;
  password.placeholder = "Contraseña";
  const submit = document.createElement("button");
  submit.type = "submit";
  submit.textContent = "Entrar";
  form.append(user, password, submit);
  form.onsubmit = async (event) => {
    event.preventDefault();
    try {
      await api("POST", "/api/v1/auth/login", { username: user.value, password: password.value });
      await enterSession();
    } catch (error) {
      // Without this the cook types a wrong password and the screen says
      // nothing at all.
      statusNode.textContent = error.message;
    }
  };
  linesNode.append(form);
  document.querySelector("#watch").hidden = true;
  statusNode.textContent = "Inicia sesión con el usuario de cocina.";
}

function passwordForm() {
  if (mode === "password") return;
  mode = "password";
  clearBoard();
  const form = document.createElement("form");
  const current = document.createElement("input");
  current.type = "password";
  current.required = true;
  current.placeholder = "Contraseña actual";
  const next = document.createElement("input");
  next.type = "password";
  next.required = true;
  next.minLength = 12;
  next.placeholder = "Nueva contraseña";
  const submit = document.createElement("button");
  submit.type = "submit";
  submit.textContent = "Guardar";
  form.append(current, next, submit);
  form.onsubmit = async (event) => {
    event.preventDefault();
    try {
      await api("POST", "/api/v1/auth/change-password", {
        current_password: current.value,
        new_password: next.value,
      });
      await enterSession();
    } catch (error) {
      statusNode.textContent = error.message;
    }
  };
  linesNode.append(form);
  statusNode.textContent = "Cambia la contraseña temporal.";
}

async function enterSession() {
  let me;
  try {
    me = await api("GET", "/api/v1/me");
  } catch (error) {
    if (error.status === 401) loginForm();
    else statusNode.textContent = error.message;
    return;
  }
  if (me.must_change_password) {
    passwordForm();
    return;
  }
  try {
    if (me.is_platform_admin) await watchBranches();
    else await chooseBranch(me);
  } catch (error) {
    statusNode.textContent = error.message;
  }
}

async function watchBranches() {
  const places = [];
  for (const company of await api("GET", "/api/v1/companies")) {
    for (const branch of await api("GET", "/api/v1/companies/" + company.id + "/branches")) {
      places.push({ id: branch.id, name: company.name + " · " + branch.name });
    }
  }
  const picker = document.querySelector("#watch-branch");
  picker.replaceChildren();
  for (const place of places) {
    const option = document.createElement("option");
    option.value = place.id;
    option.textContent = place.name;
    picker.append(option);
  }
  document.querySelector("#watch").hidden = false;
  document.querySelector("#logout").hidden = true;
  watching = true;
  if (places.length === 0) {
    statusNode.textContent = "Todavía no hay sucursales.";
    return;
  }
  const asked = new URLSearchParams(location.search).get("branch");
  picker.value = places.some((place) => place.id === asked) ? asked : places[0].id;
  const show = () => {
    scope = "?branch_id=" + encodeURIComponent(picker.value);
    history.replaceState(null, "", "?branch=" + encodeURIComponent(picker.value));
    mode = "lines";
    clearBoard();
    statusNode.textContent = "Cargando comandas…";
    refresh();
  };
  picker.onchange = show;
  show();
}

async function chooseBranch(me) {
  // A cook may enter where the admin's session ended.
  watching = false;
  scope = "";
  document.querySelector("#watch").hidden = true;
  document.querySelector("#logout").hidden = false;
  if (!me.context) {
    const branches = await api("GET", "/api/v1/me/branches");
    if (branches.length === 1) {
      await api("POST", "/api/v1/me/active-branch", { branch_id: branches[0].branch_id });
    } else {
      mode = "branches";
      clearBoard();
      for (const branch of branches) {
        const button = document.createElement("button");
        button.type = "button";
        button.textContent = branch.name;
        button.onclick = async () => {
          await api("POST", "/api/v1/me/active-branch", { branch_id: branch.branch_id });
          mode = "lines";
          refresh();
        };
        linesNode.append(button);
      }
      statusNode.textContent = "Elige la sucursal.";
      return;
    }
  }
  mode = "lines";
  await loadBranchSettings();
  refresh();
}

async function refresh() {
  // The first load can fail on a bad connection; keep trying to enter.
  if (mode === "starting") return enterSession();
  // A form owns the screen until the cook submits it.
  if (mode !== "lines") return;
  // The admin can change branch while an answer is on its way. A late answer
  // for the previous branch must not be drawn under the new name.
  const asked = scope;
  try {
    const response = await fetch("/api/v1/kitchen/lines" + scope, {
      credentials: "include",
      headers: { "X-Nonah-Request": "1" },
    });
    if (response.status === 401) {
      loginForm();
      return;
    }
    if (response.status === 403) {
      const body = await response.json().catch(() => ({}));
      if (body.error?.code === "PASSWORD_CHANGE_REQUIRED") {
        passwordForm();
        return;
      }
    }
    if (!response.ok) throw new Error("No se pueden consultar las comandas.");
    const lines = await response.json();
    const voidResponse = await fetch("/api/v1/kitchen/voids" + scope, {
      credentials: "include",
      headers: { "X-Nonah-Request": "1" },
    });
    if (voidResponse.status === 401) {
      loginForm();
      return;
    }
    if (!voidResponse.ok) throw new Error("No se pueden consultar las anulaciones.");
    const voids = await voidResponse.json();
    if (asked !== scope || mode !== "lines") return;
    clearBoard();
    for (const notice of voids) {
      const card = document.createElement("li");
      card.className = "void";
      const label = document.createElement("strong");
      label.className = "void-label";
      label.textContent = "ANULADO";
      const table = document.createElement("span");
      table.className = "table";
      table.textContent = (notice.table_label || "Sin mesa") + (notice.round > 1 ? " · " + notice.round + "ª vuelta" : "");
      const item = document.createElement("span");
      item.className = "item void-item";
      item.textContent = notice.quantity + " × " + notice.name + (notice.note ? " (" + notice.note + ")" : "");
      const ago = document.createElement("span");
      ago.className = "waiting";
      ago.textContent = "Hace " + notice.minutes_ago + " min";
      const dismiss = document.createElement("button");
      dismiss.type = "button";
      dismiss.textContent = "Descartar";
      dismiss.onclick = async () => {
        try {
          await api("POST", "/api/v1/kitchen/voids/" + notice.id + "/dismiss");
          refresh();
        } catch (error) {
          statusNode.textContent = error.message;
        }
      };
      card.append(label, table, item, ago);
      if (!watching) card.append(dismiss);
      linesNode.append(card);
    }
    zonesNode.hidden = false;
    const roomZone = { list: document.querySelector("#room-lines"), count: document.querySelector("#room-count"), turn: 0 };
    const togoZone = { list: document.querySelector("#togo-lines"), count: document.querySelector("#togo-count"), turn: 0 };
    const finish = async (path, body) => {
      try {
        await api("POST", path, body);
        refresh();
      } catch (error) {
        statusNode.textContent = error.message;
      }
    };
    const groups = new Map();
    let lateCount = 0;
    for (const line of lines) {
      const key = line.bill_id + ":" + line.round;
      let group = groups.get(key);
      if (!group) {
        const zone = line.service === "takeaway" ? togoZone : roomZone;
        const node = document.createElement("li");
        node.className = "comanda";
        if (line.minutes_waiting >= lateMinutes) {
          node.classList.add("late");
          const flag = document.createElement("span");
          flag.className = "late-flag";
          flag.textContent = "+1 h 30";
          flag.title = "Lleva más de una hora y media esperando";
          node.append(flag);
        }
        // The server sends the longest wait first, so this is the cooking order.
        const turn = document.createElement("span");
        turn.className = "turn";
        turn.textContent = String(++zone.turn);
        turn.setAttribute("aria-label", "Turno " + zone.turn);
        if (line.minutes_waiting >= 15) {
          lateCount++;
        }
        const table = document.createElement("span");
        table.className = "table";
        table.textContent = line.table_label || "Sin mesa";
        const waiting = document.createElement("span");
        waiting.className = "waiting";
        waiting.textContent = waitLabel(line.minutes_waiting);
        const heading = document.createElement("header");
        heading.className = "comanda-heading";
        heading.append(turn, table);
        // The round number means nothing to a cook. What matters is whether the
        // table already ordered before, so the first round says nothing and a
        // later one is marked as what it is: more food for a table being served.
        if (line.round > 1) {
          const again = document.createElement("strong");
          again.className = "round";
          again.textContent = line.round + "ª vuelta";
          again.title = "Esta mesa ya había pedido antes";
          heading.append(again);
        }
        heading.append(waiting);
        const items = document.createElement("ul");
        items.className = "comanda-lines";
        node.append(heading, items);
        zone.list.append(node);
        group = { node, items, ids: [] };
        groups.set(key, group);
      }
      const row = document.createElement("li");
      const item = document.createElement("span");
      item.className = "item";
      item.textContent = line.quantity + " × " + line.name + (line.note ? " (" + line.note + ")" : "");
      const done = document.createElement("button");
      done.type = "button";
      done.textContent = "Listo";
      done.onclick = () => finish("/api/v1/kitchen/lines/" + line.id + "/ready");
      row.append(item);
      if (!watching) row.append(done);
      group.items.append(row);
      group.ids.push(line.id);
    }
    // With a single product "Listo" already finishes the comanda.
    for (const group of groups.values()) {
      if (watching || group.ids.length < 2) continue;
      const all = document.createElement("button");
      all.type = "button";
      all.className = "all-ready";
      all.textContent = "Todo";
      all.title = "Toda la orden está lista";
      all.onclick = () => finish("/api/v1/kitchen/ready", { line_ids: group.ids });
      group.node.append(all);
    }
    for (const zone of [roomZone, togoZone]) {
      zone.count.textContent = String(zone.turn);
      if (zone.turn) continue;
      const none = document.createElement("li");
      none.className = "none";
      none.textContent = "Sin pedidos";
      zone.list.append(none);
    }
    // The count is read at a glance from across the kitchen, so it has to say
    // "1 comanda demorada", never "1 demoradas". The late count is comandas,
    // not lines: a whole block waits together.
    const count = (total, one, many) => `${total} ${total === 1 ? one : many}`;
    statusNode.textContent =
      (lines.length ? count(lines.length, "línea abierta", "líneas abiertas") : "No hay líneas abiertas.") +
      (lateCount ? ` · ${count(lateCount, "comanda demorada", "comandas demoradas")}` : "") +
      (voids.length ? ` · ${count(voids.length, "anulación pendiente", "anulaciones pendientes")}` : "");
  } catch (error) {
    statusNode.textContent = error.message;
  }
}

document.querySelector("#logout").onclick = async () => {
  try {
    await api("POST", "/api/v1/auth/logout", {});
  } catch (error) {
    statusNode.textContent = error.message;
  }
  loginForm();
};
enterSession();
setInterval(refresh, 10000);

const statusNode = document.querySelector("#status");
const linesNode = document.querySelector("#lines");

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
  linesNode.replaceChildren();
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
    await api("POST", "/api/v1/auth/login", { username: user.value, password: password.value });
    await enterSession();
  };
  linesNode.append(form);
  statusNode.textContent = "Inicia sesión con el usuario de cocina.";
}

function passwordForm() {
  linesNode.replaceChildren();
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
    await api("POST", "/api/v1/auth/change-password", {
      current_password: current.value,
      new_password: next.value,
    });
    await enterSession();
  };
  linesNode.append(form);
  statusNode.textContent = "Cambia la contraseña temporal.";
}

async function enterSession() {
  const me = await api("GET", "/api/v1/me");
  if (me.must_change_password) {
    passwordForm();
    return;
  }
  if (!me.context) {
    const branches = await api("GET", "/api/v1/me/branches");
    if (branches.length === 1) {
      await api("POST", "/api/v1/me/active-branch", { branch_id: branches[0].branch_id });
    } else {
      linesNode.replaceChildren();
      for (const branch of branches) {
        const button = document.createElement("button");
        button.type = "button";
        button.textContent = branch.name;
        button.onclick = async () => {
          await api("POST", "/api/v1/me/active-branch", { branch_id: branch.branch_id });
          refresh();
        };
        linesNode.append(button);
      }
      statusNode.textContent = "Elige la sucursal.";
      return;
    }
  }
  refresh();
}

async function refresh() {
  try {
    const response = await fetch("/api/v1/kitchen/lines", {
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
    const voidResponse = await fetch("/api/v1/kitchen/voids", {
      credentials: "include",
      headers: { "X-Nonah-Request": "1" },
    });
    if (voidResponse.status === 401) {
      loginForm();
      return;
    }
    if (!voidResponse.ok) throw new Error("No se pueden consultar las anulaciones.");
    const voids = await voidResponse.json();
    linesNode.replaceChildren();
    for (const notice of voids) {
      const card = document.createElement("li");
      card.className = "void";
      const label = document.createElement("strong");
      label.className = "void-label";
      label.textContent = "ANULADO";
      const table = document.createElement("span");
      table.className = "table";
      table.textContent = (notice.table_label || "Sin mesa") + " · Comanda " + notice.round;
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
      card.append(label, table, item, ago, dismiss);
      linesNode.append(card);
    }
    const groups = new Map();
    let lateCount = 0;
    for (const line of lines) {
      const key = line.bill_id + ":" + line.round;
      let group = groups.get(key);
      if (!group) {
        group = document.createElement("li");
        group.className = "comanda";
        if (line.minutes_waiting >= 15) {
          group.classList.add("late");
          lateCount++;
        }
        const table = document.createElement("span");
        table.className = "table";
        table.textContent = line.table_label || "Sin mesa";
        if (line.service === "takeaway") {
          const togo = document.createElement("strong");
          togo.className = "togo";
          togo.textContent = "PARA LLEVAR";
          table.append(" ", togo);
        }
        const round = document.createElement("strong");
        round.className = "round";
        round.textContent = "Comanda " + line.round;
        const waiting = document.createElement("span");
        waiting.className = "waiting";
        waiting.textContent = line.minutes_waiting + " min";
        const heading = document.createElement("header");
        heading.className = "comanda-heading";
        heading.append(table, round, waiting);
        const items = document.createElement("ul");
        items.className = "comanda-lines";
        group.append(heading, items);
        linesNode.append(group);
        groups.set(key, group);
      }
      const row = document.createElement("li");
      const item = document.createElement("span");
      item.className = "item";
      item.textContent = line.quantity + " × " + line.name + (line.note ? " (" + line.note + ")" : "");
      const done = document.createElement("button");
      done.type = "button";
      done.textContent = "Listo";
      done.onclick = async () => {
        await fetch("/api/v1/kitchen/lines/" + line.id + "/ready", {
          method: "POST",
          credentials: "include",
          headers: { "X-Nonah-Request": "1" },
        });
        refresh();
      };
      row.append(item, done);
      group.querySelector(".comanda-lines").append(row);
    }
    statusNode.textContent = (lines.length ? `${lines.length} líneas abiertas` : "No hay líneas abiertas.") + (lateCount ? ` · ${lateCount} demoradas` : "") + (voids.length ? ` · ${voids.length} anulaciones pendientes` : "");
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
refresh();
setInterval(refresh, 10000);

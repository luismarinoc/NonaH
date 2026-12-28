const app = document.querySelector("#app");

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
    const error = new Error(data.error?.message || "No se pudo completar");
    error.code = data.error?.code;
    throw error;
  }
  return data;
}

function money(amount) {
  return new Intl.NumberFormat("es-CL", { style: "currency", currency: "CLP", maximumFractionDigits: 0 }).format(amount);
}

function screen(title, body) {
  app.innerHTML = `<h1>${title}</h1>${body}`;
}

function showError(error) {
  const node = document.querySelector(".error");
  if (node) node.textContent = error.message;
}

async function start() {
  try {
    const me = await api("GET", "/api/v1/me");
    if (me.must_change_password) return passwordScreen();
    if (!me.context) return branchScreen();
    return floor(me);
  } catch {
    loginScreen();
  }
}

function loginScreen() {
  screen("Entrar", `
    <form id="login" class="stack">
      <label>Usuario<input name="username" autocomplete="username" required></label>
      <label>Contraseña<input name="password" type="password" autocomplete="current-password" required></label>
      <p class="error"></p>
      <button class="primary" type="submit">Entrar</button>
    </form>`);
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

function passwordScreen() {
  screen("Nueva contraseña", `
    <form id="password" class="stack">
      <label>Actual<input name="current_password" type="password" required></label>
      <label>Nueva<input name="new_password" type="password" minlength="12" required></label>
      <p class="error"></p>
      <button class="primary" type="submit">Guardar</button>
    </form>`);
  document.querySelector("#password").onsubmit = async (event) => {
    event.preventDefault();
    const form = new FormData(event.target);
    try {
      await api("POST", "/api/v1/auth/change-password", {
        current_password: form.get("current_password"),
        new_password: form.get("new_password"),
      });
      start();
    } catch (error) {
      showError(error);
    }
  };
}

async function branchScreen() {
  const branches = await api("GET", "/api/v1/me/branches");
  screen("Sucursal", `<div class="stack" id="branches"></div>`);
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

async function floor() {
  const catalog = await api("GET", "/api/v1/catalog");
  let bill = await api("GET", "/api/v1/bills/current");
  screen("Cuenta", `
    <div class="products" id="products"></div>
    <section class="ticket">
      <div id="lines"></div>
      <p class="total" id="total"></p>
      <div class="stack">
        <button class="primary" id="close" type="button">Cerrar cuenta</button>
        <button id="day" type="button">Ver el día</button>
        <p class="error"></p>
        <p id="day-total"></p>
      </div>
    </section>`);
  const products = document.querySelector("#products");
  for (const item of catalog) {
    const button = document.createElement("button");
    const name = document.createElement("span");
    name.textContent = item.name;
    const amount = document.createElement("span");
    amount.className = "amount";
    amount.textContent = money(item.amount);
    button.append(name, amount);
    button.onclick = async () => {
      try {
        if (!bill.id) {
          bill = await api("POST", "/api/v1/bills", { table_label: "Mostrador" });
        }
        await api("POST", `/api/v1/bills/${bill.id}/lines`, { product_id: item.id, quantity: 1 });
        bill = await api("GET", `/api/v1/bills/${bill.id}`);
        renderBill();
      } catch (error) {
        showError(error);
      }
    };
    products.append(button);
  }
  function renderBill() {
    const lines = document.querySelector("#lines");
    lines.replaceChildren();
    for (const line of bill.lines || []) {
      const row = document.createElement("p");
      row.className = "row";
      const label = document.createElement("span");
      label.textContent = line.quantity + " " + line.name;
      const value = document.createElement("span");
      value.textContent = money(line.quantity * line.unit_amount);
      row.append(label, value);
      lines.append(row);
    }
    document.querySelector("#total").textContent = money(bill.total || 0);
  }
  renderBill();
  document.querySelector("#close").onclick = async () => {
    if (!bill.id) return;
    try {
      bill = await api("POST", `/api/v1/bills/${bill.id}/close`, {});
      renderBill();
      document.querySelector("#close").disabled = true;
    } catch (error) {
      showError(error);
    }
  };
  document.querySelector("#day").onclick = async () => {
    const report = await api("GET", "/api/v1/reports/day");
    const day = document.querySelector("#day-total");
    day.replaceChildren();
    const summary = document.createElement("p");
    summary.textContent = `${report.bill_count} cuentas · ${money(report.total)}`;
    day.append(summary);
    for (const line of report.lines || []) {
      const row = document.createElement("p");
      row.className = "row";
      const label = document.createElement("span");
      label.textContent = line.quantity + " " + line.name;
      const value = document.createElement("span");
      value.textContent = money(line.amount);
      row.append(label, value);
      day.append(row);
    }
  };
}

start();

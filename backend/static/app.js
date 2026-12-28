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
    if (me.is_platform_admin && !me.context) return setupScreen();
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

function setupScreen() {
  const state = { companyId: null, branchId: null };
  screen("Local", `
    <div class="stack" id="existing"></div>
    <form id="company" class="stack">
      <label>Empresa<input name="name" required></label>
      <button class="primary" type="submit">Crear empresa</button>
    </form>
    <form id="branch" class="stack" hidden>
      <label>Sucursal<input name="name" required></label>
      <button class="primary" type="submit">Crear sucursal</button>
    </form>
    <form id="product" class="stack" hidden>
      <label>Producto<input name="name" required></label>
      <label>Precio<input name="amount" inputmode="numeric" required></label>
      <button class="primary" type="submit">Agregar a la carta</button>
    </form>
    <form id="waiter" class="stack" hidden>
      <label>Rol<select name="role"><option value="waiter">Garzón</option><option value="kitchen">Cocina</option></select></label>
      <label>Usuario<input name="username" autocomplete="off" required></label>
      <label>Contraseña temporal<input name="password" type="password" minlength="12" required></label>
      <button class="primary" type="submit">Crear garzón</button>
    </form>
    <div id="priced"></div>
    <button id="branch-day" type="button" hidden>Ver el día</button>
    <div id="day-box"></div>
    <p id="setup-note"></p>
    <p class="error"></p>`);
  const note = document.querySelector("#setup-note");
  function showBranchTools() {
    document.querySelector("#product").hidden = false;
    document.querySelector("#waiter").hidden = false;
    document.querySelector("#branch-day").hidden = false;
    loadProducts().catch(showError);
  }
  async function loadProducts() {
    const products = await api("GET", "/api/v1/branches/" + state.branchId + "/products");
    const list = document.querySelector("#priced");
    list.replaceChildren();
    for (const item of products) {
      const row = document.createElement("p");
      row.className = "row";
      const label = document.createElement("span");
      label.textContent = item.name + " · " + money(item.amount);
      const price = document.createElement("input");
      price.inputMode = "numeric";
      price.value = String(item.amount);
      const save = document.createElement("button");
      save.type = "button";
      save.textContent = "Precio";
      save.onclick = async () => {
        await api("POST", "/api/v1/branches/" + state.branchId + "/prices", {
          product_id: item.id,
          amount: Number(price.value),
        });
        note.textContent = "Precio actualizado.";
        await loadProducts();
      };
      const hide = document.createElement("button");
      hide.type = "button";
      hide.textContent = "Ocultar";
      hide.onclick = async () => {
        await api("POST", "/api/v1/products/" + item.id + "/disable", {});
        note.textContent = "Producto oculto.";
        await loadProducts();
      };
      row.append(label, price, save, hide);
      list.append(row);
    }
  }
  async function loadExisting() {
    const companies = await api("GET", "/api/v1/companies");
    const list = document.querySelector("#existing");
    list.replaceChildren();
    for (const company of companies) {
      const add = document.createElement("button");
      add.textContent = "Sucursal en " + company.name;
      add.onclick = () => {
        state.companyId = company.id;
        state.branchId = null;
        note.textContent = add.textContent;
        document.querySelector("#branch").hidden = false;
      };
      list.append(add);
      const branches = await api("GET", "/api/v1/companies/" + company.id + "/branches");
      for (const branch of branches) {
        const button = document.createElement("button");
        button.textContent = company.name + " · " + branch.name;
        button.onclick = () => {
          state.companyId = company.id;
          state.branchId = branch.id;
          note.textContent = button.textContent;
          document.querySelector("#branch").hidden = false;
          showBranchTools();
        };
        list.append(button);
      }
    }
  }
  loadExisting().catch(showError);
  document.querySelector("#branch-day").onclick = async () => {
    const report = await api("GET", "/api/v1/branches/" + state.branchId + "/day");
    const box = document.querySelector("#day-box");
    box.replaceChildren();
    const summary = document.createElement("p");
    summary.textContent = money(report.total);
    box.append(summary);
    for (const line of report.lines || []) {
      const row = document.createElement("p");
      row.textContent = line.quantity + " " + line.name;
      box.append(row);
    }
  };
  document.querySelector("#company").onsubmit = async (event) => {
    event.preventDefault();
    try {
      const name = new FormData(event.target).get("name");
      const company = await api("POST", "/api/v1/companies", { code: String(name).trim(), name });
      state.companyId = company.id;
      note.textContent = "Empresa lista.";
      document.querySelector("#branch").hidden = false;
    } catch (error) {
      showError(error);
    }
  };
  document.querySelector("#branch").onsubmit = async (event) => {
    event.preventDefault();
    try {
      const name = new FormData(event.target).get("name");
      const branch = await api("POST", `/api/v1/companies/${state.companyId}/branches`, {
        code: String(name).trim(),
        name,
        timezone: "America/Santiago",
      });
      state.branchId = branch.id;
      note.textContent = "Sucursal lista.";
      showBranchTools();
      await loadExisting();
    } catch (error) {
      showError(error);
    }
  };
  document.querySelector("#product").onsubmit = async (event) => {
    event.preventDefault();
    const form = new FormData(event.target);
    try {
      const product = await api("POST", `/api/v1/companies/${state.companyId}/products`, { name: form.get("name") });
      await api("POST", `/api/v1/branches/${state.branchId}/prices`, {
        product_id: product.id,
        amount: Number(form.get("amount")),
      });
      note.textContent = "Producto agregado.";
      event.target.reset();
      await loadProducts();
    } catch (error) {
      showError(error);
    }
  };
  document.querySelector("#waiter").onsubmit = async (event) => {
    event.preventDefault();
    const form = new FormData(event.target);
    try {
      const user = await api("POST", "/api/v1/users", {
        username: form.get("username"),
        temporary_password: form.get("password"),
      });
      await api("POST", "/api/v1/memberships", {
        user_id: user.id,
        company_id: state.companyId,
        role: "member",
      });
      await api("POST", "/api/v1/assignments", {
        user_id: user.id,
        branch_id: state.branchId,
        role: form.get("role"),
      });
      note.textContent = "Garzón creado. Ya puede entrar y cambiar la contraseña.";
      event.target.reset();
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
    <div class="stack" id="open-bills"></div>
    <button id="new-table" type="button">Nueva mesa</button>
    <label>Mesa<input id="table" value="Mostrador"></label>
    <label>Nota para el siguiente producto<input id="line-note" maxlength="80" autocomplete="off" placeholder="Ej. sin cebolla"></label>
    <div class="products" id="products"></div>
    <section class="ticket">
      <p id="table-label"></p>
      <div id="lines"></div>
      <p class="total" id="total"></p>
      <label>Nº operación<input id="operation" inputmode="numeric" autocomplete="off"></label>
      <div class="stack">
        <button class="primary" id="close" type="button">Cerrar cuenta</button>
        <button id="cancel" type="button">Anular mesa</button>
        <button id="day" type="button">Ver el día</button>
        <button id="logout" type="button">Salir</button>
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
        if (!bill.id || bill.status === "closed" || bill.status === "none") {
          const table = document.querySelector("#table").value.trim() || "Mostrador";
          bill = await api("POST", "/api/v1/bills", { table_label: table });
        }
        const note = document.querySelector("#line-note");
        await api("POST", `/api/v1/bills/${bill.id}/lines`, { product_id: item.id, quantity: 1, note: note.value });
        note.value = "";
        bill = await api("GET", `/api/v1/bills/${bill.id}`);
        renderBill();
        await renderOpen();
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
      label.textContent = line.quantity + " " + line.name + (line.ready ? " · listo" : "");
      if (line.note) {
        const note = document.createElement("small");
        note.textContent = line.note;
        label.append(document.createElement("br"), note);
      }
      const value = document.createElement("span");
      value.textContent = money(line.quantity * line.unit_amount);
      const less = document.createElement("button");
      less.type = "button";
      less.textContent = "−";
      less.onclick = async () => {
        bill = await api("POST", "/api/v1/bills/" + bill.id + "/lines/remove", { product_id: line.product_id, note: line.note });
        renderBill();
        await renderOpen();
      };
      row.append(label, value, less);
      lines.append(row);
    }
    document.querySelector("#total").textContent = money(bill.total || 0);
    const tableLabel = document.querySelector("#table-label");
    tableLabel.textContent = bill.table_label || "";
  }
  setInterval(async () => {
    if (!bill.id || bill.status !== "open") return;
    try {
      bill = await api("GET", "/api/v1/bills/" + bill.id);
      renderBill();
    } catch (_error) {
      /* the next tap shows the error */
    }
  }, 5000);
  async function renderOpen() {
    const open = await api("GET", "/api/v1/bills/open");
    const list = document.querySelector("#open-bills");
    list.replaceChildren();
    for (const item of open) {
      const button = document.createElement("button");
      button.textContent = (item.table_label || "Mesa") + " · " + money(item.total);
      button.onclick = async () => {
        bill = await api("GET", "/api/v1/bills/" + item.id);
        document.querySelector("#table").value = bill.table_label || "";
        renderBill();
      };
      list.append(button);
    }
  }
  document.querySelector("#new-table").onclick = () => {
    bill = { status: "none", lines: [], total: 0 };
    renderBill();
    document.querySelector("#table-label").textContent = "Nueva mesa";
  };
  renderBill();
  await renderOpen();
  document.querySelector("#close").onclick = async () => {
    if (!bill.id || bill.status === "closed") return;
    const operation = document.querySelector("#operation").value.trim();
    try {
      const closed = await api("POST", `/api/v1/bills/${bill.id}/close`, {
        operation_number: operation || null,
      });
      document.querySelector("#operation").value = "";
      bill = { status: "none", lines: [], total: 0 };
      renderBill();
      document.querySelector("#table-label").textContent = "Cuenta cerrada · " + money(closed.total);
      await renderOpen();
    } catch (error) {
      showError(error);
    }
  };
  document.querySelector("#cancel").onclick = async () => {
    if (!bill.id || bill.status !== "open") return;
    try {
      await api("POST", "/api/v1/bills/" + bill.id + "/cancel", {});
      bill = { status: "none", lines: [], total: 0 };
      renderBill();
      document.querySelector("#table-label").textContent = "Mesa anulada";
      await renderOpen();
    } catch (error) {
      showError(error);
    }
  };
  document.querySelector("#logout").onclick = async () => {
    try {
      await api("POST", "/api/v1/auth/logout", {});
    } catch (error) {
      showError(error);
    }
    loginScreen();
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
    const closed = await api("GET", "/api/v1/bills/today");
    for (const item of closed) {
      const row = document.createElement("p");
      row.className = "row";
      const label = document.createElement("span");
      label.textContent = (item.table_label || "Mesa") + " · " + money(item.total);
      const undo = document.createElement("button");
      undo.type = "button";
      undo.textContent = "Anular";
      undo.onclick = async () => {
        await api("POST", "/api/v1/bills/" + item.id + "/cancel", {});
        document.querySelector("#day").click();
      };
      row.append(label, undo);
      day.append(row);
    }
  };
}

start();

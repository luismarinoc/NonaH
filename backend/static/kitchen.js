const statusNode = document.querySelector("#status");
const linesNode = document.querySelector("#lines");

async function refresh() {
  try {
    const response = await fetch("/api/v1/kitchen/lines", {
      credentials: "include",
      headers: { "X-Nonah-Request": "1" },
    });
    if (!response.ok) throw new Error("No se pueden consultar las comandas. Inicia sesión en cocina y selecciona tu sucursal.");
    const lines = await response.json();
    linesNode.replaceChildren();
    for (const line of lines) {
      const row = document.createElement("li");
      const table = document.createElement("span");
      table.className = "table";
      table.textContent = line.table_label || "Sin mesa";
      const item = document.createElement("span");
      item.className = "item";
      item.textContent = line.quantity + " × " + line.name + (line.note ? " (" + line.note + ")" : "");
      row.append(table, item);
      linesNode.append(row);
    }
    statusNode.textContent = lines.length ? `${lines.length} líneas abiertas` : "No hay líneas abiertas.";
  } catch (error) {
    statusNode.textContent = error.message;
  }
}

refresh();
setInterval(refresh, 10000);
